// Palettes on Windows (docs/research/31-palettes.md): the value's C# port against the shared vectors
// (crates/proto/fixtures/palette.json), the strip's drag, and the editor, the inspector's strip and the
// Palette viewer's page against a real core and the array engine.

using System.Text.Json;
using PlumCraft.Models;
using Xunit;
using static PlumCraft.Kit.Tests.Support;

namespace PlumCraft.Kit.Tests;

public class PaletteValue
{
    static List<string> Hexes(IEnumerable<PaletteColor> p) => [.. p.Select(c => c.Hex)];

    [Fact]
    public void TheSharedVectorsReadAsTheRustReadsThem()
    {
        var v = ReadFixture("crates/proto/fixtures/palette.json");
        var cases = v.Get("read").Items().ToList();
        Assert.True(cases.Count >= 5);
        foreach (var c in cases)
            Assert.Equal(c.Get("colors").Items().Select(x => x.GetString()!).ToList(), Hexes(Palettes.Parse(c.Get("value"))));
        // the rows an array viewer turns into colours round the same way
        foreach (var c in v.Get("rows").Items().Where(c => c.Get("colors") is { ValueKind: JsonValueKind.Array }))
        {
            var cols = (int)c.Get("cols").U64()!;
            var rows = c.Get("values").Items().Select(x => x.GetDouble()).Chunk(cols);
            Assert.Equal(c.Get("colors").Items().Select(x => x.GetString()!).ToList(), Hexes(rows.Select(r => PaletteColor.OfUnit(r[0], r[1], r[2]))));
        }
    }

    [Fact]
    public void ColoursRoundAndInkAsTheRustDoes()
    {
        Assert.Equal("#00ff80", PaletteColor.OfUnit(-1, 2, 0.5).Hex);
        Assert.Equal("#000000", PaletteColor.OfUnit(double.NaN, 0, 0).Hex);
        Assert.Equal("#aabbcc", PaletteColor.OfHex("#ABC")?.Hex);
        foreach (var bad in new[] { null, "", "#", "#ééé", "# 12 34", "12345", "##12345", "gggggg", "#1122334" }) Assert.Null(PaletteColor.OfHex(bad));
        Assert.Equal("#000000", PaletteColor.OfHex("#ffff00")?.Ink.Hex);
        Assert.Equal("#ffffff", PaletteColor.OfHex("#0000ff")?.Ink.Hex);
        Assert.Equal("palette, 1 colour", Palettes.Summary(1));
        // hostile text: too long, not JSON after all, nested deep
        Assert.Empty(Palettes.ParseText(new string('f', Palettes.MaxText + 1)));
        Assert.Equal(["#ffffff"], Hexes(Palettes.ParseText("[ #fff")));
        Assert.Empty(Palettes.ParseText(new string('[', 100_000)));
        Assert.Equal(Palettes.MaxColors, Palettes.ParseText(string.Join(",", Enumerable.Repeat("#123", 5000))).Count);
    }

    [Fact]
    public void ADragFindsTheSwatchItIsOver()
    {
        // 20 wide, 3 apart
        Assert.Equal(0, Palettes.SwatchAt(5, 5, 20, 3, 4));
        Assert.Equal(1, Palettes.SwatchAt(24, 5, 20, 3, 4));
        Assert.Equal(3, Palettes.SwatchAt(500, 5, 20, 3, 4));
        Assert.Equal(0, Palettes.SwatchAt(-50, 5, 20, 3, 4));
        Assert.Null(Palettes.SwatchAt(5, 80, 20, 3, 4));
        Assert.Null(Palettes.SwatchAt(5, 5, 20, 3, 0));
    }

