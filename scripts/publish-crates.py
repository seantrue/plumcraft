#!/usr/bin/env python3
"""Publish the workspace's crates to crates.io in dependency order. Publishing can't be undone:
without --publish this only prints what would go, in order, and what is up already.

    scripts/publish-crates.py                 the plan
    scripts/publish-crates.py --publish       publish what is not up yet
    scripts/publish-crates.py [--publish] plumcraft-proto plumcraft-store    those crates only

Safe to run again: a version already up is skipped. Waits out crates.io's limit on new crates, and
stops on any other error. Run it from the commit the release tags; cargo refuses uncommitted
changes. Crates with `publish = false` are left out.
"""

import argparse
import json
import pathlib
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIMITED = ("too many", "429", "rate limit")


def plan():
    """[(name, version)] of the publishable crates, each after the ones it depends on."""
    meta = json.loads(subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
                                     cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout)  # fmt: skip
    crates = {p["name"]: p for p in meta["packages"] if p["publish"] != []}
    order, state = [], {}

    def visit(name):
        if state.get(name) == "done":
            return
        if state.get(name) == "open":
            raise SystemExit(f"publish-crates: {name} depends on itself")
        state[name] = "open"
        for d in crates[name]["dependencies"]:
            # a dev-dependency by path alone (no version) is dropped from what is published
            if d["name"] in crates and not (d["kind"] == "dev" and d["req"] == "*"):
                visit(d["name"])
        state[name] = "done"
        order.append((name, crates[name]["version"]))

    for name in sorted(crates):
        visit(name)
    return order


def is_up(name, version):
    """Whether crates.io's index has this version."""
    n = name.lower()
    folder = {1: "1", 2: "2", 3: f"3/{n[:1]}"}.get(len(n), f"{n[:2]}/{n[2:4]}")
    try:
        with urllib.request.urlopen(f"https://index.crates.io/{folder}/{n}", timeout=30) as r:
            return any(json.loads(line)["vers"] == version for line in r.read().decode().splitlines())
    except urllib.error.HTTPError as e:
        if e.code in (404, 410, 451):
            return False
        raise


def say(text):
    print(f"{time.strftime('%H:%M:%S')} {text}", flush=True)


def publish(name, version, waits):
    for _ in range(waits + 1):
        r = subprocess.run(["cargo", "publish", "--locked", "-p", name], cwd=ROOT, stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, text=True)  # fmt: skip
        if r.returncode == 0 or is_up(name, version):
            say(f"published {name} {version}")
            return True
        if not any(w in r.stdout.lower() for w in LIMITED):
            break
        say(f"{name}: over crates.io's limit, waiting 5 minutes")
        time.sleep(300)
    say(f"STOPPED on {name}:")
    print("\n".join(r.stdout.splitlines()[-15:]))
    return False


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--publish", action="store_true")
    ap.add_argument("--waits", type=int, default=24, help="5-minute waits allowed per crate (default 24)")
    ap.add_argument("crates", nargs="*")
    a = ap.parse_args()
    order = plan()
    if unknown := set(a.crates) - {n for n, _ in order}:
        ap.error(f"not a publishable crate: {', '.join(sorted(unknown))}")
    for name, version in order:
        if a.crates and name not in a.crates:
            continue
        if is_up(name, version):
            say(f"up already {name} {version}")
        elif not a.publish:
            say(f"would publish {name} {version}")
        elif not publish(name, version, a.waits):
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
