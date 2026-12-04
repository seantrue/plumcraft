// The mask editor (docs/shell-interface.md 12.22; note 24 section 27: the Windows editors in C# on the core's
// models): the Mac's MaskEditorView in WinUI, drawn with Win2D from the kit's MaskModel.
//
// - Brush: Mask (towards Level), Erase, Paint (Grey into the picture); Size, Hardness, Flow, Density.
// - View: Alpha (the mask as the picture's alpha over black, Unmasked of the picture where it is 0), Mask,
//   Picture. Fit puts the canvas back whole; Clear is `mask.clear`.
// - The canvas: the pointer paints (only what the stroke touched is copied to the bitmap); the wheel pans, with
//   Ctrl it zooms about the pointer, as does a pinch. With the canvas focused the Mac's keys work: `[` `]`
//   size, `\` cycles the view, `x` swaps Mask and Erase, 1-9 and 0 set the level. Undo and Redo are the
//   document's (the panel window's Ctrl+Z).

using System.Numerics;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using PlumCraft.Kit;
using PlumCraft.Models;
using Windows.System;
using Windows.UI;

namespace PlumCraft.App;

public sealed class MaskView : Grid
{
    const float AreaW = 720, AreaH = 480, Margin12 = 12;
    const float MinScale = 0.02f, MaxScale = 64f;

    readonly MaskModel model;
    readonly StackPanel tools = new() { Orientation = Orientation.Horizontal, Spacing = 4 };
    readonly StackPanel views = new() { Orientation = Orientation.Horizontal, Spacing = 4 };
    readonly Button clear = new() { Content = "Clear" };
    readonly Grid sliders = new() { ColumnSpacing = 16, RowSpacing = 2 };
    readonly CanvasControl canvas = new() { Width = AreaW, Height = AreaH, IsTabStop = true, UseSystemFocusVisuals = true };
    readonly StackPanel empty = new() { Spacing = 12, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    readonly TextBlock error = new() { Foreground = new SolidColorBrush(Microsoft.UI.Colors.IndianRed), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
    readonly TextBlock wired = new() { Text = "A wire feeds this value: edit it where it comes from.", Foreground = Ui.Brush("TextFillColorSecondaryBrush"), Visibility = Visibility.Collapsed };
    CanvasBitmap? bitmap;
    /// <summary>Where the canvas sits: `scale` DIPs a canvas pixel, its top left `origin` from the area's.</summary>
    float scale = 1;
    Vector2 origin;
    bool fitted;
    Vector2? hover;
    bool showing;
    string? slidersFor;

    public MaskView(MaskModel model)
    {
        this.model = model;
        Padding = new Thickness(20, 8, 20, 20);
        for (int r = 0; r < 5; r++) RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
        foreach (var (t, name, tip) in new[] {
            (MaskTool.Mask, "Mask", "Paint the mask towards Level (x swaps with Erase; 1-9, 0 set the level)"),
            (MaskTool.Erase, "Erase", "Take away from the mask (x swaps with Mask)"),
            (MaskTool.Paint, "Paint", "Paint Grey into the picture") })
        {
            var b = new ToggleButton { Content = name, Tag = t };
            AutomationProperties.SetName(b, $"{name} brush");
            ToolTipService.SetToolTip(b, tip);
            b.Click += (_, _) => { model.Tool = t; Show(); };
            tools.Children.Add(b);
        }
        foreach (var v in new[] { MaskViewMode.Alpha, MaskViewMode.Mask, MaskViewMode.Picture })
        {
            var b = new ToggleButton { Content = v.ToString(), Tag = v };
            AutomationProperties.SetName(b, $"{v} view");
            ToolTipService.SetToolTip(b, "What the canvas shows: the mask as the picture's alpha, the mask alone, or the picture alone (\\ cycles them)");
            b.Click += (_, _) => { model.View = v; Show(); };
            views.Children.Add(b);
        }
        var fit = new Button { Content = "Fit" };
        ToolTipService.SetToolTip(fit, "The whole picture in the window");
        fit.Click += (_, _) => { fitted = false; canvas.Invalidate(); };
        clear.Click += (_, _) => model.Clear();
        ToolTipService.SetToolTip(clear, "Nothing painted: the mask as it starts");
        bar.Children.Add(tools);
        bar.Children.Add(views);
        bar.Children.Add(fit);
        bar.Children.Add(clear);
        Children.Add(bar);
        for (int c = 0; c < 3; c++) sliders.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(220) });
        Children.Add(sliders.At(0, 1));

        var area = new Grid { Width = AreaW, Height = AreaH, Margin = new Thickness(0, 8, 0, 8) };
        AutomationProperties.SetName(canvas, "Mask canvas");
        canvas.Draw += Draw;
        canvas.PointerPressed += Pressed;
        canvas.PointerMoved += Moved;
        canvas.PointerReleased += Released;
        canvas.PointerExited += (_, _) => { hover = null; canvas.Invalidate(); };
        canvas.PointerCaptureLost += (_, _) => model.End();
        canvas.PointerWheelChanged += Wheel;
        canvas.ManipulationMode = ManipulationModes.Scale;
        canvas.ManipulationDelta += (_, e) => { if (e.Delta.Scale != 1) Zoom(e.Delta.Scale, e.Position.ToVector2()); };
        canvas.CharacterReceived += (_, e) => { if (model.Key(e.Character)) { e.Handled = true; Show(); } };
        area.Children.Add(canvas);
        var run = new Button { Content = "Run", HorizontalAlignment = HorizontalAlignment.Center };
        run.Click += (_, _) => model.RunGraph();
        empty.Children.Add(new TextBlock { Text = "Run the graph to paint on its picture.", Foreground = Ui.Brush("TextFillColorSecondaryBrush") });
        empty.Children.Add(run);
        area.Children.Add(empty);
        Children.Add(area.At(0, 2));
        Children.Add(error.At(0, 3));
        Children.Add(wired.At(0, 4));

        model.Changed += Show;
        Unloaded += (_, _) => model.Changed -= Show;
        Show();
    }