    [Fact]
    public void AWidgetSaysWhereItsColoursComeFrom()
    {
        static Widget W(string from) => Shell.Decode<Widget>(Jsonv.Parse($$"""{"kind": "palette", "value": null, "default": null, "blank": true, "clearable": false, "int": false, "choices": [], "colors": ["#ff0000", "nope", "#00ff00"], "colorsFrom": "{{from}}"}"""), Shell.Strict);
        Assert.Equal(WidgetWord.Palette, W("own").KindWord);
        Assert.Equal((2, false, true), (W("own").Swatches.colors.Count, W("own").Swatches.faded, W("own").Swatches.own));
        Assert.Equal((true, false), (W("start").Swatches.faded, W("start").Swatches.own));
        Assert.Equal((false, false), (W("none").Swatches.faded, W("none").Swatches.own));
    }
}

public class PaletteEditing
{
    static List<string> Hexes(IEnumerable<PaletteColor> p) => [.. p.Select(c => c.Hex)];

    [Fact]
    public Task TheEditorStartsFromTheWiredPaletteAndEditsThroughTheCore() => OnContext(async () =>
    {
        using var core = OpenCore("palette-editor", ("engine", S("array")));
        var model = await Started(core);
        // a palette made by one node, wired into another: what a run hands the second's editor
        var a = await Add(model, "array.edit_palette", 0, 0);
        var b = await Add(model, "array.edit_palette", 500, 0);
        await model.RunAsync("wire.connect", O(("from", PortRef(a, "palette")), ("to", PortRef(b, "start"))));
        await model.RunAsync("palette.replace", O(("node", S(a)), ("colors", Jsonv.Parse("""["#ff0000", "#00ff00"]"""))));
        var ed = new PaletteEditorModel(new ReportModel(model, "editor:" + b));
        await ed.ReloadAsync();
        Assert.True(ed.Loaded, ed.Error);
        Assert.Equal((0, false, false), (ed.Colors.Count, ed.Faded, ed.Own));

        await model.RunAsync("run.start", O(("targets", Jsonv.Array([S(b)]))));
        Assert.True(await model.WaitAsync(() => { _ = ed.ReloadAsync(); return ed.Faded; }, TimeSpan.FromSeconds(120)), ed.Describe().ToJsonString());
        Assert.Equal(["#ff0000", "#00ff00"], Hexes(ed.Colors));
        Assert.Contains("wired in", ed.About);
        // the face's row says the same: faded, from the wire
        Assert.True(await model.WaitAsync(() => model.FaceOf(b)?.Inputs.First(r => r.Key == "colors").Widget is { KindWord: WidgetWord.Palette } w && w.Swatches is { faded: true, colors.Count: 2 }));

        // the first edit copies the wired palette; each edit is one undo step
        await ed.SendAsync("palette.set", ("index", Jsonv.Of(1L)), ("color", S("#0000ff")));
        Assert.Equal((true, false), (ed.Own, ed.Faded));
        Assert.Equal(["#ff0000", "#0000ff"], Hexes(ed.Colors));
        await ed.SendAsync("palette.move", ("from", Jsonv.Of(1L)), ("to", Jsonv.Of(0L)));
        Assert.Equal(["#0000ff", "#ff0000"], Hexes(ed.Colors));
        await ed.SendAsync("palette.add");
        Assert.Equal(["#0000ff", "#ff0000", "#ff0000"], Hexes(ed.Colors));
        await ed.SendAsync("palette.remove", ("index", Jsonv.Of(0L)));
        Assert.Equal(["#ff0000", "#ff0000"], Hexes(ed.Colors));
        await model.RunAsync("edit.undo");
        await ed.ReloadAsync();
        Assert.Equal(["#0000ff", "#ff0000", "#ff0000"], Hexes(ed.Colors));

        // refused: said, and nothing changed; a command taken clears it
        await ed.SendAsync("palette.remove", ("index", Jsonv.Of(99L)));
        Assert.Contains("no colour 99", ed.Error);
        Assert.Equal(3, ed.Colors.Count);
        await ed.SendAsync("palette.replace", ("colors", Palettes.Value(Palettes.ParseText("#123, #456"))));
        Assert.Null(ed.Error);
        Assert.Equal(["#112233", "#445566"], Hexes(ed.Colors));

        // Reset: the palette wired in again
        await ed.SendAsync("palette.reset");
        Assert.Equal((false, true), (ed.Own, ed.Faded));
        Assert.Equal(["#ff0000", "#00ff00"], Hexes(ed.Colors));
        Assert.Equal(7, ed.Sent);
        model.Stop();
    });

