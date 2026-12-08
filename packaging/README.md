# Releases and install images

Scripts that build PlumCraft's install images. The maintainer: "Only build egui for the Linux
version. Windows is C# only." So the egui editor's image is built for Linux only, and holds the
editor, the `plumcraft` command line and the text, array, audio and craft engines (the way to get
the audio engine without a checkout, as `plumcraft-audio` isn't on crates.io). Windows' image is
Plummer, the native shell (C#, WinUI 3, `native/windows`), with the core and the same four engines.
The Mac's release is the native app's, `native/apple/release.sh`: no egui image is built for the Mac.

| Script | Runs on | Makes |
|---|---|---|
| `linux.sh` | Linux | Plummer for Linux (the egui editor): `plummer-VERSION-linux-ARCH.tar.gz`, `.deb` |
| `windows-plummer.sh` | Windows, under Git for Windows' bash | Plummer: `Plummer-VERSION-windows-x86_64-setup.exe`, `Plummer-VERSION-windows-x86_64.zip` |
| `release.sh` | Linux, or macOS with a host named | The gate, a Linux machine's images (this one's, or `--linux-host`'s), Plummer from a Windows host if named, `SHA256SUMS`, and a GitHub release if asked |

All of them write to `dist/`. Each script's header lists its options.

## Linux: Plummer

Install a Rust toolchain, `pkg-config` and ALSA's headers (Debian: `libasound2-dev`). The `.deb`
needs `dpkg-deb`, and is skipped with a warning without it.

On Linux the egui editor is **Plummer** (the maintainer's decision 7A, note 24 section 27), with the
Mac's and Windows' plums icon. The package `plummer` installs the programs into `/usr/lib/plummer`,
puts `plummer`, `plumcraft-editor` and `plumcraft` on PATH, and registers the `.plum` type: a desktop
entry (`plumcraft-editor.desktop`: its ID is the window's app id, so the desktop matches the window to
it; it opens `.plum` files with Plummer), the shared-mime-info type `application/x-plumcraft-graph`
(`plummer-mime.xml`, as the Mac declares it) and the graph's document icon. Debian's triggers update
the MIME and desktop databases. It conflicts with and replaces the earlier `plumcraft` package. The
tarball has the same files under `share/`; copy them into `~/.local/share` and run
`update-mime-database ~/.local/share/mime` for a hand install.

## Windows: Plummer

Install the MSVC Rust toolchain with `x86_64-pc-windows-msvc`, the .NET 10 SDK (`DOTNET=` if
`dotnet` isn't on PATH), uv and Inno Setup 6, and clone the repository (shared files are copies, not links, so no
`core.symlinks` is needed). Then, in Git for Windows' bash, `packaging/windows-plummer.sh`. It builds
the core as a DLL (`plumcraft-ffi`) and the engine programs the Mac app carries (text, array, audio,
craft), release with no debug info, publishes the app Release and self-contained for `win-x64` (the
.NET runtime and the Windows App SDK in its folder) with the workspace version, and lays out one
folder, `Plummer\`: `Plummer.exe` and its files, `plumcraft_ffi.dll` and the four
`plumcraft-*-engine.exe` beside it, where the core looks for them, and `licences\`. It checks that
those programs are x86-64 and that `Plummer.exe` carries the version. Without Inno Setup it makes
the zip only, with a warning.

The installer (`plummer.iss`) installs for the user by default, with no administrator needed, or
for everyone if chosen, into a `Plummer` folder of its own, with an AppId of its own (not the earlier
egui Windows installer's, so a machine that has that one keeps it). It adds a Start menu entry, optionally a desktop icon, and
opens `.plum` graphs with Plummer (a task, on by default; Plummer opens each file named on its
command line in a window). The uninstaller removes all of them. `licences\THIRD-PARTY.txt` holds the
Rust crates' licences (`third_party.py`) and the NuGet packages' (`nuget_notices.py`: the .NET
runtime, the Windows App SDK, Win2D and the rest, each package's own texts); the Windows App SDK's
and Win2D's terms are also in `licences\` as the core's acknowledgements carry them. Neither the
installer nor Plummer is signed yet, so SmartScreen warns whoever downloads them.

A silent install for one user, with no shortcuts and no file type (as the checks use):
`Plummer-VERSION-windows-x86_64-setup.exe /VERYSILENT /CURRENTUSER /DIR=FOLDER /NOICONS /TASKS=""`.

## Licences

Each image carries `THIRD-PARTY.txt`, made by `third_party.py`, with the licences of every crate in
the binaries and of what those crates bundle. Some crates keep their licence at their repository's
root, so `collect_licences.py` fetches those into `licences/`, which is tracked so a release build
stays offline. Run it when dependencies change:

```sh
python3 packaging/collect_licences.py
```

It fails if a crate has no licence text and isn't on its `NONE_PUBLISHED` list. Plummer's image
also carries the NuGet packages' texts (`nuget_notices.py`, above).

## Making a release

Bump `version` under `[workspace.package]` and merge it, then, from a clean `main`:

```sh
packaging/release.sh [--linux-host HOST] --windows-host HOST [--windows-jump JUMP] --upload
```

On Linux the egui images are this machine's; on a Mac, name `--linux-host` for them (the Mac builds
none). The Windows host builds Plummer with `windows-plummer.sh` from a copy of HEAD sent over ssh,
and the zip and installer are fetched back. The Mac and iPad apps are `native/apple/release.sh`'s.

Without `--upload`, nothing leaves the machine. With it, the script pushes the tag `plumcraft-vVERSION`
and makes a draft GitHub release to read over. `--publish` skips the draft. `--linux-host` needs
a Rust toolchain and the Linux packages above on that host, and `--windows-host` what Windows
needs above, with OpenSSH. `--windows-jump` reaches a Windows VM through the machine that hosts
it: for one on a Linux host, `--windows-host $WINDOWS_HOST --windows-jump $LINUX_HOST`.

Crates and the Python SDK release separately. `vVERSION` tags are the SDK's.
