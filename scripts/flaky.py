#!/usr/bin/env python3
"""Run a command N times, with B busy loops beside it, and count its failures: for a test that
fails now and then, or only on a loaded machine.

    scripts/flaky.py -n 50 -b 8 -- cargo nextest run -p plumcraft-ffi
    scripts/flaky.py -n 200 -- target/debug/deps/session-0123abcd --exact a_test --nocapture

A run past --limit seconds is ended, with whatever it started, and counts as a failure. A failing
run prints the lines matching --grep. Run cargo's tests on scratch state (. scripts/scratch-env.sh).
Exit 1 when any run failed.
"""

import argparse
import os
import re
import signal
import subprocess
import sys


def once(command, limit):
    """(ok, output) of one run. Its own process group, so a time-out ends its children too."""
    p = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", start_new_session=True)
    try:
        out, _ = p.communicate(timeout=limit)
        return p.returncode == 0, out, f"exit {p.returncode}"
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        out, _ = p.communicate()
        return False, out, f"ended after {limit:g} s"
    except BaseException:
        os.killpg(p.pid, signal.SIGKILL)
        raise


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("-n", "--runs", type=int, default=20)
    ap.add_argument("-b", "--busy", type=int, default=0, help="busy loops to run beside it (default 0)")
    ap.add_argument("--limit", type=float, default=600.0, help="seconds a run may take (default 600)")
    ap.add_argument("--grep", default=r"panicked at|assertion|^\s*(left|right):|^\s+(FAIL|TIMEOUT|SIG\w+|LEAK)\b|^FAILED ")
    ap.add_argument("command", nargs=argparse.REMAINDER)
    a = ap.parse_args()
    command = a.command[1:] if a.command[:1] == ["--"] else a.command
    if not command:
        ap.error("give the command after --")
    wanted, failed = re.compile(a.grep), 0
    loads = [subprocess.Popen([sys.executable, "-c", "while True: pass"]) for _ in range(a.busy)]
    try:
        for i in range(1, a.runs + 1):
            ok, out, how = once(command, a.limit)
            if ok:
                continue
            failed += 1
            print(f"run {i}: {how}", flush=True)
            lines = [line[:300] for line in out.splitlines() if wanted.search(line)] or out.splitlines()[-4:]
            for line in dict.fromkeys(lines[:12]):
                print(f"    {line.strip()}", flush=True)
    finally:
        for p in loads:
            p.kill()
        for p in loads:
            p.wait()
    print(f"{failed} of {a.runs} runs failed ({a.busy} busy loops)")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
