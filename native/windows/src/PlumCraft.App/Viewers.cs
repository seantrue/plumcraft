// The viewers of a pop-out (N5 slice 4; PlumCraftShell's Viewers.swift and the Mac app's Popouts.swift),
// each drawing what the core gives (`popout.get`, `viewer.data`, `media.get`) with the platform's own
// controls and sending what the person does as the core's commands. Nothing large is read on the UI
// thread: the core reads and pages on its media workers, and what it lends is copied on a worker.

using System.Globalization;
using System.Numerics;
using System.Text;
using System.Text.Json;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using PlumCraft.App.Canvas;
using PlumCraft.Kit;
using PlumCraft.Models;
using Border = Microsoft.UI.Xaml.Controls.Border;
using Windows.Media.Core;
using Windows.Media.Playback;

namespace PlumCraft.App;

/// <summary>One viewer: its element, kept while the value's viewer stays the same, told each new value.</summary>
public interface IViewer
{
    string Kind { get; }
    FrameworkElement View { get; }
    void Update(PopoutValue v);
    System.Text.Json.Nodes.JsonObject? Describe();
    /// <summary>The window closed: stop what plays.</summary>
    void Gone() { }
}

static class V
{
    public static TextBlock Message(string s, bool error = false) => new()
    {
        Text = s, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(16), HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
        TextAlignment = TextAlignment.Center, Foreground = error ? new SolidColorBrush(Microsoft.UI.Colors.IndianRed) : Ui.Brush("TextFillColorSecondaryBrush"), IsTextSelectionEnabled = true,
    };

    public static ToggleButton Toggle(string label, bool on, Func<bool, Task> run)
    {
        var b = new ToggleButton { Content = label, IsChecked = on, Padding = new Thickness(10, 3, 10, 4) };
        b.Click += async (_, _) => await run(b.IsChecked == true);
        return b;
    }

    public static StackPanel Row(params UIElement[] items)
    {
        var s = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Padding = new Thickness(12, 6, 12, 6) };
        foreach (var i in items) s.Children.Add(i);
        return s;
    }

    /// <summary>A page bar: "rows 1–500 of 100,000", the previous and next page (the core's).</summary>
    public static Grid PageBar(string what, ulong start, int shown, ulong total, ulong page, ulong pages, Func<ulong, Task> go)
    {
        var g = Ui.Columns(Ui.Star, Ui.Auto, Ui.Auto, Ui.Auto);
        g.Padding = new Thickness(12, 4, 8, 4);
        g.Children.Add(new TextBlock
        {
            Text = total == 0 ? $"no {what}" : $"{what} {start + 1:N0}–{start + (ulong)shown:N0} of {total:N0}", Style = Ui.TextStyle("CaptionTextBlockStyle"),
            Foreground = Ui.Brush("TextFillColorSecondaryBrush"), VerticalAlignment = VerticalAlignment.Center,
        });
        if (pages > 1)
        {
            var prev = Ui.GlyphButton(Ui.G.Back, "Previous Page", () => go(page - 1), 12);
            prev.IsEnabled = page > 0;
            var next = Ui.GlyphButton(Ui.G.Forward, "Next Page", () => go(page + 1), 12);
            next.IsEnabled = page + 1 < pages;
            g.Children.Add(prev.At(1));
            g.Children.Add(new TextBlock { Text = $"page {page + 1:N0} of {pages:N0}", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center }.At(2));
            g.Children.Add(next.At(3));
        }
        return g;
    }

    public static Image Picture(CanvasBitmap bmp, Stretch stretch = Stretch.Uniform)
    {
        var src = new CanvasImageSource(CanvasDevice.GetSharedDevice(), bmp.SizeInPixels.Width, bmp.SizeInPixels.Height, 96);
        using (var ds = src.CreateDrawingSession(Microsoft.UI.Colors.Transparent)) ds.DrawImage(bmp);
        return new Image { Source = src, Stretch = stretch };
    }

    public static string Stats(JsonElement? stats) =>
        string.Join(" · ", stats.Items().Select(s => $"{s.Get("name").Str()} {s.Get("min").Str() ?? "?"} to {s.Get("max").Str() ?? "?"}"));

    public static Border Frame(UIElement child) => new() { Child = child, Background = Ui.Brush("SubtleFillColorSecondaryBrush"), CornerRadius = new CornerRadius(6) };
}

/// <summary>An array's channels (B154 slice 1; contract 13.2.2): each channel's range and NaN count, and its
/// histogram drawn with Win2D as the core scaled it (`heights` 0 to 1, the axis's ends as `lo` and `hi`), under a
/// Log scale toggle that is the core's `viewer.array {log}`. Nothing here is computed or kept by the shell.</summary>
public sealed class ChannelStatsPanel
{
    readonly PopoutModel pop;
    readonly StackPanel root = new() { Spacing = 6, Padding = new Thickness(12, 6, 12, 8) };
    readonly CheckBox log = new() { Content = "Log scale", MinWidth = 0 };
    readonly StackPanel channels = new() { Spacing = 8 };
    bool following;
    List<ArrayViews.Channel> shown = [];

    public ChannelStatsPanel(PopoutModel pop)
    {
        this.pop = pop;
        ToolTipService.SetToolTip(log, "Each bar on a log scale, ln(1 + count): the core's viewer.array {log}");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(log, "histogram-log");
        log.Click += async (_, _) => { if (!following) await pop.CommandAsync("viewer.array", ("log", Jsonv.Of(log.IsChecked == true))); };
        root.Children.Add(log);
        root.Children.Add(channels);
        root.Visibility = Visibility.Collapsed;
    }

    public FrameworkElement View => root;

    /// <summary>What the panel shows now, for the app's status (a check reads it back).</summary>
    public System.Text.Json.Nodes.JsonObject Describe() => new()
    {
        ["channels"] = shown.Count, ["log"] = log.IsChecked == true,
        ["bars"] = shown.FirstOrDefault()?.Histogram?.Heights.Count(x => x > 0) ?? 0,
    };

    public void Update(PopoutValue v)
    {
        var cs = ArrayViews.Channels(v.Stats);
        root.Visibility = cs.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        following = true;
        log.IsChecked = v.State.Get("array").Get("log").IsTrue();
        log.Visibility = cs.Any(c => c.Histogram is not null) ? Visibility.Visible : Visibility.Collapsed;
        following = false;
        if (cs.SequenceEqual(shown, ChannelSame.Instance)) return;
        shown = cs;
        channels.Children.Clear();
        foreach (var c in cs.Take(16))
        {
            var block = new StackPanel { Spacing = 2 };
            block.Children.Add(new TextBlock { Text = c.Line, Style = Ui.TextStyle("CaptionTextBlockStyle"), FontFamily = new FontFamily("Cascadia Mono, Consolas"), IsTextSelectionEnabled = true });
            if (c.Histogram is { } h)
            {
                var bars = new CanvasControl { Height = 48, MinWidth = 120 };
                bars.Draw += (s, e) => DrawHistogram(s, e, h);
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(bars, $"{c.Name} histogram, {h.Bins} bins from {h.Lo} to {h.Hi}{(h.Log ? ", log scale" : "")}");
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(bars, "histogram");
                ToolTipService.SetToolTip(bars, $"{h.Bins} bins from {h.Lo} to {h.Hi}, the tallest {h.Top:N0}{(h.Log ? ", log scale" : "")}");
                block.Children.Add(bars);
                var ends = Ui.Columns(Ui.Star, Ui.Auto);
                ends.Children.Add(Ui.Caption(h.Lo, wrap: false));
                var hi = Ui.Caption(h.Hi, wrap: false);
                hi.HorizontalAlignment = HorizontalAlignment.Right;
                ends.Children.Add(hi.At(1));
                block.Children.Add(ends);
            }
            channels.Children.Add(block);
        }
    }

    static void DrawHistogram(CanvasControl sender, CanvasDrawEventArgs e, ArrayViews.Histogram h)
    {
        var ds = e.DrawingSession;
        var w = (float)sender.ActualWidth;
        var ht = (float)sender.ActualHeight;
        var field = Application.Current.Resources["ControlFillColorSecondaryBrush"] is SolidColorBrush fb ? fb.Color : Windows.UI.Color.FromArgb(20, 128, 128, 128);
        ds.FillRoundedRectangle(0, 0, w, ht, 2, 2, field);
        if (h.Heights.Length == 0) return;
        var accent = (Windows.UI.Color)Application.Current.Resources["SystemAccentColor"];
        var bw = w / h.Heights.Length;
        for (int i = 0; i < h.Heights.Length; i++)
        {
            var frac = (float)h.Heights[i];
            if (frac <= 0) continue;
            ds.FillRectangle(i * bw, ht - frac * ht, MathF.Max(bw, 1), frac * ht, accent);
        }
    }

    sealed class ChannelSame : IEqualityComparer<ArrayViews.Channel>
    {
        public static readonly ChannelSame Instance = new();
        public bool Equals(ArrayViews.Channel? a, ArrayViews.Channel? b) =>
            a is not null && b is not null && a.Line == b.Line && (a.Histogram, b.Histogram) switch
            {
                (null, null) => true,
                ({ } x, { } y) => x.Lo == y.Lo && x.Hi == y.Hi && x.Log == y.Log && x.Top == y.Top && x.Heights.SequenceEqual(y.Heights),
                _ => false,
            };
        public int GetHashCode(ArrayViews.Channel c) => c.Line.GetHashCode();
    }
}

/// <summary>A short message in a viewer's place.</summary>
public sealed class MessageViewer(Func<PopoutValue, string> say, bool error = false) : IViewer
{
    readonly Grid g = new();
    string text = "";
    public string Kind => error ? "error" : "none";
    public FrameworkElement View => g;
    public void Update(PopoutValue v)
    {
        text = say(v);
        g.Children.Clear();
        g.Children.Add(V.Message(text, error));
    }
    public System.Text.Json.Nodes.JsonObject? Describe() => new() { ["message"] = text };
}

// ---------------- scalar and text ----------------

public sealed class ScalarViewer : IViewer
{
    readonly StackPanel s = new() { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Spacing = 4 };
    readonly TextBlock value = new() { FontSize = 40, FontWeight = Microsoft.UI.Text.FontWeights.SemiLight, IsTextSelectionEnabled = true, HorizontalAlignment = HorizontalAlignment.Center };
    readonly TextBlock kind = Ui.Caption("", wrap: false);
    public ScalarViewer()
    {
        kind.HorizontalAlignment = HorizontalAlignment.Center;
        s.Children.Add(value);
        s.Children.Add(kind);
    }
    public string Kind => "scalar";
    public FrameworkElement View => s;
    public void Update(PopoutValue v)
    {
        value.Text = Scalar(v.Value, v.Summary);
        kind.Text = v.Media ?? "scalar";
    }

    /// <summary>A scalar: the core's text when it gave one (its summary), else the value with grouping.</summary>
    public static string Scalar(JsonElement? value, string? summary)
    {
        if (value is not { } v || v.ValueKind is JsonValueKind.Null or JsonValueKind.Undefined) return summary ?? "—";
        return v.ValueKind switch
        {
            JsonValueKind.True => "true",
            JsonValueKind.False => "false",
            JsonValueKind.String => v.GetString() ?? "",
            JsonValueKind.Number when v.TryGetInt64(out var n) => n.ToString("N0", CultureInfo.CurrentCulture),
            JsonValueKind.Number when v.TryGetDouble(out var d) => d.ToString("#,##0.######", CultureInfo.CurrentCulture),
            _ => v.GetRawText(),
        };
    }
    public System.Text.Json.Nodes.JsonObject? Describe() => new() { ["value"] = value.Text };
}

/// <summary>Selectable text; Wrap, Monospaced and Show All are the core's `viewer.text`, the whole text read
/// from the value's own bytes.</summary>
public sealed class TextViewer : IViewer
{
    readonly PopoutModel pop;
    readonly Grid g = new();
    readonly TextBlock info = Ui.Caption("", wrap: false);
    readonly ToggleButton wrap, mono;
    readonly Button all = new() { Content = "Show All", Padding = new Thickness(10, 3, 10, 4) };
    readonly TextBlock text = new() { IsTextSelectionEnabled = true, FontSize = 13, Margin = new Thickness(14, 10, 14, 14) };
    readonly ScrollViewer scroll = new() { HorizontalScrollMode = ScrollMode.Auto };
    readonly Dictionary<string, string> whole = [];
    public TextViewer(PopoutModel pop)
    {
        this.pop = pop;
        wrap = V.Toggle("Wrap", true, on => pop.TextAsync(wrap: on));
        mono = V.Toggle("Monospaced", false, on => pop.TextAsync(mono: on));
        all.Click += async (_, _) => await pop.TextAsync(all: true);
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        var bar = Ui.Columns(Ui.Star, Ui.Auto);
        bar.Padding = new Thickness(12, 6, 12, 6);
        info.VerticalAlignment = VerticalAlignment.Center;
        bar.Children.Add(info);
        bar.Children.Add(V.Row(wrap, mono, all).At(1));
        ((StackPanel)bar.Children[1]).Padding = new Thickness(0);
        g.Children.Add(bar);
        scroll.Content = text;
        g.Children.Add(scroll.At(0, 1));
    }
    public string Kind => "text.plain";
    public FrameworkElement View => g;
    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        var tv = v.Text;
        wrap.IsChecked = tv?.Wrap ?? true;
        mono.IsChecked = tv?.Mono ?? false;
        var shown = v.Excerpt?.Text ?? "";
        var total = (long)(v.Excerpt?.TotalChars ?? (ulong)shown.Length);
        var handle = v.Data is { } d ? Pictures.HandleOf(d) : null;
        if (tv?.All == true && handle is not null && total > shown.Length)
        {
            if (!whole.TryGetValue(handle, out var w))
            {
                info.Text = "reading the whole text…";
                w = await Whole(handle);
                if (w is not null) whole[handle] = w;
            }
            if (w is not null) shown = w;
        }
        text.Text = shown;
        text.TextWrapping = tv?.Wrap == false ? TextWrapping.NoWrap : TextWrapping.Wrap;
        text.FontFamily = new FontFamily(tv?.Mono == true ? "Cascadia Mono, Consolas" : FaceText.Family);
        scroll.HorizontalScrollBarVisibility = tv?.Wrap == false ? ScrollBarVisibility.Auto : ScrollBarVisibility.Disabled;
        var cut = shown.Length < total;
        info.Text = cut ? $"first {shown.Length:N0} of {total:N0} characters" : $"{total:N0} characters";
        all.Visibility = cut && handle is not null ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>The value's own bytes as UTF-8 (media.get {want: "bytes"}, then plum_blob), at most 8 MB.</summary>
    async Task<string?> Whole(string handle)
    {
        var model = pop.Model;
        try
        {
            var note = await model.Core.RequestAsync<MediaNote>("media.get", Jsonv.Object(("handle", Jsonv.Of(handle)), ("want", Jsonv.Of("bytes"))), model.RequestDoc);
            var key = note.Key;
            if (note.StatusWord == MediaWord.Pending)
            {
                if (!await model.WaitAsync(() => model.Media.TryGetValue(key, out var m) && m.StatusWord != MediaWord.Pending, TimeSpan.FromSeconds(30))) return null;
                note = model.Media[key];
            }
            if (note.StatusWord != MediaWord.Ready) return null;
            var core = model.Core;
            return await Task.Run(() =>
            {
                using var lease = core.Blob(key, out _);
                if (lease is null) return null;
                var span = lease.Span;
                return Encoding.UTF8.GetString(span[..Math.Min(span.Length, 8 << 20)]);
            });
        }
        catch (Exception) { return null; }
    }
    public System.Text.Json.Nodes.JsonObject? Describe() => new()
    {
        ["text"] = text.Text[..Math.Min(text.Text.Length, 200)], ["shown"] = text.Text.Length, ["wrap"] = wrap.IsChecked == true, ["mono"] = mono.IsChecked == true,
    };
}

