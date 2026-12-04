// The mask brush, for drawing a stroke as it is painted (docs/shell-interface.md 12.22): the Rust model's
// maths (plumcraft_proto::masks) ported to C#, the same arithmetic in the same order, as the Swift port
// (PlumCraftModels' Masks.swift) is for the Apple shells, so the stroke the pointer lays is the stroke the
// core keeps. Pinned by the shared vectors (crates/proto/fixtures/masks.json) in the kit tests: the file's
// bytes, the pixel hash and the unrounded mask's bits. The stroke itself still goes to the core as one
// `mask.stroke` when it lifts; the core's file is what the node reads.

namespace PlumCraft.Models;

public enum MaskTool { Mask, Erase, Paint }

public static class MaskTools
{
    public static string Name(this MaskTool t) => t switch { MaskTool.Erase => "erase", MaskTool.Paint => "paint", _ => "mask" };

    public static MaskTool? Named(string? s) => s switch { "mask" => MaskTool.Mask, "erase" => MaskTool.Erase, "paint" => MaskTool.Paint, _ => null };
}

public readonly record struct MaskBrush(MaskTool Tool = MaskTool.Mask, double Radius = 24, double Hardness = 0.5, float Flow = 0.6f,
    float Density = 1, byte Value = 0, float Level = 1)
{
    public const double MaxRadius = 400.0;
    public const double MinRadius = 0.5;

    public MaskBrush() : this(MaskTool.Mask) { }
}

/// <summary>An edit: the picture as painted and the mask, `w × h`, row by row.</summary>
public sealed class MaskCanvas
{
    public int W { get; }
    public int H { get; }
    public byte[] Rgb { get; }
    public float[] Mask { get; }

    MaskCanvas(int w, int h, byte[] rgb, float[] mask)
    {
        W = w;
        H = h;
        Rgb = rgb;
        Mask = mask;
    }

    /// <summary>A clean canvas on `picture` (RGBA bytes), starting from `base` (one value a pixel) if given.</summary>
    public static MaskCanvas On(int w, int h, byte[] picture, float[]? @base = null)
    {
        w = Math.Max(w, 0);
        h = Math.Max(h, 0);
        int n = w * h;
        var rgb = new byte[n * 3];
        for (int i = 0; i < n && i * 4 + 2 < picture.Length; i++)
        {
            rgb[i * 3] = picture[i * 4];
            rgb[i * 3 + 1] = picture[i * 4 + 1];
            rgb[i * 3 + 2] = picture[i * 4 + 2];
        }
        var mask = new float[n];
        if (@base is not null)
            for (int i = 0; i < Math.Min(n, @base.Length); i++) mask[i] = float.IsFinite(@base[i]) ? Math.Clamp(@base[i], 0f, 1f) : 0;
        return new(w, h, rgb, mask);
    }

    /// <summary>An edit read back from its file's RGBA bytes (alpha the mask).</summary>
    public static MaskCanvas? FromRgba(int w, int h, byte[] rgba)
    {
        if (w <= 0 || h <= 0 || rgba.Length != w * h * 4) return null;
        var rgb = new byte[w * h * 3];
        var mask = new float[w * h];
        for (int i = 0; i < w * h; i++)
        {
            rgb[i * 3] = rgba[i * 4];
            rgb[i * 3 + 1] = rgba[i * 4 + 1];
            rgb[i * 3 + 2] = rgba[i * 4 + 2];
            mask[i] = rgba[i * 4 + 3] / 255f;
        }
        return new(w, h, rgb, mask);
    }

    public MaskCanvas Copy() => new(W, H, (byte[])Rgb.Clone(), (float[])Mask.Clone());

    /// <summary>The file's bytes: RGBA, alpha the mask rounded to 8 bits.</summary>
    public byte[] Rgba()
    {
        var o = new byte[W * H * 4];
        for (int i = 0; i < W * H; i++)
        {
            o[i * 4] = Rgb[i * 3];
            o[i * 4 + 1] = Rgb[i * 3 + 1];
            o[i * 4 + 2] = Rgb[i * 3 + 2];
            o[i * 4 + 3] = Masks.Alpha(Mask[i]);
        }
        return o;
    }

