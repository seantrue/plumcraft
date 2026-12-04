// The mask editor's model (docs/shell-interface.md 12.22; note 24 section 27, the Windows editors in C# on the
// core's models): the Mac's MaskModel (PlumCraftShell/MaskEditor.swift) in C#. The picture the node's last run
// sent (and the mask it starts from), the edit as the core holds it (`mask.get`, its file read back), and a
// stroke in progress painted with the C# port of the brush (bit for bit the core's). When the pointer lifts,
// one `mask.stroke` goes to the core, invoked as the person's (a document with nowhere to write asks for a
// folder once), and the file the core wrote is read back in place of the view's own canvas.

using System.Text.Json;
using System.Text.Json.Nodes;
using PlumCraft.Models;

namespace PlumCraft.Kit;

/// <summary>What the mask editor's canvas shows.</summary>
public enum MaskViewMode { Alpha, Mask, Picture }

public sealed class MaskModel(ReportModel report)
{
    public ReportModel Report { get; } = report;
    public string Node => Report.Key["editor:".Length..];

    // the brush
    public MaskTool Tool { get; set; } = MaskTool.Mask;
    public double Radius { get; set; } = 24;
    public double Hardness { get; set; } = 0.5;
    public double Flow { get; set; } = 0.6;
    public double Density { get; set; } = 1;
    /// <summary>The grey Paint lays down, 0-255.</summary>
    public double Grey { get; set; }
    /// <summary>The mask value the Mask brush paints towards.</summary>
    public double Level { get; set; } = 1;

    MaskViewMode view = MaskViewMode.Alpha;
    double unmasked;
    /// <summary>What the canvas shows; a change composites it again.</summary>
    public MaskViewMode View { get => view; set { view = value; Recomposite(null); } }
    /// <summary>How much of the picture shows where nothing is masked (the Alpha view).</summary>
    public double Unmasked { get => unmasked; set { unmasked = value; Recomposite(null); } }

    public int W { get; private set; }
    public int H { get; private set; }
    /// <summary>The edit's value (its file's path as the node holds it; "" for nothing painted).</summary>
    public string Value { get; private set; } = "";
    public string? File { get; private set; }
    public bool Wired { get; private set; }
    public bool HasBase => baseMask is not null;
    public bool HasPicture => picture.Length > 0;
    public string? Error { get; private set; }
    public bool Loaded { get; private set; }
    public int Sent { get; private set; }
    public MaskCanvas? Canvas { get; private set; }
    public bool Stroking => stroke is not null;
    /// <summary>What is shown: BGRA (opaque), `W × H`, composited from the canvas and the view.</summary>
    public byte[] Shown { get; private set; } = [];
    /// <summary>The pixels composited since the last `TakeDirty` (x0, y0, x1, y1); null with `Whole` set: all of them.</summary>
    (int x0, int y0, int x1, int y1)? dirty;
    public bool Whole { get; private set; }
    public event Action? Changed;

    byte[] picture = [];
    float[]? baseMask;
    string? pictureHandle, baseHandle, loadedFile;
    MaskStroke? stroke;
    bool again;
    Task? loading;
    readonly List<Task> sending = [];

    public MaskBrush Brush => new(Tool, Math.Clamp(Radius, MaskBrush.MinRadius, MaskBrush.MaxRadius), Math.Clamp(Hardness, 0, 1), (float)Math.Clamp(Flow, 0, 1),
        (float)Math.Clamp(Density, 0, 1), (byte)Math.Clamp(Math.Round(Grey), 0, 255), (float)Math.Clamp(Level, 0, 1));

    MaskCanvas Start => MaskCanvas.On(W, H, picture, baseMask);

    /// <summary>What changed in `Shown` since last asked: all of it (`Whole`) or a rectangle.</summary>
    public (bool whole, (int x0, int y0, int x1, int y1)? rect) TakeDirty()
    {
        var r = (Whole, dirty);
        Whole = false;
        dirty = null;
        return r;
    }

    // ---------- loading ----------

    /// <summary>Read the run's picture and the edit again; one read at a time, the task the whole chain.</summary>
    public Task ReloadAsync()
    {
        if (loading is { IsCompleted: false })
        {
            again = true;
            return loading;
        }
        return loading = Chain();
    }

    async Task Chain()
    {
        do
        {
            again = false;
            await LoadOnce();
        } while (again);
        Changed?.Invoke();
    }

    /// <summary>The commands sent and their reloads, done (for tests and scripts).</summary>
    public Task Settled() => Task.WhenAll(sending.ToArray());

