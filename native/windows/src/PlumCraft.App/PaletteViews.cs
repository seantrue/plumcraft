// Palettes on Windows (docs/research/31-palettes.md; docs/shell-interface.md 12.21a): the Mac's
// PaletteViews.swift in WinUI.
//
// - PaletteStrip: a swatch a colour, then Add and (once the node has its own edit) Reset, in the parameters
//   inspector and at the head of the editor. A click on a swatch opens its picker; a swatch dragged onto
//   another moves there; with one focused, Delete removes it and Alt+Left and Alt+Right move it.
// - SwatchPicker: the system's ColorPicker (its hex field with it) in a flyout, sent as one `palette.set` when
//   it closes, with Insert After and Remove.
// - PaletteEditorView: the value editor kind `palette`: the strip larger, a row a colour (its picker, its hex,
//   up, down, remove), Add Colour, Reset, and a list pasted in.
// - PaletteViewer: a pop-out's Palette viewer, drawn from the core's swatches (`viewer.data {part: palette}`).
//
// Every change is one `palette.*` command, one undo step; what is shown follows the core. Swatches and rows
// are updated in place, so the keyboard's focus and an open picker outlive a change.

using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using PlumCraft.Kit;
using PlumCraft.Models;
using Border = Microsoft.UI.Xaml.Controls.Border;
using Windows.System;

namespace PlumCraft.App;

/// <summary>Runs a `palette.*` command with its extra parameters (the node and port are the caller's).</summary>
public delegate Task PaletteSend(string command, params (string, JsonElement)[] extra);

static class PaletteUi
{
    public static Windows.UI.Color Ui(this PaletteColor c, double alpha = 1) => Windows.UI.Color.FromArgb((byte)Math.Round(alpha * 255), c.R, c.G, c.B);
    public static SolidColorBrush Brush(this PaletteColor c, double alpha = 1) => new(c.Ui(alpha));
    public const double Faded = 0.45;
    public static JsonElement N(int i) => Jsonv.Of((long)i);

    /// <summary>A swatch as a button. Its colour is its content, not its background: a button's template paints its
    /// own background while the pointer is over it.</summary>
    public static (Button button, Border fill) Swatch(double w, double h)
    {
        var fill = new Border { CornerRadius = new CornerRadius(3), BorderThickness = new Thickness(1), BorderBrush = PlumCraft.App.Ui.Brush("ControlStrongStrokeColorDefaultBrush") };
        var b = new Button
        {
            Content = fill, Width = w, Height = h, MinWidth = 0, MinHeight = 0, Padding = new Thickness(0), BorderThickness = new Thickness(0), CornerRadius = new CornerRadius(3),
            Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch,
        };
        return (b, fill);
    }
}

