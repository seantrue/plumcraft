// An 8-bit RGBA PNG's own bytes, read without the platform's image decoder (S4b), as the Swift
// PNGRGBA.swift: the mask editor's files keep the picture's colours where the mask (alpha) is 0, and a
// decoder that premultiplies turns them black. Reads what the core writes (8 bits a channel, RGBA or RGB,
// not interlaced); anything else is null. Hostile input is bounded and never throws.

using System.IO.Compression;

namespace PlumCraft.Models;

public static class PngRgba
{
    /// <summary>The largest picture read (pixels).</summary>
    public const int MaxPixels = 64 << 20;

    /// <summary>`(w, h, rgba)`, or null when `b` isn't such a PNG.</summary>
    public static (int w, int h, byte[] rgba)? Decode(byte[] b)
    {
        try { return Read(b); }
        catch (Exception e) when (e is InvalidDataException or IOException or ArgumentException or OverflowException) { return null; }
    }

    static (int w, int h, byte[] rgba)? Read(byte[] b)
    {
        ReadOnlySpan<byte> sig = [137, 80, 78, 71, 13, 10, 26, 10];
        if (b.Length <= 8 || !b.AsSpan(0, 8).SequenceEqual(sig)) return null;
        long U32(int i) => i >= 0 && i + 4 <= b.Length ? (long)b[i] << 24 | (long)b[i + 1] << 16 | (long)b[i + 2] << 8 | b[i + 3] : -1;
        int at = 8, w = 0, h = 0, channels = 0;
        using var idat = new MemoryStream();
        while (at + 8 <= b.Length)
        {
            long len = U32(at);
            if (len < 0 || len > b.Length - at - 12) return null;
            var type = System.Text.Encoding.ASCII.GetString(b, at + 4, 4);
            int body = at + 8;
            if (type == "IHDR")
            {
                if (len != 13) return null;
                long ww = U32(body), hh = U32(body + 4);
                byte depth = b[body + 8], color = b[body + 9], interlace = b[body + 12];
                if (depth != 8 || interlace != 0 || (color != 6 && color != 2)) return null;
                if (ww <= 0 || hh <= 0 || ww > MaxPixels / hh) return null;
                (w, h, channels) = ((int)ww, (int)hh, color == 6 ? 4 : 3);
            }
            else if (type == "IDAT") idat.Write(b, body, (int)len);
            else if (type == "IEND") break;
            at += 12 + (int)len;
        }
        if (w <= 0 || channels <= 0 || idat.Length <= 6) return null;
        int stride = w * channels;
        long need = (long)h * (stride + 1);
        var rows = new byte[need];
        idat.Position = 0;
        using (var z = new ZLibStream(idat, CompressionMode.Decompress, leaveOpen: true))
        {
            int got = 0;
            while (got < need)
            {
                int n = z.Read(rows, got, (int)(need - got));
                if (n <= 0) return null;
                got += n;
            }
        }
        var o = new byte[w * h * 4];
        var prev = new byte[stride];
        var cur = new byte[stride];
        for (int y = 0; y < h; y++)
        {
            int row = y * (stride + 1);
            byte filter = rows[row];
            for (int x = 0; x < stride; x++)
            {
                int v = rows[row + 1 + x];
                int a = x >= channels ? cur[x - channels] : 0;
                int up = prev[x];
                int c = x >= channels ? prev[x - channels] : 0;
                int p;
                switch (filter)
                {
                    case 0: p = 0; break;
                    case 1: p = a; break;
                    case 2: p = up; break;
                    case 3: p = (a + up) / 2; break;
                    case 4:
                        int bs = a + up - c;
                        int pa = Math.Abs(bs - a), pb = Math.Abs(bs - up), pc = Math.Abs(bs - c);
                        p = pa <= pb && pa <= pc ? a : pb <= pc ? up : c;
                        break;
                    default: return null;
                }
                cur[x] = unchecked((byte)(v + p));
            }
            for (int x = 0; x < w; x++)
            {
                int q = (y * w + x) * 4;
                o[q] = cur[x * channels];
                o[q + 1] = cur[x * channels + 1];
                o[q + 2] = cur[x * channels + 2];
                o[q + 3] = channels == 4 ? cur[x * channels + 3] : (byte)255;
            }
            (prev, cur) = (cur, prev);
        }
        return (w, h, o);
    }
}
