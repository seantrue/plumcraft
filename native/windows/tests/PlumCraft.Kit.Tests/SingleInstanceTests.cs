// One Plummer per person and data folder (note 24 section 27, decision 9A): a later launch's graphs go to
// the app already serving the pipe.

using PlumCraft.Core;
using Xunit;

namespace PlumCraft.Kit.Tests;

public class SingleInstanceTests
{
    [Fact]
    public void ALaterLaunchHandsItsGraphsToTheRunningApp()
    {
        var name = SingleInstance.PipeName("PlummerTest", Path.Combine(Path.GetTempPath(), Guid.NewGuid().ToString("N")));
        Assert.False(SingleInstance.TryHandOff(name, ["C:\\none.plum"], 200), "nothing serves it yet");
        var got = new System.Collections.Concurrent.BlockingCollection<string[]>();
        using (SingleInstance.Serve(name, got.Add))
        {
            Assert.True(SingleInstance.TryHandOff(name, [@"C:\graphs\a b.plum", @"C:\graphs\ünï.json"], 2000));
            Assert.True(got.TryTake(out var first, 5000));
            Assert.Equal([@"C:\graphs\a b.plum", @"C:\graphs\ünï.json"], first);
            // a launch with nothing to open: the app comes forward
            Assert.True(SingleInstance.TryHandOff(name, [], 2000));
            Assert.True(got.TryTake(out var second, 5000));
            Assert.Empty(second);
        }
    }

    [Fact]
    public void AnotherDataFolderIsAnotherApp()
    {
        Assert.Equal(SingleInstance.PipeName("Plummer", @"C:\a\Plummer"), SingleInstance.PipeName("Plummer", @"c:\A\Plummer\"));
        Assert.NotEqual(SingleInstance.PipeName("Plummer", @"C:\a\Plummer"), SingleInstance.PipeName("Plummer", @"C:\b\Plummer"));
        Assert.Empty(SingleInstance.Decode("not json"));
        Assert.Empty(SingleInstance.Decode(null));
    }
}
