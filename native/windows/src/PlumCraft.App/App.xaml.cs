// PlumCraft for Windows (N5 slice 2): a WinUI 3 app on the Windows kit. One core per process (the kit's
// PlumCore, in-process through the C ABI), one core document per window (decision 8), each window a
// DocWindow showing its graph on the Composition canvas. Unpackaged (WindowsPackageType None) with the
// Windows App SDK carried in its folder, so the .exe runs from there with nothing installed.

using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using PlumCraft.Core;
using PlumCraft.Kit;
using PlumCraft.Models;

namespace PlumCraft.App;

public partial class App : Application
{
    public App()
    {
        CoreHost.Mark("app");
        // the app's theme is the appearance asked for (`--appearance`), else the system's: the panels' theme
        // brushes (cards, secondary text) are read from the app's resources, so they follow it (N5 slice 4)
        switch (Options.Parse(Environment.GetCommandLineArgs()).Appearance)
        {
            case "dark": RequestedTheme = ApplicationTheme.Dark; break;
            case "light": RequestedTheme = ApplicationTheme.Light; break;
        }
        InitializeComponent();
        // a diagnostic for a fault the platform raises past the handler below (a stowed exception): every
        // exception thrown, as it is thrown, when PLUMMER_TRACE is set
        if (Environment.GetEnvironmentVariable("PLUMMER_TRACE") is { Length: > 0 })
            AppDomain.CurrentDomain.FirstChanceException += (_, e) => CoreHost.Log($"thrown: {e.Exception.GetType().Name} 0x{e.Exception.HResult:x8} {e.Exception.Message}\n{Environment.StackTrace}");
        UnhandledException += (_, e) =>
        {
            CoreHost.Log($"unhandled: {e.Exception}");
            // the person's work is in the core; a fault in a view is logged, not a crash (rule 1)
            e.Handled = true;
        };
    }

    protected override async void OnLaunched(LaunchActivatedEventArgs args)
    {
        var o = Options.Parse(Environment.GetCommandLineArgs());
        CoreHost.Options = o;
        Canvas.CompositionCanvas.WireLayers = o.WireLayers;
        CoreHost.Status.Path = o.Status;
        CoreHost.Mark("launched");
        // a person's launch while Plummer runs (a graph opened from Explorer): its graphs go to the running
        // app, which opens them, and this one quits (note 24 section 27, decision 9A)
        if (CoreHost.JoinsRunningApp(o))
        {
            var pipe = SingleInstance.PipeName(CoreHost.AppName, o.Root);
            if (SingleInstance.TryHandOff(pipe, o.Paths.Select(Path.GetFullPath)))
            {
                Exit();
                return;
            }
            var ui = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
            CoreHost.Joined = SingleInstance.Serve(pipe, paths => ui.TryEnqueue(async () => await CoreHost.OpenFromAnotherLaunchAsync(paths)), CoreHost.Log);
        }
        try
        {
            await CoreHost.StartAsync();
        }
        catch (Exception e)
        {
            CoreHost.Log($"the core didn't open: {e}");
            CoreHost.Status.Set("error", e.Message);
            Exit();
        }
    }
}

/// <summary>The process's one core, its windows and the status file scripts wait on.</summary>
public static class CoreHost
{
    /// <summary>The app's name (the maintainer, 2026-11-21: "Plummer will be the new base app/platform"): window
    /// titles, About, the executable, the data folder. The project, kit, core and protocol stay PlumCraft.</summary>
    public const string AppName = "Plummer";
    public const string AppId = "com.swapwizard.plummer.windows";

    public static Options Options { get; set; } = new();
    /// <summary>The pipe later launches hand their graphs to (decision 9A); none for a scripted launch.</summary>
    public static SingleInstance? Joined { get; set; }

    /// <summary>A person's launch (no scratch root, control port, status file or bench) joins the running app.</summary>
    public static bool JoinsRunningApp(Options o) => !o.RootGiven && o.ControlPort is null && !o.Scripted;

    /// <summary>Graphs another launch was given: each in a window of its own, as Explorer's Open does on the
    /// Mac's Finder; none, the app comes forward (a new window when it has none).</summary>
    public static async Task OpenFromAnotherLaunchAsync(string[] paths)
    {
        if (paths.Length == 0)
        {
            if (Windows.FirstOrDefault() is { } w) w.Activate();
            else await OpenWindowAsync(null);
            return;
        }
        foreach (var p in paths) await OpenWindowAsync(p);
    }
    public static PlumCore? Core { get; private set; }
    public static readonly List<DocWindow> Windows = [];
    public static readonly StatusFile Status = new();
    public static readonly Stopwatch Clock = Stopwatch.StartNew();
    static readonly object logLock = new();

    static readonly System.Text.Json.Nodes.JsonObject marks = [];

    /// <summary>When something happened, in ms since the process started (the status file's `marks`).</summary>
    public static void Mark(string what)
    {
        try
        {
            var ms = Math.Round((DateTime.Now - Process.GetCurrentProcess().StartTime).TotalMilliseconds, 1);
            lock (marks) marks[what] = ms;
            Status.Set("marks", marks.DeepClone());
        }
        catch (Exception) { }
    }