/// <summary>One colour's picker, in a flyout from its swatch.</summary>
static class SwatchPicker
{
    /// <summary>`now` is the colour at `index` as the palette stands: one changed elsewhere while the picker was open
    /// (an undo, a run) isn't overwritten by a picker that opened on another.</summary>
    public static void Show(FrameworkElement anchor, int index, PaletteColor start, Func<int, PaletteColor?> now, PaletteSend send, Action<bool>? open = null)
    {
        var picker = new ColorPicker { IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorChannelTextInputVisible = false, Color = start.Ui() };
        AutomationProperties.SetAutomationId(picker, "palette.picker");
        PaletteColor? picked = null;
        var done = false;
        picker.ColorChanged += (_, e) => picked = new PaletteColor(e.NewColor.R, e.NewColor.G, e.NewColor.B);
        var insert = new Button { Content = "Insert After" };
        ToolTipService.SetToolTip(insert, "Add a copy of this colour after it");
        AutomationProperties.SetAutomationId(insert, "palette.insertAfter");
        var remove = new Button { Content = "Remove" };
        ToolTipService.SetToolTip(remove, "Take this colour out");
        AutomationProperties.SetAutomationId(remove, "palette.remove");
        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        bar.Children.Add(insert);
        bar.Children.Add(remove);
        // which one: down here, since the spectrum's own tooltip covers what is above it
        var which = Ui.Caption($"Colour {index + 1}", wrap: false);
        which.VerticalAlignment = VerticalAlignment.Center;
        bar.Children.Add(which);
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(picker);
        panel.Children.Add(bar);
        // fitted to the screen, not to the window: in a window partly below the screen's edge its buttons were too
        var fly = new Flyout { Content = panel, Placement = FlyoutPlacementMode.BottomEdgeAlignedLeft, ShouldConstrainToRootBounds = false };
        insert.Click += async (_, _) =>
        {
            done = true;
            fly.Hide();
            await send("palette.add", ("at", PaletteUi.N(index + 1)), ("color", Jsonv.Of(start.Hex)));
        };
        remove.Click += async (_, _) =>
        {
            done = true;
            fly.Hide();
            await send("palette.remove", ("index", PaletteUi.N(index)));
        };
        fly.Closed += async (_, _) =>
        {
            // the picker closed: its colour is one palette.set
            var change = !done && picked is { } p && p != start && now(index) == start ? p : (PaletteColor?)null;
            if (change is { } c) await send("palette.set", ("index", PaletteUi.N(index)), ("color", Jsonv.Of(c.Hex)));
            open?.Invoke(false);
        };
        open?.Invoke(true);
        fly.ShowAt(anchor);
    }
}

/// <summary>The strip: a swatch a colour, scrolled sideways when they don't fit, then Add and Reset.</summary>
public sealed class PaletteStrip : Grid
{
    const double Gap = 3;
    /// <summary>How far (DIPs) a press moves before it is a drag.</summary>
    const double DragFrom = 5;

    readonly double side;
    readonly PaletteSend send;
    readonly bool offersReset;
    readonly StackPanel swatches = new() { Orientation = Orientation.Horizontal, Spacing = Gap };
    readonly TextBlock none = Ui.Caption("no colours", wrap: false);
    readonly Button add, reset;
    readonly List<(Button button, Border fill)> made = [];
    List<PaletteColor> colors = [];
    bool faded;
    int? pressed, over;
    bool dragging;
    Windows.Foundation.Point from;

    /// <summary>A swatch's picker opened (true) or closed: the inspector keeps its rows while one is open.</summary>
    public event Action<bool>? Picking;

    public PaletteStrip(double side, bool offersReset, PaletteSend send)
    {
        this.side = side;
        this.send = send;
        this.offersReset = offersReset;
        ColumnSpacing = 4;
        foreach (var w in new[] { Ui.Star, Ui.Auto, Ui.Auto }) ColumnDefinitions.Add(new ColumnDefinition { Width = w });
        var inner = new Grid();
        none.VerticalAlignment = VerticalAlignment.Center;
        inner.Children.Add(swatches);
        inner.Children.Add(none);
        // room under the swatches for the scroll bar, and as much above, so they stay level with the row's label
        inner.Padding = new Thickness(1, 8, 1, 8);
        Children.Add(new ScrollViewer
        {
            Content = inner, HorizontalScrollMode = ScrollMode.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollMode = ScrollMode.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
        });
        add = Ui.GlyphButton(AddGlyph, "Add a colour: a copy of the last", () => send("palette.add"), 12);
        AutomationProperties.SetAutomationId(add, "palette.add");
        add.VerticalAlignment = VerticalAlignment.Center;
        Children.Add(add.At(1));
        reset = Ui.GlyphButton(Ui.G.Reset, "Reset Palette: back to the palette wired in (empty when none is)", () => send("palette.reset"), 12);
        AutomationProperties.SetAutomationId(reset, "palette.strip.reset");
        reset.VerticalAlignment = VerticalAlignment.Center;
        Children.Add(reset.At(2));
        Show([], false, false);
    }

    const string AddGlyph = "\uE710";

