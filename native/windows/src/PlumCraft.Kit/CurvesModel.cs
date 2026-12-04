// The curves editor's model (docs/shell-interface.md 12.21; note 24 section 27, the Windows editors on the
// core's models): the Mac's CurvesModel (PlumCraftShell/CurvesEditor.swift) in C#. The value as the core
// holds it (or as a drag leaves it), what the node's last run sent the editor (`node.editorData`), and
// the tab shown. Every edit is a core command: a gesture is the view's until it lifts, then one
// `curves.edit` (one undo step); On, Presets, Equalize and Reset are `curves.edit`, `curves.preset`,
// `curves.equalize` and `curves.reset`.

using System.Text.Json;
using System.Text.Json.Nodes;
using PlumCraft.Models;

namespace PlumCraft.Kit;

public sealed class CurvesModel(ReportModel report)
{
    public ReportModel Report { get; } = report;
    public string Node => Report.Key["editor:".Length..];
    /// <summary>The four curves (master, red, green, blue).</summary>
    public CurvesCurve[] Set { get; private set; } = Curves.IdentitySet();
    /// <summary>0 is All (the master curve); 1 to 3 a channel's own.</summary>
    public int Tab { get; set; }
    public List<string> Names { get; private set; } = [];
    public List<double[]> Histograms { get; private set; } = [];
    public bool Live { get; private set; }
    /// <summary>The run's picture's handle (`data.picture.ref`).</summary>
    public string? Picture { get; private set; }
    public string? Error { get; private set; }
    public bool Wired { get; private set; }
    public bool Loaded { get; private set; }
    /// <summary>A drag under way: the point dragged, and whether letting go removes it.</summary>
    public int? Dragging { get; private set; }
    public bool Removing { get; private set; }
    /// <summary>The commands sent (for scripts).</summary>
    public int Sent { get; private set; }
    public event Action? Changed;

    bool again;
    Task? loading;
    CurvesCurve? before;
    readonly List<Task> sending = [];

    public List<string> Tabs => Curves.Tabs(Names);
    public CurvesCurve Curve => Set[Math.Min(Tab, 3)];
    public double[] Histogram => Curves.TabHistogram(Histograms, Tab);
    public bool CanEqualize => Curves.CanEqualize(Histogram);

    /// <summary>Edited: not the identity, or turned off.</summary>
    public bool Edited(int k) => k < Set.Length && (!Set[k].IsIdentity || !Set[k].Enabled);

    /// <summary>Read the value and the run's data again (the core's reports stamp moved, an edit came back). One
    /// read at a time: asked again during one, it reads once more after it, and the task returned is the
    /// whole chain, so whoever awaits it sees what the core holds now.</summary>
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
    }

    async Task LoadOnce()
    {
        try
        {
            var r = await Report.Model.RunAsync("node.editorData", Jsonv.Object(("node", Jsonv.Of(Node))));
            // a drag in hand keeps its points: the core's come after it lifts
            if (Dragging is null) Set = Curves.Parse(r.Get("value"));
            Wired = r.Get("wired").IsTrue();
            var d = r.Get("data");
            Names = [.. d.Get("names").Items().Select(n => n.Str()).OfType<string>()];
            Histograms = [.. d.Get("histograms").Items().Select(h => h.Items().Select(c => c.Double() is { } v && double.IsFinite(v) && v > 0 ? v : 0).ToArray())];
            Live = d.Get("live").IsTrue();
            Picture = d.Get("picture").Get("ref") is { } pr ? (pr.ValueKind == JsonValueKind.String ? pr.GetString() : pr.Get("handle").Str()) : null;
            Error = d.Get("error").Str();
            if (Tab >= Tabs.Count) Tab = 0;
            Loaded = true;
        }
        catch (Exception e) { Error = e.Message; }
        Changed?.Invoke();
    }

    /// <summary>The commands sent and their reloads, done (for tests and scripts).</summary>
    public Task Settled() => Task.WhenAll(sending.ToArray());

    static TaskScheduler Here() => SynchronizationContext.Current is null ? TaskScheduler.Default : TaskScheduler.FromCurrentSynchronizationContext();

    void Send(string command, params (string, JsonElement)[] extra)
    {
        var p = new List<(string, JsonElement)> { ("node", Jsonv.Of(Node)), ("channel", Jsonv.Of((long)Math.Min(Tab, 3))) };
        p.AddRange(extra);
        Sent++;
        var t = SendAsync(command, Jsonv.Object([.. p]));
        sending.Add(t);
        _ = t.ContinueWith(_ => sending.Remove(t), Here());
    }

    async Task SendAsync(string command, JsonElement p)
    {
        try { await Report.Model.RunAsync(command, p); Error = null; }
        catch (Exception e) { Error = e.Message; }
        await ReloadAsync();
    }

    /// <summary>Send the tab's curve as it is now (a gesture's end, On).</summary>
    void Commit() => Send("curves.edit", ("points", Curves.PointsJson(Curve)), ("enabled", Jsonv.Of(Curve.Enabled)));

    public void SetEnabled(bool on)
    {
        Curve.Enabled = on;
        Commit();
    }

    public void Reset() => Send("curves.reset");
    public void Preset(string name) => Send("curves.preset", ("preset", Jsonv.Of(name)));
    public void Equalize() => Send("curves.equalize");

    // Gestures (unit coordinates, y up)

    /// <summary>A press at (x, y): the point it takes (one added on empty space), or null.</summary>
    public int? Press(double x, double y, double reach)
    {
        before = Curve.Copy();
        Dragging = Curves.Hit(Curve, x, y, reach) ?? Curves.Insert(Curve, x, y);
        Removing = false;
        Changed?.Invoke();
        return Dragging;
    }

    /// <summary>The pointer at (x, y); `outside` when it is well off the plot.</summary>
    public void Drag(double x, double y, bool outside)
    {
        if (Dragging is not { } i) return;
        Removing = outside && Curve.Points.Count > 2;
        if (!Removing) Curves.Move(Curve, i, x, y);
        Changed?.Invoke();
    }

    /// <summary>Lift: one `curves.edit` when the curve changed.</summary>
    public void Lift()
    {
        if (Dragging is not { } i) return;
        if (Removing) Curves.Remove(Curve, i);
        Dragging = null;
        Removing = false;
        if (!Curve.Same(before)) Commit();
        before = null;
        Changed?.Invoke();
    }

    /// <summary>Remove point `i` (a double-click): one `curves.edit`.</summary>
    public void RemoveAt(int i)
    {
        if (Curves.Remove(Curve, i)) Commit();
    }

    /// <summary>Move point `i`'s y by `dy` (the keyboard's adjust): one `curves.edit`.</summary>
    public void Nudge(int i, double dy)
    {
        if (i < 0 || i >= Curve.Points.Count) return;
        var p = Curve.Points[i];
        Curves.Move(Curve, i, p.X, p.Y + dy);
        Commit();
    }

    /// <summary>For scripts (`ui.inspect`, the status file), as the Mac's `describe`.</summary>
    public JsonObject Describe() => new()
    {
        ["kind"] = "curves", ["node"] = Node, ["tab"] = Tab, ["tabs"] = new JsonArray([.. Tabs.Select(t => (JsonNode)t)]),
        ["points"] = new JsonArray([.. Curve.Points.Select(p => (JsonNode)new JsonArray(p.X, p.Y))]), ["enabled"] = Curve.Enabled,
        ["histogram"] = Histogram.Length > 0, ["picture"] = Picture is not null, ["live"] = Live,
        ["dragging"] = Dragging is not null, ["sent"] = Sent, ["error"] = Error,
    };
}