    /// <summary>The display's frame period (EnumDisplaySettings), for the core's coalescing.</summary>
    public static double FrameMs { get; private set; } = 16.7;

    public static void Log(string s)
    {
        Debug.WriteLine(s);
        try
        {
            Directory.CreateDirectory(Path.Combine(Options.Root, "logs"));
            lock (logLock) File.AppendAllText(Path.Combine(Options.Root, "logs", "app.log"), $"{DateTime.Now:O} {s}\n");
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }

    /// <summary>This program's build stamp (B151): `{commit, dirty, date}` from the metadata the build wrote
    /// (PlumCraft.App.csproj's PlumStampBuild), as the Apple apps' Info.plist; null when it has none.</summary>
    static System.Text.Json.Nodes.JsonObject? BuildStamp()
    {
        var meta = typeof(App).Assembly.GetCustomAttributes(typeof(System.Reflection.AssemblyMetadataAttribute), false)
            .Cast<System.Reflection.AssemblyMetadataAttribute>().ToDictionary(m => m.Key, m => m.Value, StringComparer.Ordinal);
        if (!meta.TryGetValue("PlumBuildCommit", out var commit) || !meta.TryGetValue("PlumBuildDate", out var date) || commit is null || date is null) return null;
        System.Text.Json.Nodes.JsonNode? dirty = meta.GetValueOrDefault("PlumBuildDirty") switch { "yes" => true, "no" => false, _ => null };
        return new System.Text.Json.Nodes.JsonObject { ["commit"] = commit, ["dirty"] = dirty, ["date"] = date };
    }

    /// <summary>The store this launch uses (note 24 section 27, as the Mac's): COMMONKIT_STORE_ROOT when set,
    /// else --store-root, else a scripted launch's own (`store` under --root: null), else the preferences'
    /// `store_root` (the core's preferences file, Settings' key), else commonkit's shared default.</summary>
    static string? StoreFor(Options o)
    {
        var env = Environment.GetEnvironmentVariable("COMMONKIT_STORE_ROOT");
        if (string.IsNullOrWhiteSpace(env) && o.StoreRoot is null && o.RootGiven) return null;
        return ShellConfig.ResolveSharedStore(env, o.StoreRoot, PreferredStore(Path.Combine(o.Root, "prefs", "prefs.json")));
    }

    /// <summary>The preferences' `store_root`, or null when there is none or the file can't be read.</summary>
    static string? PreferredStore(string prefs)
    {
        try
        {
            if (!File.Exists(prefs)) return null;
            return System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(prefs))?["store_root"]?.GetValue<string>();
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Text.Json.JsonException or InvalidOperationException or FormatException)
        {
            return null;
        }
    }

    public static async Task StartAsync()
    {
        var o = Options;
        Status.Path = o.Status;
        var (hz, _, _) = Interop.Display();
        if (hz > 1) FrameMs = 1000.0 / hz;
        var dark = Appearance.SystemDark();
        if (o.Appearance == "dark") dark = true;
        if (o.Appearance == "light") dark = false;
        var cfg = new ShellConfig
        {
            Root = o.Root, StoreRoot = StoreFor(o), Engine = o.Engine, ControlPort = o.ControlPort, TokenFile = o.TokenFile, FrameMs = FrameMs, Dark = dark,
            ShellVersion = typeof(App).Assembly.GetName().Version?.ToString(3) ?? "0.1.0",
        };
        cfg.Prepare();
        var json = cfg.ToJson();
        // the shell names itself: the core's default (PlumCraft, the egui editor's) stays
        json["app"]!["name"] = AppName;
        json["app"]!["id"] = AppId;
        // which build this is (B151): the core's About line shows it
        if (BuildStamp() is { } built) json["app"]!["built"] = built;
        json["engines"]!["auto"] = true;
        // an application's own graphs, shipped beside it (its samples, its styles: 4.5, B185): a folder named
        // Bundled beside the app, read-only, whose graphs open with no review
        var bundled = Path.Combine(AppContext.BaseDirectory, "Bundled");
        if (Directory.Exists(bundled)) json["dirs"]!["bundled"] = bundled;
        // a window per document: New, Open and Quit are the core's, and it says which documents to show
        // and Windows' own share panel (decision 3A; platform.share, 4.2): File › Share…, a pop-out's Share…, a
        // Share Result's line
        if (json["platform"] is not System.Text.Json.Nodes.JsonObject plat) json["platform"] = plat = new System.Text.Json.Nodes.JsonObject();
        plat["document_windows"] = true;
        plat["share"] = true;
        var display = json["display"]!.AsObject();
        var look = Appearance.Now(dark);
        display["contrast"] = look.Contrast;
        display["reduce_motion"] = look.ReduceMotion;
        display["reduce_transparency"] = look.ReduceTransparency;
        var t0 = Clock.Elapsed.TotalMilliseconds;
        Mark("config");
        var core = new PlumCore(json);
        Mark("core");
        // whether the library is an application's, its engines registered before the core opened (4.5)
        Status.Set("appLibrary", AppLibrary.Present);
        Core = core;
        // the core's own first document closes: each window opens its own (document.open)
        try
        {
            var list = await core.ResultAsync("document.list");
            if (list.Get("docs") is { ValueKind: JsonValueKind.Array } docs)
                foreach (var d in docs.EnumerateArray())
                    if (d.Get("doc").U64() is { } id) await core.ResultAsync("document.close", Jsonv.Object(("discard", Jsonv.True)), id);
        }
        catch (PlumException e) { Log($"closing the core's first document: {e.Message}"); }
        Status.Set("core_open_ms", Clock.Elapsed.TotalMilliseconds - t0);
        if (o.ControlPort is not null)
        {
            try
            {
                var c = await core.ResultAsync("core.control");
                if (c.Get("port").U64() is { } port) Status.Set("port", port);
                Status.Set("tokenFile", o.TokenFile);
            }
            catch (PlumException e) { Log($"core.control: {e.Message}"); }
        }
        Appearance.Follow(core, o.Appearance is null);
        _ = FollowWindows(core);
        if (o.Paths.Count == 0) await OpenWindowAsync(null, first: true);
        else
            for (int i = 0; i < o.Paths.Count; i++) await OpenWindowAsync(Path.GetFullPath(o.Paths[i]), first: i == 0);
    }

