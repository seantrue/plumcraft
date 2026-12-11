//! The palette's commands (`docs/control-protocol.md`; the value `plumcraft_proto::palette`;
//! `docs/research/31-palettes.md`): every change the palette strip or the palette editor makes is
//! one of these, and one undo step, so the inline strip, the editor window, the control channel and
//! a script make the same edits. Each acts on a node's PALETTE input as `node.set` does, stores the
//! canonical value (`["#rrggbb", …]`), and is refused for a port a wire feeds.
//!
//! - `palette.add {node, port?, color?, at?}`: a colour inserted (the end by default; with no
//!   colour, a copy of the one before it, else mid grey);
//! - `palette.remove {node, port?, index}`;
//! - `palette.set {node, port?, index, color}`: one colour changed;
//! - `palette.move {node, port?, from, to}`: one colour moved, the rest keep their order;
//! - `palette.replace {node, port?, colors}`: the whole palette (a paste, a script);
//! - `palette.reset {node, port?}`: the edit cleared: the palette wired in again, else none.
//!
//! **Where an edit starts** (decision 2B): the port's own palette once it has one; until then the
//! palette the node's last run says it started from (`NodeReport.editor.palette.start`, the one
//! wired in), else an empty one. So the first edit copies the wired palette and changes it.
//!
//! `port` defaults to the input the node's `palette` editor names, else its only PALETTE input
//! with a widget.

use plumcraft_graph::{NodeId, PortRef};
use plumcraft_proto::catalogue::core_types::PALETTE;
use plumcraft_proto::palette::{self, Rgb};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, opt_str_param, str_param};
use crate::{Result, Session, SessionError};

/// The editor kind these commands edit.
pub const KIND: &str = "palette";

fn params(what: impl Into<String>) -> SessionError {
    SessionError::Params(what.into())
}

/// The node, its palette input, and the palette an edit starts from.
struct Target {
    node: NodeId,
    port: String,
    colors: Vec<Rgb>,
}

/// The PALETTE input a command edits on a node of kind `def`: the one named, else the one its
/// palette editor names, else its only PALETTE input with a widget.
fn port_of(def: &plumcraft_proto::catalogue::NodeDef, named: Option<&str>) -> Result<String> {
    if let Some(p) = named {
        return Ok(p.to_owned());
    }
    if let Some(e) = def.editor.as_ref().filter(|e| e.kind == KIND && !e.port.is_empty()) {
        return Ok(e.port.clone());
    }
    let mut ps = def.inputs.iter().filter(|q| q.ty == PALETTE && q.has_widget());
    match (ps.next(), ps.next()) {
        (Some(p), None) => Ok(p.name.clone()),
        (None, _) => Err(params(format!("{} has no palette to edit", def.id))),
        _ => Err(params(format!("{} has more than one palette: say which port", def.id))),
    }
}

/// What the node's last run says its palette started from (2B): the one wired in.
fn started_from(s: &Session, node: &NodeId) -> Option<Vec<Rgb>> {
    let start = s.run.node(&node.0)?.editor.get(KIND)?.get("start")?;
    (!start.is_null()).then(|| palette::parse_value(start))
}

fn target(s: &Session, p: &Value) -> Result<Target> {
    let node = NodeId::from(str_param(p, "node")?);
    let n = s.graph().node(&node).ok_or_else(|| params(format!("no node {node}")))?;
    let def = s.catalog().node(&n.kind).ok_or_else(|| params(format!("{} isn't in the catalogue", n.kind)))?;
    let port = port_of(def, opt_str_param(p, "port")?)?;
    let declared = def.inputs.iter().find(|q| q.name == port).ok_or_else(|| params(format!("{} has no input {port}", n.kind)))?;
    if declared.ty != PALETTE {
        return Err(params(format!("{port} is a {}, not a palette", declared.ty)));
    }
    if s.graph().wire_into(&PortRef::new(node.clone(), port.clone())).is_some() {
        return Err(params(format!("{port} comes from a wire: there is no palette here to edit")));
    }
    let current = plumcraft_graph::ports::current_value(def, n, &port, declared);
    let colors = if current.is_null() { started_from(s, &node).unwrap_or_default() } else { palette::parse_value(&current) };
    Ok(Target { node, port, colors })
}

/// Store `value` on the target's port as one undo step named `label`.
fn store_value(s: &mut Session, label: &str, node: NodeId, port: String, value: Value) -> Result<Value> {
    let at = PortRef::new(node, port);
    s.edit(label, |g, catalog| Ok(g.set_value_checked(catalog, &at, value.clone())?))?;
    Ok(json!({"palette": value}))
}