// ---------------- pictures ----------------

/// <summary>Where a pop-out's picture comes from (the Swift kit's PictureSource).</summary>
public sealed record PictureSource(string Handle, string Want, int? Px, (int w, int h)? Full)
{
    public static (int w, int h)? FullSize(PopoutValue v)
    {
        var f = v.Form;
        if (f.Get("width").U64() is { } w && f.Get("height").U64() is { } h && w > 0 && h > 0) return ((int)w, (int)h);
        if (f.Get("shape").At(0).U64() is { } sh && f.Get("shape").At(1).U64() is { } sw && sw > 0 && sh > 0) return ((int)sw, (int)sh);
        return null;
    }

    public static PictureSource? Of(PopoutValue v, int svgPx = 2048)
    {
        var full = FullSize(v);
        if (v.Viewer == "svg" && v.Handle is { } sh) return new(sh, "svg", svgPx, null);
        if (v.Viewer == "array.pictures" && v.Views?.FirstOrDefault() is { } p && Pictures.HandleOf(p.Ref) is { } ph) return new(ph, "rgba", null, full);
        if (v.Media == "image" && v.Handle is { } ih && full is { } f) return new(ih, "image", Math.Min(2048, Math.Max(f.w, f.h)), full);
        if (v.Picture is { } pic && (pic.Handle ?? Pictures.HandleOf(pic.Ref)) is { } rh) return new(rh, "rgba", null, full);
        return null;
    }

    /// <summary>More detail than shown, for a zoom past it: a picture file decoded larger, an SVG drawn larger.</summary>
    public PictureSource? Sharper(int shown, PopoutValue v)
    {
        if (Want == "svg") return (Px ?? 0) < 4096 ? this with { Px = 4096 } : null;
        if (v.Media != "image" || v.Handle is not { } h || Full is not { } f || Math.Max(f.w, f.h) <= shown) return null;
        return new(h, "image", Math.Min(4096, Math.Max(f.w, f.h)), Full);
    }

    public static readonly (string id, string label)[] Channels = [("rgba", "All Channels"), ("rgb", "Colour"), ("r", "Red"), ("g", "Green"), ("b", "Blue"), ("a", "Alpha")];

    /// <summary>A picture's one channel as grey, or its colour without alpha (`viewer.picture`'s channel), from
    /// premultiplied BGRA; made on a worker. `rgba` gives it back as it is.</summary>
    public static byte[] Isolate(byte[] bgra, string channel)
    {
        if (channel == "rgba") return bgra;
        var o = new byte[bgra.Length];
        for (int i = 0; i + 3 < bgra.Length; i += 4)
        {
            int b = bgra[i], g = bgra[i + 1], r = bgra[i + 2], a = bgra[i + 3];
            byte Un(int c) => a == 0 ? (byte)0 : (byte)Math.Min(255, c * 255 / a);
            if (channel == "rgb") { o[i] = Un(b); o[i + 1] = Un(g); o[i + 2] = Un(r); o[i + 3] = 255; continue; }
            var v = channel switch { "r" => Un(r), "g" => Un(g), "b" => Un(b), _ => (byte)a };
            o[i] = v; o[i + 1] = v; o[i + 2] = v; o[i + 3] = 255;
        }
        return o;
    }
}

