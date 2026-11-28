#!/usr/bin/env bash
# Run the gate, build this machine's images (on Linux, the egui editor's), and optionally a Linux and a
# Windows host's, then write checksums. Nothing leaves this machine without --upload.
#
# The maintainer: "Only build egui for the Linux version. Windows is C# only." The egui editor is
# built for Linux only (linux.sh); Windows' image is Plummer, the native shell (windows-plummer.sh);
# the Mac's release is the native app's, native/apple/release.sh, so on a Mac this builds no image of
# its own and needs --linux-host or --windows-host.
#
#   packaging/release.sh [--linux-host HOST] [--windows-host HOST [--windows-jump JUMP]]
#                        [--skip-gate] [--upload] [--publish]
#
# --linux-host HOST  also build on HOST over ssh, from a `git archive` of HEAD.
# --windows-host HOST  also build Plummer on Windows HOST (OpenSSH, PowerShell, Git for Windows, Rust
#                    with x86_64-pc-windows-msvc, the .NET 10 SDK, uv, Inno Setup) the same way, with
#                    packaging/windows-plummer.sh. --windows-jump JUMP reaches it through JUMP (ssh
#                    JUMP, then ssh HOST from there), for a VM only its host can reach.
# --skip-gate        don't run the tests first.
# --upload           push the tag plumcraft-vVERSION and make a draft GitHub release with the images.
#                    When the tag is there already (the crates went out first), the images go on
#                    its release (made if missing; files of the same name replaced), as long as
#                    nothing built has changed since the tag: only docs, packaging/ and .github/.
#                    So installers for released crates need no version bump, PR or CI run.
# --publish          with --upload, publish it instead of leaving a draft.
#
# The tag is plumcraft-vVERSION (as commonkit-v and npexact-v name their crates): it marks the
# app release and the crates published from the same commit. vVERSION tags are the Python SDK's,
# which has its own version. Releases up to 0.2.2 were tagged app-vVERSION.

source "$(dirname "${BASH_SOURCE[0]}")/common.sh"

linux_host='' windows_host='' windows_jump='' gate=yes upload='' publish=''
while [[ $# -gt 0 ]]; do
    case $1 in
        --linux-host) linux_host=${2:?--linux-host needs a host}; shift ;;
        --skip-gate) gate='' ;;
        --upload) upload=yes ;;
        --publish) publish=yes ;;
        --windows-host) windows_host=${2:?--windows-host needs a host}; shift ;;
        --windows-jump) windows_jump=${2:?--windows-jump needs a host}; shift ;;
        *) sed -n '2,16p' "${BASH_SOURCE[0]}" >&2; exit 2 ;;
    esac
    shift
done
[[ -z $publish || -n $upload ]] || { echo "--publish needs --upload" >&2; exit 2; }

cd "$ROOT" || exit 2
VERSION=$(version)
TAG="plumcraft-v$VERSION"

[[ -z $(git status --porcelain) ]] || { echo "commit or stash first: the working tree is dirty" >&2; exit 2; }
if [[ -n $upload ]]; then
    git fetch -q origin
    [[ $(git rev-parse HEAD) == $(git rev-parse origin/main) ]] || { echo "--upload releases origin/main: HEAD isn't it" >&2; exit 2; }
    git fetch -q origin "refs/tags/$TAG:refs/tags/$TAG" 2>/dev/null || true
    tagged=''
    if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
        # The tag is there (the crates went out from it): the images may join its release when
        # nothing that goes into them has changed since.
        built=$(git diff --name-only "$TAG" HEAD | grep -vE '^(docs/|packaging/|\.github/|[^/]+\.md$)' || true)
        [[ -z $built ]] || { printf '%s exists, and these changed since it:\n%s\nbump the workspace version\n' "$TAG" "$built" >&2; exit 2; }
        tagged=yes
    fi
fi

if [[ -n $gate ]]; then
    cargo test --all-features
    cargo clippy --all-targets --all-features -- -D warnings
    cargo fmt --all --check
    (cd python && uv run pytest && uv run ruff check .)
fi

# On a Mac there is nothing to build here: the Mac's release is native/apple/release.sh.
if [[ $(uname -s) == Darwin && -z $linux_host && -z $windows_host ]]; then
    echo "the Mac's release is native/apple/release.sh; here, name --linux-host or --windows-host" >&2
    exit 2