fn store(s: &mut Session, label: &str, t: Target) -> Result<Value> {
    let value = palette::to_value(&t.colors);
    store_value(s, label, t.node, t.port, value)
}

fn index(p: &Value, key: &str) -> Result<usize> {
    p.get(key).and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).ok_or_else(|| params(format!("{key} is a colour's place, from 0")))
}

fn color(p: &Value) -> Result<Rgb> {
    palette::parse_color(p.get("color").unwrap_or(&Value::Null)).map_err(params)
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let mut t = target(s, p)?;
    let at = match p.get("at") {
        None | Some(Value::Null) => None,
        Some(_) => Some(index(p, "at")?),
    };
    let c = match p.get("color") {
        None | Some(Value::Null) => {
            // a copy of the colour it follows, so a new swatch starts near its neighbour
            let before = at.unwrap_or(t.colors.len()).min(t.colors.len()).checked_sub(1);
            before.and_then(|i| t.colors.get(i).copied()).unwrap_or(palette::DEFAULT_COLOR)
        }
        Some(_) => color(p)?,
    };
    let placed = palette::add(&mut t.colors, at, c).map_err(params)?;
    let mut out = store(s, "Add Colour", t)?;
    out["index"] = json!(placed);
    Ok(out)
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let mut t = target(s, p)?;
    palette::remove(&mut t.colors, index(p, "index")?).map_err(params)?;
    store(s, "Remove Colour", t)
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let mut t = target(s, p)?;
    palette::set(&mut t.colors, index(p, "index")?, color(p)?).map_err(params)?;
    store(s, "Change Colour", t)
}

fn move_colour(s: &mut Session, p: &Value) -> Result<Value> {
    let mut t = target(s, p)?;
    palette::move_to(&mut t.colors, index(p, "from")?, index(p, "to")?).map_err(params)?;
    store(s, "Move Colour", t)
}

fn replace(s: &mut Session, p: &Value) -> Result<Value> {
    let mut t = target(s, p)?;
    t.colors = palette::parse_strict(p.get("colors").unwrap_or(&Value::Null)).map_err(params)?;
    store(s, "Replace Palette", t)
}