/// <summary>A picture, an SVG drawn by the core, or an array's one picture: Fit and 1:1 the core's
/// `viewer.zoom`, the channel the core's `viewer.picture`, the readout of the value's own numbers under the
/// pointer (`viewer.data probe`), a click pinning the probe (`viewer.probe`), more detail asked for once a
/// zoom passes the picture's own pixels.</summary>
public sealed class PictureViewer : IViewer
{
    readonly PopoutModel pop;
    readonly Pictures pictures;
    readonly Grid g = new();
    readonly TextBlock info = Ui.Caption("", wrap: false);
    readonly TextBlock reading = new() { Style = Ui.TextStyle("CaptionTextBlockStyle"), FontFamily = new FontFamily("Cascadia Mono, Consolas"), Margin = new Thickness(12, 0, 12, 4), TextTrimming = TextTrimming.CharacterEllipsis };
    readonly ComboBox channel = new() { MinWidth = 130 };
    readonly ToggleButton fit = new() { Content = "Fit", Padding = new Thickness(12, 3, 12, 4), CornerRadius = new CornerRadius(4, 0, 0, 4) };
    readonly ToggleButton one = new() { Content = "1:1", Padding = new Thickness(12, 3, 12, 4), CornerRadius = new CornerRadius(0, 4, 4, 0) };
    readonly ScrollViewer scroll = new()
    {
        ZoomMode = ZoomMode.Enabled, MinZoomFactor = MinZoom, MaxZoomFactor = (float)PictureZoom.MaxScale,
        HorizontalScrollMode = ScrollMode.Auto, VerticalScrollMode = ScrollMode.Auto,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
    };
    // laid out at the value's own size in DIPs (times `lay`), the zoom the scroll viewer's: one rule for Fit, 1:1 and
    // a kept zoom. WinUI's scroll viewer zooms out to 0.1 at most, so a picture that fits only smaller than that is
    // laid out smaller (`lay` < 1): its scale is then lay x the zoom factor.
    const float MinZoom = 0.1f;
    double lay = 1;
    readonly Image image = new() { Stretch = Stretch.Fill, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    readonly Window window;
    PictureSource? src;
    CanvasBitmap? original;
    (int w, int h) shownSize;
    string shownChannel = "rgba";
    bool following, sharpened, loading;
    DateTime lastAsk = DateTime.MinValue;
    PopoutValue? value;
    JsonElement? lastReading;
    readonly ChannelStatsPanel stats;
    /// <summary>B159: the zoom and view a pinch, a Ctrl+wheel, a pan of a kept zoom, or a zoom ask made, in the
    /// picture's own terms; null: it fits, or shows 1:1 when the core says so. The viewer outlives the pop-out's
    /// items (Popouts.Show keeps a viewer of the same kind), so the next item shows at the same zoom and centre.</summary>
    PictureZoom? kept { get => memory.Kept; set => memory.Kept = value; }
    /// <summary>Kept by the pop-out, not the viewer: an item that is still running has no picture, so the viewer
    /// is made again for the next one (the Mac keeps it in the pop-out's controller too).</summary>
    readonly ZoomMemory memory;
    JsonElement? pendingAsk;
    /// <summary>The view this viewer last set (zoom, offsets), so a view change it made isn't taken for a person's.</summary>
    (float z, double x, double y)? ourView;
    /// <summary>When a person last turned the wheel or touched the view: a view change soon after is theirs.</summary>
    DateTime personAt = DateTime.MinValue;
    System.Text.Json.Nodes.JsonObject? zoomFacts;
    /// <summary>Told when what the viewer shows changed after its update returned (the picture loaded, a zoom
    /// applied or kept), so the status file follows.</summary>
    public Action? Changed { get; init; }

    public PictureViewer(PopoutModel pop, Pictures pictures, Window window, ZoomMemory? memory = null)
    {
        this.memory = memory ?? new ZoomMemory();
        this.pop = pop;
        this.pictures = pictures;
        this.window = window;
        stats = new ChannelStatsPanel(pop);
        foreach (var (_, label) in PictureSource.Channels) channel.Items.Add(label);
        ToolTipService.SetToolTip(channel, "Channel");
        ToolTipService.SetToolTip(fit, "Fit the picture to the window");
        ToolTipService.SetToolTip(one, "One pixel of the picture to one of the screen");
        channel.SelectionChanged += async (_, _) =>
        {
            if (following || channel.SelectedIndex < 0) return;
            await pop.CommandAsync("viewer.picture", ("channel", Jsonv.Of(PictureSource.Channels[channel.SelectedIndex].id)));
        };
        // Fit and 1:1 forget a kept zoom at once (the core's zoomAsk says the same a moment later)
        fit.Click += async (_, _) => { kept = null; await pop.ZoomAsync("fit"); Apply(); };
        one.Click += async (_, _) => { kept = null; await pop.ZoomAsync("1:1"); Apply(); };
        foreach (var h in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto }) g.RowDefinitions.Add(new RowDefinition { Height = h });
        var bar = Ui.Columns(Ui.Star, Ui.Auto, Ui.Auto);
        bar.Padding = new Thickness(12, 6, 12, 4);
        info.VerticalAlignment = VerticalAlignment.Center;
        bar.Children.Add(info);
        bar.Children.Add(channel.At(1));
        var seg = new StackPanel { Orientation = Orientation.Horizontal };
        seg.Children.Add(fit);
        seg.Children.Add(one);
        bar.Children.Add(seg.At(2));
        g.Children.Add(bar);
        g.Children.Add(reading.At(0, 1));
        scroll.Content = image;
        scroll.Background = Ui.Brush("SolidBackgroundFillColorSecondaryBrush");
        g.Children.Add(scroll.At(0, 2));
        // an array's channels and histograms under its picture (13.2.2); nothing for a picture without stats
        g.Children.Add(stats.View.At(0, 3));
        scroll.SizeChanged += (_, _) => Apply();
        scroll.ViewChanged += (_, e) =>
        {
            if (e.IsIntermediate) return;
            Keep();
            Detail();
            // the view as it now is, for the status file (a ChangeView lands after the call returns)
            Changed?.Invoke();
        };
        // a person's input: a wheel turn, a finger or a pen or the mouse down on the picture (a pinch, a pan). Not
        // DirectManipulation's events: they fire for this viewer's own ChangeView too.
        scroll.AddHandler(UIElement.PointerWheelChangedEvent, new PointerEventHandler((_, _) => personAt = DateTime.UtcNow), true);
        scroll.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => personAt = DateTime.UtcNow), true);
        image.PointerMoved += Probe;
        // which value's picture is drawn, read back (a new view mode changes only the picture's handle)
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(image, "view-picture");
        image.PointerPressed += Pin;
    }

    public string Kind => "picture";
    public FrameworkElement View => g;

    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        value = v;
        // a zoom asked of the pop-out (`viewer.zoom`), taken once (B159)
        if (v.ZoomAsk is { ValueKind: JsonValueKind.Object } a && a.Get("seq").U64() is { } seq && seq > memory.AskSeen)
        {
            memory.AskSeen = seq;
            pendingAsk = a.Clone();
        }
        stats.Update(v);
        channel.Visibility = v.Viewer == "svg" ? Visibility.Collapsed : Visibility.Visible;
        var c = v.State.Get("picture").Get("channel").Str() ?? "rgba";
        following = true;
        channel.SelectedIndex = Math.Max(0, Array.FindIndex(PictureSource.Channels, x => x.id == c));
        following = false;
        var s = PictureSource.Of(v);
        if (s is null)
        {
            info.Text = "no picture: run the graph";
            return;
        }
        if (src is null || src.Handle != s.Handle || src.Want != s.Want || original is null)
        {
            if (loading) return;
            loading = true;
            src = s;
            sharpened = false;
            info.Text = "loading…";
            var bmp = await pictures.LoadAsync(s.Handle, s.Want, s.Px);
            loading = false;
            if (bmp is null)
            {
                info.Text = pictures.Failures.GetValueOrDefault(s.Handle) ?? "couldn't load the picture";
                return;
            }
            original = bmp;
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(image, s.Handle);
            shownSize = ((int)bmp.SizeInPixels.Width, (int)bmp.SizeInPixels.Height);
            shownChannel = "";
            var f = s.Full;
            info.Text = $"{shownSize.w} × {shownSize.h} px{(f is { } ff && (ff.w != shownSize.w || ff.h != shownSize.h) ? $" of {ff.w} × {ff.h}" : "")} · {(s.Want == "svg" ? "SVG" : v.Media ?? "picture")}";
        }
        await Channel(c);
        Apply();
    }

    /// <summary>The channel shown, made from the picture on a worker.</summary>
    async Task Channel(string c)
    {
        if (original is null || c == shownChannel) return;
        shownChannel = c;
        var bmp = original;
        if (c == "rgba")
        {
            image.Source = V.Picture(bmp).Source;
            return;
        }
        var bytes = bmp.GetPixelBytes();
        var w = (int)bmp.SizeInPixels.Width;
        var h = (int)bmp.SizeInPixels.Height;
        var iso = await Task.Run(() => PictureSource.Isolate(bytes, c));
        var made = CanvasBitmap.CreateFromBytes(CanvasDevice.GetSharedDevice(), iso, w, h, Windows.Graphics.DirectX.DirectXPixelFormat.B8G8R8A8UIntNormalized, 96, CanvasAlphaMode.Premultiplied);
        image.Source = V.Picture(made).Source;
    }

    /// <summary>Laid out at the value's own size in DIPs, then zoomed: a kept zoom (B159) at its scale and
    /// centre; else fitted (at most 8), or 1:1 (a pixel of the value to one of the screen). A zoom ask waits for
    /// the view to have a size (a fit of an unsized view is the smallest zoom).</summary>
    void Apply()
    {
        var isOne = value?.Fit == "1:1";
        fit.IsChecked = kept is null && !isOne;
        one.IsChecked = kept is null && isOne;
        if (shownSize.w <= 0 || src is null) return;
        var f = src.Full ?? shownSize;
        double pw = f.w, ph = f.h;
        var raster = window.Content?.XamlRoot?.RasterizationScale ?? 1;
        double vw = scroll.ViewportWidth, vh = scroll.ViewportHeight;
        var fits = PictureZoom.Fit(vw, vh, pw, ph);
        if (fits is not { } fs) return;
        lay = Math.Min(1, fs / MinZoom);
        image.Width = pw * lay;
        image.Height = ph * lay;
        if (pendingAsk is { } a)
        {
            pendingAsk = null;
            var now = kept ?? Shown(pw, ph) ?? new PictureZoom(isOne ? 1 / raster : fs, 0.5, 0.5);
            kept = PictureZoom.Asked(a, now, raster, pw, ph);
            fit.IsChecked = kept is null && !isOne;
            one.IsChecked = kept is null && isOne;
        }
        var z = kept ?? new PictureZoom(isOne ? 1 / raster : fs, 0.5, 0.5);
        var zf = (float)Math.Clamp(z.Scale / lay, MinZoom, PictureZoom.MaxScale);
        var shown = z with { Scale = zf * lay };
        var (ox, oy) = shown.Offset(vw, vh, pw, ph);
        ourView = (zf, ox, oy);
        // the picture's new size laid out first: a view asked of the old extent is clamped to it
        scroll.UpdateLayout();
        scroll.ChangeView(ox, oy, zf, true);
        zoomFacts = shown.Facts(kept is not null, fs);
        Changed?.Invoke();
    }

    /// <summary>The view shown now, in the picture's own terms; null before it is laid out.</summary>
    PictureZoom? Shown(double pw, double ph) =>
        scroll.ViewportWidth > 0 && scroll.ViewportHeight > 0 && pw > 0 && ph > 0
            ? PictureZoom.Shown(scroll.ZoomFactor * lay, scroll.HorizontalOffset, scroll.VerticalOffset, scroll.ViewportWidth, scroll.ViewportHeight, pw, ph)
            : null;

    /// <summary>A view change a person made (a pinch or Ctrl+wheel; a pan of a zoom already kept) is the view
    /// kept through the items (B159). One this viewer made, or a layout's, is not.</summary>
    void Keep()
    {
        if (src is null || shownSize.w <= 0 || (DateTime.UtcNow - personAt).TotalMilliseconds > 1500) return;
        var zoomed = ourView is not { } o || Math.Abs(scroll.ZoomFactor - o.z) > 1e-3;
        var moved = ourView is not { } p || Math.Abs(scroll.HorizontalOffset - p.x) > 1 || Math.Abs(scroll.VerticalOffset - p.y) > 1;
        if (!(zoomed || (moved && kept is not null))) return;
        var f = src.Full ?? shownSize;
        if (Shown(f.w, f.h) is not { } now) return;
        kept = now;
        ourView = (scroll.ZoomFactor, scroll.HorizontalOffset, scroll.VerticalOffset);
        fit.IsChecked = false;
        one.IsChecked = false;
        zoomFacts = now.Facts(true, PictureZoom.Fit(scroll.ViewportWidth, scroll.ViewportHeight, f.w, f.h));
        Changed?.Invoke();
    }

    /// <summary>Zoomed in past the picture's own pixels: more detail, once (a picture file decoded larger, an
    /// SVG drawn larger, an array's larger rendition from the core).</summary>
    async void Detail()
    {
        if (sharpened || src is null || value is null || shownSize.w <= 0) return;
        var f = src.Full ?? shownSize;
        var scale = window.Content?.XamlRoot?.RasterizationScale ?? 1;
        _ = f;
        // device pixels a shown pixel covers now
        var screenPerShown = scroll.ZoomFactor * image.ActualWidth * scale / shownSize.w;
        if (screenPerShown <= 1.01) return;
        if (src.Sharper(Math.Max(shownSize.w, shownSize.h), value) is { } sharper)
        {
            sharpened = true;
            info.Text += " · reading more detail…";
            if (await pictures.LoadAsync(sharper.Handle, sharper.Want, sharper.Px) is { } bmp)
            {
                src = sharper;
                original = bmp;
                shownSize = ((int)bmp.SizeInPixels.Width, (int)bmp.SizeInPixels.Height);
                shownChannel = "";
                await Channel(value.State.Get("picture").Get("channel").Str() ?? "rgba");
                info.Text = $"{shownSize.w} × {shownSize.h} px · {(sharper.Want == "svg" ? "drawn" : "decoded")} · detail";
            }
        }
        else if (value.Media == "ndarray" && src.Full is { } full && Math.Max(full.w, full.h) > Math.Max(shownSize.w, shownSize.h))
        {
            sharpened = true;
            info.Text += " · asking for detail…";
            await pop.ZoomAsync("detail");
        }
    }

    (ulong row, ulong col)? PixelAt(PointerRoutedEventArgs e)
    {
        if (src is null || shownSize.w <= 0 || image.ActualWidth <= 0) return null;
        var p = e.GetCurrentPoint(image).Position;
        var f = src.Full ?? shownSize;
        if (p.X < 0 || p.Y < 0 || p.X >= image.ActualWidth || p.Y >= image.ActualHeight) return null;
        var col = Math.Min(f.w - 1, (int)(p.X / image.ActualWidth * f.w));
        var row = Math.Min(f.h - 1, (int)(p.Y / image.ActualHeight * f.h));
        return ((ulong)Math.Max(0, row), (ulong)Math.Max(0, col));
    }

    async void Probe(object sender, PointerRoutedEventArgs e)
    {
        if (value?.Viewer == "svg" || PixelAt(e) is not { } px || (DateTime.UtcNow - lastAsk).TotalMilliseconds < 50) return;
        lastAsk = DateTime.UtcNow;
        var r = await pop.DataAsync("probe", TimeSpan.FromSeconds(5), ("row", Jsonv.Of(px.row)), ("col", Jsonv.Of(px.col)));
        lastReading = r;
        reading.Text = $"row {px.row}, col {px.col}  {r.Get("text").Str() ?? r.Get("unavailable").Str() ?? r.Get("error").Str() ?? ""}";
    }

    async void Pin(object sender, PointerRoutedEventArgs e)
    {
        if (value?.Viewer == "svg" || PixelAt(e) is not { } px) return;
        try { await pop.Model.RunAsync("viewer.probe", Jsonv.Object(("popout", Jsonv.Of(pop.Id)), ("row", Jsonv.Of(px.row)), ("col", Jsonv.Of(px.col)))); } catch (Exception) { }
    }

    public System.Text.Json.Nodes.JsonObject? Describe() => new()
    {
        ["picture"] = $"{shownSize.w}x{shownSize.h}", ["loaded"] = original is not null, ["channel"] = shownChannel, ["fit"] = value?.Fit ?? "fit", ["want"] = src?.Want,
        ["detail"] = sharpened, ["reading"] = lastReading.Get("text").Str(), ["stats"] = stats.Describe(),
        ["zoom"] = zoomFacts?.DeepClone(),
        // the view as the scroll viewer shows it (what `zoom` asked for, measured)
        ["view"] = src is not null && Shown((src.Full ?? shownSize).w, (src.Full ?? shownSize).h) is { } now ? now.Facts(kept is not null, null) : null,
    };
}

/// <summary>A pop-out's picture zoom and view kept through its items (B159), and the zoom ask (`zoomAsk.seq`) last
/// taken: the pop-out's, outliving the viewer.</summary>
public sealed class ZoomMemory
{
    public PictureZoom? Kept { get; set; }
    public ulong AskSeen { get; set; }
}

/// <summary>An array's several pictures (one per channel), each with its caption, sharing one zoom and view and one
/// probe, as the egui editor's array view and the Mac's SharedZoomPictures do (note 26 slice 2): Ctrl+wheel or a
/// pinch on any picture zooms them all, a drag pans them all, Fit forgets it, 1:1 is a screen pixel a value pixel,
/// a tap reads the value's own numbers there (`viewer.data probe`) and pins the probe (`viewer.probe`). The zoom is
/// the shell's, kept by the pop-out in the picture's own terms through a list's items (B159, `ZoomMemory`); a
/// `zoomAsk` is taken as for one picture. Its channels and their histograms above (13.2.2).</summary>
public sealed class ArrayPicturesViewer : IViewer
{
    const double TileW = 230, TileH = 180;
    readonly PopoutModel pop;
    readonly Pictures pictures;
    readonly ScrollViewer scroll = new();
    readonly StackPanel outer = new();
    readonly StackPanel panel = new() { Spacing = 8, Padding = new Thickness(12) };
    readonly ChannelStatsPanel stats;
    readonly Button fitButton = new() { Content = "Fit", Padding = new Thickness(12, 3, 12, 4) };
    readonly Button oneButton = new() { Content = "1:1", Padding = new Thickness(12, 3, 12, 4) };
    readonly TextBlock percent = Ui.Caption("", wrap: false);
    readonly TextBlock reading = new() { Style = Ui.TextStyle("CaptionTextBlockStyle"), FontFamily = new FontFamily("Cascadia Mono, Consolas"), TextTrimming = TextTrimming.CharacterEllipsis };
    readonly List<(Microsoft.UI.Xaml.Controls.Canvas tile, Image image)> tiles = [];
    readonly ZoomMemory memory;
    PopoutValue? value;
    int count;
    string? key;
    /// <summary>A drag or a pinch under way, on top of what is kept: its scale and its translation (DIPs).</summary>
    double pinch = 1;
    Windows.Foundation.Point drag;
    JsonElement? lastReading;
    /// <summary>Told when the zoom shown changed, so the status file follows.</summary>
    public Action? Changed { get; init; }

    public ArrayPicturesViewer(PopoutModel pop, Pictures pictures, ZoomMemory? memory = null)
    {
        this.pop = pop;
        this.pictures = pictures;
        this.memory = memory ?? new ZoomMemory();
        stats = new ChannelStatsPanel(pop);
        fitButton.Click += (_, _) => { this.memory.Kept = null; Show(); };
        oneButton.Click += (_, _) => { this.memory.Kept = Shown() with { Scale = 1 / Raster }; Show(); };
        ToolTipService.SetToolTip(fitButton, "Fit each picture to its tile");
        ToolTipService.SetToolTip(oneButton, "One pixel of the value to one of the screen");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(fitButton, "pictures-fit");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(oneButton, "pictures-one");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(percent, "pictures-zoom");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(reading, "pictures-reading");
        percent.VerticalAlignment = VerticalAlignment.Center;
        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        bar.Children.Add(fitButton);
        bar.Children.Add(oneButton);
        bar.Children.Add(percent);
        outer.Children.Add(stats.View);
        panel.Children.Add(bar);
        panel.Children.Add(reading);
        outer.Children.Add(panel);
        scroll.Content = outer;
    }

    public string Kind => "array.pictures";
    public FrameworkElement View => scroll;
    double Raster => scroll.XamlRoot?.RasterizationScale ?? 1;

    /// <summary>The value's size in pixels (the pictures may be smaller renditions of it).</summary>
    (double w, double h) Full =>
        value is { } v && PictureSource.FullSize(v) is { } f ? (f.w, f.h)
        : value?.Views is { Count: > 0 } vs ? (vs[0].W, vs[0].H) : (1, 1);

    double Fit => PictureZoom.Fit(TileW, TileH, Full.w, Full.h) ?? 1;

    /// <summary>What is shown: the kept zoom (or each tile fitted, about the middle), with a gesture under way.</summary>
    PictureZoom Shown()
    {
        var (fw, fh) = Full;
        var z = memory.Kept ?? new PictureZoom(Fit, 0.5, 0.5);
        var sc = Math.Clamp(z.Scale * pinch, PictureZoom.MinScale, PictureZoom.MaxScale);
        return new PictureZoom(sc, Math.Clamp(z.Cx - drag.X / (fw * sc), 0, 1), Math.Clamp(z.Cy - drag.Y / (fh * sc), 0, 1));
    }

    /// <summary>A gesture ended: what it made is kept.</summary>
    void Keep()
    {
        memory.Kept = Shown();
        pinch = 1;
        drag = default;
        Show();
    }