    /// <summary>The documents the core opens for New and Open (`changed` domain `window`): a window each,
    /// placed from the window it was asked in.</summary>
    static async Task FollowWindows(PlumCore core)
    {
        var feed = core.Subscribe();
        try
        {
            await foreach (var b in feed.Reader.ReadAllAsync())
                foreach (var w in WindowWanted.Of(b))
                {
                    if (Windows.Any(x => x.Doc == w.Doc)) continue;
                    var from = Windows.FirstOrDefault(x => x.Doc == w.From);
                    var win = new DocWindow(core, w.Doc, false);
                    Windows.Add(win);
                    win.PlaceFrom(from);
                    win.Activate();
                    Mark("window_from_core");
                }
        }
        catch (Exception e) { Log($"following the core's windows: {e.Message}"); }
    }

    /// <summary>A new document (`document.open`, a graph's path or none) in a new window: what the app was
    /// launched with (its command line is the platform's way of opening files).</summary>
    public static async Task<DocWindow?> OpenWindowAsync(string? path, bool first = false)
    {
        if (Core is not { } core) return null;
        try
        {
            var p = path is null ? Jsonv.EmptyObject : Jsonv.Object(("path", Jsonv.Of(path)));
            var r = await core.ResultAsync("document.open", p);
            if (r.Get("doc").U64() is not { } doc) throw new PlumException("document.open gave no doc");
            // the budgets' graph (--nodes): built before the window, so its first frame has every face
            if (first && Options.Nodes > 0)
            {
                Mark("document");
                await core.ResultAsync("spike.scene", Jsonv.Object(("nodes", Jsonv.Of((long)Options.Nodes)), ("wires", Jsonv.Of((long)Options.Wires))), doc);
                Mark("scene_built");
            }
            var w = new DocWindow(core, doc, first);
            Mark("window");
            if (!first) w.PlaceFrom(Windows.LastOrDefault());
            Windows.Add(w);
            w.Activate();
            return w;
        }
        catch (Exception e)
        {
            Log($"opening {path ?? "a new graph"}: {e.Message}");
            Windows.FirstOrDefault()?.Banner($"Couldn't open {(path is null ? "a new graph" : Path.GetFileName(path))}: {e.Message}", true);
            return null;
        }
    }

    /// <summary>A window's document closed and the window went: the last one quits the app.</summary>
    public static void Closed(DocWindow w)
    {
        Windows.Remove(w);
        Status.RemoveWindow(w.Doc);
        if (Windows.Count == 0)
        {
            Joined?.Dispose();
            Joined = null;
            Status.Set("quit", true);
            Core?.Dispose();
            Core = null;
            Application.Current.Exit();
        }
    }
}

/// <summary>What the app writes to `--status`: scripts wait on it with a time limit, never on a process
/// name. Written atomically on every change.</summary>
public sealed class StatusFile
{
    public string? Path;
    readonly JsonObject state = new() { ["pid"] = Environment.ProcessId };
    readonly SortedDictionary<ulong, JsonObject> windows = [];

    public JsonNode? Get(string key) => state[key]?.DeepClone();

    public void Set(string key, JsonNode? v)
    {
        state[key] = v;
        Write();
    }

    public void Window(ulong doc, JsonObject v)
    {
        windows[doc] = v;
        Write();
    }

    public void RemoveWindow(ulong doc)
    {
        windows.Remove(doc);
        Write();
    }

    void Write()
    {
        if (Path is null) return;
        var s = state.DeepClone().AsObject();
        s["windows"] = new JsonArray([.. windows.Values.Select(w => w.DeepClone())]);
        try
        {
            var tmp = Path + ".tmp";
            File.WriteAllText(tmp, s.ToJsonString());
            File.Move(tmp, Path, true);
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
    }
}
