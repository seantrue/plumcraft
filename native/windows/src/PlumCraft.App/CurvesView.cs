// The curves editor (docs/shell-interface.md 12.21; note 24 section 27: the Windows editors in C# on the
// core's models): the Mac's CurvesEditorView in WinUI, drawn with Win2D from the kit's CurvesModel.
//
// - Tabs: All (the master curve), then the channels the last run names (Red, Green, Blue before a run;
//   none for one channel), each marked • when its curve is edited.
// - On, Presets, Equalize (needs the run's histogram), Reset: the core's commands.
// - The plot: the tab's histogram behind, the grid and the diagonal, the other edited curves as ghosts,
//   then the tab's curve and its points. Press adds a point (or takes the one under it), drag moves it
//   between its neighbours, drag well off the plot removes it, double-click removes the point under the
//   pointer. With the plot focused, Left and Right pick a point, Up and Down move it (Shift: further),
//   Delete removes it. A gesture is the view's until it lifts, then one `curves.edit`: one undo step.
// - The preview: the run's picture through the curves' 8-bit tables when the run says that shows what
//   they do (`live`), else the last result as it is.

using System.Numerics;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Geometry;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using PlumCraft.App.Canvas;
using PlumCraft.Kit;
using PlumCraft.Models;
using Windows.System;
using Windows.UI;

namespace PlumCraft.App;

public sealed class CurvesView : Grid
{
    /// <summary>The plot's side, and the preview's, in DIPs.</summary>
    const float Side = 300;
    /// <summary>The plot's margin inside its square, so the end points show whole.</summary>
    const float Inset = 10;
    /// <summary>How near (DIPs) a press must be to take a point.</summary>
    const float Grab = 10;
    /// <summary>How far past the plot a drag removes its point, in DIPs.</summary>
    const float RemoveBeyond = 24;

    readonly CurvesModel model;
    readonly Pictures? pictures;
    readonly StackPanel tabs = new() { Orientation = Orientation.Horizontal, Spacing = 4 };
    readonly CheckBox on = new() { Content = "On", MinWidth = 0 };
    readonly Button equalize = new() { Content = "Equalize" };
    readonly Button reset = new() { Content = "Reset" };
    readonly CanvasControl plot = new() { Width = Side, Height = Side, IsTabStop = true, UseSystemFocusVisuals = true };
    readonly CanvasControl preview = new() { Width = Side, Height = Side };
    readonly TextBlock caption = new() { Style = Ui.TextStyle("CaptionTextBlockStyle"), Foreground = Ui.Brush("TextFillColorSecondaryBrush"), TextWrapping = TextWrapping.Wrap, MaxWidth = Side };
    readonly TextBlock error = new() { Foreground = new SolidColorBrush(Microsoft.UI.Colors.IndianRed), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
    bool showing;
    /// <summary>The point the keyboard moves: the last pressed or picked.</summary>
    int selected = -1;
    /// <summary>The preview: the run's picture's bytes (straight RGBA) and the bitmap made of them through the curves shown.</summary>
    string? sourceHandle;
    (int w, int h, byte[] rgba)? source;
    string? sourceMiss;
    CanvasBitmap? shown;
    string? shownFor;
    bool loading;

    public CurvesView(CurvesModel model, Pictures? pictures)
    {
        this.model = model;
        this.pictures = pictures;
        Padding = new Thickness(20, 12, 20, 20);
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Children.Add(tabs);

        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(0, 8, 0, 8) };
        ToolTipService.SetToolTip(on, "Apply this curve");
        on.Click += (_, _) => model.SetEnabled(on.IsChecked == true);
        var presets = new MenuFlyout { Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft };
        foreach (var (name, help) in Curves.Presets)
        {
            var item = new MenuFlyoutItem { Text = name };
            ToolTipService.SetToolTip(item, help);
            item.Click += (_, _) => model.Preset(name);
            presets.Items.Add(item);
        }
        var presetsButton = new DropDownButton { Content = "Presets", Flyout = presets };
        equalize.Click += (_, _) => model.Equalize();
        reset.Click += (_, _) => model.Reset();
        ToolTipService.SetToolTip(reset, "Back to a straight line");
        controls.Children.Add(on);
        controls.Children.Add(presetsButton);
        controls.Children.Add(equalize);
        controls.Children.Add(reset);
        Children.Add(controls.At(0, 1));

        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 16 };
        AutomationProperties.SetName(plot, "Curve plot");
        ToolTipService.SetToolTip(plot, "Press to add a point; drag one to move it; drag it well off the plot, or double-click it, to remove it");
        plot.Draw += DrawPlot;
        plot.PointerPressed += Pressed;
        plot.PointerMoved += Moved;
        plot.PointerReleased += Released;
        plot.PointerCaptureLost += (_, _) => model.Lift();
        plot.DoubleTapped += TappedTwice;
        plot.KeyDown += Key;
        row.Children.Add(plot);
        var right = new StackPanel { Spacing = 6 };
        AutomationProperties.SetName(preview, "Curves preview");
        preview.Draw += DrawPreview;
        right.Children.Add(preview);
        right.Children.Add(caption);
        row.Children.Add(right);
        Children.Add(row.At(0, 2));
        Children.Add(error.At(0, 3));

