//! The text engine's catalogue: every node described, every port with a tooltip that says what
//! it is (`plumcraft_engine::help`), and the Python twin (`python/src/plumcraft_text`, whose
//! catalogue `python/tests/golden/text_schema.json` holds) saying the same words.

use plumcraft_proto::catalogue::{Port, SchemaReply};

#[test]
fn every_node_and_port_has_help() {
    let gaps = plumcraft_engine::help::gaps(&plumcraft_text::engine().schema());
    assert!(gaps.is_empty(), "{} gaps in the text engine's help:\n{}", gaps.len(), gaps.join("\n"));
}

/// A port's words: its name, label and tooltip.
fn words(p: &Port) -> (String, Option<String>, Option<String>) {
    (p.name.clone(), p.label.clone(), p.tooltip.clone())
}

#[test]
fn the_python_twin_has_the_same_help() {
    let golden = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../python/tests/golden/text_schema.json")).unwrap();
    let python: SchemaReply = serde_json::from_str(&golden).unwrap();
    let rust = plumcraft_text::engine().schema();
    assert_eq!(rust.families, python.families, "the families");
    let mut ids: Vec<&str> = rust.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut theirs: Vec<&str> = python.nodes.iter().map(|n| n.id.as_str()).collect();
    ids.sort_unstable();
    theirs.sort_unstable();
    assert_eq!(ids, theirs, "the same nodes");
    for r in &rust.nodes {
        let Some(p) = python.nodes.iter().find(|p| p.id == r.id) else { continue };
        assert_eq!((&r.display, &r.description, &r.family), (&p.display, &p.description, &p.family), "{}", r.id);
        assert_eq!(r.inputs.iter().map(words).collect::<Vec<_>>(), p.inputs.iter().map(words).collect::<Vec<_>>(), "{}'s inputs", r.id);
        assert_eq!(r.outputs.iter().map(words).collect::<Vec<_>>(), p.outputs.iter().map(words).collect::<Vec<_>>(), "{}'s outputs", r.id);
    }
}