    public void Show(List<PaletteColor> shown, bool faded, bool own)
    {
        var grew = made.Count > 0 && shown.Count == colors.Count + 1;
        var held = HeldFocus;
        colors = shown;
        this.faded = faded;
        var n = Math.Min(shown.Count, Palettes.EditMaxColors);
        while (made.Count > n)
        {
            made.RemoveAt(made.Count - 1);
            swatches.Children.RemoveAt(made.Count);
        }
        while (made.Count < n) Make(made.Count);
        for (int i = 0; i < n; i++)
        {
            made[i].fill.Background = shown[i].Brush(faded ? PaletteUi.Faded : 1);
            var tip = $"Colour {i + 1}: {shown[i].Hex}\n" + (faded ? "From the palette wired in: a change copies it into this node" : "Click to change it, drag it onto another to move it");
            ToolTipService.SetToolTip(made[i].button, tip);
            AutomationProperties.SetName(made[i].button, $"Colour {i + 1}: {shown[i].Hex}");
        }
        // more than an edit may hold (a long palette wired in): the rest counted
        none.Text = shown.Count == 0 ? "no colours" : $"+{shown.Count - n}";
        none.Margin = new Thickness(n * (side + Gap) + 2, 0, 0, 0);
        none.Visibility = shown.Count == 0 || shown.Count > n ? Visibility.Visible : Visibility.Collapsed;
        reset.Visibility = offersReset && own ? Visibility.Visible : Visibility.Collapsed;
        if (grew && n > 0) made[n - 1].button.StartBringIntoView();
        // the last swatch taken out with the keyboard on it
        if (held is { } h && h >= n) TakeFocus(h);
    }

    /// <summary>The place the focus is to take once a move or a rebuild is done (-1: Add).</summary>
    int? wanted;

    /// <summary>Where the keyboard is in this strip: a swatch's place, -1 for Add; null when it is elsewhere.</summary>
    public int? HeldFocus
    {
        get
        {
            if (wanted is not null) return wanted;
            if (XamlRoot is not { } xr || FocusManager.GetFocusedElement(xr) is not Button b) return null;
            var i = made.FindIndex(m => m.button == b);
            return i >= 0 ? i : b == add || b == reset ? -1 : null;
        }
    }

    /// <summary>The keyboard to the swatch at `i` (the last when there are fewer, Add when there are none).</summary>
    public void TakeFocus(int i)
    {
        wanted = i;
        // once this strip is in the window and drawn: the rows taken away hand the focus on after that
        if (IsLoaded) Later();
        else Loaded += (_, _) => Later();
    }