    /// <summary>Every tile at the zoom shown: the picture `full x scale` DIPs, its centre at the tile's middle.</summary>
    void Show()
    {
        var z = Shown();
        var (fw, fh) = Full;
        double w = fw * z.Scale, h = fh * z.Scale;
        foreach (var (tile, image) in tiles)
        {
            image.Width = w;
            image.Height = h;
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(image, TileW / 2 - z.Cx * w);
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(image, TileH / 2 - z.Cy * h);
        }
        percent.Text = $"{Math.Round(z.Scale * 100)}%";
        fitButton.IsEnabled = memory.Kept is not null;
        Changed?.Invoke();
    }

    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        value = v;
        stats.Update(v);
        // a zoom asked of the pop-out (`viewer.zoom`), taken once (B159): its scale and centre kept, Fit forgetting
        if (v.ZoomAsk is { ValueKind: JsonValueKind.Object } a && a.Get("seq").U64() is { } seq && seq > memory.AskSeen)
        {
            memory.AskSeen = seq;
            memory.Kept = a.Get("to").Str() == "1:1" ? Shown() with { Scale = 1 / Raster } : PictureZoom.Asked(a.Clone(), memory.Kept ?? Shown(), Raster, Full.w, Full.h);
            Show();
        }
        var views = v.Views ?? [];
        var k = string.Join("|", views.Select(p => Pictures.HandleOf(p.Ref)));
        if (k == key) return;
        key = k;
        count = views.Count;
        foreach (var x in panel.Children.OfType<VariableSizedWrapGrid>().ToList()) panel.Children.Remove(x);
        tiles.Clear();
        var wrap = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = TileW + 10, ItemHeight = TileH + 30 };
        panel.Children.Insert(1, wrap);
        var loads = new List<(Image img, string h)>();
        for (var i = 0; i < views.Count; i++)
        {
            var p = views[i];
            var cell = new Grid { RowSpacing = 3, Margin = new Thickness(0, 0, 10, 10) };
            cell.RowDefinitions.Add(new RowDefinition { Height = new GridLength(TileH) });
            cell.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var tile = new Microsoft.UI.Xaml.Controls.Canvas
            {
                Width = TileW, Height = TileH, Background = Ui.Brush("SubtleFillColorSecondaryBrush"),
                Clip = new RectangleGeometry { Rect = new Windows.Foundation.Rect(0, 0, TileW, TileH) },
                ManipulationMode = ManipulationModes.TranslateX | ManipulationModes.TranslateY | ManipulationModes.Scale,
            };
            var img = new Image { Stretch = Stretch.Fill };
            // named by its caption, its value's handle as its status: which picture is shown, read back
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(img, p.Caption is { Length: > 0 } cap ? cap : "picture");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(img, "view-picture");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(tile, $"pictures-tile-{i}");
            tile.Children.Add(img);
            Gestures(tile);
            cell.Children.Add(tile);
            cell.Children.Add(Ui.Caption(p.Caption ?? "", wrap: false).At(0, 1));
            wrap.Children.Add(cell);
            tiles.Add((tile, img));
            if (Pictures.HandleOf(p.Ref) is { } h)
            {
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetItemStatus(img, h);
                loads.Add((img, h));
            }
        }
        Show();
        foreach (var (img, h) in loads)
        {
            if (await pictures.LoadAsync(h) is { } bmp) img.Source = V.Picture(bmp).Source;
            Changed?.Invoke();
        }
    }

    /// <summary>A tile's gestures, which move every tile: a drag or a pinch (touch, pen, or the mouse's drag),
    /// Ctrl+wheel about the tile's middle, a tap the probe.</summary>
    void Gestures(Microsoft.UI.Xaml.Controls.Canvas tile)
    {
        tile.ManipulationDelta += (_, e) =>
        {
            pinch *= e.Delta.Scale;
            drag = new Windows.Foundation.Point(drag.X + e.Delta.Translation.X, drag.Y + e.Delta.Translation.Y);
            Show();
        };
        tile.ManipulationCompleted += (_, _) => Keep();
        tile.PointerWheelChanged += (_, e) =>
        {
            if ((e.KeyModifiers & Windows.System.VirtualKeyModifiers.Control) == 0) return;
            var d = e.GetCurrentPoint(tile).Properties.MouseWheelDelta;
            pinch = Math.Pow(1.0015, d);
            Keep();
            e.Handled = true;
        };
        tile.Tapped += async (_, e) =>
        {
            var at = e.GetPosition(tile);
            var z = Shown();
            var (fw, fh) = Full;
            double w = fw * z.Scale, h = fh * z.Scale;
            double c = (at.X - (TileW / 2 - z.Cx * w)) / w, r = (at.Y - (TileH / 2 - z.Cy * h)) / h;
            if (c < 0 || c >= 1 || r < 0 || r >= 1) return;
            ulong row = (ulong)(r * fh), col = (ulong)(c * fw);
            var got = await pop.DataAsync("probe", TimeSpan.FromSeconds(5), ("row", Jsonv.Of(row)), ("col", Jsonv.Of(col)));
            lastReading = got;
            reading.Text = $"row {row}, col {col}  {got.Get("text").Str() ?? got.Get("unavailable").Str() ?? got.Get("error").Str() ?? ""}";
            try { await pop.Model.RunAsync("viewer.probe", Jsonv.Object(("popout", Jsonv.Of(pop.Id)), ("row", Jsonv.Of(row)), ("col", Jsonv.Of(col)))); } catch (Exception) { }
            Changed?.Invoke();
        };
    }

    public System.Text.Json.Nodes.JsonObject? Describe() => new()
    {
        ["pictures"] = count, ["key"] = key, ["stats"] = stats.Describe(),
        ["zoom"] = Shown().Facts(memory.Kept is not null, Fit), ["reading"] = lastReading.Get("text").Str(),
        ["loaded"] = tiles.Count(t => t.image.Source is not null),
    };
}

// ---------------- table and grid ----------------