    [Fact]
    public Task TheInspectorsStripEditsItsRow() => OnContext(async () =>
    {
        using var core = OpenCore("palette-strip", ("engine", S("array")));
        var model = await Started(core);
        var n = await Add(model, "array.edit_palette", 0, 0);
        var p = new ParametersModel(model);
        model.WindowsChanged += p.Follow;
        model.SceneChanged += _ => p.SceneChanged();
        var notes = new List<string>();
        p.Noted += (_, text, error) => { if (error) notes.Add(text); };
        await p.OpenAsync(n);
        ParametersReply.Row? Row() => p.Reply?.Sections.SelectMany(s => s.Rows).FirstOrDefault(r => r.Input.Key == "colors");
        Assert.True(await model.WaitAsync(() => Row() is not null), p.Error);
        Assert.True(Row()!.Editable);
        Assert.True(await p.PaletteAsync("palette.add", "colors", ("color", S("#e8590c"))));
        Assert.True(await model.WaitAsync(() => Row()!.Input.Widget!.Swatches is { own: true, colors: [{ Hex: "#e8590c" }] }));
        Assert.False(await p.PaletteAsync("palette.set", "colors", ("index", Jsonv.Of(0L)), ("color", S("not a colour"))));
        Assert.Single(notes);
        Assert.False(await p.PaletteAsync("row.set", "colors"), "only palette commands");
        Assert.True(await p.PaletteAsync("palette.reset", "colors"));
        Assert.True(await model.WaitAsync(() => Row()!.Input.Widget!.Swatches is { own: false, colors.Count: 0 }));
        model.Stop();
    });

    [Fact]
    public Task APopoutsPalettePageHasTheSwatches() => OnContext(async () =>
    {
        using var core = OpenCore("palette-viewer", ("engine", S("array")));
        var model = await Started(core);
        var a = await Add(model, "array.edit_palette", 0, 0);
        var b = await Add(model, "array.array_to_palette", 500, 0);
        await model.RunAsync("palette.replace", O(("node", S(a)), ("colors", Jsonv.Parse("""["#ffff00", "#0000ff"]"""))));
        await model.RunAsync("wire.connect", O(("from", PortRef(a, "palette")), ("to", PortRef(b, "table"))));
        await model.RunAsync("run.start", O(("targets", Jsonv.Array([S(b)]))));
        // the r, g, b table and the PALETTE made of it: both open as swatches first
        foreach (var (node, source) in new[] { (a, "array"), (b, "palette") })
        {
            var before = model.Windows.Popouts?.Count ?? 0;
            await model.RunAsync("view.popout", PortRef(node, "palette"));
            Assert.True(await model.WaitAsync(() => model.Windows.Popouts?.Count == before + 1));
            var pop = new PopoutModel(model, model.Windows.Popouts![^1]);
            model.WindowsChanged += w => { if (w.Popouts?.FirstOrDefault(x => x.Id == pop.Id) is { } e) pop.Update(e); };
            pop.Refresh();
            Assert.True(await model.WaitAsync(() => pop.Value?.Viewer == "palette", TimeSpan.FromSeconds(120)), $"{source}: {pop.Value?.Viewer ?? "no value"}");
            var page = await pop.DataAsync("palette");
            Assert.Equal("ready", page.Get("status").Str());
            Assert.Equal(source, page.Get("source").Str());
            Assert.Equal(["#ffff00", "#0000ff"], page.Get("colors").Items().Select(c => c.Get("hex").Str()!));
            Assert.Equal(["#000000", "#ffffff"], page.Get("colors").Items().Select(c => c.Get("ink").Str()!));
        }
        model.Stop();
    });
}
