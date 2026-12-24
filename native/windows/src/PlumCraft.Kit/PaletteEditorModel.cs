// The palette editor's model (docs/shell-interface.md 12.21a; note 31): the Mac's PaletteEditorModel
// (PlumCraftShell/PaletteViews.swift) in C#. The node's palette as the core holds it, or the palette wired in
// (what the last run sent the editor, `node.editorData`), and the commands that change it: every change is one
// `palette.*`, one undo step. (`PaletteModel`, in Editing.cs, is the node palette's.)

using System.Text.Json;
using System.Text.Json.Nodes;
using PlumCraft.Models;

namespace PlumCraft.Kit;

public sealed class PaletteEditorModel(ReportModel report)
{
    public ReportModel Report { get; } = report;
    public string Node => Report.Key["editor:".Length..];
    public List<PaletteColor> Colors { get; private set; } = [];
    /// <summary>The palette wired in is shown (nothing edited yet).</summary>
    public bool Faded { get; private set; }
    /// <summary>The node has a palette of its own (Reset clears it).</summary>
    public bool Own { get; private set; }
    /// <summary>The edited input itself comes from a wire: nothing here to edit (the core refuses, saying so).</summary>
    public bool Wired { get; private set; }
    public bool Loaded { get; private set; }
    public string? Error { get; private set; }
    /// <summary>The commands sent (for scripts).</summary>
    public int Sent { get; private set; }
    public event Action? Changed;

    bool again;
    Task? loading;
    readonly List<Task> sending = [];

    /// <summary>What the editor says of the palette it shows.</summary>
    public string About =>
        !Loaded ? ""
        : Wired ? "This palette comes from a wire: there is nothing here to edit"
        : Own ? "This node's palette, kept in the graph"
        : Faded ? "The palette wired in: a change copies it into this node"
        : "No palette yet: add a colour, or wire one in and run the graph";

    /// <summary>Read the value and the run's data again. One read at a time: asked again during one, it reads once
    /// more after it, and the task returned is the whole chain.</summary>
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
            try
            {
                var r = await Report.Model.RunAsync("node.editorData", Jsonv.Object(("node", Jsonv.Of(Node))));
                var start = r.Get("data").Get("start");
                Own = r.Get("value") is { ValueKind: not JsonValueKind.Null };
                Faded = !Own && start is { ValueKind: not JsonValueKind.Null };
                Wired = r.Get("wired").IsTrue();
                Colors = Palettes.Parse(Own ? r.Get("value") : start);
                Loaded = true;
            }
            catch (Exception e) { Error = e.Message; }
        } while (again);
        Changed?.Invoke();
    }

    /// <summary>One `palette.*` command on this node, then the palette read again. A refusal stays in `Error` until
    /// a command is taken.</summary>
    public Task SendAsync(string command, params (string, JsonElement)[] extra)
    {
        Sent++;
        var t = Run(command, Jsonv.Object([("node", Jsonv.Of(Node)), .. extra]));
        sending.RemoveAll(x => x.IsCompleted);
        sending.Add(t);
        return t;
    }

    async Task Run(string command, JsonElement p)
    {
        try { await Report.Model.RunAsync(command, p); Error = null; }
        catch (Exception e) { Error = e.Message; }
        await ReloadAsync();
    }

    /// <summary>The commands sent and their reloads, done (for tests and scripts).</summary>
    public Task Settled() => Task.WhenAll(sending.ToArray());

    /// <summary>For scripts (the status file).</summary>
    public JsonObject Describe() => new()
    {
        ["kind"] = "palette", ["node"] = Node, ["count"] = Colors.Count, ["colors"] = new JsonArray([.. Colors.Take(32).Select(c => (JsonNode)c.Hex)]),
        ["faded"] = Faded, ["own"] = Own, ["wired"] = Wired, ["sent"] = Sent, ["error"] = Error,
    };
}
