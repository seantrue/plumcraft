//! Palettes (note 31) through the executor: Palette's edit over the palette wired in, what it
//! tells its editor, its swatch-strip thumbnail, and Palette to Array and back.

mod common;

use common::{array, engine, error, json_out, ok, root, run};
use plumcraft_proto::display::Rendition;
use serde_json::{Value, json};

/// An array output's values as f64, row by row.
fn rows(a: &plumcraft_engine::Array) -> Vec<f64> {
    plumcraft_engine::arrays::values(a).expect("values").into_iter().map(f64::from).collect()
}

#[test]
fn an_edit_replaces_the_wired_palette_and_a_blank_edit_passes_it_through() {
    let e = engine(&root("palette-edit"));
    let start = json!(["#ff0000", "#00ff00"]);
    let graph = |colors: Value| {
        json!({
            "src": {"kind": "array.edit_palette", "values": {"colors": start}},
            "p": {"kind": "array.edit_palette", "values": {"colors": colors}},
        })
    };
    let r = ok(run(&e, graph(Value::Null), &[("src", "palette", "p", "start")], &["p"]));
    let a = array(&e, &r, "p", "palette");
    assert_eq!((a.dtype.as_str(), a.shape.as_slice(), a.table), ("<f8", &[2u64, 3][..], true), "the research software's table");
    assert_eq!(a.names, ["r", "g", "b"]);
    assert_eq!(rows(&a), [1.0, 0.0, 0.0, 0.0, 1.0, 0.0], "nothing edited: the palette wired in");
    assert_eq!(r.nodes["p"].editor["palette"]["start"], start, "the editor is told where it starts");
    match &r.nodes["p"].thumb {
        Some(Rendition::Rgba8 { w, h, summary, .. }) => assert_eq!((*w, *h, summary.as_str()), (160, 32, "palette, 2 colours")),
        other => panic!("a swatch strip, not {other:?}"),
    }
    let r = ok(run(&e, graph(json!(["#0000FF"])), &[("src", "palette", "p", "start")], &["p"]));
    assert_eq!(rows(&array(&e, &r, "p", "palette")), [0.0, 0.0, 1.0], "the edit");
    let alone = ok(run(&e, json!({"p": {"kind": "array.edit_palette", "values": {}}}), &[], &["p"]));
    assert_eq!(array(&e, &alone, "p", "palette").shape, [0u64, 3]);
    assert_eq!(alone.nodes["p"].editor["palette"]["start"], Value::Null);
    assert!(!matches!(alone.nodes["p"].thumb, Some(Rendition::Rgba8 { .. })), "an empty palette has no strip");
}

/// A palette wired in that isn't 8-bit (Pigment Palette's floats, an alpha column) comes out as it
/// came until it is edited; the editor sees it rounded.
#[test]
fn a_wired_table_passes_through_exactly() {
    let e = engine(&root("palette-exact"));
    let nodes = json!({
        "g": {"kind": "array.constant", "values": {"width": 4, "height": 2, "channels": 1, "value": 0.3}},
        "p": {"kind": "array.edit_palette", "values": {}},
    });
    let r = ok(run(&e, nodes, &[("g", "constant", "p", "start")], &["p", "g"]));
    let (a, g) = (array(&e, &r, "p", "palette"), array(&e, &r, "g", "constant"));
    assert_eq!((a.dtype.as_str(), a.shape.as_slice(), rows(&a)), (g.dtype.as_str(), g.shape.as_slice(), rows(&g)));
    assert_eq!(r.nodes["p"].editor["palette"]["start"], json!(["#4d4d4d", "#4d4d4d"]));
}

#[test]
fn to_an_array_and_back_is_the_same_palette() {
    let e = engine(&root("palette-array"));
    let p = json!(["#000000", "#1f77b4", "#ff7f0e", "#ffffff"]);
    let nodes = json!({
        "p": {"kind": "array.edit_palette", "values": {"colors": p}},
        "b": {"kind": "array.array_to_palette", "values": {}},
        "t": {"kind": "array.palette_to_array", "values": {}},
        "c": {"kind": "array.array_to_palette", "values": {}},
    });
    let r = ok(run(&e, nodes, &[("p", "palette", "b", "table"), ("b", "palette", "t", "palette"), ("t", "table", "c", "table")], &["b", "t", "c"]));
    let a = array(&e, &r, "t", "table");
    assert_eq!((a.shape.as_slice(), a.table), (&[4u64, 3][..], true));
    assert_eq!(a.names, ["r", "g", "b"]);
    assert_eq!(json_out(&r, "b", "palette"), p);
    assert_eq!(json_out(&r, "c", "palette"), p);
}

#[test]
fn a_table_with_alpha_reads_and_too_few_columns_is_refused() {
    let e = engine(&root("palette-alpha"));
    // a gradient's columns as rows: (3, 4) here is r, g, b, a for three colours
    let nodes = |cols: u64| {
        json!({
            "g": {"kind": "array.constant", "values": {"width": cols, "height": 3, "channels": 1, "value": 0.5}},
            "b": {"kind": "array.array_to_palette", "values": {}},
        })
    };
    let r = ok(run(&e, nodes(4), &[("g", "constant", "b", "table")], &["b"]));
    assert_eq!(json_out(&r, "b", "palette"), json!(["#808080", "#808080", "#808080"]));
    let r = run(&e, nodes(2), &[("g", "constant", "b", "table")], &["b"]);
    assert!(error(&r, "b").contains("needs r, g and b"), "{}", error(&r, "b"));
}