fi

rm -rf "$DIST"
mkdir -p "$DIST"

case $(uname -s) in
    Darwin) echo "no egui image on a Mac: the Mac's release is native/apple/release.sh" ;;
    Linux) packaging/linux.sh ;;
    *) echo "no images for $(uname -s)" >&2; exit 2 ;;
esac

if [[ -n $linux_host ]]; then
    # shellcheck disable=SC2029 # $remote is meant to expand here
    remote="plumcraft-release-$VERSION"
    git archive --format=tar HEAD | ssh "$linux_host" "rm -rf '$remote' && mkdir '$remote' && tar -xC '$remote'"
    ssh "$linux_host" "cd '$remote' && . \"\$HOME/.cargo/env\" 2>/dev/null; packaging/linux.sh"
    scp "$linux_host:$remote/dist/plumcraft-$VERSION-linux-*" "$DIST/"
    ssh "$linux_host" "rm -rf '$remote'"
fi

if [[ -n $windows_host ]]; then
    # A command on the Windows host (its shell is PowerShell), through the jump host if any.
    win() {
        if [[ -n $windows_jump ]]; then
            # shellcheck disable=SC2029 # meant to expand here
            ssh "$windows_jump" "ssh $windows_host $(printf '%q' "$1")"
        else
            ssh "$windows_host" "$1"
        fi
    }
    # Copy a file to (to:PATH) or from (from:PATH) the Windows host's home, through the jump host.
    wincp() {
        local dir=$1 src=$2 dst=$3 hop="plumcraft-release-hop-$VERSION"
        if [[ -z $windows_jump ]]; then
            if [[ $dir == to ]]; then scp -q "$src" "$windows_host:$dst"; else scp -q "$windows_host:$src" "$dst"; fi
        elif [[ $dir == to ]]; then
            scp -q "$src" "$windows_jump:$hop" && ssh "$windows_jump" "scp -q $hop $windows_host:$dst && rm $hop"
        else
            ssh "$windows_jump" "scp -q $windows_host:$src $hop" && scp -q "$windows_jump:$hop" "$dst" && ssh "$windows_jump" "rm $hop"
        fi
    }
    remote="plumcraft-release-$VERSION"
    tree=$(mktemp -d)
    # Links dereferenced: an unprivileged Windows can't make them, and the crates share files by them.
    git archive --format=tar HEAD | tar -xC "$tree"
    tar -chf "$tree.tar" -C "$tree" .
    rm -rf "$tree"
    wincp to "$tree.tar" "$remote.tar"
    rm -f "$tree.tar"
    win "Remove-Item -Recurse -Force $remote -ErrorAction SilentlyContinue; New-Item -ItemType Directory $remote | Out-Null; tar -xf $remote.tar -C $remote; Remove-Item $remote.tar"
    # PATH from the registry: an ssh session doesn't get the user's (a per-user .NET SDK is on it)
    # shellcheck disable=SC2016 # PowerShell's variables, not this shell's
    win '$env:Path = [Environment]::GetEnvironmentVariable("Path","Machine")+";"+[Environment]::GetEnvironmentVariable("Path","User"); '"& 'C:\Program Files\Git\bin\bash.exe' -lc 'cd ~/$remote && packaging/windows-plummer.sh'"
    for f in "Plummer-$VERSION-windows-x86_64.zip" "Plummer-$VERSION-windows-x86_64-setup.exe"; do
        wincp from "$remote/dist/$f" "$DIST/$f"
    done
    win "Remove-Item -Recurse -Force $remote"
fi

(cd "$DIST" && shasum -a 256 -- * >SHA256SUMS)
ls -l "$DIST"

if [[ -n $upload ]]; then
    if [[ -z $tagged ]]; then
        git tag -a "$TAG" -m "PlumCraft $VERSION"
        git push origin "$TAG"
    fi
    if gh release view "$TAG" >/dev/null 2>&1; then
        gh release upload "$TAG" --clobber "$DIST"/*
        [[ -z $publish ]] || gh release edit "$TAG" --draft=false --latest
    else
        args=(--verify-tag --title "PlumCraft $VERSION" --notes-file CHANGELOG.md)
        [[ -n $publish ]] || args+=(--draft)
        gh release create "$TAG" "${args[@]}" "$DIST"/*
    fi
fi
