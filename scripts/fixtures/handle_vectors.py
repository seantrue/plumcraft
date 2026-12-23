#!/usr/bin/env python3
# /// script
# requires-python = ">=3.12"
# dependencies = ["numpy", "blake3"]
# ///
"""The digests in crates/proto/fixtures/handles.json (docs/interface.md 4.2), worked out from each
vector's bytes with hashlib, blake3 and numpy, independently of the Rust and SDK code they check.

    uv run scripts/fixtures/handle_vectors.py            check the file
    uv run scripts/fixtures/handle_vectors.py --write    give every vector its md5 and b3 handle

To add a vector, write its name, recipe, dtype and shape (nd1), bytes_b64 and note, then --write.
nd1: the little-endian dtype string, Python's repr of the shape tuple, then the C-order
little-endian bytes. raw: the bytes. The first md5 handles came from the research software's own
code; this gives the same ones.
"""

import base64
import hashlib
import json
import pathlib
import sys

import blake3
import numpy as np

FILE = pathlib.Path(__file__).resolve().parents[2] / "crates/proto/fixtures/handles.json"


def hashed(v):
    data = base64.b64decode(v["bytes_b64"])
    if v["recipe"] == "raw":
        return data
    a = np.frombuffer(data, np.dtype(v["dtype"])).reshape(v["shape"])
    a = a.astype(a.dtype.newbyteorder("<")) if a.dtype.byteorder == ">" else a
    return a.dtype.str.encode() + repr(tuple(a.shape)).encode() + a.tobytes()


def main():
    if sys.argv[1:] not in ([], ["--write"]):
        raise SystemExit(__doc__)
    doc = json.loads(FILE.read_text("utf-8"))
    wrong = 0
    for v in doc["vectors"]:
        data = hashed(v)
        want = {
            "handle": f"md5:{v['recipe']}:{hashlib.md5(data).hexdigest()}",
            "b3": f"b3:{v['recipe']}:{blake3.blake3(data).hexdigest()}",
        }
        for k, h in want.items():
            if v.get(k) != h:
                wrong += 1
                print(f"{v['name']}: {k} is {v.get(k)}, should be {h}")
        v.update(want)
    if sys.argv[1:]:
        FILE.write_text(json.dumps(doc, indent=1, ensure_ascii=False) + "\n", "utf-8")
        print(f"wrote {FILE}: {wrong} handles changed")
        return 0
    print(f"{len(doc['vectors'])} vectors, {wrong} wrong handles")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
