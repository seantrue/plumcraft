// B159 on Windows: a pop-out picture's zoom and view kept in the picture's own terms (PictureZoom), the same
// rule as the Swift kit's: a zoom ask applied once, Fit and 1:1 forgetting it, the view held inside the
// picture, the same centre for an item of another size.

using System.Text.Json;
using Xunit;

namespace PlumCraft.Kit.Tests;

public class PictureZoomTests
{
    static JsonElement J(string s) => JsonDocument.Parse(s).RootElement.Clone();
    static readonly PictureZoom Now = new(0.5, 0.5, 0.5);

    [Fact]
    public void FitIsUnknownUntilTheViewHasASizeAndAtMostEight()
    {
        Assert.Null(PictureZoom.Fit(0, 300, 100, 100));
        Assert.Equal(2, PictureZoom.Fit(400, 200, 100, 100));
        Assert.Equal(8, PictureZoom.Fit(4000, 4000, 10, 10));
    }

    [Fact]
    public void FitAndOneToOneForgetWhatWasKept()
    {
        Assert.Null(PictureZoom.Asked(J("""{"seq": 1, "to": "fit"}"""), Now, 1, 100, 100));
        Assert.Null(PictureZoom.Asked(J("""{"seq": 2, "to": "1:1"}"""), Now, 1, 100, 100));
    }

    [Fact]
    public void InOutAndANumberSetTheScaleAndAtTheCentre()
    {
        Assert.Equal(1, PictureZoom.Asked(J("""{"to": "in"}"""), Now, 1, 100, 100)!.Value.Scale);
        Assert.Equal(0.25, PictureZoom.Asked(J("""{"to": "out"}"""), Now, 1, 100, 100)!.Value.Scale);
        // a number is screen pixels per value pixel: at 150% display scaling, 3 is 2 DIPs a pixel
        var z = PictureZoom.Asked(J("""{"to": 3, "at": [19.5, 79.5]}"""), Now, 1.5, 200, 100)!.Value;
        Assert.Equal(2, z.Scale, 6);
        Assert.Equal(0.4, z.Cx, 6);
        Assert.Equal(0.2, z.Cy, 6);
        Assert.Equal(PictureZoom.MaxScale, PictureZoom.Asked(J("""{"to": 9999}"""), Now, 1, 100, 100)!.Value.Scale);
    }

    [Fact]
    public void TheOffsetHoldsTheViewInsideThePictureAndShownReadsItBack()
    {
        var z = new PictureZoom(4, 0.5, 0.95);
        // a 100 x 100 picture at 4 is 400 x 400; a 200 x 100 view about (200, 380) is held at the bottom edge
        var (ox, oy) = z.Offset(200, 100, 100, 100);
        Assert.Equal(100, ox, 6);
        Assert.Equal(300, oy, 6);
        var back = PictureZoom.Shown(4, ox, oy, 200, 100, 100, 100);
        Assert.Equal(0.5, back.Cx, 6);
        Assert.Equal(0.875, back.Cy, 6);
        // smaller than the view: no offset, the centre is the middle
        Assert.Equal((0.0, 0.0), new PictureZoom(1, 0.1, 0.9).Offset(500, 500, 100, 100));
        Assert.Equal(0.5, PictureZoom.Shown(1, 0, 0, 500, 500, 100, 100).Cx);
    }

    [Fact]
    public void AnItemOfAnotherSizeKeepsTheScaleAndTheRelativeCentre()
    {
        var z = new PictureZoom(2, 0.25, 0.75);
        var (ax, ay) = z.Offset(100, 100, 400, 400);
        var (bx, by) = z.Offset(100, 100, 800, 200);
        Assert.Equal(PictureZoom.Shown(2, ax, ay, 100, 100, 400, 400).Cx, PictureZoom.Shown(2, bx, by, 100, 100, 800, 200).Cx, 6);
        Assert.Equal(0.75, PictureZoom.Shown(2, bx, by, 100, 100, 800, 200).Cy, 6);
    }
}
