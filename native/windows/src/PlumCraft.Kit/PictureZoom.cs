// B159: a pop-out picture's zoom and view, kept by the shell in the picture's own terms so that stepping
// through a list's items keeps them. The core keeps Fit and 1:1 (`viewer.zoom`) and sends every zoom asked of
// the pop-out (`popout.get`'s `zoomAsk`); a pinch, a scroll and a pan are the shell's
// (docs/shell-interface.md 13.2.1, "where the line falls"). The Windows counterpart of the Swift kit's
// PictureZoom (PlumCraftShell/PictureZoom.swift).
//
// The rule: within one pop-out, a zoom and view, once made, stay through every item: the same scale (view
// units per pixel of the value: DIPs here, points on the Mac) and the same centre as a fraction of the
// picture, so items of one size show the same region at the same zoom, and an item of another size the same
// zoom about the same relative point. With nothing kept the picture fits (or shows 1:1 when the core says
// so). Fit or 1:1 asked again forgets what was kept.

using System.Text.Json;
using System.Text.Json.Nodes;
using PlumCraft.Models;

namespace PlumCraft.Kit;

/// <summary>A picture's zoom and view, in its own terms: `Scale` view units per pixel of the value, `Cx`, `Cy`
/// the point at the middle of the view as a fraction of the picture's width and height.</summary>
public readonly record struct PictureZoom(double Scale, double Cx, double Cy)
{
    /// <summary>The smallest and largest scales a viewer takes.</summary>
    public const double MinScale = 0.01, MaxScale = 64;

    /// <summary>The scale that fits a `pw` × `ph` picture (value pixels) in a `vw` × `vh` view, at most 8: null
    /// while the view isn't laid out yet (a zero size), which is when a fit can't be known.</summary>
    public static double? Fit(double vw, double vh, double pw, double ph) =>
        vw > 0 && vh > 0 && pw > 0 && ph > 0 ? Math.Min(Math.Min(vw / pw, vh / ph), 8) : null;

    /// <summary>What a zoom ask (`zoomAsk {seq, to, at}`) makes of the view: a kept zoom, or null to forget it
    /// (fit and 1:1 are then the core's `fit`). `current` is the view shown now, `raster` the screen's pixels
    /// per view unit (a number `to` is screen pixels per value pixel), `pw` × `ph` the value's size.</summary>
    public static PictureZoom? Asked(JsonElement ask, PictureZoom current, double raster, double pw, double ph)
    {
        var z = current;
        var to = ask.Get("to");
        switch (to)
        {
            case { ValueKind: JsonValueKind.String } s when s.GetString() is "fit" or "1:1": return null;
            case { ValueKind: JsonValueKind.String } s when s.GetString() == "in": z = z with { Scale = current.Scale * 2 }; break;
            case { ValueKind: JsonValueKind.String } s when s.GetString() == "out": z = z with { Scale = current.Scale / 2 }; break;
            case { ValueKind: JsonValueKind.Number } n: z = z with { Scale = n.GetDouble() / Math.Max(raster, 1) }; break;
        }
        if (ask.Get("at") is { ValueKind: JsonValueKind.Array } at && at.GetArrayLength() == 2
            && at[0].ValueKind == JsonValueKind.Number && at[1].ValueKind == JsonValueKind.Number && pw > 0 && ph > 0)
        {
            double r = at[0].GetDouble(), c = at[1].GetDouble();
            z = z with { Cx = Math.Clamp((c + 0.5) / pw, 0, 1), Cy = Math.Clamp((r + 0.5) / ph, 0, 1) };
        }
        return z with { Scale = Math.Clamp(z.Scale, MinScale, MaxScale) };
    }

    /// <summary>The view's offset (view units, in the picture laid out at `Scale`) that puts the centre in the
    /// middle of a `vw` × `vh` view, held inside the picture where it is larger than the view; 0 where the view
    /// is the larger (the picture is then centred by its layout).</summary>
    public (double x, double y) Offset(double vw, double vh, double pw, double ph)
    {
        static double One(double c, double d, double v) => d <= v ? 0 : Math.Clamp(c * d - v / 2, 0, d - v);
        return (One(Cx, pw * Scale, vw), One(Cy, ph * Scale, vh));
    }

    /// <summary>The view shown: a `vw` × `vh` view at offset (`ox`, `oy`) of the picture laid out at `scale`.</summary>
    public static PictureZoom Shown(double scale, double ox, double oy, double vw, double vh, double pw, double ph)
    {
        static double One(double o, double d, double v) => d <= v ? 0.5 : Math.Clamp((o + v / 2) / d, 0, 1);
        return new PictureZoom(scale, One(ox, Math.Max(pw * scale, 1), vw), One(oy, Math.Max(ph * scale, 1), vh));
    }

    /// <summary>For a status file: the scale (also as a percentage), the centre, whether it was kept, the fit.</summary>
    public JsonObject Facts(bool kept, double? fit)
    {
        var o = new JsonObject
        {
            ["scale"] = Math.Round(Scale, 4), ["percent"] = Math.Round(Scale * 100, 1),
            ["centre"] = new JsonArray(Math.Round(Cx, 4), Math.Round(Cy, 4)), ["kept"] = kept,
        };
        if (fit is { } f) o["fit"] = Math.Round(f, 4);
        return o;
    }
}
