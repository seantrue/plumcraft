"""B178: an HTTP engine started with `--lifeline` exits when the UI that started it goes. The UI
holds the engine's stdin and reads its stderr through pipes, so both close at once; the engine's
farewell on stderr then failed (BrokenPipeError), which ended the lifeline before its exit and left
the engine running (found as orphaned engines after CI's tests and on the maintainer's Mac)."""

import os
import subprocess
import sys
import time
from pathlib import Path


def _started(tmp_path: Path) -> subprocess.Popen:
    port = tmp_path / "port"
    env = dict(os.environ, PLUMCRAFT_ENGINE_TOKEN="b178", COMMONKIT_STORE_ROOT=str(tmp_path / "store"))
    proc = subprocess.Popen(
        [sys.executable, "-m", "plumcraft_text", "--lifeline", "--listen", "127.0.0.1:0", "--port-file", str(port)],
        stdin=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        env=env,
    )
    deadline = time.monotonic() + 30
    while not port.exists():
        assert proc.poll() is None, proc.stderr.read().decode() if proc.stderr else "exited"
        assert time.monotonic() < deadline, "the engine didn't listen"
        time.sleep(0.05)
    return proc


def _exits_within(proc: subprocess.Popen, seconds: float) -> bool:
    try:
        proc.wait(timeout=seconds)
        return True
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
        return False


def test_an_http_engine_exits_when_its_ui_goes_though_its_stderr_is_gone_too(tmp_path: Path) -> None:
    proc = _started(tmp_path)
    assert proc.stderr is not None and proc.stdin is not None
    proc.stderr.close()
    proc.stdin.close()
    assert _exits_within(proc, 5), "the engine kept running after its UI went"


def test_an_http_engine_says_why_it_exits_when_stdin_closes(tmp_path: Path) -> None:
    proc = _started(tmp_path)
    assert proc.stderr is not None and proc.stdin is not None
    proc.stdin.close()
    assert _exits_within(proc, 5)
    assert "has gone; exiting" in proc.stderr.read().decode()