        model.Changed += Show;
        Unloaded += (_, _) => model.Changed -= Show;
        Show();
    }

    void Show()
    {
        if (showing) return;
        showing = true;
        try
        {
            var names = model.Tabs;
            if (tabs.Children.Count != names.Count || tabs.Children.OfType<ToggleButton>().Select(b => b.Tag as string).Where((t, k) => t != names[k]).Any())
            {
                tabs.Children.Clear();
                for (int k = 0; k < names.Count; k++)
                {
                    int tab = k;
                    var b = new ToggleButton { Tag = names[k], MinWidth = 56 };
                    ToolTipService.SetToolTip(b, k == 0 ? "Every channel, before its own curve" : "This channel, after the All curve");
                    b.Click += (_, _) =>
                    {
                        model.Tab = tab;
                        selected = -1;
                        Show();
                    };
                    tabs.Children.Add(b);
                }
            }
            for (int k = 0; k < tabs.Children.Count; k++)
            {
                var b = (ToggleButton)tabs.Children[k];
                var label = model.Edited(k) ? $"{names[k]} •" : names[k];
                b.Content = label;
                AutomationProperties.SetName(b, names[k]);
                b.IsChecked = model.Tab == k;
            }
            on.IsChecked = model.Curve.Enabled;
            equalize.IsEnabled = model.CanEqualize;
            ToolTipService.SetToolTip(equalize, model.CanEqualize ? "Points at the quantiles of the channel's values" : "Run the graph first: equalizing needs the channel's histogram");
            reset.IsEnabled = !model.Curve.IsIdentity;
            error.Text = model.Error ?? "";
            error.Visibility = model.Error is null ? Visibility.Collapsed : Visibility.Visible;
            if (selected >= model.Curve.Points.Count) selected = -1;
            plot.Invalidate();
            Preview();
        }
        finally { showing = false; }
    }

    // ---------- the plot ----------

    Rect Inner => new(Inset, Inset, Side - 2 * Inset, Side - 2 * Inset);

    readonly record struct Rect(float X, float Y, float W, float H)
    {
        public float Bottom => Y + H;
    }

    Vector2 ToScreen(double x, double y)
    {
        var r = Inner;
        return new((float)(r.X + x * r.W), (float)(r.Bottom - y * r.H));
    }

    (double x, double y) ToUnit(Windows.Foundation.Point p)
    {
        var r = Inner;
        return ((p.X - r.X) / Math.Max(1, r.W), (r.Bottom - p.Y) / Math.Max(1, r.H));
    }

    double Reach => Grab / Math.Max(1, Inner.W);

    static Color Res(string key, Color fallback) => Application.Current.Resources.TryGetValue(key, out var v) ? v switch
    {
        Color c => c,
        SolidColorBrush b => b.Color,
        _ => fallback,
    } : fallback;

    Color Channel(int k) => k switch
    {
        1 => Color.FromArgb(255, 220, 80, 80),
        2 => Color.FromArgb(255, 90, 190, 100),
        3 => Color.FromArgb(255, 90, 140, 230),
        _ => Appearance.Dark ? Color.FromArgb(255, 235, 235, 235) : Color.FromArgb(255, 30, 30, 30),
    };

    static Color Fade(Color c, double a) => Color.FromArgb((byte)(c.A * a), c.R, c.G, c.B);

    void DrawPlot(CanvasControl sender, CanvasDrawEventArgs e)
    {
        var ds = e.DrawingSession;
        var field = Res("ControlFillColorSecondaryBrush", Color.FromArgb(20, 128, 128, 128));
        var dim = Res("TextFillColorSecondary", Color.FromArgb(255, 128, 128, 128));
        var accent = Res("SystemAccentColor", Color.FromArgb(255, 0, 120, 215));
        ds.FillRoundedRectangle(0, 0, Side, Side, 6, 6, field);
        var r = Inner;
        // the tab's histogram behind, square-root scaled
        var hist = model.Histogram;
        var top = hist.Length > 0 ? hist.Max() : 0;
        if (top > 0)
        {
            var bw = r.W / hist.Length;
            var c = Fade(Channel(model.Tab), 0.22);
            for (int i = 0; i < hist.Length; i++)
            {
                var h = (float)Math.Sqrt(hist[i] / top) * r.H * 0.9f;
                if (h > 0) ds.FillRectangle(r.X + i * bw, r.Bottom - h, bw + 0.75f, h, c);
            }
        }
        // the grid in quarters, and the diagonal
        var grid = Fade(dim, 0.4);
        foreach (var q in new[] { 0.25, 0.5, 0.75 })
        {
            ds.DrawLine(ToScreen(q, 0), ToScreen(q, 1), grid, 0.5f);
            ds.DrawLine(ToScreen(0, q), ToScreen(1, q), grid, 0.5f);
        }
        ds.DrawLine(ToScreen(0, 0), ToScreen(1, 1), Fade(dim, 0.6), 0.5f);
        // the other edited curves as ghosts, then the tab's
        for (int k = 0; k < Math.Min(model.Tabs.Count, 4); k++)
            if (k != model.Tab && model.Edited(k)) DrawCurve(ds, model.Set[k], Fade(Channel(k), 0.35), 1);
        var cur = model.Curve;
        DrawCurve(ds, cur, cur.Enabled ? Channel(model.Tab) : dim, 2);
        // the points over the line
        for (int i = 0; i < cur.Points.Count; i++)
        {
            var s = ToScreen(cur.Points[i].X, cur.Points[i].Y);
            var held = model.Dragging == i;
            var radius = held || i == selected ? 7f : 5f;
            if (held && model.Removing) ds.DrawCircle(s, radius, Microsoft.UI.Colors.IndianRed, 1.5f);
            else
            {
                ds.FillCircle(s, radius, Microsoft.UI.Colors.White);
                ds.DrawCircle(s, radius, accent, 1.5f);
            }
        }
    }

    void DrawCurve(CanvasDrawingSession ds, CurvesCurve c, Color color, float width)
    {
        using var b = new CanvasPathBuilder(ds);
        for (int i = 0; i <= 128; i++)
        {
            double x = i / 128.0;
            var p = ToScreen(x, c.Enabled ? Curves.Evaluate(c.Points, x) : x);
            if (i == 0) b.BeginFigure(p); else b.AddLine(p);
        }
        b.EndFigure(CanvasFigureLoop.Open);
        using var g = CanvasGeometry.CreatePath(b);
        ds.DrawGeometry(g, color, width);
    }

    void Pressed(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(plot);
        if (!pt.Properties.IsLeftButtonPressed) return;
        plot.Focus(FocusState.Pointer);
        var (x, y) = ToUnit(pt.Position);
        if (model.Press(x, y, Reach) is { } i) selected = i;
        plot.CapturePointer(e.Pointer);
        e.Handled = true;
    }

    void Moved(object sender, PointerRoutedEventArgs e)
    {
        if (model.Dragging is null) return;
        var p = e.GetCurrentPoint(plot).Position;
        var (x, y) = ToUnit(p);
        var outside = p.X < -RemoveBeyond || p.Y < -RemoveBeyond || p.X > Side + RemoveBeyond || p.Y > Side + RemoveBeyond;
        model.Drag(x, y, outside);
        e.Handled = true;
    }

    void Released(object sender, PointerRoutedEventArgs e)
    {
        model.Lift();
        plot.ReleasePointerCapture(e.Pointer);
        e.Handled = true;
    }

    void TappedTwice(object sender, DoubleTappedRoutedEventArgs e)
    {
        var (x, y) = ToUnit(e.GetPosition(plot));
        if (Curves.Hit(model.Curve, x, y, Reach) is { } i)
        {
            model.RemoveAt(i);
            selected = -1;
        }
        e.Handled = true;
    }

    void Key(object sender, KeyRoutedEventArgs e)
    {
        var n = model.Curve.Points.Count;
        var shift = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift) & Windows.UI.Core.CoreVirtualKeyStates.Down) != 0;
        switch (e.Key)
        {
            case VirtualKey.Left: selected = selected <= 0 ? n - 1 : selected - 1; plot.Invalidate(); break;
            case VirtualKey.Right: selected = (selected + 1) % n; plot.Invalidate(); break;
            case VirtualKey.Up when selected >= 0: model.Nudge(selected, shift ? 0.1 : 0.01); break;
            case VirtualKey.Down when selected >= 0: model.Nudge(selected, shift ? -0.1 : -0.01); break;
            case VirtualKey.Delete or VirtualKey.Back when selected >= 0:
                model.RemoveAt(selected);
                selected = -1;
                break;
            default: return;
        }
        e.Handled = true;
    }

    // ---------- the preview ----------

    async void Preview()
    {
        if (!model.Loaded || (model.Histograms.Count == 0 && model.Picture is null))
        {
            caption.Text = "Run the graph to see the values' histogram and a preview.";
            shown = null;
            preview.Invalidate();
            return;
        }
        if (model.Picture is not { } handle || pictures is null)
        {
            caption.Text = "";
            return;
        }
        if (handle != sourceHandle && !loading)
        {
            loading = true;
            var got = await pictures.LendAsync(handle, "rgba");
            loading = false;
            sourceHandle = handle;
            shown = null;
            shownFor = null;
            if (got is { } g && g.note.W is { } w && g.note.H is { } h && g.bytes.Length >= (long)w * h * 4)
            {
                source = ((int)w, (int)h, g.bytes);
                sourceMiss = null;
            }
            else
            {
                source = null;
                sourceMiss = pictures.Failures.GetValueOrDefault(handle) ?? "the picture didn't load";
            }
            if (model.Picture != handle) { Preview(); return; }
        }
        if (source is not { } src)
        {
            caption.Text = sourceMiss is { } miss ? $"No preview: {miss}" : "";
            return;
        }
        // live: the picture through the curves now; otherwise the last result as it is
        var want = model.Live ? string.Join("|", model.Set.Select(c => $"{c.Enabled}:{string.Join(",", c.Points)}")) : "as-is";
        if (shown is null || shownFor != want)
        {
            var set = model.Live ? model.Set.Select(c => c.Copy()).ToArray() : null;
            var single = model.Names.Count == 1;
            var bgra = await Task.Run(() => Bgra(src.rgba, src.w * src.h, set, single));
            shown = CanvasBitmap.CreateFromBytes(CanvasDevice.GetSharedDevice(), bgra, src.w, src.h,
                Windows.Graphics.DirectX.DirectXPixelFormat.B8G8R8A8UIntNormalized, 96, CanvasAlphaMode.Premultiplied);
            shownFor = want;
            preview.Invalidate();
        }
        caption.Text = model.Live ? "Live preview" : "The last result: the curves show in it on the next run";
    }

    /// <summary>Straight RGBA, through the curves' 8-bit tables when given (one channel, shown grey: every colour
    /// through channel 0's), premultiplied into BGRA for Direct2D.</summary>
    public static byte[] Bgra(byte[] rgba, int pixels, CurvesCurve[]? set, bool single)
    {
        byte[]? lr = null, lg = null, lb = null;
        if (set is not null)
        {
            lr = Curves.Lut8(set, 0);
            lg = single ? lr : Curves.Lut8(set, 1);
            lb = single ? lr : Curves.Lut8(set, 2);
        }
        var dst = new byte[pixels * 4];
        for (int i = 0; i < dst.Length; i += 4)
        {
            int r = rgba[i], g = rgba[i + 1], b = rgba[i + 2], a = rgba[i + 3];
            if (lr is not null) { r = lr[r]; g = lg![g]; b = lb![b]; }
            dst[i] = (byte)(b * a / 255); dst[i + 1] = (byte)(g * a / 255); dst[i + 2] = (byte)(r * a / 255); dst[i + 3] = (byte)a;
        }
        return dst;
    }

    void DrawPreview(CanvasControl sender, CanvasDrawEventArgs e)
    {
        if (shown is not { } bmp) return;
        var w = (float)bmp.SizeInPixels.Width;
        var h = (float)bmp.SizeInPixels.Height;
        var scale = Math.Min(1f, Side / Math.Max(w, h));
        e.DrawingSession.DrawImage(bmp, new Windows.Foundation.Rect(0, 0, w * scale, h * scale));
    }
}
