#!/usr/bin/env bash
# Build Plummer for Windows x86-64 (the native shell, C# and WinUI 3, native/windows): a zip and an
# installer, into dist/. Runs under Git for Windows' bash on Windows:
#
#   "C:\Program Files\Git\bin\bash.exe" packaging/windows-plummer.sh
#
# From a git clone made with symbolic links (`git clone -c core.symlinks=true`, which needs Developer
# Mode or the right to make links): the engines' build scripts include a linked `digest.rs`, and About
# reads the commit from git (B193); a copy without git says "unknown" there.
#
# Needs the MSVC Rust toolchain with x86_64-pc-windows-msvc, the .NET 10 SDK, uv (for a Python to
# write THIRD-PARTY.txt; or set PYTHON) and Inno Setup 6 (`winget install JRSoftware.InnoSetup`).
# What it builds: the core as a DLL (plumcraft-ffi) and the engine programs the Mac app carries
# (text, array, audio, craft), release with no debug info; then the app, published Release,
# self-contained for win-x64, with the workspace version stamped in. Everything goes in one folder:
# the core finds the engine programs beside the program that loaded it, Plummer.exe. The command
# line (`plumcraft`, apps/plumcraft-cli: no egui, no window) goes beside them, as plumcraft.exe, and
# finds the text engine there too; the installer doesn't put it on PATH.
#
# DOTNET=PATH        the dotnet to use, if `dotnet` isn't on PATH.
# ISCC=PATH          Inno Setup's compiler, if it isn't in one of its usual places.
# SKIP_BUILD=1       use the Rust binaries already built (target/x86_64-pc-windows-msvc/release).
# STAGE_ONLY=1       lay the folder out in dist/stage-windows-plummer and stop.

caller_python=${PYTHON:-}
# cargo's target, named so common.sh's RELEASE is its folder (Directory.Build.props looks there too)
export CARGO_BUILD_TARGET=${CARGO_BUILD_TARGET:-x86_64-pc-windows-msvc}
source "$(dirname "${BASH_SOURCE[0]}")/common.sh"

case $(uname -s) in
    MINGW* | MSYS* | CYGWIN*) ;;
    *) echo "windows-plummer.sh runs under Git for Windows' bash" >&2; exit 2 ;;
esac
[[ $CARGO_BUILD_TARGET == x86_64-pc-windows-msvc ]] || { echo "Plummer's Windows image is x86-64: CARGO_BUILD_TARGET=$CARGO_BUILD_TARGET" >&2; exit 2; }

VERSION=$(version)
STAGE="$DIST/stage-windows-plummer"
NAME="Plummer-$VERSION-windows-x86_64"
APPDIR="$STAGE/Plummer"
APP_PROJECT="$ROOT/native/windows/src/PlumCraft.App/PlumCraft.App.csproj"
# What the app's folder holds of Rust: the core it loads, the engines it can start as processes and
# the command line.
PLUMMER_CRATES=(plumcraft-ffi plumcraft-text plumcraft-array plumcraft-audio plumcraft-craft plumcraft)
ENGINES=(plumcraft-text-engine plumcraft-array-engine plumcraft-audio-engine plumcraft-craft-engine)
PROGRAMS=("${ENGINES[@]}" plumcraft)

if [[ -z $caller_python ]]; then
    PYTHON=$(uv python find 2>/dev/null) || { echo "no Python: install uv, then 'uv python install'" >&2; exit 2; }
fi
DOTNET=${DOTNET:-$(command -v dotnet || true)}
[[ -n $DOTNET ]] || { echo "no dotnet: install the .NET 10 SDK or set DOTNET" >&2; exit 2; }

iscc=${ISCC:-}
if [[ -z $iscc ]]; then
    for c in "${LOCALAPPDATA:-}/Programs/Inno Setup 6/ISCC.exe" "/c/Program Files (x86)/Inno Setup 6/ISCC.exe" "/c/Program Files/Inno Setup 6/ISCC.exe"; do
        [[ -f $(cygpath -u "$c" 2>/dev/null || echo "$c") ]] && { iscc=$(cygpath -u "$c"); break; }
    done
fi

# The machine type in a PE file's header (8664 for x86-64), as four hex digits.
pe_machine() {
    local pe
    pe=$(od -An -tu4 -j60 -N4 "$1" | tr -d ' ')
    od -An -tx2 -j$((pe + 4)) -N2 "$1" | tr -d ' '
}

