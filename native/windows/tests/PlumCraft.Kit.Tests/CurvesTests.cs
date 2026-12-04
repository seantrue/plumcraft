// The curves value's C# port against the shared vectors (crates/proto/fixtures/curves.json): every y the
// Rust gives, bit for bit; the value read as the Rust reads it; and the gestures' rules (neighbours, two
// points kept, hit), as the Swift port's tests (PlumCraftModelsTests/CurvesTests.swift).

using System.Globalization;
using System.Text.Json;
using PlumCraft.Models;
using Xunit;
using static PlumCraft.Kit.Tests.Support;

namespace PlumCraft.Kit.Tests;

public class CurvesTests
{
    static double Bits(JsonElement s) => BitConverter.Int64BitsToDouble(long.Parse(s.GetString()!, NumberStyles.HexNumber));

    [Fact]
    public void TheSharedVectorsHoldBitForBit()
    {
        var cases = ReadFixture("crates/proto/fixtures/curves.json").Get("cases").Items().ToList();
        Assert.True(cases.Count >= 10);
        int n = 0;
        foreach (var c in cases)
        {
            var pts = c.Get("point_bits").Items().Select(p => new CurvePoint(Bits(p[0]), Bits(p[1]))).ToList();
            foreach (var s in c.Get("samples").Items())
            {
                double x = Bits(s[2]), want = Bits(s[3]);
                double got = Curves.Evaluate(pts, x);
                Assert.True(BitConverter.DoubleToInt64Bits(got) == BitConverter.DoubleToInt64Bits(want), $"{c.Get("name").Str()} at {x:R}: {got:R} not {want:R}");
                n++;
            }
        }
        Assert.True(n >= 400, $"{n} samples");
    }

    [Fact]
    public void AValueParsesAsTheRustReadsIt()
    {
        var s = """{"master":{"points":[{"x":1,"y":0.9},{"x":0,"y":0.1}],"enabled":true},"red":{"points":[[0,0],[1,1]],"enabled":false}}""";
        var set = Curves.Parse(Jsonv.Of(s));
        Assert.Equal(4, set.Length);
        Assert.Equal([new CurvePoint(0, 0.1), new CurvePoint(1, 0.9)], set[0].Points);
        Assert.True(!set[1].Enabled && set[2].IsIdentity);
        Assert.All(Curves.Parse(Jsonv.Of("not json")), c => Assert.True(c.IsIdentity));
        var comfy = Curves.Parse(Jsonv.Parse("""{"points":[[0,0.2],[1,1]]}"""));
        Assert.Equal(new CurvePoint(0, 0.2), comfy[0].Points[0]);
        // the lookup table: master then red
        var lut = Curves.Lut8(set, 0);
        Assert.Equal(26, lut[0]);
        Assert.Equal(230, lut[255]);
    }

    [Fact]
    public void GesturesKeepNeighboursAndTwoPoints()
    {
        var c = CurvesCurve.Identity();
        Assert.Equal(1, Curves.Insert(c, 0.5, 0.7));
        Assert.Equal(3, c.Points.Count);
        Curves.Move(c, 1, 2.0, -1);
        Assert.Equal(new CurvePoint(1 - Curves.MinGap, 0), c.Points[1]);
        Curves.Move(c, 1, -3, 0.5);
        Assert.Equal(Curves.MinGap, c.Points[1].X);
        Assert.Equal(1, Curves.Hit(c, 0.01, 0.5, 0.05));
        Assert.Null(Curves.Hit(c, 0.5, 0.5, 0.05));
        Assert.True(Curves.Remove(c, 1));
        Assert.False(Curves.Remove(c, 0), "two points are kept");
        for (int k = 0; k < 70; k++) Curves.Insert(c, k / 70.0, 0.5);
        Assert.Equal(Curves.EditMaxPoints, c.Points.Count);
    }

    [Fact]
    public void TheTabsFollowTheRunsChannels()
    {
        Assert.Equal(["All", "Red", "Green", "Blue"], Curves.Tabs([]));
        Assert.Equal(["All"], Curves.Tabs(["value"]));
        Assert.Equal(["All", "L", "A", "B"], Curves.Tabs(["l", "a", "b", "alpha"]));
        Assert.Equal([2.0, 3.0], Curves.TabHistogram([[1, 2], [3, 4]], 0));
        Assert.Empty(Curves.TabHistogram([[1, 2]], 2));
        Assert.False(Curves.CanEqualize([0, double.NaN]));
    }
}

/// <summary>The curves editor's model on a real core and the array engine: Apply Curve's curves read, a drag one
/// `curves.edit` (one undo step), a run's histogram and picture arriving, Equalize and Reset the core's.</summary>
public class CurvesModelTests
{
    [Fact]
    public Task TheModelEditsThroughTheCoreAndReadsTheRun() => OnContext(async () =>
    {
        using var core = OpenCore("curves-model", ("engine", S("array")));
        var model = await Started(core);
        var m = await Add(model, "array.mandelbrot", 0, 0);
        var c = await Add(model, "array.apply_curve", 500, 0);
        await model.RunAsync("node.set", O(("node", S(m)), ("port", S("width")), ("value", Jsonv.Of(64L))));
        await model.RunAsync("node.set", O(("node", S(m)), ("port", S("height")), ("value", Jsonv.Of(48L))));
        await model.RunAsync("wire.connect", O(("from", PortRef(m, "escape")), ("to", PortRef(c, "array"))));
        var curves = new PlumCraft.Kit.CurvesModel(new PlumCraft.Kit.ReportModel(model, "editor:" + c));
        await curves.ReloadAsync();
        Assert.True(curves.Loaded, curves.Error);
        Assert.Equal(["All", "Red", "Green", "Blue"], curves.Tabs);
        Assert.False(curves.CanEqualize, "no histogram before a run");

        // a gesture: press on empty space, drag up, lift: one curves.edit, one undo step
        Assert.Equal(1, curves.Press(0.5, 0.5, 0.03));
        curves.Drag(0.5, 0.8, outside: false);
        curves.Lift();
        await curves.Settled();
        Assert.Equal([new CurvePoint(0, 0), new CurvePoint(0.5, 0.8), new CurvePoint(1, 1)], curves.Curve.Points);
        Assert.Equal(1, curves.Sent);
        await model.RunAsync("edit.undo");
        await curves.ReloadAsync();
        Assert.True(curves.Curve.IsIdentity, "the whole gesture undone in one step");

        // a run sends the editor its data: one channel, its histogram and picture
        await model.RunAsync("run.start");
        Assert.True(await model.WaitAsync(() => { _ = curves.ReloadAsync(); return curves.Picture is not null && curves.CanEqualize; }, TimeSpan.FromSeconds(120)),
            $"the run's data never came: {curves.Describe().ToJsonString()}");
        Assert.Equal(["All"], curves.Tabs);
        curves.Equalize();
        await curves.Settled();
        Assert.False(curves.Curve.IsIdentity, $"equalized: {curves.Describe().ToJsonString()}");
        curves.Reset();
        await curves.Settled();
        Assert.True(curves.Curve.IsIdentity);
    });
}