    async Task LoadOnce()
    {
        if (stroke is not null) return;
        try
        {
            var d = await Report.Model.RunAsync("node.editorData", Jsonv.Object(("node", Jsonv.Of(Node))));
            Wired = d.Get("wired").IsTrue();
            var data = d.Get("data");
            Error = data.Get("error").Str();
            var ph = Handle(data.Get("picture").Get("ref"));
            var bh = Handle(data.Get("base").Get("ref"));
            int nw = (int)(data.Get("w").Double() ?? 0), nh = (int)(data.Get("h").Double() ?? 0);
            bool fresh = false;
            if (ph is null)
            {
                picture = [];
                (W, H) = (0, 0);
                Canvas = null;
                Shown = [];
                pictureHandle = null;
                Loaded = true;
                return;
            }
            if (ph != pictureHandle || nw != W || nh != H)
            {
                if (await Rgba(ph, nw, nh) is not { } px) { Error = "the picture didn't load"; return; }
                picture = px;
                pictureHandle = ph;
                (W, H) = (nw, nh);
                fresh = true;
            }
            if (bh != baseHandle || fresh)
            {
                baseHandle = bh;
                baseMask = bh is not null && await Rgba(bh, W, H) is { } bp ? [.. Enumerable.Range(0, W * H).Select(i => bp[i * 4] / 255f)] : null;
                fresh = true;
            }
            var g = await Report.Model.RunAsync("mask.get", Jsonv.Object(("node", Jsonv.Of(Node))));
            Value = g.Get("value").Str() ?? "";
            File = g.Get("file").Str();
            if (stroke is not null) return;
            if (fresh || File != loadedFile || Canvas is null)
            {
                if (File is { } f)
                {
                    var read = ReadEdit(f, W, H);
                    if (read is null) Error = $"couldn't read the edit {Value}";
                    Canvas = read ?? Start;
                }
                else Canvas = Start;
                loadedFile = File;
                Recomposite(null);
            }
            Loaded = true;
        }
        catch (Exception e) { Error = e.Message; }
    }

    static string? Handle(JsonElement? r) => r is { ValueKind: JsonValueKind.String } s ? s.GetString() : r.Get("handle").Str();

    /// <summary>A rendition's straight RGBA, when it is `w × h`.</summary>
    async Task<byte[]?> Rgba(string handle, int w, int h)
    {
        if (w <= 0 || h <= 0) return null;
        var got = await Report.Model.LendAsync(handle, "rgba");
        return got is { } g && g.note.W == (uint)w && g.note.H == (uint)h && g.bytes.Length >= w * h * 4 ? g.bytes : null;
    }

    /// <summary>An edit file's canvas, read from its own bytes, when it is `w × h`.</summary>
    public static MaskCanvas? ReadEdit(string path, int w, int h)
    {
        try
        {
            var png = PngRgba.Decode(System.IO.File.ReadAllBytes(path));
            return png is { } p && p.w == w && p.h == h ? MaskCanvas.FromRgba(w, h, p.rgba) : null;
        }
        catch (IOException) { return null; }
        catch (UnauthorizedAccessException) { return null; }
    }

    // ---------- drawing ----------

    /// <summary>Composite the canvas into `Shown` (`r`: only these pixels; null all): the mask as the picture's alpha
    /// over black (all of the picture where it is 1, `Unmasked` of it where it is 0), the mask alone, or the
    /// picture alone.</summary>
    void Recomposite((int x0, int y0, int x1, int y1)? r)
    {
        if (Canvas is not { W: > 0, H: > 0 } c) { Shown = []; return; }
        if (Shown.Length != c.W * c.H * 4)
        {
            Shown = new byte[c.W * c.H * 4];
            r = null;
        }
        var (x0, y0, x1, y1) = r ?? (0, 0, c.W - 1, c.H - 1);
        float floor = (float)Math.Clamp(unmasked, 0, 1);
        for (int y = Math.Max(y0, 0); y <= Math.Min(y1, c.H - 1); y++)
        {
            for (int x = Math.Max(x0, 0); x <= Math.Min(x1, c.W - 1); x++)
            {
                int i = y * c.W + x;
                float m = Math.Clamp(c.Mask[i], 0f, 1f);
                for (int k = 0; k < 3; k++)
                {
                    float p = c.Rgb[i * 3 + k];
                    float v = view switch
                    {
                        MaskViewMode.Alpha => p * (floor + (1 - floor) * m),
                        MaskViewMode.Mask => m * 255,
                        _ => p,
                    };
                    // BGRA: blue first
                    Shown[i * 4 + (2 - k)] = (byte)Math.Clamp(MathF.Round(v, MidpointRounding.AwayFromZero), 0f, 255f);
                }
                Shown[i * 4 + 3] = 255;
            }
        }
        if (r is { } d && !Whole) dirty = dirty is { } o ? (Math.Min(o.x0, d.x0), Math.Min(o.y0, d.y0), Math.Max(o.x1, d.x1), Math.Max(o.y1, d.y1)) : d;
        else { Whole = true; dirty = null; }
        Changed?.Invoke();
    }