/// <summary>A page of a table (`viewer.data table`: the core's sort and page, `viewer.table`) or of an array's
/// numbers (`viewer.data grid`: the plane and page, `viewer.grid`), in a virtualised list under a header of
/// the page's own column widths. A table's header sorts through the core. Which 64 columns of a wide grid
/// show is the shell's, as a scroll position is.</summary>
public sealed class TableViewer : IViewer
{
    readonly PopoutModel pop;
    readonly bool grid;
    readonly Grid g = new();
    readonly Grid header = new();
    readonly ListView list = new() { SelectionMode = ListViewSelectionMode.None, IsItemClickEnabled = false };
    readonly ScrollViewer across = new() { HorizontalScrollMode = ScrollMode.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollMode = ScrollMode.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled };
    readonly StackPanel top = new() { Spacing = 2, Padding = new Thickness(12, 6, 12, 4) };
    readonly ContentControl pager = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch };
    double[] widths = [];
    /// <summary>Widths a person dragged, by column (note 26 slice 3; the Mac's `dragged`): a column's width is the
    /// shell's (docs/shell-interface.md 13.2.1), kept while the viewer shows this table (these column names).</summary>
    readonly Dictionary<int, double> dragged = [];
    string draggedFor = "";
    bool numericRows;
    bool[] numeric = [];
    string? asked;
    JsonElement? page;
    int fetches;
    public double LastPageMs { get; private set; }

    sealed record RowItem(ulong Index, string[] Cells, double?[] Tints, bool Selected = false);

    public TableViewer(PopoutModel pop, bool grid)
    {
        this.pop = pop;
        this.grid = grid;
        foreach (var h in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto }) g.RowDefinitions.Add(new RowDefinition { Height = h });
        g.Children.Add(top);
        var inner = new Grid();
        inner.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        inner.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        header.Padding = new Thickness(12, 0, 0, 0);
        header.HorizontalAlignment = HorizontalAlignment.Left;
        list.HorizontalAlignment = HorizontalAlignment.Left;
        header.BorderBrush = Ui.Brush("DividerStrokeColorDefaultBrush");
        header.BorderThickness = new Thickness(0, 0, 0, 1);
        inner.Children.Add(header);
        inner.Children.Add(list.At(0, 1));
        across.Content = inner;
        g.Children.Add(across.At(0, 1));
        g.Children.Add(pager.At(0, 2));
        list.ItemTemplate = (DataTemplate)XamlReader.Load("<DataTemplate xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"><Grid/></DataTemplate>");
        list.ItemContainerStyle = ContainerStyle();
        list.ContainerContentChanging += Fill;
        list.PointerWheelChanged += (_, _) => personScrolled = true;
        list.ManipulationStarted += (_, _) => personScrolled = true;
    }

    static Style ContainerStyle()
    {
        var s = new Style(typeof(ListViewItem));
        s.Setters.Add(new Setter(Control.PaddingProperty, new Thickness(12, 0, 0, 0)));
        s.Setters.Add(new Setter(FrameworkElement.MinHeightProperty, 30.0));
        s.Setters.Add(new Setter(Control.HorizontalContentAlignmentProperty, HorizontalAlignment.Stretch));
        return s;
    }

    public string Kind => grid ? "array.grid" : "table.grid";
    public FrameworkElement View => g;
    public ListView List => list;
    public ScrollViewer? Inner => FindScroll(list);

    static ScrollViewer? FindScroll(DependencyObject d)
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(d); i++)
        {
            var c = VisualTreeHelper.GetChild(d, i);
            if (c is ScrollViewer s) return s;
            if (FindScroll(c) is { } x) return x;
        }
        return null;
    }

    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        var part = grid ? "grid" : "table";
        var st = v.State.Get(part);
        var key = $"{pop.Window.Stamp}|{st?.GetRawText()}";
        if (key == asked && page is not null) return;
        asked = key;
        var t0 = System.Diagnostics.Stopwatch.StartNew();
        // the grid's window of columns is the core's (`viewer.grid {cols}`, `state.grid.col`); viewer.data reads it
        var r = await pop.DataAsync(part);
        if (key != asked) return;
        LastPageMs = t0.Elapsed.TotalMilliseconds;
        fetches++;
        if (r.Get("status").Str() != "ready")
        {
            page = null;
            top.Children.Clear();
            top.Children.Add(V.Message($"{(grid ? "These numbers" : "This table")} can't be shown: {r.Get("error").Str() ?? "the value couldn't be read"}"));
            list.ItemsSource = null;
            return;
        }
        page = r;
        Show(r, v);
    }

    void Show(JsonElement r, PopoutValue v)
    {
        var start = r.Get("start").U64() ?? 0;
        var cells = r.Get("cells").Items().ToList();
        string[] names;
        if (grid)
        {
            var c0 = r.Get("firstCol").U64() ?? 0;
            var width = cells.FirstOrDefault().Items().Count();
            names = [.. Enumerable.Range(0, width).Select(i => (c0 + (ulong)i).ToString(CultureInfo.InvariantCulture))];
            numeric = [.. names.Select(_ => true)];
        }
        else
        {
            var cols = r.Get("columns").Items().ToList();
            names = [.. cols.Select((c, i) => c.Get("name").Str() ?? $"c{i + 1}")];
            numeric = [.. cols.Select(c => c.Get("numeric").IsTrue())];
        }
        numericRows = grid;
        // each cell's place in its range, 0 to 1, when colour by value is on (note 26 slice 2; the core's)
        var tints = r.Get("tints").Items().ToList();
        var chosen = r.Get("selected").Items().Select(x => x.ValueKind == JsonValueKind.True).ToList();
        var rows = cells.Select((c, i) => new RowItem(start + (ulong)i, [.. c.Items().Select(x => x.Str() ?? x.GetRawText())],
            i < tints.Count ? [.. tints[i].Items().Select(t => t.Double())] : [], i < chosen.Count && chosen[i])).ToList();
        // each column as wide as its header and the page's cells need, within reason, or as a person dragged it
        var shape = string.Join("\u001f", names);
        if (shape != draggedFor) { dragged.Clear(); draggedFor = shape; }
        widths = [.. names.Select((n, i) =>
        {
            if (dragged.TryGetValue(i, out var w)) return w;
            var longest = rows.Take(200).Select(x => i < x.Cells.Length ? x.Cells[i].Length : 0).DefaultIfEmpty(0).Max();
            return Math.Clamp(Math.Max(n.Length + 3, longest) * 7.6 + 24, 64, 360);
        })];
        Header(names, v);
        Top(r, v);
        list.Width = widths.Sum() + (numericRows ? 64 : 0) + 40;
        list.ItemsSource = rows;
        Follow(r, rows, start);
        pager.Content = V.PageBar("rows", start, rows.Count, r.Get("rows").U64() ?? 0, r.Get("page").U64() ?? 0, r.Get("pages").U64() ?? 1,
            async n => await pop.CommandAsync(grid ? "viewer.grid" : "viewer.table", ("page", Jsonv.Of(n))));
    }

    /// <summary>Colour by value and, for an array, the number format: each the core's (`viewer.grid {colored, format}`,
    /// `viewer.table {colored}`, note 26 slice 2), as the Apple shells' `CellOptions`.</summary>
    FrameworkElement Options(PopoutValue v)
    {
        var command = grid ? "viewer.grid" : "viewer.table";
        var st = v.State.Get(grid ? "grid" : "table");
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        var colour = new ToggleButton { Content = "Colour by Value", IsChecked = st.Get("colored").IsTrue(), Padding = new Thickness(8, 2, 8, 2) };
        ToolTipService.SetToolTip(colour, $"Tint each number from its range's lowest to its highest ({command} colored)");
        colour.Click += async (_, _) => await pop.CommandAsync(command, ("colored", Jsonv.Of(colour.IsChecked == true)));
        line.Children.Add(colour);
        if (grid)
        {
            var shown = st.Get("format").Str();
            var f = new MenuFlyout();
            foreach (var name in new string?[] { null }.Concat(st.Get("formats").Items().Select(x => x.Str())))
            {
                var it = new ToggleMenuFlyoutItem { Text = name ?? "Default", IsChecked = shown == name };
                it.Click += async (_, _) => await pop.CommandAsync("viewer.grid", ("format", name is null ? Jsonv.Null : Jsonv.Of(name)));
                f.Items.Add(it);
            }
            var b = new DropDownButton { Content = $"Format: {shown ?? "Default"}", Flyout = f };
            ToolTipService.SetToolTip(b, "How the numbers are written (viewer.grid format)");
            line.Children.Add(b);
        }
        // the value's selection (note 26 slice 8, decision 7A): its rows marked, or only they
        if (!grid && page?.Get("selectedRows").U64() is { } n)
        {
            line.Children.Add(new TextBlock { Text = $"{n} of {page.Get("allRows").U64()} selected", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center });
            var only = new ToggleButton { Content = "Selected Only", IsChecked = st.Get("selectedOnly").IsTrue(), Padding = new Thickness(8, 2, 8, 2) };
            only.Click += async (_, _) => await pop.CommandAsync("viewer.table", ("selectedOnly", Jsonv.Of(only.IsChecked == true)));
            line.Children.Add(only);
        }
        if (page is { } pg && pg.Get("range") is { } range && range.ValueKind == JsonValueKind.Array)
            line.Children.Add(new TextBlock { Text = $"{range.At(0).Str()} to {range.At(1).Str()}", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center });
        return line;
    }

    void Top(JsonElement r, PopoutValue v)
    {
        top.Children.Clear();
        top.Visibility = Visibility.Visible;
        top.Children.Add(Options(v));
        if (!grid) return;
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        line.Children.Add(new TextBlock { Text = $"{r.Get("dtype").Str()} · {string.Join("×", r.Get("shape").Items().Select(x => x.U64()?.ToString(CultureInfo.InvariantCulture)))}", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center });
        if (r.Get("planes").U64() is { } planes && planes > 1)
        {
            var plane = r.Get("plane").U64() ?? 0;
            var down = Ui.GlyphButton(Ui.G.Back, "Previous Plane", async () => await pop.CommandAsync("viewer.grid", ("plane", Jsonv.Of(plane == 0 ? 0 : plane - 1))), 12);
            var up = Ui.GlyphButton(Ui.G.Forward, "Next Plane", async () => await pop.CommandAsync("viewer.grid", ("plane", Jsonv.Of(Math.Min(plane + 1, planes - 1)))), 12);
            line.Children.Add(down);
            line.Children.Add(new TextBlock { Text = $"{r.Get("planeName").Str() ?? "plane"} {plane + 1} of {planes}", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center });
            line.Children.Add(up);
        }
        // the window of columns the core shows (decision 26): a caption, and a step either way through
        // `viewer.grid {cols}`, each enabled as the page's prevCols and nextCols say; no column kept here
        var c0 = r.Get("firstCol").U64() ?? 0;
        var c1 = r.Get("endCol").U64() ?? c0;
        var prev = r.Get("prevCols").IsTrue();
        var next = r.Get("nextCols").IsTrue();
        if (prev || next)
        {
            var left = Ui.GlyphButton(Ui.G.Back, "Columns to the left", async () => await pop.CommandAsync("viewer.grid", ("cols", Jsonv.Of("prev"))), 12);
            left.IsEnabled = prev;
            var right = Ui.GlyphButton(Ui.G.Forward, "Columns to the right", async () => await pop.CommandAsync("viewer.grid", ("cols", Jsonv.Of("next"))), 12);
            right.IsEnabled = next;
            var all = r.Get("cols").U64();
            line.Children.Add(left);
            line.Children.Add(new TextBlock { Text = $"columns {c0}–{(c1 > 0 ? c1 - 1 : 0)}{(all is { } a ? $" of {a}" : "")}", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center });
            line.Children.Add(right);
        }
        top.Children.Add(line);
        if (V.Stats(v.Stats) is { Length: > 0 } st) top.Children.Add(Ui.Caption(st));
    }

    void Header(string[] names, PopoutValue v)
    {
        header.Children.Clear();
        header.ColumnDefinitions.Clear();
        var st = v.State.Get("table");
        var sort = st.Get("sort").U64();
        var desc = st.Get("desc").IsTrue();
        int k = 0;
        if (numericRows)
        {
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(64) });
            header.Children.Add(new TextBlock { Text = "row", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 6, 0, 6) });
            k = 1;
        }
        for (int i = 0; i < names.Length; i++)
        {
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(widths[i]) });
            var col = i;
            var text = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, HorizontalAlignment = numeric[i] ? HorizontalAlignment.Right : HorizontalAlignment.Left };
            text.Children.Add(new TextBlock { Text = names[i], FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
            if (!grid && sort == (ulong)i) text.Children.Add(Ui.Icon(desc ? Ui.G.Down : Ui.G.Up, 10));
            FrameworkElement cell;
            if (grid) cell = new Border { Child = text, Padding = new Thickness(8, 6, 8, 6) };
            else
            {
                var b = new Button { Content = text, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = numeric[i] ? HorizontalAlignment.Right : HorizontalAlignment.Left, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0), Padding = new Thickness(8, 6, 8, 6) };
                ToolTipService.SetToolTip(b, $"Sort by {names[i]}");
                // a click on a header sorts by it, again the other way (the core sorts)
                b.Click += async (_, _) => await pop.CommandAsync("viewer.table", ("sort", Jsonv.Of((long)col)), ("desc", Jsonv.Of(sort == (ulong)col && !desc)));
                cell = b;
            }
            header.Children.Add(cell.At(i + k));
            header.Children.Add(Edge(col, k, names[col]).At(i + k));
        }
    }

    /// <summary>The handle at a header's trailing edge: a drag sets the column's width (at least 48), as on the Mac.</summary>
    FrameworkElement Edge(int col, int k, string name)
    {
        var handle = new Border
        {
            Width = 8, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Stretch,
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent),
            Child = new Border { Width = 2, Height = 18, Background = Ui.Brush("ControlStrokeColorDefaultBrush"), HorizontalAlignment = HorizontalAlignment.Center },
        };
        ToolTipService.SetToolTip(handle, $"Drag to set the width of {name}");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(handle, $"Width of {name}");
        double? from = null, startWidth = null;
        handle.PointerPressed += (_, e) =>
        {
            from = e.GetCurrentPoint(header).Position.X;
            startWidth = widths[col];
            handle.CapturePointer(e.Pointer);
            e.Handled = true;
        };
        handle.PointerMoved += (_, e) =>
        {
            if (from is not { } x0 || startWidth is not { } w0) return;
            var w = Math.Max(48, w0 + e.GetCurrentPoint(header).Position.X - x0);
            header.ColumnDefinitions[col + k].Width = new GridLength(w);
            e.Handled = true;
        };
        void End(Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
        {
            if (from is not { } x0 || startWidth is not { } w0) return;
            var w = Math.Max(48, w0 + e.GetCurrentPoint(header).Position.X - x0);
            from = startWidth = null;
            handle.ReleasePointerCapture(e.Pointer);
            dragged[col] = w;
            widths[col] = w;
            header.ColumnDefinitions[col + k].Width = new GridLength(w);
            list.Width = widths.Sum() + (numericRows ? 64 : 0) + 40;
            // the rows already drawn take the width now; the rest as they are filled
            for (int i = 0; i < list.Items.Count; i++)
                if (list.ContainerFromIndex(i) is ListViewItem c && c.ContentTemplateRoot is Grid cg) Widen(cg);
            e.Handled = true;
        }
        handle.PointerReleased += (_, e) => End(e);
        handle.PointerCaptureLost += (_, _) => from = startWidth = null;
        return handle;
    }

    /// <summary>A row's columns as wide as the header's.</summary>
    void Widen(Grid cellGrid)
    {
        int k = numericRows ? 1 : 0;
        for (int i = 0; i < widths.Length && i + k < cellGrid.ColumnDefinitions.Count; i++)
            if (cellGrid.ColumnDefinitions[i + k].Width.Value != widths[i]) cellGrid.ColumnDefinitions[i + k].Width = new GridLength(widths[i]);
    }

    void Fill(ListViewBase sender, ContainerContentChangingEventArgs e)
    {
        if (e.InRecycleQueue || e.Item is not RowItem r || e.ItemContainer.ContentTemplateRoot is not Grid cellGrid) return;
        // a selected row marked whole (note 26 slice 8)
        e.ItemContainer.Background = r.Selected ? new SolidColorBrush(Windows.UI.Color.FromArgb(56, 255, 127, 14)) : null;
        var need = widths.Length + (numericRows ? 1 : 0);
        if (cellGrid.ColumnDefinitions.Count != need || cellGrid.Children.Count != need)
        {
            cellGrid.ColumnDefinitions.Clear();
            cellGrid.Children.Clear();
            if (numericRows) cellGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(64) });
            foreach (var w in widths) cellGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(w) });
            for (int i = 0; i < need; i++)
            {
                // a cell's text selects and copies (note 26 slice 3: tables as tables, as egui's and the Apple shells' do)
                var t = new TextBlock { TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center, Padding = new Thickness(8, 0, 8, 0), IsTextSelectionEnabled = true };
                cellGrid.Children.Add(new Border { Child = t, VerticalAlignment = VerticalAlignment.Stretch }.At(i));
            }
        }
        Widen(cellGrid);
        int k = 0;
        if (numericRows)
        {
            var rt = (TextBlock)((Border)cellGrid.Children[0]).Child;
            rt.Text = r.Index.ToString(CultureInfo.InvariantCulture);
            rt.Foreground = Ui.Brush("TextFillColorSecondaryBrush");
            k = 1;
        }
        for (int i = 0; i < widths.Length; i++)
        {
            var cell = (Border)cellGrid.Children[i + k];
            var t = (TextBlock)cell.Child;
            t.Text = i < r.Cells.Length ? r.Cells[i] : "";
            cell.Background = i < r.Tints.Length && r.Tints[i] is { } tint ? new SolidColorBrush(Tint(tint)) : null;
            t.TextAlignment = numeric[i] ? TextAlignment.Right : TextAlignment.Left;
            Microsoft.UI.Xaml.Documents.Typography.SetNumeralAlignment(t, numeric[i] ? Microsoft.UI.Xaml.FontNumeralAlignment.Tabular : Microsoft.UI.Xaml.FontNumeralAlignment.Normal);
        }
    }

    ulong? seenSeq;
    bool personScrolled;

    /// <summary>A selection that arrives (`selectionSeq`), from this window or another, is shown: the page holding its
    /// first row (`firstSelected`) asked of the core, then that row scrolled to the top; unless the person scrolled.</summary>
    void Follow(JsonElement r, List<RowItem> rows, ulong start)
    {
        if (r.Get("selectionSeq").U64() is not { } seq || seq == seenSeq) return;
        var first = r.Get("firstSelected");
        if (personScrolled || first.Get("at").U64() is not { } at) { seenSeq = seq; return; }
        if (first.Get("page").U64() is { } want && want != (r.Get("page").U64() ?? 0))
        {
            _ = pop.CommandAsync("viewer.table", ("page", Jsonv.Of(want)));
            return;
        }
        seenSeq = seq;
        if (at >= start && (int)(at - start) < rows.Count) list.ScrollIntoView(rows[(int)(at - start)], ScrollIntoViewAlignment.Leading);
    }

    /// <summary>A cell's tint for its place `t` (0 to 1) in its range: the accent, from clear to strong.</summary>
    static Windows.UI.Color Tint(double t)
    {
        var a = (Windows.UI.Color)Application.Current.Resources["SystemAccentColor"];
        return Windows.UI.Color.FromArgb((byte)Math.Round(Math.Clamp(t, 0, 1) * 150), a.R, a.G, a.B);
    }

    public System.Text.Json.Nodes.JsonObject? Describe() => page is not { } r ? new() { ["status"] = "loading" } : new()
    {
        ["status"] = "ready", ["colored"] = r.Get("colored").Bool(), ["rows"] = r.Get("rows").U64(), ["page"] = r.Get("page").U64(), ["pages"] = r.Get("pages").U64(), ["sort"] = r.Get("sort").U64(),
        ["desc"] = r.Get("desc").Bool(), ["first"] = r.Get("cells").At(0).At(0).Str(), ["fetches"] = fetches, ["pageMs"] = Math.Round(LastPageMs, 1),
    };
}

// ---------------- charts: the core's display list ----------------

/// <summary>A chart the core lays out (note 26 slices 5 to 7; the maintainer's decisions 1A and 5A: the core lays
/// charts out, each shell paints them, Windows with Win2D). `viewer.data {part: "chart", width, height}` at this
/// view's size gives the plot rectangle, marks in the chart's own points, the axes' ticks and titles, a legend and
/// an accessibility outline; nothing is scaled or counted here. A table's chart (`table.chart`) adds its
/// choices: the kind and the columns, each one `viewer.chart`.</summary>
public sealed class ChartViewer : IViewer
{
    readonly PopoutModel pop;
    readonly bool table;
    readonly Grid g = new();
    readonly StackPanel choices = new() { Orientation = Orientation.Horizontal, Spacing = 8, Padding = new Thickness(12, 6, 12, 2) };
    readonly CanvasControl canvas = new() { MinHeight = 160 };
    readonly TextBlock note = new() { Style = Ui.TextStyle("CaptionTextBlockStyle"), Margin = new Thickness(12, 2, 12, 2) };
    readonly StackPanel tools = new() { Orientation = Orientation.Horizontal, Spacing = 8, Margin = new Thickness(12, 0, 12, 2) };
    readonly TextBlock readout = new() { Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center };
    JsonElement? list;
    string? asked;
    (double w, double h) size;
    PopoutValue? last;
    int reload;
    readonly string? kind;

