//! The audio engine's catalogue: every node described, every port with a tooltip that says what
//! it is (`plumcraft_engine::help`).

#[test]
fn every_node_and_port_has_help() {
    let gaps = plumcraft_engine::help::gaps(&plumcraft_audio::engine().schema());
    assert!(gaps.is_empty(), "{} gaps in the audio engine's help:\n{}", gaps.len(), gaps.join("\n"));
}