    /// <summary>The hash an edit file's name carries.</summary>
    public ulong PixelHash()
    {
        const ulong prime = 0x0100_0000_01b3;
        ulong hv = unchecked(((0xcbf2_9ce4_8422_2325UL ^ (ulong)W) * prime) ^ (ulong)H);
        for (int i = 0; i < W * H; i++)
        {
            uint word = Rgb[i * 3] | (uint)Rgb[i * 3 + 1] << 8 | (uint)Rgb[i * 3 + 2] << 16 | (uint)Masks.Alpha(Mask[i]) << 24;
            hv = unchecked((hv ^ word) * prime);
        }
        return hv ^ (hv >> 32);
    }
}

/// <summary>A stroke in progress: its dabs so far, its coverage, the canvas as it began, and the area its dabs
/// have touched (for a redraw of only that).</summary>
public sealed class MaskStroke
{
    public MaskBrush Brush { get; }
    internal (double x, double y)? Prev;
    internal readonly List<(double x, double y)> Dabs = [];
    internal readonly List<float> Pressures = [];
    internal readonly float[] Coverage;
    internal readonly MaskCanvas Base;
    /// <summary>The pixels touched since `TakeDirty()` (x0, y0, x1, y1), inclusive.</summary>
    public (int x0, int y0, int x1, int y1)? Dirty { get; internal set; }
    /// <summary>The points given, for the command sent on lift.</summary>
    public List<double[]> Points { get; } = [];

    internal MaskStroke(MaskBrush brush, MaskCanvas canvas)
    {
        Brush = brush;
        Coverage = new float[canvas.Mask.Length];
        Base = canvas.Copy();
    }

    public (int x0, int y0, int x1, int y1)? TakeDirty()
    {
        var d = Dirty;
        Dirty = null;
        return d;
    }
}

public static class Masks
{
    const double StationaryPx = 1e-6;

    /// <summary>Rust's `f32::clamp(0, 1)`.</summary>
    static float Unit(float v) => v < 0 ? 0 : v > 1 ? 1 : v;

    /// <summary>Rust's `(m.clamp(0, 1) * 255 + 0.5) as u8`: saturating, NaN to 0.</summary>
    public static byte Alpha(float m)
    {
        float v = Unit(m) * 255f + 0.5f;
        return float.IsNaN(v) ? (byte)0 : (byte)MathF.Truncate(Math.Clamp(v, 0f, 255f));
    }

    static double Dist((double x, double y) a, (double x, double y) b)
    {
        double dx = a.x - b.x, dy = a.y - b.y;
        return Math.Sqrt(dx * dx + dy * dy);
    }

    static float Smooth(float e0, float e1, float x)
    {
        float t = Unit((x - e0) / (e1 - e0));
        return t * t * (3.0f - 2.0f * t);
    }

    public static double DabSpacing(double r) => Math.Max(r / 4.0, 0.5);

    static bool PushDabs(List<(double x, double y)> dabs, (double x, double y)? prev, (double x, double y) q, double r)
    {
        if (!double.IsFinite(q.x) || !double.IsFinite(q.y)) return false;
        if (prev is { } p)
        {
            double d = Dist(p, q);
            if (double.IsNaN(d) || d <= StationaryPx) return false;
            double nf = Math.Ceiling(d / DabSpacing(r));
            int n = double.IsFinite(nf) ? (int)Math.Min(Math.Max(nf, 0), 1_000_000) : 0;
            for (int k = 1; k < n; k++)
            {
                double t = (double)k / n;
                dabs.Add((p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t));
            }
        }
        dabs.Add(q);
        return true;
    }

    static float DabAlpha(double dd, double r, double hard)
    {
        if (dd > r) return 0;
        if (dd <= hard) return 1;
        return 1.0f - Smooth((float)hard, (float)r, (float)dd);
    }

    static float Accumulate(float v, float a, float flow, float density) => Math.Min(v + a * flow * (1.0f - v), density);

    static double PressureRadius(double r, float p)
    {
        double pp = float.IsNaN(p) ? 1.0 : Unit(p);
        return Math.Min(Math.Max(r * (0.1 + 0.9 * pp), 0.5), Math.Max(r, 0.5));
    }

    static float PressureFlow(float flow, float p) => flow * (float.IsNaN(p) ? 1 : Unit(p));

    static double Clamp(double v, double lo, double hi) => v < lo ? lo : v > hi ? hi : v;

