// What the core makes of a handle as bytes (N5 slice 4: `media.get`, then the blob lent by plum_blob and copied
// out on a worker), for the kit's models and the app's views alike: a waveform's peaks, a sound's samples, a
// rendition's straight RGBA (the mask editor's picture). Pictures.LendAsync is this.

using PlumCraft.Models;

namespace PlumCraft.Kit;

public static class MediaBytes
{
    /// <summary>The bytes the core makes of `handle` as `want`, with the note that says their shape; null when they
    /// couldn't be had (`failures`, when given, says why). At most `cap` bytes.</summary>
    public static async Task<(MediaNote note, byte[] bytes)?> LendAsync(this DocumentModel model, string handle, string want, int? px = null,
        long cap = 512L << 20, TimeSpan? timeout = null, IDictionary<string, string>? failures = null)
    {
        try
        {
            var ask = new List<(string, System.Text.Json.JsonElement)> { ("handle", Jsonv.Of(handle)), ("want", Jsonv.Of(want)) };
            if (px is { } p) ask.Add(("px", Jsonv.Of((long)p)));
            var note = await model.Core.RequestAsync<MediaNote>("media.get", Jsonv.Object([.. ask]), model.RequestDoc);
            var key = note.Key;
            if (note.StatusWord == MediaWord.Pending)
            {
                var ok = await model.WaitAsync(() => model.Media.TryGetValue(key, out var m) && m.StatusWord != MediaWord.Pending, timeout ?? TimeSpan.FromSeconds(60));
                if (!ok || !model.Media.TryGetValue(key, out var m2)) { if (failures is not null) failures[handle] = "it didn't come in time"; return null; }
                note = m2;
            }
            if (note.StatusWord != MediaWord.Ready) { if (failures is not null) failures[handle] = note.Reason ?? $"it is {note.Status}"; return null; }
            var core = model.Core;
            var copy = await Task.Run(() =>
            {
                using var lease = core.Blob(key, out _);
                if (lease is null || lease.Length > cap) return null;
                return lease.Span.ToArray();
            });
            if (copy is null) { if (failures is not null) failures[handle] = "the bytes went before they were read, or are too many"; return null; }
            return (note, copy);
        }
        catch (Exception e)
        {
            if (failures is not null) failures[handle] = e.Message;
            return null;
        }
    }
}
