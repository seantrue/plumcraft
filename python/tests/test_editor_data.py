"""B195: a node's editor data (its `_editor` output, with `_editor_picture` as each kind's
`picture`) goes out with its `done` or `cached` record the moment it finishes, as well as in the
run's reply, so an editor has it before a slow node downstream lets the run end. As the Rust
SDK's (`crates/engine/tests/editor_record.rs`)."""

import numpy as np

from plumcraft_engine import CancelToken, exec, simple
from plumcraft_text import engine


def _edited(editor):
    return simple(
        {"id": "test.edited", "inputs": [], "outputs": [{"name": "text", "type": "TEXT"}]},
        lambda _: {"text": "x", "_editor": editor, "_editor_picture": np.full((6, 8), 0.5, dtype=np.float32)},
    )


def _run(e, store):
    req = {
        "run_id": "r",
        "generation": 1,
        "targets": ["n"],
        "graph": {"kind": "inline", "graph": {"nodes": {"n": {"kind": "test.edited"}}, "wires": []}},
    }
    records = []
    reply = exec.run(e, req, records.append, CancelToken(), "test", store)
    return reply, records


def test_the_done_and_cached_records_carry_the_nodes_editor_data():
    e = engine().with_node(_edited({"t.kind": {"w": 8, "h": 6}}))
    store = exec.Memo()
    for want in ("done", "cached"):
        reply, records = _run(e, store)
        node = reply["nodes"]["n"]
        assert node["state"] == want, reply
        finished = [r for r in records if r["node_id"] == "n" and r["state"] == want]
        assert len(finished) == 1, records
        editor = finished[0].get("editor")
        assert editor is not None, f"{want}: the record carries the editor data: {finished[0]}"
        assert editor == node["editor"], "the record's is the reply's"
        assert editor["t.kind"]["w"] == 8 and editor["t.kind"]["h"] == 6
        picture = editor["t.kind"]["picture"]
        assert picture["kind"] == "rgba8" and (picture["w"], picture["h"]) == (8, 6), picture
        assert all("editor" not in r for r in records if r["state"] != want), "only the finishing record carries it"
        assert set(node.get("outputs", {})) == {"text"}, "the editor's keys aren't ports"


def test_a_node_that_gives_no_editor_data_sends_none():
    e = engine().with_node(_edited(None))
    reply, records = _run(e, exec.Memo())
    assert "editor" not in reply["nodes"]["n"]
    assert all("editor" not in r for r in records)
    # data that isn't JSON can't cross: none, not a failed run
    e = engine().with_node(_edited({"t.kind": {"bad": object()}}))
    reply, records = _run(e, exec.Memo())
    assert reply["nodes"]["n"]["state"] == "done" and "editor" not in reply["nodes"]["n"]
