// A curves value, for drawing (docs/shell-interface.md 12.21): the Rust model's maths
// (plumcraft_proto::curves) ported to C#, so the curve drawn is the curve applied, as the Swift port
// (PlumCraftModels' Curves.swift) is for the Apple shells. Pinned to the Rust by the shared vectors
// (crates/proto/fixtures/curves.json), compared by bit pattern in the kit tests. Every edit still goes
// to the core as a command (`curves.edit`, …): this only draws, hit-tests and shapes a gesture's points
// before they are sent.

using System.Text.Json;

namespace PlumCraft.Models;

/// <summary>One point of a curve, each coordinate in 0..1.</summary>
public readonly record struct CurvePoint(double X, double Y);

/// <summary>One curve: its points sorted by x, and whether it is on.</summary>
public sealed record CurvesCurve
{
    public List<CurvePoint> Points { get; init; } = [new(0, 0), new(1, 1)];
    public bool Enabled { get; set; } = true;

    public static CurvesCurve Identity() => new();

    public CurvesCurve Copy() => new() { Points = [.. Points], Enabled = Enabled };

    /// <summary>Two points, (0, 0) and (1, 1).</summary>
    public bool IsIdentity => Points.Count == 2 && Points[0] == new CurvePoint(0, 0) && Points[1] == new CurvePoint(1, 1);

    /// <summary>Does it change values?</summary>
    public bool Applies => Enabled && Points.Count > 0 && !IsIdentity;

    /// <summary>The curve at `x`, or `x` when it doesn't apply.</summary>
    public double At(double x) => Applies ? Curves.Evaluate(Points, x) : x;

    public bool Same(CurvesCurve? o) => o is not null && o.Enabled == Enabled && o.Points.SequenceEqual(Points);
}

public static class Curves
{
    /// <summary>The channels' keys, in the order channels take them.</summary>
    public static readonly string[] ChannelKeys = ["master", "red", "green", "blue"];
    /// <summary>The most points an edit leaves on a curve (the core refuses more).</summary>
    public const int EditMaxPoints = 64;
    /// <summary>The least x between neighbouring points an edit leaves.</summary>
    public const double MinGap = 1e-3;
    /// <summary>The presets the core's `curves.preset` takes, with what each does.</summary>
    public static readonly (string Name, string Help)[] Presets =
        [("Light S", "A little more contrast"), ("Medium S", "More contrast"), ("Strong S", "Much more contrast"), ("Inverse S", "Less contrast")];

    /// <summary>Rust's `f64::clamp(0, 1)`: NaN stays NaN.</summary>
    static double Unit(double v) => v < 0 ? 0 : v > 1 ? 1 : v;

    /// <summary>Each point's slope: the secant through its neighbours (the end segments' own at the ends; 0
    /// where they share an x).</summary>
    static double[] Slopes(double[] xs, double[] ys)
    {
        int n = xs.Length;
        var m = new double[n];
        for (int i = 0; i < n; i++)
        {
            int lo = Math.Max(i - 1, 0), hi = Math.Min(i + 1, n - 1);
            double dx = xs[hi] - xs[lo];
            m[i] = dx != 0 ? (ys[hi] - ys[lo]) / dx : 0;
        }
        return m;
    }

