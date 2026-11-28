//! The core Share Result node (FR9; the maintainer, 2026-11-28: "1 yes, 2 any value, core node,
//! warning on \"share result\" for unsupported", and "FR9 - same format as \"Save ...\" node.").
//!
//! It takes any value on one input and has no outputs. Its face carries a Share Result… button
//! and a format choice: pressing the button has the engine that made the value write it to a file
//! in the chosen format (the formats Save Result… offers for that value, with the same default),
//! then the shell's share sheet opens on the file. No engine runs it: before a run (or a save) it
//! is left out with its wire, so a run only computes the value wired into it. A shell with no
//! share sheet shows the button disabled, with the reason, and a warning on the node.
//!
//! Nothing here shares anything: the editor does, through `node.share`.

use std::sync::LazyLock;

use serde_json::json;

use crate::catalogue::{NodeDef, Port, Socket, scalars};

/// The node's kind. Core defines it; no engine runs it (it is left out of every run).
pub const KIND: &str = "core.share";
/// Its one input: the value shared.
pub const PORT: &str = "value";
/// Its format choice: a save format's id (the catalogue's `save_formats`), or null for the
/// value's default (the first Save Result… offers).
pub const FORMAT: &str = "format";
/// The type of its input: no engine declares it, and it takes a wire of any type.
pub const TYPE: &str = "SHARE";

/// What the node does, as the palette and its header say it.
const ABOUT: &str = "Sends the value wired into it with the platform's share sheet, as a file in the format chosen (the formats Save Result… offers for that value, the same one first). It shares when its Share Result… button is pressed, not when the graph runs; a run only works out the value.";

static DEF: LazyLock<NodeDef> = LazyLock::new(|| NodeDef {
    id: KIND.into(),
    display: "Share Result".into(),
    category: vec!["Building blocks".into(), "Share".into()],
    description: ABOUT.into(),
    inputs: vec![
        Port {
            name: PORT.into(),
            ty: TYPE.into(),
            socket: Some(Socket::Socket),
            tooltip: Some("Any value: a picture, a text, a table, a sound…".into()),
            default: json!(null),
            ..Default::default()
        },
        Port {
            name: FORMAT.into(),
            ty: scalars::ENUM.into(),
            socket: Some(Socket::Widget),
            tooltip: Some("The file's format: the ones Save Result… offers for the value wired in, its default first".into()),
            default: json!(null),
            ..Default::default()
        },
    ],
    outputs: Vec::new(),
    family: "core".into(),
    icon: "share".into(),
    ..Default::default()
});

/// The Share Result node's definition, which every catalogue the editor shows holds.
pub fn def() -> &'static NodeDef {
    &DEF
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::SchemaReply;

    #[test]
    fn every_catalogue_has_it_and_its_input_takes_any_type() {
        let c = SchemaReply::default();
        let d = c.node(KIND).unwrap();
        assert_eq!(d.display, "Share Result");
        assert!(d.outputs.is_empty(), "it gives nothing on");
        for ty in ["ARRAY", "TEXT", "x.pack.doc", "FLOAT", "ANY"] {
            assert!(c.accepts(ty, TYPE), "{ty}");
        }
        assert!(!c.accepts(TYPE, "TEXT"), "nothing is of its type");
        // it round-trips as JSON as any node type does
        let back: NodeDef = serde_json::from_value(serde_json::to_value(d).unwrap()).unwrap();
        assert_eq!(&back, d);
    }
}
