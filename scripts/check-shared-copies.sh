#!/bin/sh
# Shared files are copies, not symlinks (shared-copies.txt). On Windows, Git checks a symlink out
# as a text file holding its target unless core.symlinks is on, and Cargo's checkouts of a git
# dependency do the same, so a build script's include!("digest.rs") or include_bytes! of a font
# got a path instead of the file.
#
#   scripts/check-shared-copies.sh         # fail if a copy differs from its source, or a symlink is tracked
#   scripts/check-shared-copies.sh --fix   # copy each source over its copy
set -u
cd "$(dirname "$0")/.."
fix=0
[ "${1:-}" = "--fix" ] && fix=1
status=0

links=$(git ls-files -s | awk '$1 == "120000" { print $4 }')
if [ -n "$links" ]; then
  echo "shared copies: symlinks are tracked (copy the file instead and list it in shared-copies.txt):"
  echo "$links"
  status=1
fi

grep -v -e '^#' -e '^[[:space:]]*$' shared-copies.txt | {
  s=0
  while read -r copy src; do
    if [ ! -f "$src" ]; then
      echo "shared copies: $copy's source $src is missing"; s=1; continue
    fi
    if ! cmp -s "$src" "$copy"; then
      if [ "$fix" -eq 1 ]; then
        cp "$src" "$copy" && echo "shared copies: updated $copy from $src"
      else
        echo "shared copies: $copy differs from $src (scripts/check-shared-copies.sh --fix)"; s=1
      fi
    fi
  done
  exit "$s"
} || status=1

[ "$status" -eq 0 ] && echo "shared copies: ok ($(grep -c -v -e '^#' -e '^[[:space:]]*$' shared-copies.txt) copies match their sources; no symlinks tracked)"
exit "$status"
