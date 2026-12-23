# Source this before a build, test or launch that must not touch the person's own state:
#
#   . scripts/scratch-env.sh             # tests: the preferences variable is unset (a Rust test sets it)
#   SCRATCH_PREFS=1 . scripts/scratch-env.sh    # app launches: preferences go to scratch too
#
# The store, marks, test run and craft root go to $SCRATCH_RUN: the folder that is already named
# there, or a new one under $TMPDIR. Whoever sources this removes it. b3 digests, no debug info.
SCRATCH_RUN="${SCRATCH_RUN:-$(mktemp -d "${TMPDIR:-/tmp}/plumcraft-scratch.XXXXXX")}"
[ -n "$SCRATCH_RUN" ] && mkdir -p "$SCRATCH_RUN/store" "$SCRATCH_RUN/marks" "$SCRATCH_RUN/craft" || {
  echo "scratch-env: no scratch folder" >&2
  return 1 2>/dev/null || exit 1
}
export SCRATCH_RUN COMMONKIT_TEST_RUN="$SCRATCH_RUN" COMMONKIT_STORE_ROOT="$SCRATCH_RUN/store" \
  COMMONKIT_MARK_DIR="$SCRATCH_RUN/marks" PLUMCRAFT_CRAFT_ROOT="$SCRATCH_RUN/craft" \
  COMMONKIT_HASH=b3 COMMONKIT_STORE_MIN_FREE_GB=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
unset PLUMCRAFT_EDITOR_PREFS
[ -z "${SCRATCH_PREFS:-}" ] || export PLUMCRAFT_EDITOR_PREFS="$SCRATCH_RUN/prefs.json"