    /// <param name="kind">The viewer it is, when not the plot or the table's chart: `view.histogram` (FR6), the core's chart of a value's derived bins.</param>
    public ChartViewer(PopoutModel pop, bool table, string? kind = null)
    {
        this.pop = pop;
        this.table = table;
        this.kind = kind;
        foreach (var h in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star) }) g.RowDefinitions.Add(new RowDefinition { Height = h });
        g.Children.Add(choices);
        g.Children.Add(note.At(0, 1));
        g.Children.Add(tools.At(0, 2));
        g.Children.Add(canvas.At(0, 3));
        canvas.Draw += Draw;
        canvas.SizeChanged += (_, e) => { size = (Math.Round(e.NewSize.Width), Math.Round(e.NewSize.Height)); if (last is { } v) Update(v); };
        // note 26 slice 8: a drag across the plot brushes its x (`viewer.select`), the wheel zooms the x about
        // the pointer (`viewer.range`), the pointer over a mark reads it (`viewer.data {part: "hit"}`); each the core's
        canvas.PointerPressed += (_, e) => { dragFrom = e.GetCurrentPoint(canvas).Position.X; dragTo = dragFrom; canvas.CapturePointer(e.Pointer); };
        canvas.PointerMoved += async (_, e) =>
        {
            var at = e.GetCurrentPoint(canvas).Position;
            if (dragFrom is not null) { dragTo = at.X; canvas.Invalidate(); return; }
            await Hit(at.X, at.Y);
        };
        canvas.PointerReleased += async (_, e) =>
        {
            canvas.ReleasePointerCapture(e.Pointer);
            if (dragFrom is { } a && dragTo is { } b && Math.Abs(b - a) > 6 && DataX(Math.Min(a, b)) is { } x0 && DataX(Math.Max(a, b)) is { } x1)
                await pop.CommandAsync("viewer.select", ("brush", Jsonv.Object(("x", Jsonv.Array([Jsonv.Of(x0), Jsonv.Of(x1)])))));
            dragFrom = dragTo = null;
            canvas.Invalidate();
        };
        canvas.PointerWheelChanged += async (_, e) =>
        {
            var pt = e.GetCurrentPoint(canvas);
            var s = Nums(list?.Get("scale").Get("x"));
            if (s.Length != 4 || DataX(pt.Position.X) is not { } c) return;
            var by = pt.Properties.MouseWheelDelta > 0 ? 1.25 : 0.8;
            var half = (s[1] - s[0]) / 2 / by;
            await pop.CommandAsync("viewer.range", ("x", Jsonv.Array([Jsonv.Of(c - half), Jsonv.Of(c + half)])));
        };
    }

    double? dragFrom, dragTo;
    int hitSeq;

    /// <summary>A point's data on the x axis, by the chart's own scale.</summary>
    double? DataX(double x)
    {
        var s = Nums(list?.Get("scale").Get("x"));
        if (s.Length != 4 || s[3] == s[2]) return null;
        return s[0] + (x - s[2]) / (s[3] - s[2]) * (s[1] - s[0]);
    }

    async Task Hit(double x, double y)
    {
        var seq = ++hitSeq;
        var r = await pop.DataAsync("hit", null, ("width", Jsonv.Of(Math.Max(size.w, 120))), ("height", Jsonv.Of(Math.Max(size.h, 120))), ("x", Jsonv.Of(x)), ("y", Jsonv.Of(y)));
        if (seq != hitSeq) return;
        readout.Text = r.Get("hit").Get("text").Str() ?? "";
    }

    public string Kind => kind ?? (table ? "table.chart" : "array.plot");
    public FrameworkElement View => g;

    public async void Update(PopoutValue v)
    {
        last = v;
        try { await UpdateAsync(); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync()
    {
        if (size.w < 2 || size.h < 2) return;
        var key = $"{pop.Window.Stamp}|{size.w}x{size.h}|{reload}";
        if (key == asked) return;
        asked = key;
        var r = await pop.DataAsync("chart", null, ("width", Jsonv.Of(Math.Max(size.w, 120))), ("height", Jsonv.Of(Math.Max(size.h, 120))));
        if (key != asked) return;
        if (r.Get("status").Str() is "failed" or "missing")
        {
            list = null;
            note.Text = $"This chart can't be drawn: {r.Get("error").Str()}";
        }
        else
        {
            list = r;
            // a histogram of every value says what it binned (FR6): the core's line
            note.Text = r.Get("derived").Get("caption").Str() ?? r.Get("a11y").Get("summary").Str() ?? "";
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(canvas, r.Get("a11y").Get("title").Str() ?? "Chart");
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetHelpText(canvas, note.Text);
        }
        Choices(r);
        Tools(r);
        canvas.Invalidate();
    }

    /// <summary>Reset Zoom while a range is shown, Clear Selection while rows are selected, and the readout.</summary>
    void Tools(JsonElement r)
    {
        tools.Children.Clear();
        var range = last?.State.Get("chart").Get("range");
        if (range.Get("x") is { ValueKind: JsonValueKind.Array } || range.Get("y") is { ValueKind: JsonValueKind.Array })
        {
            var reset = new HyperlinkButton { Content = "Reset Zoom", Padding = new Thickness(4, 0, 4, 0) };
            reset.Click += async (_, _) => await pop.CommandAsync("viewer.range", ("reset", Jsonv.True));
            tools.Children.Add(reset);
        }
        if (r.Get("selected").U64() is { } n)
        {
            tools.Children.Add(new TextBlock { Text = $"{n} selected", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center });
            var clear = new HyperlinkButton { Content = "Clear Selection", Padding = new Thickness(4, 0, 4, 0) };
            clear.Click += async (_, _) => await pop.CommandAsync("viewer.select", ("clear", Jsonv.True));
            tools.Children.Add(clear);
        }
        tools.Children.Add(readout);
    }

    static readonly (string label, string mark, bool stack)[] Kinds =
        [("Column", "column", false), ("Stacked Column", "column", true), ("Line", "line", false), ("Stacked Line", "line", true), ("Histogram", "histogram", false), ("Treemap", "treemap", false)];

    void Choices(JsonElement r)
    {
        choices.Children.Clear();
        if (!table || r.Get("columns") is null) { choices.Visibility = Visibility.Collapsed; return; }
        choices.Visibility = Visibility.Visible;
        var spec = r.Get("spec");
        var mark = spec.Get("mark").Str() ?? "column";
        var stack = spec.Get("stack").IsTrue();
        var cols = r.Get("columns").Items().Select(c => (name: c.Get("name").Str() ?? "", numeric: c.Get("numeric").IsTrue())).ToList();
        var numbers = cols.Where(c => c.numeric).Select(c => c.name).ToList();
        var all = cols.Select(c => c.name).ToList();
        var kind = new MenuFlyout();
        foreach (var k in Kinds)
        {
            var it = new ToggleMenuFlyoutItem { Text = k.label, IsChecked = k.mark == mark && k.stack == stack };
            it.Click += (_, _) => Send(("mark", Jsonv.Of(k.mark)), ("stack", Jsonv.Of(k.stack)));
            kind.Items.Add(it);
        }
        choices.Children.Add(new DropDownButton { Content = Kinds.FirstOrDefault(k => k.mark == mark && k.stack == stack).label ?? mark, Flyout = kind });
        if (mark == "treemap")
        {
            Pick("Groups", spec.Get("path").At(0).Str(), all, null, n => n is null ? Jsonv.Null : Jsonv.Array([Jsonv.Of(n)]), "path");
            Pick("Size", spec.Get("size").Str(), numbers, "Rows", n => n is null ? Jsonv.Null : Jsonv.Of(n), "size");
        }
        else
        {
            Pick("X", spec.Get("x").Str(), mark is "histogram" or "line" ? numbers : all, mark == "line" ? "Row" : null, n => n is null ? Jsonv.Null : Jsonv.Of(n), "x");
            if (mark != "histogram") Pick("Y", spec.Get("y").At(0).Str(), numbers, mark == "column" ? "Count" : null, n => n is null ? Jsonv.Null : Jsonv.Array([Jsonv.Of(n)]), "y");
            Pick("Colour", spec.Get("color").Str(), all, "None", n => n is null ? Jsonv.Null : Jsonv.Of(n), "color");
        }
    }

    void Pick(string role, string? shown, List<string> names, string? none, Func<string?, JsonElement> value, string key)
    {
        var f = new MenuFlyout();
        if (none is not null)
        {
            var it = new ToggleMenuFlyoutItem { Text = none, IsChecked = shown is null };
            it.Click += (_, _) => Send((key, value(null)));
            f.Items.Add(it);
        }
        foreach (var n in names)
        {
            var it = new ToggleMenuFlyoutItem { Text = n, IsChecked = shown == n };
            it.Click += (_, _) => Send((key, value(n)));
            f.Items.Add(it);
        }
        var b = new DropDownButton { Content = $"{role}: {shown ?? none ?? "–"}", Flyout = f };
        ToolTipService.SetToolTip(b, $"The column for {role.ToLowerInvariant()} (viewer.chart)");
        choices.Children.Add(b);
    }

    /// <summary>One choice, sent with the rest of the spec drawn (the core's own pick when none was made, so a
    /// first choice changes only what it names).</summary>
    async void Send(params (string, JsonElement)[] p)
    {
        try
        {
            var all = new Dictionary<string, JsonElement>();
            foreach (var prop in list?.Get("spec") is { ValueKind: JsonValueKind.Object } spec ? spec.EnumerateObject() : default) all[prop.Name] = prop.Value.Clone();
            foreach (var (k, value) in p) all[k] = value;
            await pop.CommandAsync("viewer.chart", [.. all.Select(kv => (kv.Key, kv.Value))]);
            reload++;
            if (last is { } v) Update(v);
        }
        catch (Exception e) { CoreHost.Log($"viewer.chart: {e}"); }
    }

    static float[] Nums(JsonElement? v) => [.. v.Items().Select(x => (float)(x.Double() ?? double.NaN)).Where(x => !float.IsNaN(x))];

    static Windows.UI.Color Colour(JsonElement? c, Windows.UI.Color accent)
    {
        var s = c.Str();
        if (s is { Length: 7 } && s[0] == '#' && uint.TryParse(s.AsSpan(1), System.Globalization.NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var n))
            return Windows.UI.Color.FromArgb(255, (byte)(n >> 16), (byte)(n >> 8), (byte)n);
        return accent;
    }

    static Windows.UI.Color Alpha(Windows.UI.Color c, double a) => Windows.UI.Color.FromArgb((byte)(c.A * a), c.R, c.G, c.B);

    void Draw(CanvasControl sender, CanvasDrawEventArgs e)
    {
        if (list is not { } l) return;
        var ds = e.DrawingSession;
        var accent = (Windows.UI.Color)Application.Current.Resources["SystemAccentColor"];
        var text = Ui.Brush("TextFillColorPrimaryBrush") is SolidColorBrush tb ? tb.Color : Microsoft.UI.Colors.Black;
        var dim = Ui.Brush("TextFillColorSecondaryBrush") is SolidColorBrush db ? db.Color : Microsoft.UI.Colors.Gray;
        var p = Nums(l.Get("plot"));
        if (p.Length != 4) return;
        var (px, py, pw, ph) = (p[0], p[1], p[2], p[3]);
        var font = (float)(l.Get("font").Double() ?? 11);
        var fmt = new Microsoft.Graphics.Canvas.Text.CanvasTextFormat { FontSize = font, WordWrapping = Microsoft.Graphics.Canvas.Text.CanvasWordWrapping.NoWrap };
        var gridC = Alpha(dim, 0.25);
        foreach (var x in Nums(l.Get("grid").Get("x"))) ds.DrawLine(x, py, x, py + ph, gridC, 0.5f);
        foreach (var y in Nums(l.Get("grid").Get("y"))) ds.DrawLine(px, y, px + pw, y, gridC, 0.5f);
        // the marks inside the plot (`clip`), over a brush: the core's, or one being dragged
        var clip = l.Get("clip").IsTrue() ? ds.CreateLayer(1f, new Windows.Foundation.Rect(px, py, pw, ph)) : null;
        var band = Nums(l.Get("selection").Get("x"));
        if (dragFrom is { } d0 && dragTo is { } d1) ds.FillRectangle((float)Math.Min(d0, d1), py, (float)Math.Abs(d1 - d0), ph, Alpha(accent, 0.15));
        else if (band.Length == 2) ds.FillRectangle(band[0], py, band[1] - band[0], ph, Windows.UI.Color.FromArgb(30, 255, 127, 14));
        foreach (var m in l.Get("marks").Items())
        {
            var c = Colour(m.Get("color"), accent);
            switch (m.Get("kind").Str())
            {
                case "points":
                {
                    var r = (float)(m.Get("r").Double() ?? 2);
                    var xy = Nums(m.Get("xy"));
                    for (int i = 0; i + 1 < xy.Length; i += 2) ds.FillCircle(xy[i], xy[i + 1], r, c);
                    break;
                }
                case "segments":
                {
                    var w = (float)(m.Get("width").Double() ?? 1);
                    var xy = Nums(m.Get("xy"));
                    for (int i = 0; i + 3 < xy.Length; i += 4) ds.DrawLine(xy[i], xy[i + 1], xy[i + 2], xy[i + 3], c, w);
                    break;
                }
                case "rects":
                {
                    var rs = Nums(m.Get("rects"));
                    var fill = Alpha(c, 0.85);
                    for (int i = 0; i + 3 < rs.Length; i += 4) ds.FillRectangle(rs[i], rs[i + 1], rs[i + 2], rs[i + 3], fill);
                    break;
                }
                case "line":
                case "area":
                {
                    var xy = Nums(m.Get("xy"));
                    if (xy.Length < 4) break;
                    using var pb = new Microsoft.Graphics.Canvas.Geometry.CanvasPathBuilder(sender);
                    pb.BeginFigure(xy[0], xy[1]);
                    for (int i = 2; i + 1 < xy.Length; i += 2) pb.AddLine(xy[i], xy[i + 1]);
                    var area = m.Get("kind").Str() == "area";
                    pb.EndFigure(area ? Microsoft.Graphics.Canvas.Geometry.CanvasFigureLoop.Closed : Microsoft.Graphics.Canvas.Geometry.CanvasFigureLoop.Open);
                    using var geo = Microsoft.Graphics.Canvas.Geometry.CanvasGeometry.CreatePath(pb);
                    if (area) ds.FillGeometry(geo, Alpha(c, 0.8));
                    else ds.DrawGeometry(geo, c, (float)(m.Get("width").Double() ?? 1.5));
                    break;
                }
                case "labels":
                    foreach (var lb in m.Get("labels").Items())
                    {
                        if (lb.Get("x").Double() is not { } x || lb.Get("y").Double() is not { } y) continue;
                        ds.DrawText(lb.Get("text").Str() ?? "", (float)x, (float)y, Microsoft.UI.Colors.White, fmt);
                        if (lb.Get("detail").Str() is { } d) ds.DrawText(d, (float)x, (float)y + font + 2, Alpha(Microsoft.UI.Colors.White, 0.8), fmt);
                    }
                    break;
            }
        }
        clip?.Dispose();
        foreach (var lg in l.Get("legend").Items())
        {
            if (lg.Get("x").Double() is not { } x || lg.Get("y").Double() is not { } y) continue;
            ds.FillRoundedRectangle((float)x, (float)y, 10, 10, 2, 2, Colour(lg.Get("color"), accent));
            ds.DrawText(lg.Get("text").Str() ?? "", (float)x + 15, (float)y - 2, text, fmt);
        }
        var axes = l.Get("axes").Items().ToList();
        if (axes.Count == 0) return;
        var axis = Alpha(dim, 0.7);
        ds.DrawLine(px, py, px, py + ph, axis, 1);
        ds.DrawLine(px, py + ph, px + pw, py + ph, axis, 1);
        var centre = new Microsoft.Graphics.Canvas.Text.CanvasTextFormat { FontSize = font, HorizontalAlignment = Microsoft.Graphics.Canvas.Text.CanvasHorizontalAlignment.Center, WordWrapping = Microsoft.Graphics.Canvas.Text.CanvasWordWrapping.NoWrap };
        var right = new Microsoft.Graphics.Canvas.Text.CanvasTextFormat { FontSize = font, HorizontalAlignment = Microsoft.Graphics.Canvas.Text.CanvasHorizontalAlignment.Right, VerticalAlignment = Microsoft.Graphics.Canvas.Text.CanvasVerticalAlignment.Center, WordWrapping = Microsoft.Graphics.Canvas.Text.CanvasWordWrapping.NoWrap };
        foreach (var a in axes)
        {
            var bottom = a.Get("side").Str() == "bottom";
            foreach (var t in a.Get("ticks").Items())
            {
                if (t.Get("at").Double() is not { } at) continue;
                var s = t.Get("text").Str() ?? "";
                if (bottom) ds.DrawText(s, (float)at, py + ph + 4, dim, centre);
                else ds.DrawText(s, px - 5, (float)at, dim, right);
            }
            var title = a.Get("title").Str() ?? "";
            if (bottom) ds.DrawText(title, px + pw / 2, py + ph + font + 10, text, centre);
            else
            {
                var old = ds.Transform;
                ds.Transform = System.Numerics.Matrix3x2.CreateRotation(-MathF.PI / 2) * System.Numerics.Matrix3x2.CreateTranslation(4, py + ph / 2);
                ds.DrawText(title, 0, 0, text, centre);
                ds.Transform = old;
            }
        }
    }

    public System.Text.Json.Nodes.JsonObject? Describe() => list is not { } l ? new() { ["status"] = "loading" } : new()
    {
        ["status"] = "ready", ["chart"] = l.Get("kind").Str(), ["marks"] = l.Get("marks").Items().Count(), ["chartSize"] = $"{size.w}x{size.h}",
    };
}

// ---------------- JSON: the outline and YAML ----------------

/// <summary>The JSON outline: the core opens and closes members (`viewer.tree {expand | collapse |
/// collapseAll}`) and lists every open member's children (`viewer.data tree`), drawn in the system's TreeView.</summary>
public sealed class TreeViewer : IViewer
{
    readonly PopoutModel pop;
    readonly Grid g = new();
    readonly TreeView tree = new() { SelectionMode = TreeViewSelectionMode.None, CanDragItems = false, CanReorderItems = false };
    readonly TextBlock rootText = Ui.Caption("", wrap: false);
    string? asked;
    bool following;
    int open;

    public TreeViewer(PopoutModel pop)
    {
        this.pop = pop;
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        var bar = Ui.Columns(Ui.Star, Ui.Auto);
        bar.Padding = new Thickness(12, 6, 12, 4);
        rootText.VerticalAlignment = VerticalAlignment.Center;
        bar.Children.Add(rootText);
        var collapse = new HyperlinkButton { Content = "Collapse All" };
        collapse.Click += async (_, _) => await pop.CommandAsync("viewer.tree", ("collapseAll", Jsonv.True));
        bar.Children.Add(collapse.At(1));
        g.Children.Add(bar);
        g.Children.Add(tree.At(0, 1));
        tree.Expanding += async (_, e) =>
        {
            if (following || e.Node.Content is not Member m) return;
            await pop.CommandAsync("viewer.tree", ("expand", Jsonv.Of(m.Pointer)));
        };
        tree.Collapsed += async (_, e) =>
        {
            if (following || e.Node.Content is not Member m) return;
            await pop.CommandAsync("viewer.tree", ("collapse", Jsonv.Of(m.Pointer)));
        };
        // a node's member as "key  text" (the template shows the node's content); Copy Value on a right click
        tree.ItemTemplate = (DataTemplate)XamlReader.Load(
            "<DataTemplate xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"><TreeViewItem Content=\"{Binding Content}\"/></DataTemplate>");
        tree.RightTapped += (_, e) =>
        {
            if (e.OriginalSource is not FrameworkElement fe || Node(fe)?.Content is not Member m) return;
            var copy = new MenuFlyout();
            var c = new MenuFlyoutItem { Text = "Copy Value" };
            c.Click += async (_, _) => await pop.TakeOutAsync("value.copy", ("pointer", Jsonv.Of(m.Pointer)));
            copy.Items.Add(c);
            copy.ShowAt(fe, e.GetPosition(fe));
            e.Handled = true;
        };
    }

    /// <summary>The outline's node an element under the pointer belongs to.</summary>
    static TreeViewNode? Node(DependencyObject? d)
    {
        for (; d is not null; d = VisualTreeHelper.GetParent(d))
            if (d is FrameworkElement { DataContext: TreeViewNode n }) return n;
        return null;
    }

    sealed record Member(string Key, string Pointer, string Text, bool IsString)
    {
        public override string ToString() => $"{Key}  {Text}";
    }

    public string Kind => "tree";
    public FrameworkElement View => g;

    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        var key = $"{pop.Window.Stamp}|{v.State.Get("tree")?.GetRawText()}";
        if (key == asked) return;
        asked = key;
        var r = await pop.DataAsync("tree");
        if (key != asked) return;
        if (r.Get("status").Str() != "ready")
        {
            rootText.Text = $"This value can't be outlined: {r.Get("error").Str()}";
            return;
        }
        rootText.Text = r.Get("root").Get("text").Str() ?? "";
        var nodes = r.Get("nodes");
        following = true;
        tree.RootNodes.Clear();
        open = 0;
        foreach (var n in Children(nodes, "")) tree.RootNodes.Add(n);
        following = false;
    }

    IEnumerable<TreeViewNode> Children(JsonElement? nodes, string at)
    {
        var node = nodes.Get(at);
        if (node is null) yield break;
        open++;
        foreach (var c in node.Get("children").Items())
        {
            var pointer = c.Get("pointer").Str() ?? "";
            var kind = c.Get("kind").Str();
            var container = (kind is "object" or "array") && (c.Get("count").U64() ?? 0) > 0;
            var m = new Member(c.Get("key").Str() ?? "", pointer, c.Get("text").Str() ?? "", kind == "string");
            var tn = new TreeViewNode { Content = m };
            if (container)
            {
                var isOpen = nodes.Get(pointer) is not null;
                if (isOpen) foreach (var k in Children(nodes, pointer)) tn.Children.Add(k);
                else tn.HasUnrealizedChildren = true;
                tn.IsExpanded = isOpen;
            }
            yield return tn;
        }
        if (node.Get("more").U64() is { } more && more > 0)
            yield return new TreeViewNode { Content = new Member($"{more:N0} more", at, "not listed", false) };
    }

    public System.Text.Json.Nodes.JsonObject? Describe() => new() { ["open"] = open, ["root"] = rootText.Text, ["members"] = tree.RootNodes.Count };
}

