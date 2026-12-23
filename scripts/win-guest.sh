#!/usr/bin/env bash
# Run PowerShell on a Windows guest, and copy files to and from it, over ssh: directly, or through
# a hop host that holds the guest's key.
#
#   scripts/win-guest.sh -c 'POWERSHELL' [TIMEOUT_S]
#   scripts/win-guest.sh FILE.ps1 [TIMEOUT_S] [ARGS...]     copies FILE to WIN_DIR and runs it there
#   scripts/win-guest.sh -put LOCAL_FILE [GUEST_FOLDER]     (default WIN_DIR)
#   scripts/win-guest.sh -get GUEST_FILE LOCAL_FILE
#
#   WIN_HOST  the guest's ssh name, on the hop host when there is one (required)
#   WIN_HOP   the hop host's ssh name (default: none, ssh straight to the guest)
#   WIN_DIR   a scratch folder on the guest (required), such as C:\work\scratch
#   HOP_DIR   a scratch folder in the hop host's home (default plumcraft-win-hop)
#
# Names with spaces or quotes are refused. Exits 0 when PowerShell did, 124 past the time limit,
# else non-zero: not always PowerShell's own code, since a guest whose ssh shell is PowerShell
# gives 1 for any failure.
set -uo pipefail
: "${WIN_HOST:?set WIN_HOST}" "${WIN_DIR:?set WIN_DIR}"
hop="${WIN_HOP:-}" hop_dir="${HOP_DIR:-plumcraft-win-hop}"
opts=(-o ConnectTimeout=15 -o BatchMode=yes -o LogLevel=ERROR)
plain() { case "$1" in *[\ \'\"\$\`\;\&\|]*) echo "win-guest: can't pass this name: $1" >&2; exit 2 ;; esac; }
for n in "$WIN_HOST" "$WIN_DIR" "$hop" "$hop_dir"; do plain "$n"; done
# an ssh session doesn't get the user's PATH: read it from the registry
pre='$ProgressPreference = "SilentlyContinue"; $env:Path = [Environment]::GetEnvironmentVariable("Path","Machine") + ";" + [Environment]::GetEnvironmentVariable("Path","User"); '
run_ps() { # TEXT TIMEOUT_S
  local enc; enc=$(printf '%s' "$pre$1" | iconv -t UTF-16LE | base64 | tr -d '\n')
  local cmd="powershell -NoProfile -EncodedCommand $enc"
  if [ -n "$hop" ]; then timeout "$2" ssh "${opts[@]}" "$hop" "ssh ${opts[*]} $WIN_HOST $cmd" </dev/null
  else timeout "$2" ssh "${opts[@]}" "$WIN_HOST" "$cmd" </dev/null; fi
}
put() { # LOCAL FOLDER
  local base; base=$(basename "$1"); plain "$base"; plain "$2"
  run_ps "New-Item -ItemType Directory -Force '$2' | Out-Null" 60 || return
  local to="$WIN_HOST:${2//\\//}/$base"
  if [ -z "$hop" ]; then timeout 600 scp -q "${opts[@]}" "$1" "$to" </dev/null; return; fi
  timeout 60 ssh "${opts[@]}" "$hop" "mkdir -p $hop_dir" </dev/null &&
    timeout 600 scp -q "${opts[@]}" "$1" "$hop:$hop_dir/$base" </dev/null &&
    timeout 600 ssh "${opts[@]}" "$hop" "scp -q ${opts[*]} $hop_dir/$base '$to'; c=\$?; rm -f $hop_dir/$base; exit \$c" </dev/null
}
get() { # GUEST_FILE LOCAL
  plain "$1"
  local from="$WIN_HOST:${1//\\//}" tmp="$hop_dir/get-$$"
  if [ -z "$hop" ]; then timeout 600 scp -q "${opts[@]}" "$from" "$2" </dev/null; return; fi
  timeout 600 ssh "${opts[@]}" "$hop" "mkdir -p $hop_dir && scp -q ${opts[*]} '$from' $tmp" </dev/null &&
    timeout 600 scp -q "${opts[@]}" "$hop:$tmp" "$2" </dev/null
  local code=$?
  timeout 60 ssh "${opts[@]}" "$hop" "rm -f $tmp" </dev/null
  return $code
}
case "${1:-}" in
  -c) run_ps "${2:?-c POWERSHELL}" "${3:-120}" ;;
  -put) put "${2:?-put LOCAL_FILE}" "${3:-$WIN_DIR}" ;;
  -get) get "${2:?-get GUEST_FILE LOCAL_FILE}" "${3:?-get GUEST_FILE LOCAL_FILE}" ;;
  *.ps1)
    file="$1" limit="${2:-120}"; shift; shift || true
    put "$file" "$WIN_DIR" || { echo "win-guest: could not copy $file" >&2; exit 1; }
    args=""
    for a in "$@"; do case "$a" in -[A-Za-z]*) args+=" $a" ;; *) args+=" '${a//\'/\'\'}'" ;; esac; done
    run_ps "powershell -NoProfile -ExecutionPolicy Bypass -File '$WIN_DIR\\$(basename "$file")'$args; exit \$LASTEXITCODE" "$limit" ;;
  *) sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 2 ;;
esac
