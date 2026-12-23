#!/usr/bin/env bash
# The Python SDK's wheel as someone with no checkout gets it: build it, install it into a clean
# environment, have it make an engine project, and run that project's own scripts, with
# plumcraft-engine resolved from the built wheel.
#
#   scripts/wheel-test.sh [PYTHON_VERSION]      (default: uv's choice)
#
# KEEP=1 leaves the work folder. Exit 1 when a step failed.
set -uo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/plumcraft-wheel.XXXXXX")"
export SCRATCH_RUN="$work/state"; unset SCRATCH_PREFS
. "$repo/scripts/scratch-env.sh" || exit 2
server=""
cleanup() {
  [ -z "$server" ] || { kill "$server" 2>/dev/null; wait "$server" 2>/dev/null; }
  [ -n "${KEEP:-}" ] && echo "kept $work" || rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
# nothing of a checkout's may help it along
unset PLUMCRAFT_HOME PLUMCRAFT_BIN VIRTUAL_ENV PYTHONPATH
failed=0
step() {
  local name="$1"; shift
  if timeout 600 "$@" >"$work/step.log" 2>&1; then
    echo "ok    $name: $(tail -n 1 "$work/step.log" | cut -c1-120)"
  else
    failed=1; echo "FAIL  $name"; tail -n 12 "$work/step.log" | sed 's/^/      /'
  fi
}
must() { step "$@"; [ $failed -eq 0 ] || exit 1; }

must "build the wheel" uv build --wheel --out-dir "$work/dist" "$repo/python"
must "clean environment" uv venv ${1:+--python "$1"} "$work/venv"
must "install" uv pip install --python "$work/venv/bin/python" "$work"/dist/*.whl
cd "$work" || exit 2
must "new engine" venv/bin/plumcraft-engine new mine-engine --name Mine --types text,table,array,svg,image,audio,list,any
cd mine-engine || exit 2
export UV_FIND_LINKS="$work/dist"
must "uv sync" uv sync
if grep -q 'tool.uv.sources' pyproject.toml; then failed=1; echo "FAIL  the project names a checkout (tool.uv.sources)"; fi
step "scripts/check" scripts/check
step "scripts/nodes" scripts/nodes
step "scripts/run" scripts/run --watch loud.text
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
.venv/bin/python -m mine_engine --listen "127.0.0.1:$port" --token-file .engine-token >"$work/server.log" 2>&1 &
server=$!
for _ in $(seq 100); do
  python3 -c "import socket; socket.create_connection(('127.0.0.1', $port), 1)" 2>/dev/null && break
  kill -0 "$server" 2>/dev/null || break
  sleep 0.1
done
step "attach to a served engine" .venv/bin/python -m plumcraft_engine.cli run examples/demo.plum --attach "http://127.0.0.1:$port"
exit $failed