public sealed class YamlViewer(PopoutModel pop) : IViewer
{
    readonly ScrollViewer scroll = new() { HorizontalScrollMode = ScrollMode.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto };
    readonly TextBlock text = new() { FontFamily = new FontFamily("Cascadia Mono, Consolas"), FontSize = 13, IsTextSelectionEnabled = true, Margin = new Thickness(14, 10, 14, 14) };
    string? asked;
    public string Kind => "yaml";
    public FrameworkElement View { get { scroll.Content ??= text; return scroll; } }
    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        var key = $"{pop.Window.Stamp}";
        if (key == asked) return;
        asked = key;
        var r = await pop.DataAsync("yaml");
        text.Text = r.Get("status").Str() == "ready" ? r.Get("text").Str() ?? "" : $"This value can't be shown as YAML: {r.Get("error").Str()}";
        if (r.Get("cut").IsTrue()) text.Text += $"\n… (the first {text.Text.Length:N0} of {r.Get("totalChars").U64():N0} characters)";
    }
    public System.Text.Json.Nodes.JsonObject? Describe() => new() { ["yaml"] = text.Text[..Math.Min(80, text.Text.Length)] };
}

// ---------------- bytes, items, opaque ----------------

public sealed class HexViewer : IViewer
{
    readonly PopoutModel pop;
    readonly Grid g = new();
    readonly TextBlock text = new() { FontFamily = new FontFamily("Cascadia Mono, Consolas"), FontSize = 12, IsTextSelectionEnabled = true, Margin = new Thickness(14, 10, 14, 10) };
    readonly ContentControl pager = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch };
    string? asked;
    public HexViewer(PopoutModel pop)
    {
        this.pop = pop;
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.Children.Add(new ScrollViewer { Content = text, HorizontalScrollMode = ScrollMode.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto });
        g.Children.Add(pager.At(0, 1));
    }
    public string Kind => "hex";
    public FrameworkElement View => g;
    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        var key = $"{pop.Window.Stamp}|{v.State.Get("hex")?.GetRawText()}";
        if (key == asked) return;
        asked = key;
        var r = await pop.DataAsync("hex");
        if (r.Get("status").Str() != "ready") { text.Text = $"These bytes can't be read: {r.Get("error").Str()}"; return; }
        text.Text = string.Join("\n", r.Get("lines").Items().Select(l => l.Str()));
        var start = r.Get("start").U64() ?? 0;
        var total = r.Get("bytes").U64() ?? 0;
        pager.Content = V.PageBar("bytes", start, (int)Math.Min(r.Get("pageBytes").U64() ?? 4096, total - Math.Min(start, total)), total, r.Get("page").U64() ?? 0, r.Get("pages").U64() ?? 1,
            async n => await pop.CommandAsync("viewer.hex", ("page", Jsonv.Of(n))));
    }
    public System.Text.Json.Nodes.JsonObject? Describe() => new() { ["lines"] = text.Text.Split('\n').Length };
}

/// <summary>A list's items as a sheet of thumbnails: one chosen shows that item (`viewer.sheet {on: false, index}`).</summary>
public sealed class ItemsViewer(PopoutModel pop, Pictures pictures) : IViewer
{
    readonly ScrollViewer scroll = new();
    int count;
    public string Kind => "items";
    public FrameworkElement View => scroll;
    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        var cells = v.Sheet.Items().ToList();
        count = cells.Count;
        var wrap = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = 168, ItemHeight = 168, Margin = new Thickness(12) };
        scroll.Content = wrap;
        for (int i = 0; i < cells.Count; i++)
        {
            var c = cells[i];
            var index = i;
            var stack = new StackPanel { Spacing = 3 };
            var frame = V.Frame(new TextBlock());
            frame.Height = 120;
            stack.Children.Add(frame);
            stack.Children.Add(Ui.Caption(c.Get("label").Str() ?? $"item {i + 1}"));
            var b = new Button { Content = stack, Margin = new Thickness(0, 0, 8, 8), HorizontalContentAlignment = HorizontalAlignment.Stretch, Width = 160 };
            b.Click += async (_, _) => await pop.CommandAsync("viewer.sheet", ("on", Jsonv.False), ("index", Jsonv.Of((long)index)));
            wrap.Children.Add(b);
            if (c.Get("thumb").Get("ref").Get("handle").Str() is { } h && await pictures.LoadAsync(h) is { } bmp) frame.Child = V.Picture(bmp);
        }
    }
    public System.Text.Json.Nodes.JsonObject? Describe() => new() { ["items"] = count };
}