if [[ -z ${SKIP_BUILD:-} ]]; then
    args=(build --release --locked)
    for crate in "${PLUMMER_CRATES[@]}"; do args+=(-p "$crate"); done
    (cd "$ROOT" && CARGO_PROFILE_RELEASE_DEBUG=0 cargo "${args[@]}")
fi
for f in plumcraft_ffi.dll "${PROGRAMS[@]/%/.exe}"; do
    [[ -f $RELEASE/$f ]] || { echo "missing $RELEASE/$f" >&2; exit 1; }
done

rm -rf "$STAGE"
mkdir -p "$APPDIR"
# The app, self-contained (the .NET runtime and the Windows App SDK in its folder), unpackaged. Its
# project copies the core DLL and the engine programs from PlumFfiDir beside Plummer.exe; the
# version is the workspace's (the About box and app.about report it).
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1
"$DOTNET" publish "$(cygpath -w "$APP_PROJECT")" -c Release -nologo -v q -p:Platform=x64 -r win-x64 --self-contained true \
    "-p:Version=$VERSION" "-p:PlumFfiDir=$(cygpath -w "$RELEASE")" -o "$(cygpath -w "$APPDIR")"
# Where the core looks for them, whatever the project copied, and the command line.
cp "$RELEASE/plumcraft_ffi.dll" "$APPDIR/"
for e in "${PROGRAMS[@]}"; do cp "$RELEASE/$e.exe" "$APPDIR/"; done
cp "$ROOT/assets/app-icon/plumcraft.ico" "$APPDIR/plummer.ico"
cp "$ROOT/assets/doc-icon/plum-document.ico" "$APPDIR/plum-document.ico"

# Every program in it is x86-64, and the app carries the version.
for f in Plummer.exe plumcraft_ffi.dll "${PROGRAMS[@]/%/.exe}"; do
    f="$APPDIR/$f"
    m=$(pe_machine "$f")
    [[ $m == 8664 ]] || { echo "$f is machine $m, not x86-64 (8664)" >&2; exit 1; }
done
stamped=$(powershell -NoProfile -Command "(Get-Item '$(cygpath -w "$APPDIR/Plummer.exe")').VersionInfo.FileVersion")
[[ ${stamped%$'\r'} == "$VERSION".* || ${stamped%$'\r'} == "$VERSION" ]] || { echo "Plummer.exe is version '$stamped', not $VERSION" >&2; exit 1; }

# The licences: PlumCraft's, the Rust crates' in the core and the engines, what the core's own
# acknowledgements name for Windows, and the NuGet packages the folder carries (the .NET runtime, the
# Windows App SDK, Win2D, WebView2's interop and the rest), each package's own texts.
mkdir -p "$APPDIR/licences"
cp "$ROOT/LICENSE-MIT" "$ROOT/LICENSE-APACHE" "$APPDIR/licences/"
cp "$ROOT"/crates/editor-core/acknowledgements/other/*.txt "$APPDIR/licences/"
{
    "$PYTHON" "$ROOT/packaging/third_party.py" "$ROOT" "${PLUMMER_CRATES[@]}"
    echo
    "$PYTHON" "$ROOT/packaging/nuget_notices.py" "$ROOT/native/windows/src/PlumCraft.App/obj/project.assets.json" "$APPDIR" "$ROOT"
} >"$APPDIR/licences/THIRD-PARTY.txt"

if [[ -n ${STAGE_ONLY:-} ]]; then
    echo "$STAGE"
    exit 0
fi

# The zip unpacks and runs from anywhere: Plummer\Plummer.exe.
rm -f "$DIST/$NAME.zip"
powershell -NoProfile -Command "Compress-Archive -Path '$(cygpath -w "$APPDIR")' -DestinationPath '$(cygpath -w "$DIST/$NAME.zip")'"
echo "$DIST/$NAME.zip"

if [[ -n $iscc ]]; then
    # MSYS2_ARG_CONV_EXCL: Git Bash would otherwise rewrite /Q and /D... into paths
    MSYS2_ARG_CONV_EXCL='*' "$iscc" /Q "/DVersion=$VERSION" "/DStage=$(cygpath -w "$APPDIR")" "/DOutputDir=$(cygpath -w "$DIST")" "$(cygpath -w "$ROOT/packaging/plummer.iss")"
    echo "$DIST/$NAME-setup.exe"
else
    echo "warning: no Inno Setup (ISCC.exe), so no installer: winget install JRSoftware.InnoSetup" >&2
fi

rm -rf "$STAGE"