    Slider Slide(string label, double min, double max, double value, double step, Action<double> set)
    {
        var s = new Slider { Header = label, Minimum = min, Maximum = max, StepFrequency = step, Value = value, Width = 200 };
        AutomationProperties.SetName(s, label);
        s.ValueChanged += (_, e) => set(e.NewValue);
        return s;
    }

    void Show()
    {
        if (showing) return;
        showing = true;
        try
        {
            foreach (var b in tools.Children.OfType<ToggleButton>()) b.IsChecked = (MaskTool)b.Tag == model.Tool;
            foreach (var b in views.Children.OfType<ToggleButton>()) b.IsChecked = (MaskViewMode)b.Tag == model.View;
            clear.IsEnabled = model.Value.Length > 0;
            // the brush's sliders, three a row (Level with Mask, Unmasked with the Alpha view, Grey with Paint)
            var key = $"{model.Tool}|{model.View}|{model.Radius:0.###}|{model.Level:0.###}";
            if (key != slidersFor)
            {
                slidersFor = key;
                sliders.Children.Clear();
                sliders.RowDefinitions.Clear();
                var list = new List<Slider>
                {
                    Slide("Size", 1, 200, model.Radius, 1, v => model.Radius = v),
                    Slide("Hardness", 0, 1, model.Hardness, 0.01, v => model.Hardness = v),
                    Slide("Flow", 0, 1, model.Flow, 0.01, v => model.Flow = v),
                    Slide("Density", 0, 1, model.Density, 0.01, v => model.Density = v),
                };
                if (model.Tool == MaskTool.Mask) list.Add(Slide("Level", 0, 1, model.Level, 0.01, v => model.Level = v));
                if (model.View == MaskViewMode.Alpha) list.Add(Slide("Unmasked", 0, 1, model.Unmasked, 0.01, v => model.Unmasked = v));
                if (model.Tool == MaskTool.Paint) list.Add(Slide("Grey", 0, 255, model.Grey, 1, v => model.Grey = v));
                for (int k = 0; k < list.Count; k++)
                {
                    if (k % 3 == 0) sliders.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                    sliders.Children.Add(list[k].At(k % 3, k / 3));
                }
            }
            empty.Visibility = model.Loaded && !model.HasPicture ? Visibility.Visible : Visibility.Collapsed;
            error.Text = model.Error ?? "";
            error.Visibility = model.Error is null ? Visibility.Collapsed : Visibility.Visible;
            wired.Visibility = model.Wired ? Visibility.Visible : Visibility.Collapsed;
            Upload();
            canvas.Invalidate();
        }
        finally { showing = false; }
    }