    public static MaskStroke Begin(MaskCanvas canvas, MaskBrush brush) => new(brush, canvas);

    /// <summary>Stroke to `q` (canvas pixels) at full pressure; repaints what its new dabs touch.</summary>
    public static void StrokeTo(MaskCanvas c, MaskStroke s, double qx, double qy)
    {
        const float p = 1;
        s.Points.Add([qx, qy]);
        int before = s.Dabs.Count;
        double r = Math.Max(s.Brush.Radius, 0.5);
        if (!PushDabs(s.Dabs, s.Prev, (qx, qy), r)) return;
        float from = s.Pressures.Count > 0 ? s.Pressures[^1] : p;
        int added = s.Dabs.Count - before;
        for (int k = 1; k <= added; k++) s.Pressures.Add(from + (p - from) * k / added);
        s.Prev = (qx, qy);
        for (int i = before; i < s.Dabs.Count; i++)
        {
            double rr = PressureRadius(r, s.Pressures[i]);
            double hard = rr * Clamp(s.Brush.Hardness, 0, 1);
            float flow = PressureFlow(Unit(s.Brush.Flow), s.Pressures[i]);
            Dab(c, s, s.Dabs[i], rr, hard, flow);
        }
    }

    /// <summary>Rust's `as usize`: saturating, a negative or NaN bound is 0.</summary>
    static int Idx(double v) => double.IsNaN(v) || v <= 0 ? 0 : v >= int.MaxValue ? int.MaxValue : (int)v;

    static void Dab(MaskCanvas c, MaskStroke s, (double x, double y) ctr, double r, double hard, float flow)
    {
        double w = c.W, h = c.H;
        if (ctr.x + r < 0 || ctr.y + r < 0 || ctr.x - r > w || ctr.y - r > h) return;
        int x0 = Idx(Math.Max(Math.Floor(ctr.x - r), 0)), y0 = Idx(Math.Max(Math.Floor(ctr.y - r), 0));
        int x1 = Idx(Math.Max(Math.Min(Math.Ceiling(ctr.x + r), w - 1), 0)), y1 = Idx(Math.Max(Math.Min(Math.Ceiling(ctr.y + r), h - 1), 0));
        if (x0 > x1 || y0 > y1) return;
        float density = Unit(s.Brush.Density);
        for (int y = y0; y <= y1; y++)
        {
            for (int x = x0; x <= x1; x++)
            {
                int i = y * c.W + x;
                if (i >= s.Coverage.Length || i >= s.Base.Mask.Length) continue;
                float a = DabAlpha(Dist((x + 0.5, y + 0.5), ctr), r, hard);
                if (a <= 0) continue;
                float v = Accumulate(s.Coverage[i], a, flow, density);
                s.Coverage[i] = v;
                float bm = s.Base.Mask[i];
                switch (s.Brush.Tool)
                {
                    // at level 1 the same operations as before levels (the core's)
                    case MaskTool.Mask: c.Mask[i] = bm + v * (Unit(s.Brush.Level) - bm); break;
                    case MaskTool.Erase: c.Mask[i] = bm * (1.0f - v); break;
                    case MaskTool.Paint:
                        float g = s.Brush.Value;
                        for (int k = 0; k < 3; k++)
                        {
                            float o = s.Base.Rgb[i * 3 + k];
                            c.Rgb[i * 3 + k] = (byte)Math.Clamp(MathF.Round(o * (1.0f - v) + g * v, MidpointRounding.AwayFromZero), 0f, 255f);
                        }
                        c.Mask[i] = bm + v * (1.0f - bm);
                        break;
                }
            }
        }
        s.Dirty = s.Dirty is { } d ? (Math.Min(d.x0, x0), Math.Min(d.y0, y0), Math.Max(d.x1, x1), Math.Max(d.y1, y1)) : (x0, y0, x1, y1);
    }

    /// <summary>The mask's size for a picture of `h × w` (the core's `canvas_size`).</summary>
    public static (int h, int w) CanvasSize(int h, int w)
    {
        double scale = Math.Max(Math.Max(h, w) / 2048.0, 1.0);
        return (Math.Max((int)Math.Round(h / scale, MidpointRounding.AwayFromZero), 1), Math.Max((int)Math.Round(w / scale, MidpointRounding.AwayFromZero), 1));
    }
}