/// <summary>A value no viewer here draws: what it is (its type, media type and size), the summary, and the
/// engine's picture of it if it sent one. Its bytes are never guessed at.</summary>
public sealed class OpaqueViewer(Pictures pictures) : IViewer
{
    readonly StackPanel s = new() { Spacing = 8, Padding = new Thickness(14) };
    string? type;
    public string Kind => "opaque";
    public FrameworkElement View => s;
    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        s.Children.Clear();
        type = v.Type;
        var g = Ui.Columns(Ui.Auto, Ui.Star);
        g.RowSpacing = 4;
        int row = 0;
        void Line(string k, string? val)
        {
            if (val is not { Length: > 0 }) return;
            g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            g.Children.Add(new TextBlock { Text = k, Foreground = Ui.Brush("TextFillColorSecondaryBrush") }.At(0, row));
            g.Children.Add(new TextBlock { Text = val, IsTextSelectionEnabled = true, TextWrapping = TextWrapping.Wrap }.At(1, row));
            row++;
        }
        Line("Type", v.Type);
        Line("Media", v.MediaType);
        if (v.Bytes is { } b) Line("Size", b < 1024 ? $"{b} bytes" : b < 1 << 20 ? $"{b / 1024.0:0.#} KB" : $"{b / 1048576.0:0.#} MB");
        Line("Summary", v.Summary);
        if (v.Viewer is { } id) Line("Viewer", $"{id}: not drawn by this app; the engine's picture stands in");
        s.Children.Add(g);
        if (v.Picture is { } pic && (pic.Handle ?? Pictures.HandleOf(pic.Ref)) is { } h && await pictures.LoadAsync(h) is { } bmp) s.Children.Add(V.Picture(bmp));
        else s.Children.Add(Ui.Caption("The engine sent no picture of it."));
    }
    public System.Text.Json.Nodes.JsonObject? Describe() => new() { ["type"] = type };
}

// ---------------- sound ----------------

/// <summary>A sound: the waveform (peaks from every sample, the core's) with the playhead, the spectrogram
/// (a picture the core makes on its workers), and playback through Windows' MediaPlayer, fed a WAVE made
/// from the samples the core lends. Play, pause, a seek, the level and loop are the core's (`viewer.audio`);
/// the playing clock is the shell's. In a scripted run (a status file or a control port) the audio device
/// is never opened and the clock runs silent.</summary>
public sealed class AudioViewer : IViewer
{
    readonly PopoutModel pop;
    readonly Pictures pictures;
    readonly Grid g = new() { Padding = new Thickness(12), RowSpacing = 8 };
    readonly Button play = new() { MinWidth = 96 };
    readonly ToggleButton loop = new() { Content = "Loop" };
    readonly TextBlock clock = new() { VerticalAlignment = VerticalAlignment.Center, MinWidth = 96 };
    readonly Slider level = new() { Minimum = 0, Maximum = 1, StepFrequency = 0.01, Width = 120, IsThumbToolTipEnabled = false, VerticalAlignment = VerticalAlignment.Center };
    readonly CanvasControl wave = new() { MinHeight = 110 };
    readonly Border spectro = V.Frame(new ProgressRing { IsActive = true, Width = 24, Height = 24 });
    readonly TextBlock error = new() { Foreground = new SolidColorBrush(Microsoft.UI.Colors.IndianRed), TextWrapping = TextWrapping.Wrap };
    readonly DispatcherTimer tick = new() { Interval = TimeSpan.FromMilliseconds(33) };
    readonly bool muted = CoreHost.Options.Status is not null || CoreHost.Options.ControlPort is not null;
    float[][] peaks = [];
    string? handle;
    PopoutValue? value;
    // the player: MediaPlayer, or the silent clock when muted
    MediaPlayer? player;
    byte[]? wav;
    int frames, channels;
    double rate;
    bool playing;
    double startAt;
    System.Diagnostics.Stopwatch? since;
    ulong seq;
    bool spectrogram;

    public AudioViewer(PopoutModel pop, Pictures pictures)
    {
        this.pop = pop;
        this.pictures = pictures;
        foreach (var h in new[] { GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
            g.RowDefinitions.Add(new RowDefinition { Height = h });
        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        bar.Children.Add(play);
        bar.Children.Add(loop);
        bar.Children.Add(clock);
        bar.Children.Add(Ui.Icon(Ui.G.Volume, 14));
        bar.Children.Add(level);
        if (muted) bar.Children.Add(new TextBlock { Text = "muted (scripted run)", Style = Ui.TextStyle("CaptionTextBlockStyle"), VerticalAlignment = VerticalAlignment.Center });
        g.Children.Add(bar);
        g.Children.Add(V.Frame(wave).At(0, 1));
        g.Children.Add(Ui.Caption("Spectrogram").At(0, 2));
        g.Children.Add(spectro.At(0, 3));
        g.Children.Add(error.At(0, 4));
        play.Click += async (_, _) =>
        {
            CoreHost.Log("sound: Play/Pause clicked");
            var st = value?.State.Get("audio");
            if (st.Get("playing").IsTrue()) await pop.CommandAsync("viewer.audio", ("play", Jsonv.False), ("at", Jsonv.Of(Position)));
            else await pop.CommandAsync("viewer.audio", ("play", Jsonv.True));
        };
        play.KeyboardAccelerators.Add(new KeyboardAccelerator { Key = Windows.System.VirtualKey.Space });
        // what reaches Play, for the autoplay question (N5 gate): pointer, keys, or neither
        play.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) => CoreHost.Log($"sound: Play pressed by {e.Pointer.PointerDeviceType}")), true);
        play.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, e) => CoreHost.Log($"sound: Play released by {e.Pointer.PointerDeviceType}")), true);
        play.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler((_, e) => CoreHost.Log($"sound: key {e.Key} on Play")), true);
        play.GotFocus += (_, e) => CoreHost.Log($"sound: Play got focus ({play.FocusState})");
        loop.Click += async (_, _) => await pop.CommandAsync("viewer.audio", ("loop", Jsonv.Of(loop.IsChecked == true)));
        level.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler(async (_, _) => await pop.CommandAsync("viewer.audio", ("level", Jsonv.Of(level.Value)))), true);
        wave.Draw += DrawWave;
        wave.PointerReleased += async (_, e) =>
        {
            var x = e.GetCurrentPoint(wave).Position.X;
            if (Seconds > 0 && wave.ActualWidth > 0) await pop.CommandAsync("viewer.audio", ("at", Jsonv.Of(Math.Clamp(x / wave.ActualWidth * Seconds, 0, Seconds))));
        };
        tick.Tick += (_, _) => Tick();
        tick.Start();
    }

    public string Kind => "audio";
    public FrameworkElement View => g;
    double Seconds => rate > 0 ? frames / rate : 0;

    double Position
    {
        get
        {
            if (!playing || since is null) return startAt;
            var p = startAt + since.Elapsed.TotalSeconds;
            return loop.IsChecked == true && Seconds > 0 ? p % Seconds : Math.Min(p, Seconds);
        }
    }

    static string Clock(double s)
    {
        var t = Math.Max(0, double.IsFinite(s) ? s : 0);
        return $"{(int)t / 60}:{t % 60:00.0}";
    }

    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(v); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync(PopoutValue v)
    {
        value = v;
        var form = v.Form;
        rate = form.Get("sample_rate").Double() ?? 0;
        frames = (int)(form.Get("frames").Double() ?? 0);
        if (v.Handle is { } h && h != handle)
        {
            handle = h;
            peaks = [];
            Load(h);
        }
        Follow();
        await Task.CompletedTask;
    }

    async void Load(string h)
    {
        // the waveform, from every sample, on the core's workers
        if (await pictures.LendAsync(h, "waveform", 1600) is { } w)
        {
            var ch = (int)(w.note.Channels ?? 1);
            var bins = (int)(w.note.Bins ?? 0);
            var f = new float[w.bytes.Length / 4];
            Buffer.BlockCopy(w.bytes, 0, f, 0, f.Length * 4);
            peaks = [.. Enumerable.Range(0, ch).Select(c => f.Skip(c * bins * 2).Take(bins * 2).ToArray())];
            wave.Invalidate();
        }
        else error.Text = pictures.Failures.GetValueOrDefault(h) ?? "the waveform couldn't be made";
        // the spectrogram, a picture on the core's workers too
        if (await pictures.LoadAsync(h, "spectrogram") is { } sp)
        {
            spectro.Child = V.Picture(sp, Stretch.Fill);
            spectrogram = true;
        }
        else spectro.Child = Ui.Caption(pictures.Failures.GetValueOrDefault(h) ?? "no spectrogram");
        // the samples, made into a WAVE for the platform's player
        if (await pictures.LendAsync(h, "bytes") is { } s)
        {
            var shape = s.note.Shape ?? [];
            frames = shape.Count > 0 ? (int)shape[0] : frames;
            channels = shape.Count > 1 ? (int)shape[^1] : 1;
            if (rate <= 0 || frames <= 0) { error.Text = "this sound has no samples to play"; return; }
            var bytes = s.bytes;
            var (ch, fr, rt) = (channels, frames, rate);
            wav = await Task.Run(() => PlumCraft.Kit.Sound.Wave(bytes, ch, fr, (int)rt));
            // PLUMMER_DUMP_WAV=<folder>: the samples as lent and the WAVE handed to MediaPlayer, for checking
            if (Environment.GetEnvironmentVariable("PLUMMER_DUMP_WAV") is { Length: > 0 } dump)
            {
                try
                {
                    Directory.CreateDirectory(dump);
                    File.WriteAllBytes(Path.Combine(dump, "samples.f32"), bytes);
                    File.WriteAllBytes(Path.Combine(dump, "player.wav"), wav);
                    File.WriteAllText(Path.Combine(dump, "note.txt"), $"shape [{string.Join(", ", shape)}] channels {ch} frames {fr} rate {rt} bytes {bytes.Length} form {value?.Form}");
                }
                catch (IOException e) { CoreHost.Log($"dumping the sound: {e.Message}"); }
            }
            Follow();
        }
        else error.Text = pictures.Failures.GetValueOrDefault(h) ?? "the samples couldn't be read";
    }

    /// <summary>The core's state: playing or not, from where, the level and loop.</summary>
    void Follow()
    {
        var st = value?.State.Get("audio");
        var want = st.Get("playing").IsTrue();
        var s = st.Get("seq").U64() ?? 0;
        if (want != playing) CoreHost.Log($"sound: the core's state says playing {want} (seq {s}, at {st.Get("at").Double()})");
        var at = (st.Get("at").Double() ?? 0);
        loop.IsChecked = st.Get("loop").IsTrue();
        var lv = st.Get("level").Double() ?? 1;
        if (Math.Abs(level.Value - lv) > 1e-6) level.Value = lv;
        play.Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Children = { Ui.Icon(want ? Ui.G.Pause : Ui.G.Play, 14), new TextBlock { Text = want ? "Pause" : "Play" } } };
        if (want && (!playing || s != seq)) Start(at);
        else if (!want && playing) Stop(at);
        else if (!want && s != seq) startAt = at;
        seq = s;
        if (player is not null)
        {
            player.Volume = lv;
            player.IsLoopingEnabled = loop.IsChecked == true;
        }
    }

    void Start(double at)
    {
        startAt = at;
        playing = true;
        since = System.Diagnostics.Stopwatch.StartNew();
        if (muted || wav is null) return;
        try
        {
            if (player is null)
            {
                var stream = new Windows.Storage.Streams.InMemoryRandomAccessStream();
                var bytes = wav;
                var writer = new Windows.Storage.Streams.DataWriter(stream);
                writer.WriteBytes(bytes);
                _ = writer.StoreAsync().AsTask().ContinueWith(_ => { });
                stream.Seek(0);
                player = new MediaPlayer { AutoPlay = false, Source = MediaSource.CreateFromStream(stream, "audio/wav") };
                player.MediaEnded += (_, _) => g.DispatcherQueue.TryEnqueue(async () => await pop.CommandAsync("viewer.audio", ("play", Jsonv.False), ("at", Jsonv.Of(0.0))));
            }
            player.PlaybackSession.Position = TimeSpan.FromSeconds(at);
            player.Play();
        }
        catch (Exception e) { error.Text = $"Windows couldn't play it: {e.Message}"; }
    }

    void Stop(double at)
    {
        startAt = at;
        playing = false;
        since = null;
        player?.Pause();
    }

    void Tick()
    {
        clock.Text = $"{Clock(Position)} / {Clock(Seconds)}";
        if (playing && muted && loop.IsChecked != true && Position >= Seconds && Seconds > 0)
        {
            playing = false;
            _ = pop.CommandAsync("viewer.audio", ("play", Jsonv.False), ("at", Jsonv.Of(0.0)));
        }
        if (playing) wave.Invalidate();
    }

    void DrawWave(CanvasControl sender, CanvasDrawEventArgs e)
    {
        var ds = e.DrawingSession;
        var w = (float)sender.ActualWidth;
        var h = (float)sender.ActualHeight;
        var lanes = peaks.Take(8).ToArray();
        var accent = (Windows.UI.Color)Application.Current.Resources["SystemAccentColor"];
        if (lanes.Length > 0)
        {
            var lh = h / lanes.Length;
            for (int li = 0; li < lanes.Length; li++)
            {
                var lane = lanes[li];
                var bins = lane.Length / 2;
                if (bins == 0) continue;
                var mid = lh * (li + 0.5f);
                var stroke = MathF.Max(1, w / bins);
                for (int b = 0; b < bins; b++)
                {
                    var x = (float)b / bins * w;
                    var lo = Math.Clamp(lane[b * 2], -1, 1);
                    var hi = Math.Clamp(lane[b * 2 + 1], -1, 1);
                    ds.DrawLine(x, mid - hi * lh / 2, x, mid - lo * lh / 2 + 0.5f, accent, stroke);
                }
            }
        }
        if (Seconds > 0)
        {
            var x = (float)(Position / Seconds) * w;
            ds.FillRectangle(x - 0.75f, 0, 1.5f, h, sender.ActualTheme == ElementTheme.Dark ? Microsoft.UI.Colors.White : Microsoft.UI.Colors.Black);
        }
    }

    public void Gone()
    {
        tick.Stop();
        player?.Dispose();
        player = null;
    }

    public System.Text.Json.Nodes.JsonObject? Describe() => new()
    {
        ["playing"] = playing, ["muted"] = muted, ["at"] = Math.Round(Position, 2), ["seconds"] = Math.Round(Seconds, 3), ["peaks"] = peaks.FirstOrDefault()?.Length / 2 ?? 0,
        ["spectrogram"] = spectrogram, ["wav"] = wav?.Length ?? 0, ["player"] = player is null ? "none" : "MediaPlayer",
    };
}