    /// <summary>The curve through `points` (sorted by x) at `x`: cubic Hermite segments with secant slopes,
    /// clamped to 0..1, flat beyond the end points; one point is its y everywhere, none leaves `x`. The same
    /// arithmetic in the same order as the Rust, so the two agree bit for bit.</summary>
    public static double Evaluate(IReadOnlyList<CurvePoint> points, double x)
    {
        if (points.Count == 0) return x;
        if (points.Count == 1) return points[0].Y;
        int n = points.Count;
        var xs = new double[n];
        var ys = new double[n];
        for (int k = 0; k < n; k++) { xs[k] = points[k].X; ys[k] = points[k].Y; }
        var m = Slopes(xs, ys);
        // the first index whose x isn't below `x` (Rust's partition_point)
        int found = n;
        if (!double.IsNaN(x))
        {
            int lo = 0, hi = n;
            while (lo < hi)
            {
                int mid = (lo + hi) / 2;
                if (xs[mid] < x) lo = mid + 1; else hi = mid;
            }
            found = lo;
        }
        int i = Math.Min(Math.Max(found - 1, 0), n - 2);
        double x1 = xs[i], x2 = xs[i + 1], y1 = ys[i], y2 = ys[i + 1], m1 = m[i], m2 = m[i + 1];
        double h = x2 - x1;
        double safe = h == 0 ? 1.0 : h;
        double t = (x - x1) / safe;
        double t2 = t * t;
        double t3 = t2 * t;
        double a = (2.0 * t3 - 3.0 * t2 + 1.0) * y1;
        double b = (t3 - 2.0 * t2 + t) * h * m1;
        double c = (-2.0 * t3 + 3.0 * t2) * y2;
        double d = (t3 - t2) * h * m2;
        double y = a + b + c + d;
        if (h == 0) y = y2;
        y = Unit(y);
        if (x <= xs[0]) y = ys[0];
        if (x >= xs[n - 1]) y = ys[n - 1];
        return y;
    }

    /// <summary>Channel `k` (0, 1, 2; a fourth and beyond take the master only) at `x`.</summary>
    public static double Apply(IReadOnlyList<CurvesCurve> set, int k, double x)
    {
        double y = set.Count > 0 ? set[0].At(x) : x;
        return k < 3 && k + 1 < set.Count ? set[k + 1].At(y) : y;
    }

    /// <summary>An 8-bit lookup table for channel `k`: entry i is the curve at i/255, rounded to 8 bits.</summary>
    public static byte[] Lut8(IReadOnlyList<CurvesCurve> set, int k)
    {
        var lut = new byte[256];
        for (int i = 0; i < 256; i++)
        {
            float y = (float)Apply(set, k, i / 255.0);
            lut[i] = (byte)(Math.Clamp(y, 0f, 1f) * 255f + 0.5f);
        }
        return lut;
    }

    /// <summary>The four curves, all the identity.</summary>
    public static CurvesCurve[] IdentitySet() => [new(), new(), new(), new()];

    /// <summary>The four curves of a value: the JSON object or that object as a string; a missing curve is the
    /// identity; ComfyUI's `{"points": …}` is the master curve. Unreadable: all identity.</summary>
    public static CurvesCurve[] Parse(JsonElement? value)
    {
        var set = IdentitySet();
        var v = value;
        if (v is { ValueKind: JsonValueKind.String } s)
        {
            v = null;
            if (s.GetString() is { } text && !string.IsNullOrWhiteSpace(text))
                try { v = Jsonv.Parse(System.Text.Encoding.UTF8.GetBytes(text)); } catch (JsonException) { }
        }
        if (v is not { ValueKind: JsonValueKind.Object } o) return set;
        if (o.Get("points") is not null && o.Get("master") is null)
        {
            set[0] = Curve(o, forceOn: true);
            return set;
        }
        for (int k = 0; k < 4; k++)
            if (o.Get(ChannelKeys[k]) is { ValueKind: JsonValueKind.Object } c) set[k] = Curve(c, forceOn: false);
        return set;
    }

    static CurvesCurve Curve(JsonElement c, bool forceOn)
    {
        var pts = new List<CurvePoint>();
        foreach (var p in c.Get("points").Items().Take(4096))
        {
            if (p.ValueKind == JsonValueKind.Array && p.GetArrayLength() >= 2 && p[0].ValueKind == JsonValueKind.Number && p[1].ValueKind == JsonValueKind.Number)
                pts.Add(new(p[0].GetDouble(), p[1].GetDouble()));
            else if (p.ValueKind == JsonValueKind.Object)
                pts.Add(new(p.Get("x").Double() ?? 0, p.Get("y").Double() ?? 0));
        }
        // a stable sort by x, as the Rust's (List.Sort isn't stable; OrderBy is)
        return new CurvesCurve { Points = [.. pts.OrderBy(q => q.X)], Enabled = forceOn || (c.Get("enabled").Bool() ?? true) };
    }

