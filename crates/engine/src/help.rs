//! Help text in a catalogue: every node described, every port (input, parameter, output, and a
//! choice's sub-ports) with a tooltip that says more than its name, and every family described.
//!
//! The engines in PlumCraft's own repository (text, audio) call [`gaps`] in their tests and fail
//! on what it returns; any engine can. It is not a conformance case (`plumcraft-conform`): an
//! engine with thin help still conforms.

use plumcraft_proto::catalogue::{Port, SchemaReply};

/// The shortest node description that says anything (the array engine's rule).
pub const MIN_DESCRIPTION: usize = 20;
/// The fewest words in a tooltip: a bare unit ("dB") or a name is not help.
pub const MIN_TOOLTIP_WORDS: usize = 3;

/// Every gap in `schema`'s help, one line each (`node.port: why`), in catalogue order. Empty
/// when the help is complete.
pub fn gaps(schema: &SchemaReply) -> Vec<String> {
    let mut out = Vec::new();
    for f in &schema.families {
        if f.description.trim().chars().count() < MIN_DESCRIPTION {
            out.push(format!("family {}: no description", f.id));
        }
    }
    for n in &schema.nodes {
        if n.description.trim().chars().count() < MIN_DESCRIPTION {
            out.push(format!("{}: no description", n.id));
        }
        if !n.family.is_empty() && !schema.families.iter().any(|f| f.id == n.family) {
            out.push(format!("{}: family {} isn't declared", n.id, n.family));
        }
        for (side, ports) in [("in", &n.inputs), ("out", &n.outputs)] {
            for p in ports.iter() {
                port_gaps(&format!("{}.{side}.{}", n.id, p.name), p, &mut out);
            }
        }
    }
    out
}

fn port_gaps(at: &str, p: &Port, out: &mut Vec<String>) {
    if let Some(why) = tooltip_gap(p) {
        out.push(format!("{at}: {why}"));
    }
    for (choice, subs) in p.options.iter().flatten() {
        for s in subs {
            port_gaps(&format!("{at}[{choice}].{}", s.name), s, out);
        }
    }
}

/// Why a port's tooltip is no help, if it isn't.
pub fn tooltip_gap(p: &Port) -> Option<&'static str> {
    let Some(tip) = p.tooltip.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
        return Some("no tooltip");
    };
    let said = plain(tip);
    if said == plain(&p.name) || p.label.as_deref().is_some_and(|l| said == plain(l)) {
        return Some("the tooltip repeats the port's name");
    }
    if said.split_whitespace().count() < MIN_TOOLTIP_WORDS {
        return Some("the tooltip is too short to say what the port is");
    }
    None
}

/// Lower case, letters and digits only, words split at `_` and punctuation.
fn plain(s: &str) -> String {
    let spaced: String = s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use plumcraft_proto::catalogue::{Family, NodeDef};

    use super::*;

    fn port(name: &str, label: Option<&str>, tip: Option<&str>) -> Port {
        Port { name: name.into(), ty: "FLOAT".into(), label: label.map(Into::into), tooltip: tip.map(Into::into), ..Default::default() }
    }

    #[test]
    fn tooltips_that_say_nothing_are_gaps() {
        assert_eq!(tooltip_gap(&port("db", None, None)), Some("no tooltip"));
        assert_eq!(tooltip_gap(&port("db", None, Some("  "))), Some("no tooltip"));
        assert_eq!(tooltip_gap(&port("fade_in", None, Some("Fade in"))), Some("the tooltip repeats the port's name"));
        assert_eq!(tooltip_gap(&port("x", Some("Target peak"), Some("target peak."))), Some("the tooltip repeats the port's name"));
        assert_eq!(tooltip_gap(&port("level", Some("Gain"), Some("dB"))), Some("the tooltip is too short to say what the port is"));
        assert_eq!(tooltip_gap(&port("db", None, Some("dB"))), Some("the tooltip repeats the port's name"));
        assert_eq!(tooltip_gap(&port("db", Some("Gain"), Some("The change in level, in dB"))), None);
    }

    #[test]
    fn nodes_families_and_sub_ports_are_checked() {
        let mut choice = port("mode", None, Some("How the node works"));
        choice.options = Some([("fast".to_owned(), vec![port("steps", None, None)])].into());
        let schema = SchemaReply {
            families: vec![Family { id: "f".into(), display: "F".into(), description: String::new() }],
            nodes: vec![NodeDef {
                id: "e.n".into(),
                family: "g".into(),
                inputs: vec![choice],
                outputs: vec![port("out", None, Some("The result of the node"))],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(gaps(&schema), ["family f: no description", "e.n: no description", "e.n: family g isn't declared", "e.n.in.mode[fast].steps: no tooltip"]);
    }
}
