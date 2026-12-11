"""PALETTE, a core type, in the Python SDK (note 31): `Palette` declares exactly the Rust SDK's wire
type, the value reads as Rust reads it (the shared vectors, `crates/proto/fixtures/palette.json`),
and a palette output carries its swatch strip as the node's thumbnail."""

import json
import pathlib
import time

from plumcraft_engine import Engine, Palette, node, palette
from plumcraft_engine.host import Host

FIXTURE = pathlib.Path(__file__).resolve().parents[2] / "crates" / "proto" / "fixtures" / "palette.json"


class Painter(Engine):
    id = "painter"
    name = "Painter"
    version = "1"

    @node
    def warm(self, n: int = 3) -> Palette:
        return ["#ff0000", "#FF8000", "#ffff00"][:n]


def test_the_shared_vectors_hold():
    v = json.loads(FIXTURE.read_text())
    for c in v["read"]:
        assert palette.to_value(palette.parse_value(c["value"])) == c["colors"], c["value"]
    for c in v["rows"]:
        got = palette.from_rows(c["values"], c["cols"])
        assert (palette.to_value(got) if got is not None else None) == c["colors"], c["values"]
    for c in v["to_rows"]:
        assert palette.to_rows(palette.parse_value(c["colors"])) == c["values"]


def test_the_palette_type_is_the_core_one():
    [w] = [w for w in Painter().wire_types if w["id"] == "PALETTE"]
    # plumcraft_proto::catalogue::core_types::palette()
    assert w == {"id": "PALETTE", "media": "palette", "color": "#e8590c", "thumb": True}


def test_the_strip_shares_the_width():
    s = palette.strip([(255, 0, 0), (0, 0, 255)], 4, 2)
    assert s.shape == (2, 4, 4) and s.dtype.name == "uint8"
    assert s[0, 0].tolist() == [255, 0, 0, 255] and s[1, 2].tolist() == [0, 0, 255, 255]
    assert palette.strip([]) is None


def test_a_palette_output_has_its_strip_for_a_thumbnail():
    h = Host(Painter)
    try:
        assert h.wait_ready(5)["state"] == "connected"
        graph = {"nodes": {"w": {"kind": "painter.warm", "values": {"n": 2}}}, "wires": []}
        h.run({"v": 2, "op": "run", "run_id": "r", "generation": 1, "graph": {"kind": "inline", "graph": graph}, "targets": ["w"]})
        deadline, since, reply = time.monotonic() + 10, 0, None
        while time.monotonic() < deadline and reply is None:
            p = h.poll(since, 200, "r")
            since = p["last_seq"]
            reply = next((e["body"] for e in p["events"] if e["kind"] == "run.reply"), None)
        n = reply["nodes"]["w"]
        assert n["outputs"]["palette"] == {"kind": "json", "value": ["#ff0000", "#FF8000"]}
        t = n["thumb"]
        assert (t["kind"], t["w"], t["h"], t["summary"]) == ("rgba8", 160, 32, "palette, 2 colours")
    finally:
        h.shutdown()
