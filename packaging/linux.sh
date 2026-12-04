#!/usr/bin/env bash
# Build Plummer for Linux (the egui editor, decision 7A of note 24 section 27): a tarball and a .deb
# for this machine's architecture, into dist/. The .deb registers the `.plum` type
# (application/x-plumcraft-graph) with its icon and opens it with Plummer; the tarball carries the
# same files under share/ for a hand install.
#
#   packaging/linux.sh
#
# Needs a Rust toolchain, pkg-config and ALSA's headers (Debian: libasound2-dev). The .deb needs
# dpkg-deb, and is skipped with a warning without it.
#
# SKIP_BUILD=1       use the binaries already in target/release.
# STAGE_ONLY=1       lay the images out in dist/stage-linux and stop; any OS, for checking them.

source "$(dirname "${BASH_SOURCE[0]}")/common.sh"

if [[ $(uname -s) != Linux && -z ${STAGE_ONLY:-} ]]; then
    echo "linux.sh runs on Linux" >&2
    exit 2
fi

VERSION=$(version)
ARCH=$(uname -m)
STAGE="$DIST/stage-linux"
NAME="plummer-$VERSION-linux-$ARCH"

[[ -n ${SKIP_BUILD:-} ]] || build_binaries

rm -rf "$STAGE"
mkdir -p "$STAGE"

# Links on PATH: `plummer` (the application), `plumcraft-editor` (the same program, its own name)
# and `plumcraft` (the command line); the editor finds its engines beside its real path. The desktop
# entry's ID is the window's app id, `plumcraft-editor`, so the desktop matches the two.
install_tree() {
    local prefix=$1 icons=$1/share/icons/hicolor
    mkdir -p "$prefix/lib/plummer" "$prefix/bin" "$prefix/share/applications" "$prefix/share/mime/packages" \
        "$icons/1024x1024/apps" "$icons/256x256/apps" "$icons/256x256/mimetypes" "$prefix/share/doc/plummer"
    copy_binaries "$prefix/lib/plummer"
    ln -s ../lib/plummer/plumcraft-editor "$prefix/bin/plummer"
    ln -s ../lib/plummer/plumcraft-editor "$prefix/bin/plumcraft-editor"
    ln -s ../lib/plummer/plumcraft "$prefix/bin/plumcraft"
    cp "$ROOT/packaging/plumcraft-editor.desktop" "$prefix/share/applications/plumcraft-editor.desktop"
    cp "$ROOT/packaging/plummer-mime.xml" "$prefix/share/mime/packages/plummer.xml"
    cp "$ROOT/assets/app-icon/plumcraft.png" "$icons/1024x1024/apps/plummer.png"
    cp "$ROOT/assets/app-icon/plummer-256.png" "$icons/256x256/apps/plummer.png"
    cp "$ROOT/assets/app-icon/plummer-graph.png" "$icons/256x256/mimetypes/application-x-plumcraft-graph.png"
    write_licences "$prefix/share/doc/plummer"
}

# Unpacks and runs from anywhere: bin/plumcraft-editor.
make_tarball() {
    mkdir -p "$STAGE/tarball"
    install_tree "$STAGE/tarball/$NAME"
}

make_deb() {
    local deb_arch root="$STAGE/deb"
    deb_arch=$(dpkg --print-architecture 2>/dev/null || echo "$ARCH")
    mkdir -p "$root/DEBIAN"
    install_tree "$root/usr"
    cat >"$root/DEBIAN/control" <<CONTROL
Package: plummer
Version: $VERSION
Section: graphics
Priority: optional
Architecture: $deb_arch
Depends: libc6, libgcc-s1, libasound2 | libasound2t64
Recommends: libvulkan1, libxkbcommon-x11-0, libwayland-client0, shared-mime-info, desktop-file-utils
Conflicts: plumcraft
Replaces: plumcraft
Maintainer: Sean D. True
Homepage: https://github.com/seantrue/plumcraft
Description: Plummer, a node-flow editor with interchangeable engines
 Plummer is PlumCraft's node-flow editor. Engines run compiled in, as separate
 processes or over HTTP. This package has the editor, the command line and the
 text, array, audio and craft engines, and opens .plum graphs. It replaces the
 earlier plumcraft package.
CONTROL
}

make_tarball
make_deb

if [[ -n ${STAGE_ONLY:-} ]]; then
    echo "$STAGE"
    exit 0
fi

tar -C "$STAGE/tarball" -czf "$DIST/$NAME.tar.gz" "$NAME"
echo "$DIST/$NAME.tar.gz"

if command -v dpkg-deb >/dev/null; then
    dpkg-deb --root-owner-group --build "$STAGE/deb" "$DIST/$NAME.deb" >/dev/null
    echo "$DIST/$NAME.deb"
else
    echo "warning: no dpkg-deb, so no .deb" >&2
fi

rm -rf "$STAGE"