    /// <summary>A curve's points as the core's commands take them: `[[x, y], …]`.</summary>
    public static JsonElement PointsJson(CurvesCurve c) =>
        Jsonv.Array(c.Points.Select(p => Jsonv.Array([Jsonv.Of(p.X), Jsonv.Of(p.Y)])));

    // Gestures (the view's; the result goes to the core as one `curves.edit`)

    /// <summary>Add a point at (x, y) (each held to 0..1) after the points at or before its x: its index, or
    /// null when the curve has `EditMaxPoints`.</summary>
    public static int? Insert(CurvesCurve c, double x, double y)
    {
        if (c.Points.Count >= EditMaxPoints || !double.IsFinite(x) || !double.IsFinite(y)) return null;
        var p = new CurvePoint(Unit(x), Unit(y));
        int i = c.Points.FindIndex(q => q.X > p.X);
        if (i < 0) i = c.Points.Count;
        c.Points.Insert(i, p);
        return i;
    }

    /// <summary>Move point `i` to (x, y): x kept between its neighbours, `MinGap` apart.</summary>
    public static void Move(CurvesCurve c, int i, double x, double y)
    {
        int n = c.Points.Count;
        if (i < 0 || i >= n || !double.IsFinite(x) || !double.IsFinite(y)) return;
        double lo = i > 0 ? c.Points[i - 1].X + MinGap : 0;
        double hi = i + 1 < n ? c.Points[i + 1].X - MinGap : 1;
        double nx = lo <= hi ? Math.Min(Math.Max(x, lo), hi) : c.Points[i].X;
        c.Points[i] = new(Unit(nx), Unit(y));
    }

    /// <summary>Remove point `i`, unless only two are left.</summary>
    public static bool Remove(CurvesCurve c, int i)
    {
        if (c.Points.Count <= 2 || i < 0 || i >= c.Points.Count) return false;
        c.Points.RemoveAt(i);
        return true;
    }

    /// <summary>The nearest point to (x, y) within `reach` (the plot's 0..1 units).</summary>
    public static int? Hit(CurvesCurve c, double x, double y, double reach)
    {
        int? best = null;
        double bestD = double.MaxValue;
        for (int i = 0; i < c.Points.Count; i++)
        {
            var p = c.Points[i];
            double d = Math.Sqrt((p.X - x) * (p.X - x) + (p.Y - y) * (p.Y - y));
            if (d <= reach && d < bestD) { best = i; bestD = d; }
        }
        return best;
    }

    /// <summary>The histogram a tab shows: its channel's (1, 2, 3), or the channels' mean for All (0).</summary>
    public static double[] TabHistogram(IReadOnlyList<double[]> histograms, int tab)
    {
        if (tab == 0)
        {
            if (histograms.Count == 0) return [];
            int n = histograms.Max(h => h.Length);
            var mean = new double[n];
            for (int i = 0; i < n; i++)
            {
                double sum = 0;
                foreach (var h in histograms) sum += h.Length > i ? h[i] : 0;
                mean[i] = sum / histograms.Count;
            }
            return mean;
        }
        return tab - 1 < histograms.Count ? histograms[tab - 1] : [];
    }

    /// <summary>Can `curves.equalize` make a curve of this histogram (anything counted)?</summary>
    public static bool CanEqualize(double[] hist) => hist.Any(c => double.IsFinite(c) && c > 0);

    /// <summary>The tabs: All, then the channels the data names (Red, Green and Blue without data; none for one).</summary>
    public static List<string> Tabs(IReadOnlyList<string> names)
    {
        var tabs = new List<string> { "All" };
        if (names.Count == 0) tabs.AddRange(["Red", "Green", "Blue"]);
        else if (names.Count > 1) tabs.AddRange(names.Take(3).Select(n => n.Length == 0 ? n : char.ToUpperInvariant(n[0]) + n[1..]));
        return tabs;
    }
}