    // ---------- a stroke (canvas pixels) ----------

    public void Begin(double x, double y)
    {
        if (Canvas is not { } c || Wired) return;
        stroke = Masks.Begin(c, Brush);
        Extend(x, y);
    }

    public void Extend(double x, double y)
    {
        if (stroke is not { } s || Canvas is not { } c) return;
        Masks.StrokeTo(c, s, x, y);
        if (s.TakeDirty() is { } d) Recomposite(d);
    }

    /// <summary>Lift: one `mask.stroke`, invoked as the person's (it may ask for a folder first).</summary>
    public void End()
    {
        if (stroke is not { } s) return;
        stroke = null;
        if (s.Points.Count == 0) return;
        var b = s.Brush;
        var p = Jsonv.Object(("node", Jsonv.Of(Node)), ("points", Jsonv.Array(s.Points.Select(q => Jsonv.Array([Jsonv.Of(q[0]), Jsonv.Of(q[1])])))),
            ("tool", Jsonv.Of(b.Tool.Name())), ("radius", Jsonv.Of(b.Radius)), ("hardness", Jsonv.Of(b.Hardness)), ("flow", Jsonv.Of((double)b.Flow)),
            ("density", Jsonv.Of((double)b.Density)), ("value", Jsonv.Of((long)b.Value)), ("level", Jsonv.Of((double)b.Level)));
        Sent++;
        Track(SendAsync(async () => await Report.Model.InvokeAsync("mask.stroke", p, person: true)));
    }

    public void Undo() => Track(SendAsync(async () => await Report.Model.RunAsync("edit.undo")));
    public void Redo() => Track(SendAsync(async () => await Report.Model.RunAsync("edit.redo")));
    public void Clear() => Track(SendAsync(async () => await Report.Model.RunAsync("mask.clear", Jsonv.Object(("node", Jsonv.Of(Node))))));
    public void RunGraph() => Track(SendAsync(async () => await Report.Model.RunAsync("run.start")));

    void Track(Task t)
    {
        sending.Add(t);
        _ = t.ContinueWith(_ => sending.Remove(t), SynchronizationContext.Current is null ? TaskScheduler.Default : TaskScheduler.FromCurrentSynchronizationContext());
    }

    async Task SendAsync(Func<Task> send)
    {
        try { await send(); Error = null; }
        catch (Exception e) { Error = e.Message; }
        await ReloadAsync();
    }

    // ---------- keys (the Mac's) ----------

    /// <summary>One of the editor's keys (`[` `]` size, `\` the view, `x` Mask and Erase, 1-9 and 0 the level): true when taken.</summary>
    public bool Key(char k)
    {
        switch (k)
        {
            case '[': Radius = Math.Max(1, Radius / 1.25); break;
            case ']': Radius = Math.Min(200, Radius * 1.25); break;
            case '\\': View = View switch { MaskViewMode.Alpha => MaskViewMode.Mask, MaskViewMode.Mask => MaskViewMode.Picture, _ => MaskViewMode.Alpha }; break;
            case 'x': Tool = Tool == MaskTool.Erase ? MaskTool.Mask : MaskTool.Erase; break;
            case >= '0' and <= '9':
                Level = k == '0' ? 1 : (k - '0') / 10.0;
                Tool = MaskTool.Mask;
                break;
            default: return false;
        }
        Changed?.Invoke();
        return true;
    }

    /// <summary>For scripts (`ui.inspect`, the status file), as the Mac's `describe`.</summary>
    public JsonObject Describe() => new()
    {
        ["kind"] = "mask", ["node"] = Node, ["w"] = W, ["h"] = H, ["value"] = Value, ["file"] = File, ["tool"] = Tool.Name(), ["radius"] = Radius,
        ["view"] = View.ToString().ToLowerInvariant(), ["unmasked"] = Unmasked, ["level"] = Level, ["base"] = HasBase, ["wired"] = Wired,
        ["picture"] = HasPicture, ["stroking"] = Stroking, ["sent"] = Sent, ["loaded"] = Loaded, ["error"] = Error,
        ["masked"] = Canvas?.Mask.Count(m => m > 0) ?? 0,
        ["mean"] = Canvas is { Mask.Length: > 0 } c ? c.Mask.Average(m => (double)m) : null,
    };
}
