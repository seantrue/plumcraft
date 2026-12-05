// An application built on the Windows shell (docs/shell-interface.md 4.5): its own library, plumcraft-ffi with
// its engines compiled in, loaded in place of PlumCraft's (the app built with -p:PlumFfiFile=), registers them
// before the first core opens. The library's entry is found by name, `plum_app_register`, which
// `plumcraft_ffi::plum_app_entry!` makes in the application's crate; PlumCraft's own library has none, and
// nothing is registered. The Windows counterpart of the Apple kit's `PlumAppLibrary` class.

using System.Runtime.InteropServices;
using System.Text;

namespace PlumCraft.Core;

/// <summary>The application's own library's registration, run once, before the first core opens.</summary>
public static class AppLibrary
{
    /// <summary>The entry's name (`plumcraft_ffi::app::ENTRY`).</summary>
    public const string Entry = "plum_app_register";

    static readonly Lazy<(bool has, string? error)> once = new(Run, LazyThreadSafetyMode.ExecutionAndPublication);

    /// <summary>Whether the library loaded is an application's (it has the entry).</summary>
    public static bool Present => once.Value.has;

    /// <summary>Why the application's registration was refused; null when it registered or there is none.</summary>
    public static string? Error => once.Value.error;

    /// <summary>Register the application's engines and file openers, once (a later call repeats the answer);
    /// throws with why when it was refused, since a core opened without them would not be the
    /// application.</summary>
    public static void Register()
    {
        if (once.Value.error is { } e) throw new PlumException(PlumErrorKind.Open, "the application's library: " + e);
    }

    static unsafe (bool, string?) Run()
    {
        // the library P/Invoke binds (the same module: loading it again only counts it again)
        if (!NativeLibrary.TryLoad(Native.Lib, typeof(AppLibrary).Assembly, null, out var lib)) return (false, null);
        if (!NativeLibrary.TryGetExport(lib, Entry, out var entry)) return (false, null);
        var said = Native.Take(((delegate* unmanaged[Cdecl]<PlumBuf>)entry)());
        return (true, said.Length == 0 ? null : Encoding.UTF8.GetString(said));
    }
}
