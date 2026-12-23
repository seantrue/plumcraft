#!/usr/bin/env bash
# The gate CI runs, on this machine, on scratch state only (scratch-env.sh): every stage runs even
# when an earlier one failed, each into its own log, with a line a stage at the end.
#
#   scripts/gate.sh                     every stage below, in this order
#   scripts/gate.sh fmt clippy          those stages only
#   NEXTEST_ARGS='-p plumcraft-session' scripts/gate.sh nextest
#
# Stages: fmt clippy nextest hash core copies private python
# Logs go to $GATE_OUT (default target/gate). $GATE_OUT/done is written last, with the exit code,
# for a caller that runs this in the background. `private` is skipped without a pattern file.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
stages=("$@")
[ $# -gt 0 ] || stages=(fmt clippy nextest hash core copies private python)
for s in "${stages[@]}"; do
  case "$s" in fmt | clippy | nextest | hash | core | copies | private | python) ;;
    *) echo "gate: no stage $s (fmt clippy nextest hash core copies private python)" >&2; exit 2 ;; esac
done
out="${GATE_OUT:-target/gate}"
mkdir -p "$out" && rm -f "$out/done" || exit 2
unset SCRATCH_RUN SCRATCH_PREFS
. scripts/scratch-env.sh || exit 2
failed=1 # until every stage has had its turn
trap 'rm -rf "$SCRATCH_RUN"; echo "$failed" >"$out/done"' EXIT
trap 'exit 130' INT TERM

nextest() {
  # shellcheck disable=SC2086  # NEXTEST_ARGS is a list of words
  cargo nextest run --all-features --no-fail-fast ${NEXTEST_ARGS:-}
  local code=$?
  # a leaked foreign or bad key fails the run, as in CI
  if ls "$COMMONKIT_MARK_DIR" | grep -E 'shm_(foreign_digest|bad_key)'; then return 1; fi
  return $code
}
stage() {
  case "$1" in
    fmt) cargo fmt --all --check ;;
    clippy) cargo clippy --all-targets --all-features -- -D warnings ;;
    nextest) nextest ;;
    hash) scripts/check-hash-gates.sh ;;
    core) scripts/check-core-toolkit-free.sh ;;
    copies) scripts/check-shared-copies.sh ;;
    private) scripts/check-private-strings.sh ;;
    python) (cd python && uv run pytest -q && uv run ruff check .) ;;
  esac
}
bad=0
for s in "${stages[@]}"; do
  if [ "$s" = private ] && [ ! -r scripts/private-strings.local ]; then
    echo "skip  private (no scripts/private-strings.local)"; continue
  fi
  t0=$SECONDS
  stage "$s" >"$out/$s.log" 2>&1; code=$?
  if [ $code -eq 0 ]; then
    echo "ok    $s ($((SECONDS - t0)) s)"
  else
    bad=1
    echo "FAIL  $s, exit $code ($((SECONDS - t0)) s): $out/$s.log"
    tail -n 12 "$out/$s.log" | sed 's/^/      /'
  fi
done
failed=$bad
exit $failed
