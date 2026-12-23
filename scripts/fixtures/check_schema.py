# /// script
# dependencies = ["jsonschema>=4.23"]
# ///
"""Validate spec-example messages against crates/proto/schema/protocol2.json, as an engine in
another language would. Run: uv run scripts/fixtures/check_schema.py"""

import json
import pathlib
import sys

from jsonschema import Draft202012Validator
from referencing import Registry, Resource

ROOT = pathlib.Path(__file__).resolve().parents[2]
DOC = json.loads((ROOT / "crates/proto/schema/protocol2.json").read_text())
REG = Registry().with_resource(DOC["$id"], Resource.from_contents(DOC))

H = "md5:nd1:9e107d9d372bb6826bd81d3542a419d6"
GOOD = {
    "Hello": {
        "v": 2,
        "op": "hello",
        "protocol": {"min": 2, "max": 2},
        "caps": ["events.push"],
        "client": {"name": "an app", "version": "0.9.0", "base": "plumcraft 0.1.0"},
    },
    "RunRequest": {
        "v": 2,
        "op": "run",
        "run_id": "0b5e",
        "generation": 17,
        "priority": 9,
        "graph": {"kind": "inline", "graph": {}},
        "targets": [],
        "watch": [{"node": "n7", "port": "value", "index": 0, "view": {"id": "heat", "params": {}}, "want": [{"kind": "rgba8"}, {"kind": "full"}], "px": 1024}],
        "preview": {"node_px": 160, "inspect_px": 1024},
        "memo": "use",
    },
    "Envelope": {
        "v": 2,
        "seq": 1043,
        "ts": 1792170000.123,
        "kind": "node.status",
        "run_id": "0b5e",
        "generation": 17,
        "body": {"node_id": "n7", "state": "progress", "fraction": 0.42},
    },
    "StatusRecord": {
        "node_id": "n7",
        "seq": 41,
        "publisher": "Step.gpu@host:4182#a1",
        "ts": 1.5,
        "state": "preview",
        "thumb": {"kind": "rgba8", "ref": {"handle": H, "at": [{"kind": "path", "path": "/x.npy"}]}, "w": 160, "h": 120},
    },
    "LiveUpdate": {"stream": "append", "node_id": "n9", "port": "text", "seq": 118, "offset": 5120, "inline": "the next tokens"},
    "RunReply": {
        "v": 2,
        "run_id": "0b5e",
        "generation": 17,
        "ok": True,
        "error": None,
        "order": ["n7"],
        "elapsed_ms": 812.4,
        "nodes": {"n7": {"state": "done", "ms": 412.0, "outputs": {"value": {"kind": "blob", "ref": {"handle": H}}}}},
        "watch": [],
    },
    "DataRef": {
        "handle": H,
        "meta": {"media": "application/x-npy", "size": 7873536, "form": {"kind": "array", "dtype": "<f4", "shape": [812, 808, 3]}},
        "at": [{"kind": "commonkit", "key": "pc:v1:array:x:c"}],
    },
    "EngineState": {"state": "unreachable", "url": "amqp://localhost", "reason": "refused", "retry_s": 4, "hint": "brew services start rabbitmq"},
}
BAD = {
    "DataRef": {"handle": "md5:nd1:NOT-HEX"},
    "StatusRecord": {"node_id": "n", "state": "melting"},
    "LiveUpdate": {"stream": "smell", "node_id": "n"},
}


def validator(name):
    return Draft202012Validator({"$ref": f"{DOC['$id']}#/messages/{name}"}, registry=REG)


failures = 0
for name, msg in GOOD.items():
    errs = list(validator(name).iter_errors(msg))
    print(f"{'ok ' if not errs else 'BAD'} good {name}" + ("" if not errs else f": {errs[0].message[:160]}"))
    failures += bool(errs)
for name, msg in BAD.items():
    errs = list(validator(name).iter_errors(msg))
    print(f"{'ok ' if errs else 'BAD'} refused {name}")
    failures += not errs
sys.exit(failures)