fn reset(s: &mut Session, p: &Value) -> Result<Value> {
    let t = target(s, p)?;
    store_value(s, "Reset Palette", t.node, t.port, Value::Null)
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    type Run = fn(&mut Session, &Value) -> Result<Value>;
    let spec = |id, label, params, run: Run| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal: true };
    vec![
        spec(
            "palette.add",
            "Add Colour",
            "{node, port?, color?: #rrggbb, at?: place from 0} -> {palette, index}: a colour inserted (the end by default; no colour: a copy of the one before, else grey), one undo step",
            add,
        ),
        spec("palette.remove", "Remove Colour", "{node, port?, index} -> {palette}: the colour at index taken out, one undo step", remove),
        spec("palette.set", "Change Colour", "{node, port?, index, color: #rrggbb} -> {palette}: one colour changed, one undo step", set),
        spec(
            "palette.move",
            "Move Colour",
            "{node, port?, from, to} -> {palette}: one colour moved to place to, the rest in order, one undo step",
            move_colour,
        ),
        spec("palette.replace", "Replace Palette", "{node, port?, colors: [#rrggbb] (at most 256)} -> {palette}: the whole palette, one undo step", replace),
        spec(
            "palette.reset",
            "Reset Palette",
            "{node, port?} -> {palette: null}: the edit cleared, so the palette wired in passes through again, one undo step",
            reset,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumcraft_proto::catalogue::SchemaReply;

    fn catalog() -> SchemaReply {
        serde_json::from_value(json!({
            "wire_types": [{"id": "PALETTE", "media": "palette"}],
            "nodes": [
                {"id": "t.pal", "display": "Palette", "editor": {"kind": "palette", "port": "colors"},
                 "inputs": [{"name": "start", "type": "PALETTE", "optional": true},
                            {"name": "colors", "type": "PALETTE", "socket": "widget", "optional": true}],
                 "outputs": [{"name": "palette", "type": "PALETTE"}]},
                {"id": "t.plain", "display": "Plain", "inputs": [{"name": "p", "type": "PALETTE", "socket": "both"}], "outputs": []},
                {"id": "t.src", "display": "Source", "inputs": [], "outputs": [{"name": "out", "type": "PALETTE"}]}
            ]
        }))
        .unwrap()
    }

    fn value(s: &Session, n: &str, port: &str) -> Value {
        s.graph().node(&NodeId::from(n)).and_then(|x| x.values.get(port).cloned()).unwrap_or(Value::Null)
    }

    fn session() -> (Session, String) {
        let mut s = Session::new(catalog());
        let n = s.execute("node.add", &json!({"kind": "t.pal"})).unwrap()["id"].as_str().unwrap().to_owned();
        (s, n)
    }

    #[test]
    fn every_edit_is_one_undo_step_and_canonical() {
        let (mut s, n) = session();
        s.execute("palette.add", &json!({"node": n, "color": "#FF0000"})).unwrap();
        let r = s.execute("palette.add", &json!({"node": n})).unwrap();
        assert_eq!(r["index"], 1);
        assert_eq!(value(&s, &n, "colors"), json!(["#ff0000", "#ff0000"]), "no colour: a copy of the one before");
        s.execute("palette.set", &json!({"node": n, "index": 1, "color": "#00f"})).unwrap();
        s.execute("palette.add", &json!({"node": n, "color": "#00ff00", "at": 0})).unwrap();
        assert_eq!(value(&s, &n, "colors"), json!(["#00ff00", "#ff0000", "#0000ff"]));
        s.execute("palette.move", &json!({"node": n, "from": 0, "to": 2})).unwrap();
        assert_eq!(value(&s, &n, "colors"), json!(["#ff0000", "#0000ff", "#00ff00"]));
        s.execute("palette.remove", &json!({"node": n, "index": 1})).unwrap();
        assert_eq!(value(&s, &n, "colors"), json!(["#ff0000", "#00ff00"]));
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(value(&s, &n, "colors"), json!(["#ff0000", "#0000ff", "#00ff00"]), "one undo step undoes one edit");
        s.execute("palette.replace", &json!({"node": n, "colors": ["#123456"]})).unwrap();
        assert_eq!(value(&s, &n, "colors"), json!(["#123456"]));
        s.execute("palette.reset", &json!({"node": n})).unwrap();
        assert_eq!(value(&s, &n, "colors"), Value::Null);
    }

    /// Decision 2B: until the palette is edited, an edit starts from the palette the last run says
    /// was wired in, so the first edit copies it and changes it.
    #[test]
    fn the_first_edit_starts_from_the_wired_palette() {
        let (mut s, n) = session();
        s.run.nodes.entry(n.clone()).or_default().editor.insert(KIND.into(), json!({"start": ["#ff0000", "#00ff00"]}));
        s.execute("palette.add", &json!({"node": n, "color": "#0000ff"})).unwrap();
        assert_eq!(value(&s, &n, "colors"), json!(["#ff0000", "#00ff00", "#0000ff"]));
        s.execute("palette.reset", &json!({"node": n})).unwrap();
        s.execute("palette.remove", &json!({"node": n, "index": 0})).unwrap();
        assert_eq!(value(&s, &n, "colors"), json!(["#00ff00"]), "after a reset the wired palette again");
    }

    #[test]
    fn bad_requests_are_refused_and_change_nothing() {
        let (mut s, n) = session();
        s.execute("palette.add", &json!({"node": n, "color": "#ffffff"})).unwrap();
        for (id, p) in [
            ("palette.add", json!({"node": n, "color": "white"})),
            ("palette.set", json!({"node": n, "index": 3, "color": "#000000"})),
            ("palette.set", json!({"node": n, "index": -1, "color": "#000000"})),
            ("palette.remove", json!({"node": n, "index": 1})),
            ("palette.move", json!({"node": n, "from": 0, "to": 1})),
            ("palette.replace", json!({"node": n, "colors": ["#000000", 4]})),
            ("palette.add", json!({"node": n, "port": "nope"})),
            ("palette.add", json!({"node": "ghost"})),
        ] {
            assert!(s.execute(id, &p).is_err(), "{id} {p}");
        }
        assert_eq!(value(&s, &n, "colors"), json!(["#ffffff"]));
    }

    #[test]
    fn the_only_palette_input_is_found_and_a_wired_one_is_refused() {
        let mut s = Session::new(catalog());
        let plain = s.execute("node.add", &json!({"kind": "t.plain"})).unwrap()["id"].as_str().unwrap().to_owned();
        s.execute("palette.add", &json!({"node": plain, "color": "#010203"})).unwrap();
        assert_eq!(value(&s, &plain, "p"), json!(["#010203"]));
        let src = s.execute("node.add", &json!({"kind": "t.src"})).unwrap()["id"].as_str().unwrap().to_owned();
        s.execute("wire.connect", &json!({"from": {"node": src, "port": "out"}, "to": {"node": plain, "port": "p"}})).unwrap();
        let e = s.execute("palette.add", &json!({"node": plain})).unwrap_err().to_string();
        assert!(e.contains("comes from a wire"), "{e}");
    }
}
