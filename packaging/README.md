# Releases and install images

Scripts that build PlumCraft's install images. Each image holds the editor, the `plumcraft`
command line and the text, array, audio and craft engines. It is the way to get the audio engine
without a checkout, as `plumcraft-audio` isn't on crates.io.

| Script | Runs on | Makes |
|---|---|---|
| `macos.sh` | macOS | `PlumCraft-VERSION-macos-ARCH.dmg` |
| `linux.sh` | Linux | `plumcraft-VERSION-linux-ARCH.tar.gz`, `.deb` |
| `windows.sh` | Windows, under Git for Windows' bash | The earlier egui Windows installer, no longer part of a release: `PlumCraft-VERSION-windows-x86_64-setup.exe`, `plumcraft-VERSION-windows-x86_64.zip` |
| `windows-plummer.sh` | Windows, under Git for Windows' bash | Windows' release image, Plummer (the native shell, `native/windows`): `Plummer-VERSION-windows-x86_64-setup.exe`, `Plummer-VERSION-windows-x86_64.zip` |
| `release.sh` | macOS or Linux | The gate, this machine's images (on a Mac, both DMGs: `arm64` and `x86_64`), a Linux and a Windows host's if named, `SHA256SUMS`, and a GitHub release if asked |

All of them write to `dist/`. Each script's header lists its options.

## macOS

`macos.sh` signs with the keychain's first Developer ID Application identity, or ad hoc without
one. To notarize, store credentials once and name the profile:

```sh
xcrun notarytool store-credentials plumcraft --apple-id YOU --team-id TEAM
NOTARY_PROFILE=plumcraft packaging/macos.sh
```

An image that isn't notarized makes Gatekeeper warn whoever downloads it.

It builds for the Mac it runs on. For an Intel image on Apple silicon, add the target once and name
it:

```sh
rustup target add x86_64-apple-darwin
CARGO_BUILD_TARGET=x86_64-apple-darwin packaging/macos.sh
```

`release.sh` builds both, `PlumCraft-VERSION-macos-arm64.dmg` and `PlumCraft-VERSION-macos-x86_64.dmg`,
so it needs both targets (`rustup target add aarch64-apple-darwin x86_64-apple-darwin`) and says so
before building. `macos.sh` checks with `lipo` that every binary is the image's architecture, and
runs the CLI of the other one when Rosetta 2 is installed; without it, the Intel image is built but
not run, and needs an Intel Mac to check.

## Linux

Install a Rust toolchain, `pkg-config` and ALSA's headers (Debian: `libasound2-dev`). The `.deb`
needs `dpkg-deb`, and is skipped with a warning without it.

## Windows: Plummer

The maintainer: "Only build egui for the Linux version. Windows is C# only." Windows' release image
is Plummer, the native shell (C#, WinUI 3, `native/windows`), from `windows-plummer.sh`; the egui
editor is built for Linux only.

Install the MSVC Rust toolchain with `x86_64-pc-windows-msvc`, the .NET 10 SDK (`DOTNET=` if
`dotnet` isn't on PATH), uv and Inno Setup 6, and clone with real links (`git clone -c
core.symlinks=true …`). Then, in Git for Windows' bash, `packaging/windows-plummer.sh`. It builds
the core as a DLL (`plumcraft-ffi`) and the engine programs the Mac app carries (text, array, audio,
craft), release with no debug info, publishes the app Release and self-contained for `win-x64` (the
.NET runtime and the Windows App SDK in its folder) with the workspace version, and lays out one
folder, `Plummer\`: `Plummer.exe` and its files, `plumcraft_ffi.dll` and the four
`plumcraft-*-engine.exe` beside it, where the core looks for them, and `licences\`. It checks that
those programs are x86-64 and that `Plummer.exe` carries the version. Without Inno Setup it makes
the zip only, with a warning.

The installer (`plummer.iss`) installs for the user by default, with no administrator needed, or
for everyone if chosen, into a `Plummer` folder of its own: its own AppId, so it and the egui
editor's can be installed side by side. It adds a Start menu entry, optionally a desktop icon, and
opens `.plum` graphs with Plummer (a task, on by default; Plummer opens each file named on its
command line in a window). The uninstaller removes all of them. `licences\THIRD-PARTY.txt` holds the
Rust crates' licences (`third_party.py`) and the NuGet packages' (`nuget_notices.py`: the .NET
runtime, the Windows App SDK, Win2D and the rest, each package's own texts); the Windows App SDK's
and Win2D's terms are also in `licences\` as the core's acknowledgements carry them. Neither the
installer nor Plummer is signed yet, so SmartScreen warns whoever downloads them.

A silent install for one user, with no shortcuts and no file type (as the checks use):
`Plummer-VERSION-windows-x86_64-setup.exe /VERYSILENT /CURRENTUSER /DIR=FOLDER /NOICONS /TASKS=""`.

## Windows: the earlier egui installer

No longer part of a release. Install the MSVC Rust toolchain, uv and Inno Setup 6 (`winget install JRSoftware.InnoSetup`), and
clone with real links (`git clone -c core.symlinks=true …`, `docs/guide.md`). Then, in Git for
Windows' bash, `packaging/windows.sh`. Without Inno Setup it makes the zip only, with a warning.

The installer (`plumcraft.iss`) installs for the user by default, with no administrator needed,
or for everyone if chosen. It adds a Start menu entry, and optionally a desktop icon and the
folder on PATH for the `plumcraft` command line. The uninstaller removes all three. Neither the
installer nor the programs are signed yet, so SmartScreen warns whoever downloads them.

A release build of the editor is a windowed app, so it opens no console. Its output goes nowhere,
so `plumcraft-editor run FILE` prints nothing on Windows; use the `plumcraft` command line.

## Licences

Each image carries `THIRD-PARTY.txt`, made by `third_party.py`, with the licences of every crate in
the binaries and of what those crates bundle. Some crates keep their licence at their repository's
root, so `collect_licences.py` fetches those into `licences/`, which is tracked so a release build
stays offline. Run it when dependencies change:

```sh
python3 packaging/collect_licences.py
```

It fails if a crate has no licence text and isn't on its `NONE_PUBLISHED` list.

## Making a release

Bump `version` under `[workspace.package]` and merge it, then, from a clean `main`:

```sh
packaging/release.sh --linux-host HOST --windows-host HOST [--windows-jump JUMP] --upload
```

Without `--upload`, nothing leaves the machine. With it, the script pushes the tag `plumcraft-vVERSION`
and makes a draft GitHub release to read over. `--publish` skips the draft. `--linux-host` needs
a Rust toolchain and the Linux packages above on that host, and `--windows-host` what Windows
needs above, with OpenSSH. `--windows-jump` reaches a Windows VM through the machine that hosts
it: for one on a Linux host, `--windows-host $WINDOWS_HOST --windows-jump $LINUX_HOST`.

Crates and the Python SDK release separately. `vVERSION` tags are the SDK's.