    /// <summary>The composited pixels to the bitmap: all of them, or only the rectangle a stroke touched.</summary>
    void Upload()
    {
        var shown = model.Shown;
        int w = model.W, h = model.H;
        if (shown.Length != w * h * 4 || w == 0)
        {
            bitmap = null;
            return;
        }
        var (whole, rect) = model.TakeDirty();
        if (bitmap is null || bitmap.SizeInPixels.Width != w || bitmap.SizeInPixels.Height != h || whole)
        {
            if (bitmap is null || bitmap.SizeInPixels.Width != w || bitmap.SizeInPixels.Height != h) fitted = false;
            bitmap = CanvasBitmap.CreateFromBytes(canvas, shown, w, h, Windows.Graphics.DirectX.DirectXPixelFormat.B8G8R8A8UIntNormalized, 96, CanvasAlphaMode.Premultiplied);
            return;
        }
        if (rect is not { } r) return;
        int rw = r.x1 - r.x0 + 1, rh = r.y1 - r.y0 + 1;
        var part = new byte[rw * rh * 4];
        for (int y = 0; y < rh; y++) Buffer.BlockCopy(shown, ((r.y0 + y) * w + r.x0) * 4, part, y * rw * 4, rw * 4);
        bitmap.SetPixelBytes(part, r.x0, r.y0, rw, rh);
    }

    void Fit()
    {
        int w = model.W, h = model.H;
        if (w <= 0 || h <= 0) return;
        scale = Math.Clamp(Math.Min((AreaW - 2 * Margin12) / w, (AreaH - 2 * Margin12) / h), MinScale, MaxScale);
        origin = new((AreaW - w * scale) / 2, (AreaH - h * scale) / 2);
        fitted = true;
    }

    void Zoom(float k, Vector2 at)
    {
        float s = Math.Clamp(scale * k, MinScale, MaxScale);
        origin = at - (at - origin) * (s / scale);
        scale = s;
        canvas.Invalidate();
    }

    (double x, double y) ToCanvas(Windows.Foundation.Point p) => ((p.X - origin.X) / scale, (p.Y - origin.Y) / scale);

    void Draw(CanvasControl sender, CanvasDrawEventArgs e)
    {
        var ds = e.DrawingSession;
        var field = Application.Current.Resources.TryGetValue("ControlFillColorSecondaryBrush", out var fb) && fb is SolidColorBrush sb ? sb.Color : Color.FromArgb(20, 128, 128, 128);
        ds.FillRoundedRectangle(0, 0, AreaW, AreaH, 4, 4, field);
        if (bitmap is null) return;
        if (!fitted) Fit();
        var r = new Windows.Foundation.Rect(origin.X, origin.Y, model.W * scale, model.H * scale);
        ds.DrawImage(bitmap, r, new Windows.Foundation.Rect(0, 0, model.W, model.H), 1,
            scale >= 2 ? CanvasImageInterpolation.NearestNeighbor : CanvasImageInterpolation.Linear);
        // the brush under the pointer
        if (hover is { } h)
        {
            float br = Math.Max(1, (float)model.Radius * scale);
            ds.DrawCircle(h, br, Color.FromArgb(200, 255, 255, 255), 1);
            ds.DrawCircle(h, br + 1, Color.FromArgb(160, 0, 0, 0), 1);
        }
    }

    void Pressed(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(canvas);
        if (!pt.Properties.IsLeftButtonPressed) return;
        // focus here, so the keys come to the canvas
        canvas.Focus(FocusState.Pointer);
        var (x, y) = ToCanvas(pt.Position);
        model.Begin(x, y);
        canvas.CapturePointer(e.Pointer);
        e.Handled = true;
    }

    void Moved(object sender, PointerRoutedEventArgs e)
    {
        var p = e.GetCurrentPoint(canvas).Position;
        hover = p.ToVector2();
        if (model.Stroking)
        {
            var (x, y) = ToCanvas(p);
            model.Extend(x, y);
            e.Handled = true;
        }
        else canvas.Invalidate();
    }

    void Released(object sender, PointerRoutedEventArgs e)
    {
        if (model.Stroking)
        {
            var (x, y) = ToCanvas(e.GetCurrentPoint(canvas).Position);
            model.Extend(x, y);
            model.End();
        }
        canvas.ReleasePointerCapture(e.Pointer);
        e.Handled = true;
    }

    /// <summary>The wheel pans; with Ctrl it zooms about the pointer.</summary>
    void Wheel(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(canvas);
        var delta = pt.Properties.MouseWheelDelta;
        var ctrl = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control) & Windows.UI.Core.CoreVirtualKeyStates.Down) != 0;
        if (ctrl) Zoom(MathF.Exp(delta * 0.002f), pt.Position.ToVector2());
        else
        {
            if (pt.Properties.IsHorizontalMouseWheel) origin.X -= delta * 0.5f; else origin.Y += delta * 0.5f;
            canvas.Invalidate();
        }
        e.Handled = true;
    }
}
