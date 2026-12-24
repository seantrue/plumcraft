// A palette value, for drawing and editing (docs/research/31-palettes.md): the Rust reading
// (plumcraft_proto::palette) ported to C#, as PlumCraftModels' Palette.swift, so the swatches drawn are the
// colours the engine gets. Pinned to the Rust by the shared vectors (crates/proto/fixtures/palette.json) in
// the kit's tests. Every edit still goes to the core as a command (`palette.add`, `palette.set`, …).

using System.Globalization;
using System.Text;
using System.Text.Json;

namespace PlumCraft.Models;

/// <summary>One colour, 8 bits a channel, sRGB.</summary>
public readonly record struct PaletteColor(byte R, byte G, byte B)
{
    /// <summary>`#rrggbb` or `#rgb`, the `#` optional, any case, spaces around ignored; else null.</summary>
    public static PaletteColor? OfHex(string? text)
    {
        if (text is null) return null;
        var t = text.AsSpan().Trim();
        if (t.Length > 0 && t[0] == '#') t = t[1..];
        switch (t.Length)
        {
            case 6:
                return Byte(t[..2]) is { } r && Byte(t[2..4]) is { } g && Byte(t[4..]) is { } b ? new(r, g, b) : null;
            case 3:
                return Byte(t[..1]) is { } x && Byte(t[1..2]) is { } y && Byte(t[2..]) is { } z ? new((byte)(x * 17), (byte)(y * 17), (byte)(z * 17)) : null;
            default:
                return null;
        }
    }

    static byte? Byte(ReadOnlySpan<char> s)
    {
        // a sign before the digit is read, as Rust's from_str_radix reads it
        if (s.Length == 2 && s[0] == '+') s = s[1..];
        return byte.TryParse(s, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var v) ? v : null;
    }

    /// <summary>From channels in 0 to 1, each clamped and rounded to 8 bits (NaN is 0).</summary>
    public static PaletteColor OfUnit(double r, double g, double b) => new(Palettes.UnitByte(r), Palettes.UnitByte(g), Palettes.UnitByte(b));

    public string Hex => $"#{R:x2}{G:x2}{B:x2}";

    /// <summary>The text colour that reads on it: black on a light colour, white on a dark one.</summary>
    public PaletteColor Ink => 0.2126 * (R / 255.0) + 0.7152 * (G / 255.0) + 0.0722 * (B / 255.0) > 0.5 ? new(0, 0, 0) : new(255, 255, 255);

    public override string ToString() => Hex;
}

public static class Palettes
{
    /// <summary>The most colours a palette reads (the Rust's `MAX_COLORS`).</summary>
    public const int MaxColors = 4096;
    /// <summary>The most colours an edit leaves (the Rust's `EDIT_MAX_COLORS`).</summary>
    public const int EditMaxColors = 256;
    /// <summary>The longest text read as a palette, in bytes.</summary>
    public const int MaxText = 1 << 20;

    public static byte UnitByte(double x) => double.IsNaN(x) ? (byte)0 : (byte)Math.Round(Math.Clamp(x, 0, 1) * 255, MidpointRounding.AwayFromZero);

    static PaletteColor? Color(JsonElement v)
    {
        if (v.ValueKind == JsonValueKind.String) return PaletteColor.OfHex(v.GetString());
        if (v.ValueKind != JsonValueKind.Array || v.GetArrayLength() != 3) return null;
        return v[0].Double() is { } r && v[1].Double() is { } g && v[2].Double() is { } b && double.IsFinite(r) && double.IsFinite(g) && double.IsFinite(b)
            ? PaletteColor.OfUnit(r, g, b) : null;
    }

    /// <summary>A value read as a palette, leniently: a list of `#rrggbb` (or `[r, g, b]` in 0 to 1), or text. What
    /// isn't a colour is skipped; what holds no colours is an empty palette.</summary>
    public static List<PaletteColor> Parse(JsonElement? v) => v switch
    {
        { ValueKind: JsonValueKind.Array } a => [.. a.EnumerateArray().Select(Color).OfType<PaletteColor>().Take(MaxColors)],
        { ValueKind: JsonValueKind.String } s => ParseText(s.GetString() ?? ""),
        _ => [],
    };

    /// <summary>Text read as a palette: a JSON list, or colours separated by commas, semicolons or spaces.</summary>
    public static List<PaletteColor> ParseText(string text)
    {
        if (Encoding.UTF8.GetByteCount(text) > MaxText) return [];
        var t = text.Trim();
        if (t.StartsWith('['))
        {
            try { return Parse(Jsonv.Parse(t)); }
            catch (JsonException) { /* not JSON: read as a list of words */ }
        }
        var found = new List<PaletteColor>();
        var from = 0;
        for (int i = 0; i <= t.Length && found.Count < MaxColors; i++)
        {
            if (i < t.Length && t[i] is not (',' or ';') && !char.IsWhiteSpace(t[i])) continue;
            if (i > from && PaletteColor.OfHex(t[from..i]) is { } c) found.Add(c);
            from = i + 1;
        }
        return found;
    }

    /// <summary>The canonical value: a list of `#rrggbb`.</summary>
    public static JsonElement Value(IEnumerable<PaletteColor> p) => Jsonv.Array(p.Select(c => Jsonv.Of(c.Hex)));

    /// <summary>"palette, N colours", as every shell says it.</summary>
    public static string Summary(int count) => count == 1 ? "palette, 1 colour" : $"palette, {count} colours";

    /// <summary>The swatch of a strip a drag at (x, y) is over, from the first swatch's top left: `count` swatches
    /// `side` wide, `gap` apart; past either end it is the end's, and well above or below the strip none (letting
    /// go there moves nothing).</summary>
    public static int? SwatchAt(double x, double y, double side, double gap, int count)
    {
        if (count <= 0 || y < -side || y > 2 * side) return null;
        return (int)Math.Clamp(Math.Floor((x + gap / 2) / (side + gap)), 0, count - 1);
    }
}
