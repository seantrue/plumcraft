#!/usr/bin/env python3
"""Hand mutations: break one behaviour at a time and see that its test fails.

    scripts/mutate.py MUTANTS.toml [NAME...]

    [[mutant]]
    name = "signed difference"
    file = "crates/ui/src/diff.rs"
    old  = "(x.as_f64() - y.as_f64()).abs()"
    new  = "x.as_f64() - y.as_f64()"
    test = "cargo test -p plumcraft-ui --lib diff"

`old` must be in the file exactly once. `test` runs in the repository's root, in a shell; `cwd`
gives another folder under it. Each file is put back after its test, on ^C too, and a file with
changes git does not have yet is fine: what is put back is what was there.

killed: the test failed. SURVIVED: it passed, so nothing checks that behaviour. NO BUILD: the
mutant does not compile, which proves nothing. Exit 1 unless every mutant was killed.
"""

import argparse
import pathlib
import signal
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
NO_BUILD = ("error: could not compile", "SyntaxError", "IndentationError")


def try_one(m, limit):
    path = ROOT / m["file"]
    before = path.read_bytes()
    old, new = m["old"].encode(), m["new"].encode()
    if (n := before.count(old)) != 1:
        return f"NOT APPLIED (`old` is in {m['file']} {n} times)", []
    try:
        path.write_bytes(before.replace(old, new))
        r = subprocess.run(
            m["test"], shell=True, cwd=ROOT / m.get("cwd", "."), timeout=limit,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace",
        )  # fmt: skip
    except subprocess.TimeoutExpired:
        return f"TIMED OUT after {limit:g} s", []
    finally:
        path.write_bytes(before)
    lines = r.stdout.splitlines()
    if any(w in r.stdout for w in NO_BUILD):
        return "NO BUILD", [x for x in lines if x.startswith("error")][:3]
    if r.returncode == 0:
        return "SURVIVED", []
    return "killed", [x.strip() for x in lines if "FAILED" in x or x.lstrip().startswith("FAIL ")][:3]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("mutants", type=pathlib.Path)
    ap.add_argument("names", nargs="*", help="only these")
    ap.add_argument("--limit", type=float, default=900.0, help="seconds a test may take (default 900)")
    a = ap.parse_args()
    rows = tomllib.loads(a.mutants.read_text("utf-8")).get("mutant", [])
    if missing := set(a.names) - {m["name"] for m in rows}:
        ap.error(f"no mutant named {', '.join(sorted(missing))}")
    rows = [m for m in rows if not a.names or m["name"] in a.names]
    if not rows:
        ap.error(f"no [[mutant]] in {a.mutants}")
    # an ending signal unwinds, so the file in hand is put back
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    alive = 0
    for m in rows:
        verdict, why = try_one(m, a.limit)
        alive += verdict != "killed"
        print(f"{verdict:9} {m['name']}", flush=True)
        for line in why:
            print(f"          {line[:200]}", flush=True)
    print(f"{len(rows) - alive} of {len(rows)} killed")
    return 1 if alive else 0


if __name__ == "__main__":
    sys.exit(main())
