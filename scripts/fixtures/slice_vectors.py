"""crates/proto/fixtures/slices.json, from Python's own slicing: what `plumcraft_proto::slice` and
`plumcraft_engine.slices` are both held to. Refusals are listed by hand; every pick comes from
`range(n)[...]`.

    python3 scripts/fixtures/slice_vectors.py
"""

import json
import pathlib

OUT = pathlib.Path(__file__).resolve().parents[2] / "crates/proto/fixtures/slices.json"

GOOD = ["0", "2", "-1", "-3", "1:", ":1", ":-1", "1:-1", "::2", "::-1", "1:-1:2", "-2:", "5:", "2:5", "-1::-1", "3:0:-1", " 1 : -1 ", "1:4:1", "::-2", ":100"]
BAD = ["", "  ", "a", "1.5", "1:2:3:4", "--1", "-", "1:2:x", "::0", "1:2:0", "+1", "1 2", "3:1", ":0", "-1:-3", "2:2", "99999999999999999999"]
CANON = {" 1 : -1 ": "1:-1"}


def py(spec: str):
    parts = [p.strip() for p in spec.split(":")]
    if len(parts) == 1:
        return int(parts[0])
    return slice(*[int(p) if p else None for p in parts])


def picks(spec: str, n: int):
    s, items = py(spec), range(n)
    if isinstance(s, int):
        return [items.index(items[s])] if -n <= s < n else None
    out = list(items[s])
    return out or None


parse = [{"spec": s, "canonical": CANON.get(s, s)} for s in GOOD] + [{"spec": s, "canonical": None} for s in BAD]
pick = [{"spec": s, "n": n, "items": picks(s, n)} for s in GOOD for n in (0, 1, 2, 3, 7, 12)]
with OUT.open("w", encoding="utf-8") as f:
    json.dump({"parse": parse, "pick": pick}, f, indent=0)
    f.write("\n")
print(len(parse), len(pick))
