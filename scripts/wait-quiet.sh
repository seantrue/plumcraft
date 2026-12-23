#!/usr/bin/env bash
# Wait for a quiet Mac with its screen unlocked before a timing run, then print the machine's
# state. A locked screen shows no window, so frames and hitches read on one mean nothing.
#
#   scripts/wait-quiet.sh [LOAD] [LIMIT_S]    1-minute load to wait for (default 3), seconds to
#                                             wait at most (default 900)
#
# Exit 0 when it is quiet, 1 when the limit passed first (the state says which it was).
set -uo pipefail
[ "$(uname)" = Darwin ] || { echo "wait-quiet: macOS only" >&2; exit 2; }
want="${1:-3}" limit="${2:-900}"
locked() { ioreg -n Root -d1 | grep -q '"CGSSessionScreenIsLocked"=Yes'; }
load() { sysctl -n vm.loadavg | awk '{print $2}'; }
code=0
until awk -v l="$(load)" -v w="$want" 'BEGIN { exit !(l < w) }' && ! locked; do
  [ "$SECONDS" -lt "$limit" ] || { code=1; break; }
  sleep 10
done
[ $code -eq 0 ] && word=quiet || word="NOT QUIET"
echo "$word after $SECONDS s: load $(load), screen $(locked && echo LOCKED || echo unlocked), $(date '+%Y-%m-%d %H:%M:%S')"
top -l 2 -s 2 -o cpu -n 6 -stats pid,command,cpu,mem | tail -7
exit $code
