#!/usr/bin/env bash
# Launch the built Mac app as the Finder does (a bare environment), but as its scripted copy
# (native/apple/PlumCraftMac/scripted-app.sh) on scratch state only, run a driver against it, and
# clean everything up. For checking one change by hand or by script; the gate is conformance.sh.
#
#   scripts/mac-launch.sh [--app X.app] [--graph FILE.plum] [--limit S] [--keep] [-- DRIVER ARGS...]
#
#   scripts/mac-launch.sh --graph some.plum
#   scripts/mac-launch.sh -- python3 claude-debug/my-check.py
#   scripts/mac-launch.sh -- bash -c 'scripts/control.py --status "$APP_STATUS" graph.trust! run.start! && "$MAC_AX" windows "$APP_PID"'
#
# The driver runs in the current folder with
#   APP_PID      the app's process        APP_INBOX    the folder of its person steps (N.step)
#   APP_STATUS   its status file          APP_SCRATCH  the scratch folder (gone afterwards)
#   APP_LOG      its output               MAC_AX       scripts/mac-ax.swift, built
# A graph that came from elsewhere is held: a driver that runs --graph's calls `graph.trust!` first.
# With no driver it prints the app's `ui.inspect`. Exits with the driver's code, 124 when it ran
# past --limit seconds (default 600), 2 when the app never got ready. --keep leaves the scratch
# folder. --app: default the Release build in native/apple/PlumCraftMac/build.
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
mac="$root/native/apple/PlumCraftMac"
bundle="$mac/build/Build/Products/Release/Plummer.app" graph="" limit=600 keep=""
while [ $# -gt 0 ]; do
  case "$1" in
    --app) bundle="${2:?--app X.app}"; shift 2 ;;
    --graph) graph="${2:?--graph FILE}"; shift 2 ;;
    --limit) limit="${2:?--limit SECONDS}"; shift 2 ;;
    --keep) keep=1; shift ;;
    --) shift; break ;;
    *) echo "mac-launch: no option $1 (see the top of $0)" >&2; exit 2 ;;
  esac
done
[ -d "$bundle" ] || { echo "mac-launch: no app at $bundle: build it, or give --app" >&2; exit 2; }
[ -z "$graph" ] || [ -r "$graph" ] || { echo "mac-launch: no graph $graph" >&2; exit 2; }
id=$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$bundle/Contents/Info.plist") || exit 2
program=$(/usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" "$bundle/Contents/Info.plist") || exit 2

scratch="$(mktemp -d "${TMPDIR:-/tmp}/mac-launch.XXXXXX")" && scratch="$(cd "$scratch" && pwd -P)" || exit 2
pid="" copy=""
cleanup() {
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
    kill -TERM "$pid" 2>/dev/null
    for _ in $(seq 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    kill -9 "$pid" 2>/dev/null
  fi
  [ -z "$copy" ] || "$mac/scripted-app.sh" clean "$copy"
  if [ -n "$keep" ]; then echo "mac-launch: kept $scratch" >&2; else rm -rf "$scratch"; fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

ax="$root/target/mac-ax"
if [ ! -x "$ax" ] || [ "$root/scripts/mac-ax.swift" -nt "$ax" ]; then
  mkdir -p "$root/target" && swiftc -O "$root/scripts/mac-ax.swift" -o "$ax" || exit 2
fi
"$mac/scripted-app.sh" clean "$id.scripted" # an earlier run that was killed
copy=$("$mac/scripted-app.sh" make "$bundle" "$scratch/app") || exit 2
mkdir -p "$scratch"/{engines,inbox,store,marks,run,craft}
open=()
if [ -n "$graph" ]; then
  open=("$scratch/$(basename "${graph%.*}").plum") # a copy: an app that saves must not write to it
  cp "$graph" "${open[0]}" || exit 2
fi
env -i HOME="$HOME" USER="${USER:-}" LOGNAME="${LOGNAME:-${USER:-}}" SHELL="${SHELL:-/bin/zsh}" TMPDIR="${TMPDIR:-/tmp}" \
  PATH=/usr/bin:/bin:/usr/sbin:/sbin __CF_USER_TEXT_ENCODING="${__CF_USER_TEXT_ENCODING:-0x0:0:0}" \
  PLUMCRAFT_EDITOR_PREFS="$scratch/prefs.json" COMMONKIT_STORE_ROOT="$scratch/store" COMMONKIT_MARK_DIR="$scratch/marks" \
  COMMONKIT_TEST_RUN="$scratch/run" PLUMCRAFT_CRAFT_ROOT="$scratch/craft" COMMONKIT_STORE_MIN_FREE_GB=2 COMMONKIT_HASH=b3 \
  PLUMCRAFT_ENGINE_FOLDER="$scratch/engines" \
  "$copy/Contents/MacOS/$program" --scratch-state --no-open-panel --status-file "$scratch/status.json" \
  --control-token-file "$scratch/token" --then "inbox:$scratch/inbox" ${open[@]+"${open[@]}"} >"$scratch/app.log" 2>&1 &
pid=$!
ready() { python3 -c 'import json, sys; w = json.load(open(sys.argv[1])).get("windows") or [{}]; sys.exit(not w[0].get("ready"))' "$scratch/status.json" 2>/dev/null; }
for _ in $(seq 300); do
  ready && break
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.2
done
if ! ready; then
  echo "mac-launch: the app had no ready window within 60 s; its status, then its log:" >&2
  { cat "$scratch/status.json"; echo; tail -n 20 "$scratch/app.log"; } >&2 2>/dev/null
  exit 2
fi
[ $# -gt 0 ] || set -- python3 "$root/scripts/control.py" --status "$scratch/status.json" --token-file "$scratch/token" ui.inspect
APP_PID=$pid APP_STATUS="$scratch/status.json" APP_INBOX="$scratch/inbox" APP_SCRATCH="$scratch" APP_LOG="$scratch/app.log" \
  APP_TOKEN="$scratch/token" MAC_AX="$ax" timeout "$limit" "$@"
code=$?
grep -iE 'panicked|fatal error' "$scratch/app.log" | head -n 10 >&2
exit $code
