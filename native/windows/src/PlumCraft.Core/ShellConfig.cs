// The core's config for a Windows shell (docs/shell-interface.md 4.1), the counterpart of the
// Swift kit's ShellConfig (PlumCraftShell). Every root but the store's is under one folder. The
// store is the one every commonkit app on this machine shares (the maintainer, 2026-12-03: "All
// launches of a commonkit app on a desktop ... should share a common, configurable cache"), as on
// the Mac: StoreRoot when the app resolved one (CoreHost: COMMONKIT_STORE_ROOT, --store-root, the
// preference, commonkit's default), else the folder's own store (a scripted --root launch, a test).
// The environment the store reads is set to it before the core opens.

using System.Text.Json.Nodes;

namespace PlumCraft.Core;

public sealed class ShellConfig
{
    /// <summary>The folder every root goes under (an app: %LOCALAPPDATA%\PlumCraft).</summary>
    public required string Root { get; init; }
    public string Engine { get; init; } = "text";
    public bool Demo { get; init; }
    /// <summary>A control port (0 picks a free one) and the file its token is written to; null: none.</summary>
    public int? ControlPort { get; init; }
    public string? TokenFile { get; init; }
    public double FrameMs { get; init; } = 16.7;
    public double Scale { get; init; } = 1.0;
    public bool Dark { get; init; }
    public string ShellVersion { get; init; } = "0.0.1-spike";
    /// <summary>Whether this machine can run Python engines (`platform.python`): by default, whether uv is
    /// found (the maintainer: "Declare Python when uv is found"), which installs a Python of its own for
    /// each engine. Install Engine… is offered when it is (B71).</summary>
    public bool? Python { get; init; }

    /// <summary>The store's folder; null: `store` under Root (a scripted launch, a test).</summary>
    public string? StoreRoot { get; init; }

    public string Dir(string name) => Path.Combine(Root, name);

    /// <summary>The store's folder this core uses.</summary>
    public string Store => StoreRoot ?? Dir("store");

    /// <summary>commonkit's own default root on Windows (contract 10.1): what every commonkit app with no
    /// COMMONKIT_STORE_ROOT uses.</summary>
    public static string SharedStoreDefault() =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "commonkit", "store");

    /// <summary>The shared store's folder for an app's launch, as the Mac shell resolves it: COMMONKIT_STORE_ROOT
    /// when set (it wins), else `flag` (--store-root), else `configured` (the preferences' store_root), else
    /// commonkit's default. A leading `~` is the home folder.</summary>
    public static string ResolveSharedStore(string? env, string? flag, string? configured)
    {
        foreach (var c in new[] { env, flag, configured })
            if (c is { } v && v.Trim().Length > 0) return ExpandHome(v.Trim());
        return SharedStoreDefault();
    }

    static string ExpandHome(string p)
    {
        if (p == "~" || p.StartsWith("~/", StringComparison.Ordinal) || p.StartsWith("~\\", StringComparison.Ordinal))
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), p.Length > 2 ? p[2..] : "");
        return p;
    }

    /// <summary>Make the folders and set the environment the store reads, for this process.</summary>
    public void Prepare()
    {
        foreach (var d in new[] { "documents", "caches", "scratch", "prefs", "logs", "marks", "run", "craft" })
            Directory.CreateDirectory(Dir(d));
        Directory.CreateDirectory(Store);
        Environment.SetEnvironmentVariable("COMMONKIT_STORE_ROOT", Store);
        Environment.SetEnvironmentVariable("COMMONKIT_MARK_DIR", Dir("marks"));
        Environment.SetEnvironmentVariable("COMMONKIT_TEST_RUN", Dir("run"));
        Environment.SetEnvironmentVariable("COMMONKIT_HASH", "b3");
        // commonkit declines every blob with under 8 GiB free by default (note 24, 15.4)
        Environment.SetEnvironmentVariable("COMMONKIT_STORE_MIN_FREE_GB", "2");
        Environment.SetEnvironmentVariable("PLUMCRAFT_CRAFT_ROOT", Dir("craft"));
        Environment.SetEnvironmentVariable("PLUMCRAFT_EDITOR_PREFS", Path.Combine(Dir("prefs"), "prefs.json"));
    }

    public JsonObject ToJson()
    {
        var o = new JsonObject
        {
            ["shell"] = 1,
            ["store_root"] = Store,
            ["demo"] = Demo,
            ["app"] = new JsonObject { ["id"] = "com.plumcraft.windows", ["name"] = "PlumCraft", ["version"] = ShellVersion },
            ["dirs"] = new JsonObject
            {
                ["documents"] = Dir("documents"), ["caches"] = Dir("caches"), ["store"] = Store,
                ["scratch"] = Dir("scratch"), ["prefs"] = Dir("prefs"), ["logs"] = Dir("logs"),
            },
            ["platform"] = new JsonObject
            {
                ["os"] = "windows", ["subprocess"] = true, ["craft_apps"] = false, ["python"] = Python ?? Uv.Find() is not null, ["multi_window"] = true,
                ["pointer"] = true, ["keyboard"] = true, ["hover"] = true, ["pencil"] = true, ["max_picture_px"] = 4096,
            },
            ["display"] = new JsonObject { ["locale"] = "en-US", ["scale"] = Scale, ["text_size"] = 14.0, ["dark"] = Dark, ["frame_ms"] = FrameMs },
            ["engines"] = new JsonObject { ["default"] = Engine, ["mode"] = "inproc" },
        };
        if (ControlPort is { } port)
            o["control"] = new JsonObject { ["port"] = port, ["token_file"] = TokenFile };
        return o;
    }
}

/// <summary>Where `uv` is, looked for as the core looks for a program (`plumcraft_host::manifest::program`):
/// `$PLUMCRAFT_UV` when it names a file, then PATH, then the usual install folders under the home folder
/// (`bin`, `.local\bin`, uv's own installer's, and `.cargo\bin`), each name with PATHEXT's extensions. An app
/// started from the desktop has the system's PATH and the user's, not a terminal's.</summary>
public static class Uv
{
    public static string? Find()
    {
        if (Environment.GetEnvironmentVariable("PLUMCRAFT_UV") is { Length: > 0 } given && File.Exists(given)) return given;
        var dirs = (Environment.GetEnvironmentVariable("PATH") ?? "").Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).ToList();
        var home = Environment.GetEnvironmentVariable("HOME") is { Length: > 0 } h ? h : Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (home.Length > 0) dirs.AddRange([Path.Combine(home, "bin"), Path.Combine(home, ".local", "bin"), Path.Combine(home, ".cargo", "bin")]);
        var exts = (Environment.GetEnvironmentVariable("PATHEXT") is { Length: > 0 } pe ? pe : ".COM;.EXE;.BAT;.CMD")
            .Split(";", StringSplitOptions.RemoveEmptyEntries);
        foreach (var d in dirs)
            foreach (var e in exts)
            {
                try
                {
                    var f = Path.Combine(d.Trim('"'), "uv" + e.ToLowerInvariant());
                    if (File.Exists(f)) return f;
                }
                catch (ArgumentException) { }
            }
        return null;
    }
}
