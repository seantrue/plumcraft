// The mask brush's C# port against the shared vectors (crates/proto/fixtures/masks.json): the file's bytes,
// the pixel hash and the unrounded mask's bits, exactly (decision 2A), as the Swift port's tests
// (PlumCraftModelsTests/MasksTests.swift).

using System.Text.Json;
using PlumCraft.Models;
using Xunit;
using static PlumCraft.Kit.Tests.Support;

namespace PlumCraft.Kit.Tests;

public class MasksTests
{
    /// <summary>The vectors' picture: pixel i is [(i % w) * 5 % 256, (i / w) * 7 % 256, i * 3 % 256, 255].</summary>
    static byte[] Picture(int w, int h) =>
        [.. Enumerable.Range(0, w * h).SelectMany(i => new[] { (byte)(i % w * 5 % 256), (byte)(i / w * 7 % 256), (byte)(i * 3 % 256), (byte)255 })];

    static MaskBrush Brush(JsonElement s)
    {
        var d = new MaskBrush();
        double Num(string k, double def, double lo, double hi) => s.Get(k).Double() is { } v ? Math.Clamp(v, lo, hi) : def;
        return new MaskBrush(MaskTools.Named(s.Get("tool").Str()) ?? d.Tool, Num("radius", d.Radius, 0.5, 400), Num("hardness", d.Hardness, 0, 1),
            (float)Num("flow", d.Flow, 0, 1), (float)Num("density", d.Density, 0, 1), (byte)Math.Round(Num("value", d.Value, 0, 255)),
            (float)Num("level", d.Level, 0, 1));
    }

    [Fact]
    public void TheSharedVectorsHoldBitForBit()
    {
        var v = ReadFixture("crates/proto/fixtures/masks.json");
        int w = (int)v.Get("w").Double()!.Value, h = (int)v.Get("h").Double()!.Value;
        var cases = v.Get("cases").Items().ToList();
        Assert.Equal(12, cases.Count);
        foreach (var c in cases)
        {
            var canvas = MaskCanvas.On(w, h, Picture(w, h));
            foreach (var s in c.Get("strokes").Items())
            {
                var st = Masks.Begin(canvas, Brush(s));
                foreach (var q in s.Get("points").Items()) Masks.StrokeTo(canvas, st, q[0].GetDouble(), q[1].GetDouble());
            }
            var name = c.Get("name").Str();
            Assert.True(Convert.ToHexStringLower(canvas.Rgba()) == c.Get("rgba").Str(), $"{name}: rgba");
            Assert.Equal(c.Get("pixel_hash").Str(), canvas.PixelHash().ToString("x16"));
            ulong bits = 0xcbf2_9ce4_8422_2325;
            foreach (var m in canvas.Mask) bits = unchecked((bits ^ BitConverter.SingleToUInt32Bits(m)) * 0x0100_0000_01b3);
            Assert.True(bits.ToString("x16") == c.Get("mask_bits").Str(), $"{name}: mask bits");
        }
    }

    [Fact]
    public void AStrokeSaysWhatItTouchedAndTheSizeRuleMatchesTheCores()
    {
        var c = MaskCanvas.On(48, 32, Picture(48, 32));
        var s = Masks.Begin(c, new MaskBrush(Radius: 4));
        Masks.StrokeTo(c, s, 24, 16);
        var d = s.TakeDirty();
        Assert.True(d is { } r && r.x0 <= 20 && r.x1 >= 28, $"{d}");
        Assert.Null(s.TakeDirty());
        Assert.Equal([24.0, 16.0], s.Points.Single());
        Assert.Equal((1365, 2048), Masks.CanvasSize(4000, 6000));
        Assert.Equal((1280, 960), Masks.CanvasSize(1280, 960));
        Assert.Equal(c.PixelHash(), MaskCanvas.FromRgba(48, 32, c.Rgba())!.PixelHash());
        Assert.Equal(0, Masks.Alpha(float.NaN));
        Assert.Equal(255, Masks.Alpha(2));
    }
}

/// <summary>The mask editor's model on a real core and the array engine: the run's picture read, a stroke painted
/// as the core paints it and sent as one `mask.stroke`, the core's file read back, undo and Clear the core's.</summary>
public class MaskModelTests
{
    [Fact]
    public Task TheModelStrokesThroughTheCoreAndReadsItsFileBack() => OnContext(async () =>
    {
        using var core = OpenCore("mask-model", ("engine", S("array")));
        var model = await Started(core);
        var m = await Add(model, "array.mandelbrot", 0, 0);
        var p = await Add(model, "array.paint_mask", 500, 0);
        await model.RunAsync("node.set", O(("node", S(m)), ("port", S("width")), ("value", Jsonv.Of(64L))));
        await model.RunAsync("node.set", O(("node", S(m)), ("port", S("height")), ("value", Jsonv.Of(48L))));
        await model.RunAsync("wire.connect", O(("from", PortRef(m, "escape")), ("to", PortRef(p, "picture"))));
        // an unsaved document's edits go where the person chose once (here, a scratch folder)
        await model.RunAsync("mask.folder", O(("folder", S(Scratch("mask-model-edits")))));
        var mask = new PlumCraft.Kit.MaskModel(new PlumCraft.Kit.ReportModel(model, "editor:" + p));
        await mask.ReloadAsync();
        Assert.True(mask.Loaded, mask.Error);
        Assert.False(mask.HasPicture, "nothing to paint on before a run");

        await model.RunAsync("run.start");
        Assert.True(await model.WaitAsync(() => { _ = mask.ReloadAsync(); return mask.HasPicture && mask.Canvas is not null; }, TimeSpan.FromSeconds(120)),
            $"the run's picture never came: {mask.Describe().ToJsonString()}");
        Assert.Equal((64, 48), (mask.W, mask.H));
        var before = mask.Describe()["mean"]!.GetValue<double>();

        // a stroke: painted as it goes (only what it touched), one mask.stroke on lift, the core's file read back
        mask.Radius = 6;
        mask.TakeDirty();
        mask.Begin(10, 20);
        mask.Extend(50, 24);
        var (whole, rect) = mask.TakeDirty();
        Assert.True(!whole && rect is { } r && r.x0 <= 4 && r.x1 >= 56 && r.y1 < 48, $"{whole} {rect}");
        mask.End();
        await mask.Settled();
        Assert.Equal(1, mask.Sent);
        Assert.EndsWith(".png", mask.Value);
        Assert.True(File.Exists(mask.File), mask.File);
        Assert.True(mask.Describe()["mean"]!.GetValue<double>() > before, mask.Describe().ToJsonString());
        Assert.Equal(mask.Canvas!.PixelHash(), PlumCraft.Kit.MaskModel.ReadEdit(mask.File!, 64, 48)!.PixelHash());

        // one undo step takes the stroke back; Clear is the core's
        mask.Undo();
        await mask.Settled();
        Assert.Equal("", mask.Value);
        Assert.Equal(before, mask.Describe()["mean"]!.GetValue<double>(), 6);
        mask.Redo();
        await mask.Settled();
        Assert.NotEqual("", mask.Value);
        mask.Clear();
        await mask.Settled();
        Assert.Equal("", mask.Value);
    });
}
