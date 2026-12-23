#!/usr/bin/env bash
# Put this checkout's changes on a Windows guest's clone of the repository, uncommitted ones too:
# the clone is set to the merge base with origin/main, then given the difference as a patch.
#
#   WIN_CLONE='C:\work\plumcraft' scripts/win-sync.sh        (WIN_HOST, WIN_DIR, WIN_HOP: win-guest.sh)
#
# WIN_CLONE is a clone kept for this: its own changes and untracked files are thrown away (the
# ignored ones, target and bin, stay, so builds are incremental). claude-debug is not sent.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${WIN_CLONE:?set WIN_CLONE, the guest clone to overwrite}" "${WIN_DIR:?set WIN_DIR}"
case "$WIN_CLONE" in *[\ \'\"\$\`\;]*) echo "win-sync: can't pass this name: $WIN_CLONE" >&2; exit 2 ;; esac
tmp="$(mktemp -d "${TMPDIR:-/tmp}/win-sync.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
base=$(git merge-base HEAD origin/main)
# a copy of the index takes the untracked files, so the real one is left as it is
cp "$(git rev-parse --git-path index)" "$tmp/index"
GIT_INDEX_FILE="$tmp/index" git add -A -- . ':(exclude)claude-debug'
patch="win-sync-$$.patch"
GIT_INDEX_FILE="$tmp/index" git diff --cached --binary "$base" -- . ':(exclude)claude-debug' >"$tmp/$patch"
echo "base $(git rev-parse --short "$base"), patch $(wc -c <"$tmp/$patch" | tr -d ' ') bytes"
scripts/win-guest.sh -put "$tmp/$patch"
scripts/win-guest.sh -c "
\$p = '$WIN_DIR\\$patch'
if (-not (Test-Path '$WIN_CLONE\\.git')) { 'no clone at $WIN_CLONE'; exit 1 }
Set-Location '$WIN_CLONE'
git fetch -q origin; git reset -q --hard; git clean -qfd; git checkout -q --detach $base
if (\$LASTEXITCODE) { 'could not check out $base'; exit 1 }
if ((Get-Item \$p).Length) { git apply --whitespace=nowarn \$p; if (\$LASTEXITCODE) { 'the patch does not apply'; exit 1 } }
Remove-Item \$p
git status --short | Select-Object -First 40
exit 0" 300
