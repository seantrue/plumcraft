// One Plummer per person and data folder (note 24 section 27, decision 9A): a graph opened from Explorer
// while the app runs joins the running app, as the Mac's Finder opens it in the running Plummer. The first
// launch serves a named pipe, private to the person; a later launch hands its paths to it and quits. An
// MSIX package's own single-instance redirection may replace this later (decision 9: "by a named pipe now;
// MSIX later"). Scripted launches (--root, a control port, a bench) never join or serve.

using System.IO.Pipes;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace PlumCraft.Core;

public sealed class SingleInstance : IDisposable
{
    readonly string name;
    readonly CancellationTokenSource stop = new();
    Task? serving;

    SingleInstance(string name) => this.name = name;

    /// <summary>The pipe's name for an app and its data folder: launches with another folder are other apps.</summary>
    public static string PipeName(string app, string root)
    {
        var key = Path.GetFullPath(root).TrimEnd('\\', '/').ToUpperInvariant();
        var hash = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(key)))[..16];
        return $"{app}-{Environment.UserName}-{hash}";
    }

    /// <summary>One message: the paths to open (none: bring the app forward), as a JSON array on one line.</summary>
    public static string Encode(IEnumerable<string> paths) => JsonSerializer.Serialize(paths.ToArray());

    public static string[] Decode(string? line)
    {
        if (string.IsNullOrWhiteSpace(line)) return [];
        try { return JsonSerializer.Deserialize<string[]>(line) ?? []; }
        catch (JsonException) { return []; }
    }

    /// <summary>Hand `paths` to the app already serving `name`; false when none is (this launch is the app).</summary>
    public static bool TryHandOff(string name, IEnumerable<string> paths, int timeoutMs = 400)
    {
        try
        {
            using var c = new NamedPipeClientStream(".", name, PipeDirection.Out, PipeOptions.CurrentUserOnly);
            c.Connect(timeoutMs);
            using var w = new StreamWriter(c, new UTF8Encoding(false)) { AutoFlush = true };
            w.WriteLine(Encode(paths));
            return true;
        }
        catch (TimeoutException) { return false; }
        catch (IOException) { return false; }
        catch (UnauthorizedAccessException) { return false; }
    }

    /// <summary>Serve `name`: each later launch's paths go to `opened` (on the pipe's thread; the caller moves
    /// them to its own).</summary>
    public static SingleInstance Serve(string name, Action<string[]> opened, Action<string>? log = null)
    {
        var s = new SingleInstance(name);
        s.serving = Task.Run(() => s.Loop(opened, log));
        return s;
    }

    async Task Loop(Action<string[]> opened, Action<string>? log)
    {
        while (!stop.IsCancellationRequested)
        {
            try
            {
                await using var p = new NamedPipeServerStream(name, PipeDirection.In, NamedPipeServerStream.MaxAllowedServerInstances,
                    PipeTransmissionMode.Byte, PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly);
                await p.WaitForConnectionAsync(stop.Token);
                using var r = new StreamReader(p, Encoding.UTF8);
                var line = await r.ReadLineAsync(stop.Token);
                opened(Decode(line));
            }
            catch (OperationCanceledException) { return; }
            catch (Exception e)
            {
                log?.Invoke($"single instance pipe: {e.Message}");
                try { await Task.Delay(250, stop.Token); } catch (OperationCanceledException) { return; }
            }
        }
    }

    public void Dispose()
    {
        stop.Cancel();
        try { serving?.Wait(1000); } catch (AggregateException) { }
        stop.Dispose();
    }
}
