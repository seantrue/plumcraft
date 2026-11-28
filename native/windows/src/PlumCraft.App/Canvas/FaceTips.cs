// What a pointer resting on a face shows (B189), the Apple shells' rule (PlumCraftCanvas's FaceTips): the
// core's words for the part under it, found from this shell's own layout of the face, so the core's hit
// test (and with it what a click or drag does) is untouched. A row's caption is a face's body to the core
// (a drag there moves the node); its tooltip is the row's.
//
// The rule (docs/shell-interface.md 8.4): an input row's `hover` covers the whole row, its pin, its caption
// and its value; an output row's its pin and label; the title and icon say what the node is
// (`header.about`); the header's state spot and badges their own `hover`; a footer line its own.
// `Widget.hover` is the port's words alone and no shell reads it. Empty words are no tooltip.

using PlumCraft.Core;
using PlumCraft.Models;
using WPoint = Windows.Foundation.Point;
using WRect = Windows.Foundation.Rect;

namespace PlumCraft.App.Canvas;

public static class FaceTips
{
    /// <summary>What the pointer at (x, y) (face coordinates, graph units) shows over `face` laid out as `L`;
    /// `hit` is the core's hit there, for a pin (drawn half outside the face).</summary>
    public static string? Tip(Face face, FaceLayout L, double x, double y, PlumHit? hit = null)
    {
        if (hit is { Kind: 2 } h)
        {
            var k = (int)h.Pin;
            return Words(h.IsOutput ? face.Outputs.ElementAtOrDefault(k)?.Hover : face.Inputs.ElementAtOrDefault(k)?.Hover);
        }
        var p = new WPoint(x, y);
        var head = face.Header;
        if (y < L.Header)
        {
            if (L.Icon is { } i && Inflate(i, 2).Contains(p)) return AboutText(head.About);
            if (Inflate(L.Spot, 3).Contains(p)) return Words(head.State.Hover);
            var tw = Math.Min(L.TitleWidth, L.Title.Max > 0 ? L.Title.Max : FaceMetrics.TitleMax);
            if (new WRect(L.Title.X - 2, 4, tw + 4, Math.Max(L.Header - 8, 1)).Contains(p)) return AboutText(head.About);
            for (int b = 0; b < L.Badges.Count && b < head.Badges.Count; b++)
                if (L.Badges[b].Rect.Contains(p)) return Words(head.Badges[b].Hover);
            return null;
        }
        if (L.Collapsed) return null;
        for (int k = 0; k < L.InputRows.Length && k < face.Inputs.Count; k++)
            if (L.InputRows[k].Contains(p)) return Words(face.Inputs[k].Hover);
        for (int k = 0; k < L.OutputRows.Length && k < face.Outputs.Count; k++)
            if (L.OutputRows[k].Contains(p)) return Words(face.Outputs[k].Hover);
        foreach (var f in L.Footer)
        {
            if (f.Index < 0 || f.Index >= face.Footer.Count || !f.Rect.Contains(p)) continue;
            var item = face.Footer[f.Index];
            if (item.Lines is { Count: > 0 } lines)
            {
                var line = (int)(Math.Max(0, y - f.Rect.Y - 2) / FaceMetrics.FooterLine);
                return line < lines.Count ? Words(lines[line].Hover) : null;
            }
            return Words(item.Hover ?? item.Full ?? item.Text);
        }
        return null;
    }

    /// <summary>The node's name, description and family: the title's and icon's tooltip.</summary>
    public static string? AboutText(About a)
    {
        var parts = new[] { a.Name, a.Description, a.Family ?? "" }.Select(s => s.Trim()).Where(s => s.Length > 0).ToList();
        return parts.Count == 0 ? null : string.Join("\n\n", parts);
    }

    static string? Words(string? s) => string.IsNullOrWhiteSpace(s) ? null : s;

    static WRect Inflate(WRect r, double d) => new(r.X - d, r.Y - d, r.Width + 2 * d, r.Height + 2 * d);
}
