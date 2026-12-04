// The shared store's folder (note 24 section 27, as the Mac shell resolves it): COMMONKIT_STORE_ROOT,
// else --store-root, else the preferences' store_root, else commonkit's default; a config with no
// StoreRoot keeps its store under its own folder (a scripted launch, these tests).

using PlumCraft.Core;
using Xunit;

namespace PlumCraft.Kit.Tests;

public class StoreRoot
{
    [Fact]
    public void TheEnvironmentThenTheFlagThenThePreferenceThenCommonkitsDefault()
    {
        Assert.Equal(@"C:\env", ShellConfig.ResolveSharedStore(@"C:\env", @"C:\flag", @"C:\pref"));
        Assert.Equal(@"C:\flag", ShellConfig.ResolveSharedStore(null, @"C:\flag", @"C:\pref"));
        Assert.Equal(@"C:\flag", ShellConfig.ResolveSharedStore("  ", @"C:\flag", @"C:\pref"));
        Assert.Equal(@"C:\pref", ShellConfig.ResolveSharedStore(null, null, @"C:\pref"));
        Assert.Equal(ShellConfig.SharedStoreDefault(), ShellConfig.ResolveSharedStore(null, null, null));
        Assert.EndsWith(Path.Combine("commonkit", "store"), ShellConfig.SharedStoreDefault());
        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        Assert.Equal(Path.Combine(home, "stores"), ShellConfig.ResolveSharedStore(null, null, "~/stores"));
    }

    [Fact]
    public void AConfigWithNoStoreRootKeepsItsStoreInItsOwnFolder()
    {
        var root = Path.Combine(Path.GetTempPath(), "plum-store-root-test");
        var own = new ShellConfig { Root = root };
        Assert.Equal(Path.Combine(root, "store"), own.Store);
        Assert.Equal(own.Store, own.ToJson()["store_root"]!.GetValue<string>());
        var shared = new ShellConfig { Root = root, StoreRoot = @"C:\shared" };
        Assert.Equal(@"C:\shared", shared.ToJson()["store_root"]!.GetValue<string>());
        Assert.Equal(@"C:\shared", shared.ToJson()["dirs"]!["store"]!.GetValue<string>());
    }
}
