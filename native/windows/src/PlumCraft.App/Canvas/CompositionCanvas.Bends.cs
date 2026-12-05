// A wire's bend points, and a wire bent by a drag (B155, B158; note 24 section 27, gap G11), the Apple
// LayerCanvas's BendRings: the dots at a wire's bend points show only while they are wanted (the wire or
// one of its bend points under the pointer, a wire with an end on a selected face, the wire a drag is
// bending), drawn smaller than the core's hit radius (5 graph units, plus the slop), so a hidden bend
// point is taken as easily as a shown one. A drag on a bend point, or on a right-angled route's corner or
// leg, draws the wire as the core says it would be (plum_drag_wire) in place of its own until the drag
// ends; a drag whose end routed the wire keeps that path until the scene brings it (no jump back).

using System.Numerics;
using Microsoft.UI.Composition;
using PlumCraft.Core;
using PlumCraft.Kit;
using PlumCraft.Models;

namespace PlumCraft.App.Canvas;

public sealed partial class CompositionCanvas
{
    /// <summary>A bend point's drawn radius (graph units). The core's hit radius stays 5.</summary>
    public const float BendDot = 3;

    BentWire? bent;
    /// <summary>A routed wire kept at its bent path until the scene brings it: its nid and since when.</summary>
    (ulong nid, double since)? bentKept;
    /// <summary>The wire under the pointer, or whose bend point is (the hit test's wire or bend).</summary>
    ulong? ringHover;
    ContainerVisual? bendDots;

    /// <summary>The dots shown now, by wire (for the status file and tests).</summary>
    public IReadOnlyDictionary<ulong, List<Point>> BendDotsShown => dotsShown;
    readonly Dictionary<ulong, List<Point>> dotsShown = [];

    /// <summary>The wire a drag is bending, as drawn now (for the status file and tests).</summary>
    public BentWire? BentShown => bent;

    /// <summary>Show the wire a drag is bending, as the core says it would be, in place of its own; null puts
    /// the wire's own back. `kept`: the drag's end routed the wire, so it keeps the bent path until the scene
    /// brings the new one (at most a second and a half).</summary>
    public void ShowBentWire(BentWire? b, bool kept = false)
    {
        var was = bent?.Nid;
        bent = b;
        if (b is { } w && w.Path.Count >= 2)
        {
            if (bentKept is { } k && k.nid != w.Nid) RestoreBent(k.nid);
            bentKept = null;
            ShowPath(w.Nid, w.Path);
        }
        else if (was is { } nid && b is null)
        {
            if (kept)
            {
                bentKept = (nid, Now);
                var q = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
                _ = Task.Delay(1600).ContinueWith(_ => q?.TryEnqueue(() =>
                {
                    if (bentKept is { } k2 && k2.nid == nid) { bentKept = null; RestoreBent(nid); }
                }));
            }
            else RestoreBent(nid);
        }
        ShowBendDots();
    }

    /// <summary>The scene changed: a routed wire kept at its bent path takes the scene's path once it has it.</summary>
    void NoteBentArrived(SceneChange c)
    {
        if (bentKept is not { } k) return;
        if (c.Changed.Contains(k.nid) || c.Removed.Contains(k.nid) || Now - k.since > 1500)
        {
            bentKept = null;
            RestoreBent(k.nid);
        }
    }

    /// <summary>The wire's own path back: its scene path, drawn as the other wires are.</summary>
    void RestoreBent(ulong nid)
    {
        movedWires.Remove(nid);
        if (Model.Wires[nid]?.Item is { } w) PathWire(w);
        PumpTiles();
    }

    /// <summary>The hit test under a hovering pointer, for the dots: a wire or one of its bend points.</summary>
    void NoteRingHover(PlumHit? h)
    {
        ulong? want = h is { Kind: 3 or 4 } hw ? hw.Wire : null;
        if (want == ringHover) return;
        ringHover = want;
        ShowBendDots();
    }

    /// <summary>The wires whose bend points show now: being bent, hovered, an end on a selected face.</summary>
    List<ulong> RingWires()
    {
        var outp = new List<ulong>();
        if (bent is { } b) outp.Add(b.Nid);
        if (ringHover is { } h && !outp.Contains(h)) outp.Add(h);
        var sel = Model.Selection;
        if (sel.Nodes.Count > 0 || sel.Groups.Count > 0)
        {
            var nodes = new HashSet<string>(sel.Nodes, StringComparer.Ordinal);
            var groups = new HashSet<string>(sel.Groups, StringComparer.Ordinal);
            bool On(string face) =>
                nodes.Contains(face) || (faceById.TryGetValue(face, out var n) && faces.TryGetValue(n, out var e) && e.Face.Proxy is { } p && groups.Contains(p.Group));
            foreach (var w in Model.Wires.Items)
            {
                if (w.Via.Count == 0 || outp.Contains(w.Nid)) continue;
                if (On(w.FromFace) || On(w.ToFace)) outp.Add(w.Nid);
            }
        }
        return outp;
    }

    /// <summary>Draw the dots RingWires names: one in each wire's colour at each of its bend points, ringed in
    /// the canvas's colour.</summary>
    void ShowBendDots()
    {
        bendDots ??= NewDotsLayer();
        bendDots.Children.RemoveAll();
        dotsShown.Clear();
        foreach (var nid in RingWires())
        {
            List<Point> via;
            if (bent is { } b && b.Nid == nid) via = b.Via;
            else if (Model.Wires[nid]?.Item is { } w && w.KindWord != WireWord.Net) via = w.Via;
            else continue;
            if (via.Count == 0 || Model.Wires[nid]?.Item is not { } wire) continue;
            var fill = Brush(Colors.Of(wire.Paint));
            var ring = Brush(Colors.Canvas);
            // one visual per dot, placed at it: a shape visual draws only inside its own box, so one box from
            // the graph's origin would clip every dot left of or above it (negative coordinates)
            const float pad = BendDot + 1;
            foreach (var p in via)
            {
                var g = compositor.CreateEllipseGeometry();
                g.Radius = new Vector2(BendDot, BendDot);
                g.Center = new Vector2(pad, pad);
                var s = compositor.CreateSpriteShape(g);
                s.FillBrush = fill;
                s.StrokeBrush = ring;
                s.StrokeThickness = 1;
                var v = compositor.CreateShapeVisual();
                v.Shapes.Add(s);
                v.Size = new Vector2(2 * pad, 2 * pad);
                v.Offset = new Vector3((float)p.X - pad, (float)p.Y - pad, 0);
                bendDots.Children.InsertAtTop(v);
            }
            dotsShown[nid] = [.. via];
        }
    }

    ContainerVisual NewDotsLayer()
    {
        var c = compositor.CreateContainerVisual();
        overlayLayer.Children.InsertAtBottom(c);
        return c;
    }
}
