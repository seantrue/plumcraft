#!/usr/bin/env python3
# /// script
# requires-python = ">=3.12"
# dependencies = ["numpy", "pillow"]
# ///
"""How two pictures differ: the pixels that do, the largest difference, and where.

    uv run scripts/pixdiff.py A.png B.png [--tolerance N] [--out DIFF.png]

A pixel differs when any of its RGBA channels is more than N (default 0) apart. --out writes a
mask of them, white on black. Exit 0 when none differ, 1 when some do or the sizes are not the same.
"""

import argparse
import sys

import numpy as np
from PIL import Image


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("a")
    ap.add_argument("b")
    ap.add_argument("--tolerance", type=int, default=0)
    ap.add_argument("--out")
    o = ap.parse_args()
    a, b = (np.asarray(Image.open(p).convert("RGBA"), np.int16) for p in (o.a, o.b))
    if a.shape != b.shape:
        print(f"sizes differ: {a.shape[1]} x {a.shape[0]} and {b.shape[1]} x {b.shape[0]}")
        return 1
    d = np.abs(a - b).max(axis=2)
    off = d > o.tolerance
    if o.out:
        Image.fromarray(off.astype(np.uint8) * 255).save(o.out)
    n = int(off.sum())
    if not n:
        print(f"no pixel differs by more than {o.tolerance} (largest difference {d.max()})")
        return 0
    ys, xs = np.nonzero(off)
    print(f"{n} of {off.size} pixels differ ({100 * n / off.size:.3f}%), by at most {d.max()}, "
          f"in x {xs.min()} to {xs.max()}, y {ys.min()} to {ys.max()}")  # fmt: skip
    return 1


if __name__ == "__main__":
    sys.exit(main())
