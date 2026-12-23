#!/usr/bin/env python3
"""Compare two folders of recorded control replies (scripts/control.py --save), before and after a
change that should alter nothing. Exit 0 when they match, 1 when they differ.

    scripts/diff-replies.py BEFORE AFTER [--ignore KEY]... [--max N]

What varies between two runs of the same build is masked: timings, run ids, generations, ports,
process ids, and paths under the temporary folder or the capture's own. --ignore masks more keys
(`--ignore pan --ignore zoom` for captures taken before the first fit settled).
"""

import argparse
import json
import pathlib
import re
import sys

VOLATILE = re.compile(
    r"^(ms|.*Ms|.*_ms|elapsed|started|ts|at|strength|runId|run_id|generation|seq|port|pid|token|tokenFile)$"
)
TEXT = [
    (re.compile(r"/(private/)?(var/folders|tmp)/[^\s\"']*"), "<tmp>"),
    (re.compile(r"\b\d+(\.\d+)? ?(ms|s)\b"), "<time>"),
]


def norm(v, own, ignore):
    if isinstance(v, dict):
        # an object under a volatile name is not a reading (a "port" can be a node's port, by name)
        return {
            k: "<masked>"
            if k in ignore or (VOLATILE.match(k) and isinstance(x, int | float))
            or (k in ("runId", "run_id", "token", "tokenFile") and isinstance(x, str))
            else norm(x, own, ignore)
            for k, x in v.items()
        }
    if isinstance(v, list):
        return [norm(x, own, ignore) for x in v]
    if isinstance(v, str):
        v = v.replace(own, "<capture>")
        for pattern, word in TEXT:
            v = pattern.sub(word, v)
    return v


def walk(a, b, path, out):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a:
                out.append(f"{path}/{k}: only after: {short(b[k])}")
            elif k not in b:
                out.append(f"{path}/{k}: only before: {short(a[k])}")
            else:
                walk(a[k], b[k], f"{path}/{k}", out)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append(f"{path}: {len(a)} items before, {len(b)} after")
        for i, (x, y) in enumerate(zip(a, b, strict=False)):
            walk(x, y, f"{path}/{i}", out)
    elif type(a) is not type(b) or a != b:
        out.append(f"{path}: {short(a)} -> {short(b)}")


def short(v):
    return json.dumps(v, ensure_ascii=False)[:160]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("before", type=pathlib.Path)
    ap.add_argument("after", type=pathlib.Path)
    ap.add_argument("--ignore", action="append", default=[], metavar="KEY")
    ap.add_argument("--max", type=int, default=20, help="differences printed per reply (default 20)")
    a = ap.parse_args()
    names = [{p.name for p in d.glob("*.json")} for d in (a.before, a.after)]
    if not names[0] and not names[1]:
        print("diff-replies: no replies in either folder", file=sys.stderr)
        return 2
    differ = 0
    for n in sorted(names[0] | names[1]):
        if n not in names[0] or n not in names[1]:
            print(f"== {n}: only {'after' if n in names[1] else 'before'}")
            differ += 1
            continue
        va, vb = (norm(json.loads((d / n).read_text("utf-8")), str(d.resolve()), set(a.ignore)) for d in (a.before, a.after))
        out = []
        walk(va, vb, "", out)
        if out:
            differ += 1
            print(f"== {n}: {len(out)} differences")
            for line in out[: a.max]:
                print(f"   {line}")
    print(f"{len(names[0] | names[1])} replies, {differ} differ")
    return 1 if differ else 0


if __name__ == "__main__":
    sys.exit(main())