    void Later() => DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, Settle);

    async void Settle()
    {
        try { await SettleAsync(); }
        catch (Exception e) { CoreHost.Log($"palette strip: focus: {e.Message}"); }
    }

    async Task SettleAsync()
    {
        // `IsLoaded` is true as soon as the strip is in the window, before it is laid out, and until then a swatch
        // refuses the focus: so laid out first, and asked again for a while
        for (int n = 0; n < 20; n++)
        {
            // not in the window any more: the strip that took its place has the focus to give
            if (wanted is not { } i || !IsLoaded) return;
            UpdateLayout();
            if ((i < 0 || made.Count == 0 ? add : made[Math.Min(i, made.Count - 1)].button).Focus(FocusState.Programmatic))
            {
                wanted = null;
                return;
            }
            await Task.Delay(25);
        }
        CoreHost.Log($"palette strip: the focus was not taken at {wanted}");
        wanted = null;
    }

    PaletteColor? At(int i) => i < colors.Count ? colors[i] : null;

    void Make(int i)
    {
        var (b, fill) = PaletteUi.Swatch(side, side);
        AutomationProperties.SetAutomationId(b, $"palette.swatch.{i}");
        b.Click += (_, _) =>
        {
            // a drag let go over its own swatch is a click to the button, not to the person
            if (dragging || At(i) is not { } c) return;
            SwatchPicker.Show(b, i, c, At, send, open => Picking?.Invoke(open));
        };
        b.KeyDown += async (_, e) =>
        {
            var alt = (Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Menu) & Windows.UI.Core.CoreVirtualKeyStates.Down) != 0;
            var to = e.Key == VirtualKey.Left ? i - 1 : i + 1;
            if (e.Key == VirtualKey.Delete)
            {
                e.Handled = true;
                await send("palette.remove", ("index", PaletteUi.N(i)));
            }
            else if (alt && (e.Key is VirtualKey.Left or VirtualKey.Right) && to >= 0 && to < made.Count)
            {
                e.Handled = true;
                // the focus goes with the colour, here or in the strip that takes this one's place
                wanted = to;
                await MoveAsync(i, to);
                Later();
            }
        };
        // the button handles the pointer (and captures it) for its click, so a drag is read from what it handled
        b.AddHandler(PointerPressedEvent, new PointerEventHandler((_, e) =>
        {
            var p = e.GetCurrentPoint(swatches);
            if (!p.Properties.IsLeftButtonPressed) return;
            pressed = i;
            from = p.Position;
        }), true);
        b.AddHandler(PointerMovedEvent, new PointerEventHandler((_, e) =>
        {
            if (pressed != i) return;
            var p = e.GetCurrentPoint(swatches).Position;
            if (!dragging && Math.Abs(p.X - from.X) < DragFrom && Math.Abs(p.Y - from.Y) < DragFrom) return;
            dragging = true;
            Mark(Palettes.SwatchAt(p.X, p.Y, side, Gap, made.Count));
        }), true);
        b.AddHandler(PointerReleasedEvent, new PointerEventHandler(async (_, e) =>
        {
            if (pressed != i) return;
            var p = e.GetCurrentPoint(swatches).Position;
            var to = dragging ? Palettes.SwatchAt(p.X, p.Y, side, Gap, made.Count) : null;
            EndDrag();
            if (to is { } t && t != i) await MoveAsync(i, t);
        }), true);
        // the capture lost to something else (a touch that scrolls the strip, another window) ends the drag; the
        // loss a release causes can come before the release, so the release goes first
        b.AddHandler(PointerCaptureLostEvent, new PointerEventHandler((_, _) => DispatcherQueue.TryEnqueue(() => { if (pressed == i) EndDrag(); })), true);
        made.Add((b, fill));
        swatches.Children.Add(b);
    }

    Task MoveAsync(int a, int to) => send("palette.move", ("from", PaletteUi.N(a)), ("to", PaletteUi.N(to)));

    void EndDrag()
    {
        Mark(null);
        pressed = null;
        dragging = false;
    }

    /// <summary>The swatch dragged dimmed, and the one a drop lands on outlined in the accent.</summary>
    void Mark(int? target)
    {
        over = target;
        for (int k = 0; k < made.Count; k++)
        {
            var hit = k == over && k != pressed;
            made[k].fill.BorderBrush = Ui.Brush(hit ? "AccentFillColorDefaultBrush" : "ControlStrongStrokeColorDefaultBrush");
            made[k].fill.BorderThickness = new Thickness(hit ? 3 : 1);
            made[k].button.Opacity = dragging && k == pressed && target is not null ? 0.4 : 1;
        }
    }
}

/// <summary>The palette editor (value editor kind `palette`), from the kit's PaletteEditorModel.</summary>
public sealed class PaletteEditorView : StackPanel
{
    readonly PaletteEditorModel model;
    readonly TextBlock about = Ui.Caption("");
    readonly PaletteStrip strip;
    readonly StackPanel rows = new() { Spacing = 2 };
    readonly TextBlock more = Ui.Caption("");
    readonly Button reset = new() { Content = "Reset" };
    readonly TextBox paste = new() { PlaceholderText = "#1f77b4, #ff7f0e, …", MinWidth = 260, IsSpellCheckEnabled = false, IsTextPredictionEnabled = false };
    readonly Button replace = new() { Content = "Replace", IsEnabled = false };
    readonly TextBlock error = new() { Foreground = new SolidColorBrush(Microsoft.UI.Colors.IndianRed), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
    readonly List<Line> lines = [];

    /// <summary>One colour's row: updated in place as the palette changes.</summary>
    sealed record Line(Border Fill, Button Swatch, TextBox Hex, Button Up, Button Down)
    {
        public PaletteColor? Shown { get; set; }
    }

    public PaletteEditorView(PaletteEditorModel model)
    {
        this.model = model;
        Spacing = 10;
        Padding = new Thickness(20, 12, 20, 20);
        strip = new PaletteStrip(32, offersReset: false, model.SendAsync);
        Children.Add(about);
        Children.Add(strip);
        AutomationProperties.SetAutomationId(rows, "palette.rows");
        Children.Add(rows);
        Children.Add(more);

        var add = new Button { Content = "Add Colour" };
        ToolTipService.SetToolTip(add, "Add a colour: a copy of the last");
        AutomationProperties.SetAutomationId(add, "palette.addColour");
        add.Click += async (_, _) => await model.SendAsync("palette.add");
        ToolTipService.SetToolTip(reset, "Clear the edit: the palette wired in passes through again");
        AutomationProperties.SetAutomationId(reset, "palette.reset");
        reset.Click += async (_, _) => await model.SendAsync("palette.reset");
        var bar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        bar.Children.Add(add);
        bar.Children.Add(reset);
        Children.Add(bar);

        AutomationProperties.SetName(paste, "Colours to replace the palette with");
        AutomationProperties.SetAutomationId(paste, "palette.paste");
        AutomationProperties.SetAutomationId(replace, "palette.replace");
        ToolTipService.SetToolTip(replace, "The palette becomes these colours");
        paste.TextChanged += (_, _) => replace.IsEnabled = Palettes.ParseText(paste.Text).Count > 0;
        paste.KeyDown += async (_, e) => { if (e.Key == VirtualKey.Enter) { e.Handled = true; await ReplaceAsync(); } };
        replace.Click += async (_, _) => await ReplaceAsync();
        var pasted = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        pasted.Children.Add(paste);
        pasted.Children.Add(replace);
        Children.Add(pasted);
        Children.Add(error);

        model.Changed += Show;
        Unloaded += (_, _) => model.Changed -= Show;
        Show();
    }

    async Task ReplaceAsync()
    {
        var list = Palettes.ParseText(paste.Text);
        if (list.Count == 0) return;
        await model.SendAsync("palette.replace", ("colors", Palettes.Value(list)));
        // a list refused (too long) stays to be mended
        if (model.Error is null) paste.Text = "";
    }

    void Show()
    {
        about.Text = model.About;
        strip.Show(model.Colors, model.Faded, model.Own);
        var n = Math.Min(model.Colors.Count, Palettes.EditMaxColors);
        while (lines.Count > n)
        {
            lines.RemoveAt(lines.Count - 1);
            rows.Children.RemoveAt(lines.Count);
        }
        while (lines.Count < n) Make(lines.Count);
        for (int i = 0; i < n; i++)
        {
            var c = model.Colors[i];
            var l = lines[i];
            l.Fill.Background = c.Brush();
            AutomationProperties.SetName(l.Swatch, $"Colour {i + 1}: {c.Hex}");
            // what is being typed stays, unless its colour changed under it
            if (l.Shown != c) l.Hex.Text = c.Hex;
            l.Shown = c;
            l.Up.IsEnabled = i > 0;
            l.Down.IsEnabled = i + 1 < n;
        }
        more.Text = $"and {model.Colors.Count - n:N0} more: an edited palette holds at most {Palettes.EditMaxColors}";
        more.Visibility = model.Colors.Count > n ? Visibility.Visible : Visibility.Collapsed;
        reset.IsEnabled = model.Own;
        error.Text = model.Error ?? "";
        error.Visibility = model.Error is null ? Visibility.Collapsed : Visibility.Visible;
    }

    PaletteColor? At(int i) => i < model.Colors.Count ? model.Colors[i] : null;

    void Make(int i)
    {
        var g = Ui.Columns(Ui.Px(28), Ui.Auto, Ui.Px(110), Ui.Auto, Ui.Auto, Ui.Auto);
        var place = Ui.Caption($"{i + 1}", wrap: false);
        place.HorizontalAlignment = HorizontalAlignment.Right;
        place.VerticalAlignment = VerticalAlignment.Center;
        g.Children.Add(place);
        var (swatch, fill) = PaletteUi.Swatch(44, 24);
        ToolTipService.SetToolTip(swatch, "Choose a colour");
        swatch.Click += (_, _) => { if (At(i) is { } c) SwatchPicker.Show(swatch, i, c, At, model.SendAsync); };
        g.Children.Add(swatch.At(1));
        var hex = new TextBox { FontFamily = new FontFamily("Cascadia Mono, Consolas"), PlaceholderText = "#rrggbb", IsSpellCheckEnabled = false, IsTextPredictionEnabled = false };
        AutomationProperties.SetName(hex, $"Colour {i + 1} hex");
        AutomationProperties.SetAutomationId(hex, $"palette.hex.{i}");
        async Task Commit()
        {
            // only what was typed: a row that went away, or one whose colour is as shown, sets nothing
            if (i >= lines.Count || lines[i].Hex != hex || lines[i].Shown is not { } was || hex.Text == was.Hex) return;
            if (PaletteColor.OfHex(hex.Text) is { } c && c != was) await model.SendAsync("palette.set", ("index", PaletteUi.N(i)), ("color", Jsonv.Of(c.Hex)));
            else hex.Text = was.Hex;
        }
        hex.KeyDown += async (_, e) =>
        {
            if (e.Key == VirtualKey.Enter) { e.Handled = true; await Commit(); }
            else if (e.Key == VirtualKey.Escape && At(i) is { } c && hex.Text != c.Hex) { e.Handled = true; hex.Text = c.Hex; }
        };
        hex.LostFocus += async (_, _) => await Commit();
        g.Children.Add(hex.At(2));
        Button Glyph(string glyph, string tip, Func<Task> run, int column)
        {
            var b = Ui.GlyphButton(glyph, $"{tip} {i + 1}", run, 12);
            g.Children.Add(b.At(column));
            return b;
        }
        var up = Glyph(Ui.G.Up, "Move up colour", () => model.SendAsync("palette.move", ("from", PaletteUi.N(i)), ("to", PaletteUi.N(i - 1))), 3);
        var down = Glyph(Ui.G.Down, "Move down colour", () => model.SendAsync("palette.move", ("from", PaletteUi.N(i)), ("to", PaletteUi.N(i + 1))), 4);
        Glyph(Ui.G.Close, "Remove colour", () => model.SendAsync("palette.remove", ("index", PaletteUi.N(i))), 5);
        lines.Add(new Line(fill, swatch, hex, up, down));
        rows.Children.Add(g);
    }
}

/// <summary>The Palette viewer (note 31, 6A): the value's colours as swatches, each with its place and hex; its r, g,
/// b (and alpha) in its tooltip. The swatches are the core's; only those in view have elements.</summary>
public sealed class PaletteViewer : IViewer
{
    readonly PopoutModel pop;
    readonly Grid g = new();
    readonly TextBlock info = Ui.Caption("");
    readonly TextBlock clipped = new() { Style = Ui.TextStyle("CaptionTextBlockStyle"), Foreground = new SolidColorBrush(Microsoft.UI.Colors.DarkOrange), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
    readonly GridView cells = new() { SelectionMode = ListViewSelectionMode.None, Padding = new Thickness(12, 0, 12, 12) };
    readonly ContentControl message = new() { HorizontalContentAlignment = HorizontalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    string? asked, failed;
    int count;

    sealed record Cell(string Place, string Hex, string Words, PaletteColor Fill, PaletteColor Ink);

    public PaletteViewer(PopoutModel pop)
    {
        this.pop = pop;
        g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        g.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        var head = new StackPanel { Padding = new Thickness(16, 6, 16, 6), Spacing = 2 };
        head.Children.Add(info);
        head.Children.Add(clipped);
        g.Children.Add(head);
        AutomationProperties.SetAutomationId(cells, "viewer-palette");
        AutomationProperties.SetName(cells, "Colours");
        cells.ItemTemplate = (DataTemplate)XamlReader.Load(
            "<DataTemplate xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"><Grid Width=\"84\" Height=\"48\" CornerRadius=\"5\" Padding=\"6,4,6,4\">"
            + "<TextBlock FontSize=\"11\" VerticalAlignment=\"Top\"/><TextBlock FontSize=\"12\" FontFamily=\"Cascadia Mono, Consolas\" VerticalAlignment=\"Bottom\"/></Grid></DataTemplate>");
        cells.ContainerContentChanging += Fill;
        g.Children.Add(cells.At(0, 1));
        g.Children.Add(message.At(0, 1));
    }

    static void Fill(ListViewBase sender, ContainerContentChangingEventArgs e)
    {
        if (e.InRecycleQueue || e.Item is not Cell c || e.ItemContainer.ContentTemplateRoot is not Grid { Children: [TextBlock place, TextBlock hex] } cell) return;
        cell.Background = c.Fill.Brush();
        place.Text = c.Place;
        hex.Text = c.Hex;
        place.Foreground = hex.Foreground = c.Ink.Brush();
        ToolTipService.SetToolTip(e.ItemContainer, c.Words);
        AutomationProperties.SetName(e.ItemContainer, c.Words);
        e.Handled = true;
    }

    public string Kind => "palette";
    public FrameworkElement View => g;

    public async void Update(PopoutValue v)
    {
        try { await UpdateAsync(); }
        catch (Exception e) { CoreHost.Log($"viewer {Kind}: {e}"); }
    }

    async Task UpdateAsync()
    {
        var key = $"{pop.Window.Stamp}";
        if (key == asked) return;
        asked = key;
        if (count == 0) message.Content = V.Message("Reading the colours…");
        var r = await pop.DataAsync("palette");
        // a newer value was asked for meanwhile: its page is the one to show
        if (key != asked) return;
        failed = r.Get("status").Str() == "ready" ? null : r.Get("error").Str() ?? "it can't be read";
        var shown = failed is null ? r.Get("colors").Items().Select(Of).ToList() : [];
        count = shown.Count;
        cells.ItemsSource = shown;
        info.Text = failed is null ? r.Get("summary").Str() ?? "" : "";
        var n = r.Get("clipped").U64() ?? 0;
        clipped.Text = $"{n:N0} channel values were outside 0-1 and are shown clamped";
        clipped.Visibility = n > 0 ? Visibility.Visible : Visibility.Collapsed;
        message.Content = failed is { } why ? V.Message($"This value can't be shown as a palette: {why}", error: true) : count == 0 ? V.Message("No colours.") : null;
    }

    static Cell Of(JsonElement s)
    {
        var hex = s.Get("hex").Str() ?? "";
        var place = $"{(s.Get("index").U64() ?? 0) + 1}";
        var rgb = s.Get("rgb").Items().Select(x => x.Str() ?? "?").Concat(["?", "?", "?"]).ToArray();
        var words = $"{place}: {hex}\nr {rgb[0]}, g {rgb[1]}, b {rgb[2]}" + (s.Get("alpha").Str() is { } a ? $", a {a}" : "");
        return new(place, hex, words, PaletteColor.OfHex(hex) ?? new(128, 128, 128), PaletteColor.OfHex(s.Get("ink").Str()) ?? new(0, 0, 0));
    }

    public JsonObject? Describe() => new() { ["colors"] = count, ["info"] = info.Text, ["clipped"] = clipped.Visibility == Visibility.Visible, ["error"] = failed };
}
