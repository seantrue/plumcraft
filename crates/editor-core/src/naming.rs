//! Names edited in place (N4 slice 3): a node's title, a group's or a frame's name, a net's, a
//! named port's, a wire's slice, the net label for every use of an output, a promoted
//! parameter's label. Before, each was a menu item the shell did itself (`rename.node`,
//! `rename.frame`, …, `Item::local`), which golden rule 4 doesn't allow ("No exceptions to the
//! rule", the maintainer). Now `name.edit {target}` opens the editor, the core's state, published
//! as the scene's `view.name` with where the text goes (`rect`, graph units: the face's title,
//! the frame's tab, the group's band, the net's tag, the input's row, the wire's middle), and
//! `name.set {text}` commits it through the command that owns the name, one undo step; Escape
//! is `name.edit {open: false}`. A shell puts one native text field over `rect`, as it does for
//! a row (`row.edit`, 12.10), so typing is the platform's.

use plumcraft_graph::{FrameId, GroupId, NetKey, NodeId, PortRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::control::check_fields;
use crate::selection::shown_id;

/// What is named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum NameTarget {
    /// A node's title (`node.title`; blank goes back to its type's name).
    Node { node: String },
    /// A group's name (`group.rename`).
    Group { group: String },
    /// A frame's title (`frame.set {title}`).
    Frame { frame: String },
    /// A net's name (`net.rename`).
    Net {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
    },
    /// An input made one of the graph's parameters (`graph.port.name`), or a named port's name
    /// (`graph.port.rename`).
    Port { node: String, port: String },
    /// A wire's slice (`wire.slice`; blank clears it).
    Slice { node: String, port: String },
    /// Every wire from an output drawn through one net (`output.label`).
    Label { node: String, port: String },
    /// A promoted parameter's label (`group.editPromoted {newLabel}`), or with `field` its help
    /// line (`doc`) or a bound of its range (`min`, `max`); empty goes back to the port's own.
    Promoted {
        group: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<PromotedField>,
    },
}

/// What of a promoted parameter is edited besides its label (decision 3A, 2026-11-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PromotedField {
    /// The help line (`group.editPromoted {doc}`); empty shows the port's own.
    Doc,
    /// The lowest value (`group.editPromoted {min}`); empty clears it.
    Min,
    /// The highest value (`group.editPromoted {max}`); empty clears it.
    Max,
}

impl PromotedField {
    fn parse(v: &Value) -> Result<Option<PromotedField>, String> {
        match v.get("field") {
            None | Some(Value::Null) => Ok(None),
            Some(f) => match f.as_str() {
                Some("doc") => Ok(Some(PromotedField::Doc)),
                Some("min") => Ok(Some(PromotedField::Min)),
                Some("max") => Ok(Some(PromotedField::Max)),
                _ => Err("field must be doc, min or max".into()),
            },
        }
    }
}

/// A promoted parameter's inner port, as the catalogue declares it (None when its node or type
/// is gone, or the address no longer resolves).
pub fn promoted_port<'a>(
    graph: &plumcraft_graph::Graph,
    catalog: &'a plumcraft_proto::catalogue::SchemaReply,
    at: &PortRef,
) -> Option<&'a plumcraft_proto::catalogue::Port> {
    let n = graph.node(&at.node)?;
    let def = catalog.node(&n.kind)?;
    plumcraft_graph::resolve_input(def, n, &at.node, &at.port).ok().map(|r| r.port)
}

/// Why `port` (the promoted parameter's inner port) takes no range, if it doesn't: only numbers
/// have one.
pub fn no_range_reason(port: Option<&plumcraft_proto::catalogue::Port>, at: &PortRef) -> Option<String> {
    use plumcraft_proto::catalogue::scalars;
    match port {
        None => Some(format!("{at} is not in the catalogue")),
        Some(p) if p.ty != scalars::FLOAT && p.ty != scalars::INT => Some(format!("only numbers have a range ({at} is {})", p.ty)),
        Some(_) => None,
    }
}

/// A bound as the field shows it: `2`, `0.5`, empty for none.
pub fn bound_text(v: Option<f64>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

/// The name being edited: the scene's `view.name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NameEdit {
    pub target: NameTarget,
    /// What the field starts with.
    pub text: String,
    /// Shown greyed in an empty field (a node's type name).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// What is being named, for the field's accessibility label ("Frame title").
    pub label: String,
    /// Where the field goes, graph units `[x0, y0, x1, y1]` (the shell keeps it at least legible,
    /// as a row's editor).
    pub rect: [f64; 4],
}

fn s<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 512).ok_or_else(|| format!("{k} must be a non-empty string"))
}

/// Read `name.edit`'s target: `{node}`, `{group}`, `{frame}`, `{net, group?}`, `{port: {node,
/// port}}`, `{slice: {node, port}}` (the wire into it), `{label: {node, port}}` (an output),
/// `{promoted: {group, label, field?: "doc" | "min" | "max"}}`.
pub fn parse_target(p: &Value) -> Result<NameTarget, String> {
    let port_of = |v: &Value| -> Result<(String, String), String> {
        check_fields(v, &["node", "port"])?;
        Ok((s(v, "node")?.to_owned(), s(v, "port")?.to_owned()))
    };
    if let Some(v) = p.get("port") {
        let (node, port) = port_of(v)?;
        return Ok(NameTarget::Port { node, port });
    }
    if let Some(v) = p.get("slice") {
        let (node, port) = port_of(v)?;
        return Ok(NameTarget::Slice { node, port });
    }
    if let Some(v) = p.get("label") {
        let (node, port) = port_of(v)?;
        return Ok(NameTarget::Label { node, port });
    }
    if let Some(v) = p.get("promoted") {
        check_fields(v, &["group", "label", "field"])?;
        return Ok(NameTarget::Promoted { group: s(v, "group")?.to_owned(), label: s(v, "label")?.to_owned(), field: PromotedField::parse(v)? });
    }
    if p.get("net").is_some() {
        let group = match p.get("group") {
            None | Some(Value::Null) => None,
            Some(_) => Some(s(p, "group")?.to_owned()),
        };
        return Ok(NameTarget::Net { name: s(p, "net")?.to_owned(), group });
    }
    if p.get("node").is_some() {
        return Ok(NameTarget::Node { node: s(p, "node")?.to_owned() });
    }
    if p.get("frame").is_some() {
        return Ok(NameTarget::Frame { frame: s(p, "frame")?.to_owned() });
    }
    if p.get("group").is_some() {
        return Ok(NameTarget::Group { group: s(p, "group")?.to_owned() });
    }
    Err("name what to edit: node, group, frame, net (with group?), port, slice, label or promoted".into())
}

fn rect_of(r: crate::plain::Rect) -> [f64; 4] {
    crate::geometry::rect_json(r)
}

/// The editor for `target`, checked against the document: what it starts with and where it goes.
pub fn open(d: &crate::document::Document, target: NameTarget) -> Result<NameEdit, String> {
    use crate::plain::{Point, Rect};
    let session = &d.session;
    let graph = session.graph();
    let catalog = session.catalog();
    let snap = &d.snapshot;
    let face_rect = |id: &str| snap.face_by_id(id).map(|(_, r)| r);
    // a face's title: its measured title part, else the header's width less the icon and menu
    let title_rect = |id: &str| -> Option<Rect> {
        let (nid, r) = snap.face_by_id(id)?;
        if let Some(t) = snap.part_rect(nid, crate::geometry::part::TITLE) {
            return Some(Rect::from_min_max(t.min, Point::new(t.max.x.max(t.min.x + 120.0).min(r.max.x - 4.0), t.max.y)));
        }
        let h = snap.face_header_of(nid).unwrap_or(28.0);
        Some(Rect::from_min_max(Point::new(r.min.x + 28.0, r.min.y + 3.0), Point::new((r.max.x - 28.0).max(r.min.x + 60.0), r.min.y + h - 3.0)))
    };
    let row_rect = |node: &str, port: &str| -> Option<Rect> {
        let face = crate::scene::faces(&d.scene_inputs(&crate::theme::DEFAULT, None, &std::collections::HashMap::new(), &[]));
        let (fi, k) = crate::inline::find(&face, node, port)?;
        let f = face.get(fi)?;
        let (nid, r) = snap.face_by_id(&f.id)?;
        snap.row_rect(nid, i32::try_from(k).ok()?).or_else(|| {
            let y = snap.pin_at(nid, false, u32::try_from(k).ok()?)?.y;
            Some(Rect::from_min_max(Point::new(r.min.x + 8.0, y - 10.0), Point::new(r.max.x - 8.0, y + 10.0)))
        })
    };
    let fallback = || Rect::from_min_max(Point::new(0.0, 0.0), Point::new(200.0, 22.0));
    let edit = match &target {
        NameTarget::Node { node } => {
            let id = NodeId::from(node.as_str());
            let n = graph.node(&id).ok_or_else(|| format!("no node {}", shown_id(node)))?;
            let hint = plumcraft_session::display_name(catalog, &n.kind);
            NameEdit {
                text: n.title.clone().unwrap_or_default(),
                hint,
                label: "Node title".into(),
                rect: rect_of(title_rect(node).unwrap_or_else(fallback)),
                target,
            }
        }
        NameTarget::Group { group } => {
            let g = graph.group(&GroupId::from(group.as_str())).ok_or_else(|| format!("no group {}", shown_id(group)))?;
            let r = snap
                .group_rect_by_id(group)
                .map(|r| Rect::from_min_max(Point::new(r.min.x + 24.0, r.min.y + 2.0), Point::new((r.max.x - 8.0).max(r.min.x + 140.0), r.min.y + 26.0)))
                .or_else(|| title_rect(&format!("group:{group}")))
                .unwrap_or_else(fallback);
            NameEdit { text: g.name.clone(), hint: String::new(), label: "Group name".into(), rect: rect_of(r), target }
        }
        NameTarget::Frame { frame } => {
            let f = graph.frames.get(&FrameId(frame.clone())).ok_or_else(|| format!("no frame {}", shown_id(frame)))?;
            let r = snap
                .frame_by_id(frame)
                .map(|(_, tab, _)| Rect::from_min_max(Point::new(tab.min.x + 18.0, tab.min.y), Point::new(tab.max.x.max(tab.min.x + 160.0), tab.max.y)))
                .unwrap_or_else(fallback);
            NameEdit { text: f.title.clone(), hint: String::new(), label: "Frame title".into(), rect: rect_of(r), target }
        }
        NameTarget::Net { name, group } => {
            let key = NetKey { group: group.as_deref().map(GroupId::from), name: name.clone() };
            if graph.net(&key).is_none() {
                return Err(format!("no net {}", shown_id(name)));
            }
            let r = snap
                .driver_tag_rect(name, group.as_deref())
                .map(|r| Rect::from_min_max(r.min, Point::new(r.max.x.max(r.min.x + 140.0), r.max.y)))
                .unwrap_or_else(fallback);
            NameEdit { text: name.clone(), hint: String::new(), label: "Net name".into(), rect: rect_of(r), target }
        }
        NameTarget::Port { node, port } => {
            let at = PortRef::new(node.as_str(), port.as_str());
            if graph.node(&at.node).is_none() {
                return Err(format!("no node {}", shown_id(node)));
            }
            let text = graph.name_of_port(&at).map(str::to_owned).unwrap_or_default();
            if text.is_empty() && graph.wire_into(&at).is_some() {
                return Err("a wired input can't be named".into());
            }
            let r = row_rect(node, port).unwrap_or_else(|| face_rect(node).unwrap_or_else(fallback));
            NameEdit { text, hint: port.clone(), label: "Port name".into(), rect: rect_of(r), target }
        }
        NameTarget::Slice { node, port } => {
            let at = PortRef::new(node.as_str(), port.as_str());
            let w = graph.wire_into(&at).ok_or_else(|| format!("no wire into {}.{}", shown_id(node), shown_id(port)))?;
            let id = format!("{node}.{port}");
            let mid = snap.wire_by_id(&id).and_then(|w| crate::wire_path::chain_middle(&w.chain));
            let r = mid.map_or_else(fallback, |m| Rect::from_min_max(Point::new(m.x - 60.0, m.y - 11.0), Point::new(m.x + 60.0, m.y + 11.0)));
            NameEdit { text: w.slice.clone().unwrap_or_default(), hint: "1:-1".into(), label: "Slice".into(), rect: rect_of(r), target }
        }
        NameTarget::Label { node, port } => {
            let id = NodeId::from(node.as_str());
            let n = graph.node(&id).ok_or_else(|| format!("no node {}", shown_id(node)))?;
            if catalog.node(&n.kind).and_then(|d| d.output(port)).is_none() {
                return Err(format!("{} has no output {}", shown_id(node), shown_id(port)));
            }
            let r = face_rect(node).and_then(|r| {
                let (nid, _) = snap.face_by_id(node)?;
                let k = (0..snap.pin_count(nid, true)).find(|k| snap.pin_port(nid, true, *k as u32).is_some_and(|p| p.port == *port))?;
                let p = snap.pin_at(nid, true, k as u32)?;
                Some(Rect::from_min_max(Point::new(r.max.x + 8.0, p.y - 11.0), Point::new(r.max.x + 168.0, p.y + 11.0)))
            });
            NameEdit { text: port.clone(), hint: String::new(), label: "Net name".into(), rect: rect_of(r.unwrap_or_else(fallback)), target }
        }
        NameTarget::Promoted { group, label, field } => {
            let g = graph.group(&GroupId::from(group.as_str())).ok_or_else(|| format!("no group {}", shown_id(group)))?;
            let pr = g.promoted.iter().find(|p| p.label == *label).ok_or_else(|| format!("{} has no parameter {}", shown_id(group), shown_id(label)))?;
            let r = snap.group_rect_by_id(group).or_else(|| face_rect(&format!("group:{group}"))).unwrap_or_else(fallback);
            // a help line is a sentence: a wider field, inside the group's own width
            let wide = if *field == Some(PromotedField::Doc) { 360.0 } else { 220.0 };
            let right = (r.min.x + wide).min(r.max.x - 4.0).max(r.min.x + 140.0);
            let r = Rect::from_min_max(Point::new(r.min.x + 24.0, r.min.y + 2.0), Point::new(right, r.min.y + 26.0));
            let port = promoted_port(graph, catalog, &pr.port);
            let (text, hint, what) = match field {
                None => (label.clone(), String::new(), "Parameter label"),
                Some(PromotedField::Doc) => {
                    let own = port.and_then(|p| p.tooltip.clone()).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "no help line".into());
                    (pr.doc.clone(), own, "Parameter help line")
                }
                Some(f @ (PromotedField::Min | PromotedField::Max)) => {
                    if let Some(why) = no_range_reason(port, &pr.port) {
                        return Err(why);
                    }
                    let (mine, own, what) = if *f == PromotedField::Min {
                        (pr.min, port.and_then(|p| p.min), "Parameter minimum")
                    } else {
                        (pr.max, port.and_then(|p| p.max), "Parameter maximum")
                    };
                    let hint = own.map_or_else(|| "none".to_owned(), |v| format!("{} (the port's)", bound_text(Some(v))));
                    (bound_text(mine), hint, what)
                }
            };
            NameEdit { text, hint, label: what.into(), rect: rect_of(r), target }
        }
    };
    Ok(edit)
}

/// The command `name.set {text}` runs for `target`, and its params; none when nothing changes.
pub fn commit(d: &crate::document::Document, target: &NameTarget, text: &str) -> Result<Option<(&'static str, Value)>, String> {
    let graph = d.session.graph();
    let t = text.trim();
    Ok(match target {
        NameTarget::Node { node } => {
            let n = graph.node(&NodeId::from(node.as_str())).ok_or_else(|| format!("no node {}", shown_id(node)))?;
            (n.title.as_deref().unwrap_or("") != t).then(|| ("node.title", json!({"node": node, "title": t})))
        }
        NameTarget::Group { group } => {
            let g = graph.group(&GroupId::from(group.as_str())).ok_or_else(|| format!("no group {}", shown_id(group)))?;
            if t.is_empty() {
                return Err("a group needs a name".into());
            }
            (g.name != t).then(|| ("group.rename", json!({"group": group, "name": t})))
        }
        NameTarget::Frame { frame } => {
            let f = graph.frames.get(&FrameId(frame.clone())).ok_or_else(|| format!("no frame {}", shown_id(frame)))?;
            (f.title != t).then(|| ("frame.set", json!({"frame": frame, "title": t})))
        }
        NameTarget::Net { name, group } => {
            if t.is_empty() {
                return Err("a net needs a name".into());
            }
            (name != t).then(|| ("net.rename", json!({"name": name, "group": group, "to": t})))
        }
        NameTarget::Port { node, port } => {
            let at = PortRef::new(node.as_str(), port.as_str());
            match graph.name_of_port(&at) {
                Some(old) if t.is_empty() => Some(("graph.port.unname", json!({"name": old}))),
                Some(old) => (old != t).then(|| ("graph.port.rename", json!({"name": old, "to": t}))),
                None if t.is_empty() => None,
                None => Some(("graph.port.name", json!({"port": {"node": node, "port": port}, "name": t}))),
            }
        }
        NameTarget::Slice { node, port } => {
            let at = PortRef::new(node.as_str(), port.as_str());
            let w = graph.wire_into(&at).ok_or_else(|| format!("no wire into {}.{}", shown_id(node), shown_id(port)))?;
            let now = w.slice.as_deref().unwrap_or("");
            (now != t).then(|| ("wire.slice", json!({"to": {"node": node, "port": port}, "slice": if t.is_empty() { Value::Null } else { json!(t) }})))
        }
        NameTarget::Label { node, port } => {
            if t.is_empty() {
                return Err("a net needs a name".into());
            }
            Some(("output.label", json!({"from": {"node": node, "port": port}, "name": t})))
        }
        NameTarget::Promoted { group, label, field } => {
            let g = graph.group(&GroupId::from(group.as_str())).ok_or_else(|| format!("no group {}", shown_id(group)))?;
            let p = g.promoted.iter().find(|p| p.label == *label).ok_or_else(|| format!("no parameter {label} in {}", g.name))?;
            let edit = |k: &str, v: Value| ("group.editPromoted", json!({"group": group, "label": label, (k): v}));
            match field {
                // empty: back to the default, the inner port's own name (FR5)
                None if t.is_empty() => (label != &plumcraft_graph::default_promoted_label(&p.port)).then(|| edit("newLabel", json!(""))),
                None => (label != t).then(|| edit("newLabel", json!(t))),
                // empty: the port's own help line shows again
                Some(PromotedField::Doc) => (p.doc != t).then(|| edit("doc", json!(t))),
                Some(f @ (PromotedField::Min | PromotedField::Max)) => {
                    let (word, now) = if *f == PromotedField::Min { ("min", p.min) } else { ("max", p.max) };
                    if let Some(why) = no_range_reason(promoted_port(graph, d.session.catalog(), &p.port), &p.port) {
                        return Err(why);
                    }
                    // empty clears the bound (the port's own applies); anything else is a number
                    let new = if t.is_empty() {
                        None
                    } else {
                        let what = if *f == PromotedField::Min { "the minimum" } else { "the maximum" };
                        Some(t.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{what} must be a number, or empty for the port's own"))?)
                    };
                    // min <= max here too, so the words name what was typed (the graph checks it again,
                    // with the inner port's own range)
                    if let Some(v) = new {
                        match f {
                            PromotedField::Min if p.max.is_some_and(|hi| v > hi) => {
                                return Err(format!("the minimum {v} is above the maximum {}", bound_text(p.max)));
                            }
                            PromotedField::Max if p.min.is_some_and(|lo| v < lo) => {
                                return Err(format!("the maximum {v} is below the minimum {}", bound_text(p.min)));
                            }
                            _ => {}
                        }
                    }
                    (now != new).then(|| edit(word, new.map_or(Value::Null, |v| json!(v))))
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    //! Decision 3A (2026-11-29): a promoted input's help line and range from the core's menus,
    //! through the core's one-line editor, so a shell that shows the core's menus needs nothing.
    use crate::document::{Document, execute};
    use crate::menu::{Context, Facts, Item, Parts, context};
    use plumcraft_graph::{GroupId, PortRef};
    use plumcraft_session::Session;
    use serde_json::{Value, json};

    /// A collapsed group of text.repeat (`times`, INT 0..1e6) and text.replace (`find`, STRING),
    /// both promoted.
    fn doc() -> (Document, String, String, String) {
        let mut d = Document::new(Session::new(plumcraft_text::engine().schema()));
        let add =
            |d: &mut Document, kind: &str, x: f64| execute(d, "node.add", &json!({"kind": kind, "pos": [x, 0]})).unwrap()["id"].as_str().unwrap().to_owned();
        let rep = add(&mut d, "text.repeat", 0.0);
        let swap = add(&mut d, "text.replace", 300.0);
        let g = execute(&mut d, "group.create", &json!({"nodes": [rep, swap], "name": "Words", "collapsed": true})).unwrap()["id"].as_str().unwrap().to_owned();
        execute(&mut d, "group.promote", &json!({"group": g, "port": {"node": rep, "port": "times"}})).unwrap();
        execute(&mut d, "group.promote", &json!({"group": g, "port": {"node": swap, "port": "find"}})).unwrap();
        (d, g, rep, swap)
    }

    fn row_menu(d: &Document, node: &str, port: &str) -> Vec<Item> {
        context(&Parts::of(&d.session), &Facts::default(), &Context::Input { port: PortRef::new(node, port) })
    }

    fn summary(items: &[Item]) -> Vec<(String, bool)> {
        items.iter().map(|i| (if i.separator { "-".to_owned() } else { i.label.clone() }, i.enabled)).collect()
    }

    fn promoted(d: &Document, g: &str, port: &str) -> plumcraft_graph::Promoted {
        d.session.graph().group(&GroupId::from(g)).unwrap().promoted.iter().find(|p| p.port.port == port).unwrap().clone()
    }

    fn set(d: &mut Document, g: &str, label: &str, field: &str, text: &str) -> Result<Value, String> {
        execute(d, "name.edit", &json!({"promoted": {"group": g, "label": label, "field": field}}))?;
        execute(d, "name.set", &json!({"text": text}))
    }

    #[test]
    fn a_numeric_promoted_row_offers_help_line_and_range() {
        let (d, _, rep, _) = doc();
        let items = row_menu(&d, &rep, "times");
        let s = |l: &str, e: bool| (l.to_owned(), e);
        assert_eq!(
            summary(&items),
            [
                s("Rename Parameter…", true),
                s("Help Line…", true),
                s("Minimum…", true),
                s("Maximum…", true),
                s("-", true),
                s("Use the Port's Own Name", false),
                s("Use the Port's Own Help Line", false),
                s("Use the Port's Own Range", false),
            ]
        );
        // every item is a command the registry knows (rule 4)
        for it in items.iter().filter(|i| !i.separator) {
            let c = it.command.as_deref().unwrap();
            assert!(plumcraft_session::find(c).is_some() || crate::canvas_cmds::find(c).is_some(), "{c}");
        }
        assert_eq!(
            items[2].params,
            Some(json!({"promoted": {"group": items[2].params.as_ref().unwrap()["promoted"]["group"], "label": "times", "field": "min"}}))
        );
        assert!(items[7].reason.as_deref().is_some_and(|r| r.contains("port's own")), "{:?}", items[7].reason);
    }

    #[test]
    fn a_text_promoted_row_has_the_range_items_disabled_with_why() {
        let (mut d, g, _, swap) = doc();
        let items = row_menu(&d, &swap, "find");
        let min = items.iter().find(|i| i.label == "Minimum…").unwrap();
        assert!(!min.enabled && min.reason.as_deref().is_some_and(|r| r.contains("only numbers have a range")), "{min:?}");
        assert!(items.iter().find(|i| i.label == "Maximum…").is_some_and(|i| !i.enabled));
        assert!(items.iter().all(|i| i.label != "Use the Port's Own Range"));
        assert!(items.iter().find(|i| i.label == "Help Line…").is_some_and(|i| i.enabled));
        // and the editor refuses to open on it, with the same words
        let e = execute(&mut d, "name.edit", &json!({"promoted": {"group": g, "label": "find", "field": "max"}})).unwrap_err();
        assert!(e.contains("only numbers have a range"), "{e}");
        assert!(d.naming.is_none());
    }

    #[test]
    fn the_help_line_is_set_and_cleared_through_the_name_editor() {
        let (mut d, g, rep, _) = doc();
        let open = execute(&mut d, "name.edit", &json!({"promoted": {"group": g, "label": "times", "field": "doc"}})).unwrap();
        assert_eq!(open["text"], "");
        assert_eq!(open["label"], "Parameter help line");
        assert!(open["hint"].as_str().unwrap().starts_with("How many copies"), "the port's own as the hint: {open}");
        assert_eq!(open["target"], json!({"promoted": {"group": g, "label": "times", "field": "doc"}}));
        let r = execute(&mut d, "name.set", &json!({"text": "  How often the words repeat "})).unwrap();
        assert_eq!(r["ran"], "group.editPromoted");
        assert_eq!(promoted(&d, &g, "times").doc, "How often the words repeat");
        assert!(d.naming.is_none(), "the editor closes");
        assert!(row_menu(&d, &rep, "times").iter().find(|i| i.label == "Use the Port's Own Help Line").is_some_and(|i| i.enabled));
        // the same text again is no step
        assert_eq!(set(&mut d, &g, "times", "doc", "How often the words repeat").unwrap()["unchanged"], true);
        // empty goes back to the port's own
        set(&mut d, &g, "times", "doc", "").unwrap();
        assert_eq!(promoted(&d, &g, "times").doc, "");
        // one undo step each
        execute(&mut d, "edit.undo", &json!({})).unwrap();
        assert_eq!(promoted(&d, &g, "times").doc, "How often the words repeat");
    }

    #[test]
    fn the_range_is_checked_in_the_core_and_an_empty_entry_clears_it() {
        let (mut d, g, rep, _) = doc();
        let open = execute(&mut d, "name.edit", &json!({"promoted": {"group": g, "label": "times", "field": "min"}})).unwrap();
        assert_eq!((open["text"].as_str(), open["hint"].as_str(), open["label"].as_str()), (Some(""), Some("0 (the port's)"), Some("Parameter minimum")));
        // not numbers: refused, the editor stays open with why
        for bad in ["two", "inf", "NaN", "1e999", "3,5"] {
            let e = execute(&mut d, "name.set", &json!({"text": bad})).unwrap_err();
            assert!(e.contains("must be a number"), "{bad}: {e}");
            assert!(d.naming.is_some());
        }
        // outside the inner port's own range (0..1e6)
        let e = execute(&mut d, "name.set", &json!({"text": "-1"})).unwrap_err();
        assert!(e.contains("outside"), "{e}");
        execute(&mut d, "name.set", &json!({"text": "2"})).unwrap();
        set(&mut d, &g, "times", "max", "10").unwrap();
        let p = promoted(&d, &g, "times");
        assert_eq!((p.min, p.max), (Some(2.0), Some(10.0)));
        // min <= max, each way
        assert!(set(&mut d, &g, "times", "min", "20").unwrap_err().contains("above the maximum 10"));
        execute(&mut d, "name.edit", &json!({"open": false})).unwrap();
        assert!(set(&mut d, &g, "times", "max", "1.5").unwrap_err().contains("below the minimum 2"));
        execute(&mut d, "name.edit", &json!({"open": false})).unwrap();
        let e = set(&mut d, &g, "times", "max", "2000000").unwrap_err();
        assert!(e.contains("outside"), "{e}");
        execute(&mut d, "name.edit", &json!({"open": false})).unwrap();
        // the editor shows what is set, the menu offers the reset
        let open = execute(&mut d, "name.edit", &json!({"promoted": {"group": g, "label": "times", "field": "max"}})).unwrap();
        assert_eq!(open["text"], "10");
        assert_eq!(open["hint"], "1000000 (the port's)");
        // empty clears that bound only
        execute(&mut d, "name.set", &json!({"text": " "})).unwrap();
        let p = promoted(&d, &g, "times");
        assert_eq!((p.min, p.max), (Some(2.0), None));
        let items = row_menu(&d, &rep, "times");
        let reset = items.iter().find(|i| i.label == "Use the Port's Own Range").unwrap();
        assert!(reset.enabled);
        execute(&mut d, reset.command.as_deref().unwrap(), reset.params.as_ref().unwrap()).unwrap();
        let p = promoted(&d, &g, "times");
        assert_eq!((p.min, p.max), (None, None));
    }

    #[test]
    fn a_whole_number_ports_bound_must_be_whole() {
        let (mut d, g, ..) = doc();
        let e = set(&mut d, &g, "times", "min", "2.5").unwrap_err();
        assert!(e.contains("the bound of a whole-number port must be a whole number"), "{e}");
        assert!(d.naming.is_some(), "the field stays open");
        execute(&mut d, "name.set", &json!({"text": "3.0"})).unwrap();
        assert_eq!(promoted(&d, &g, "times").min, Some(3.0));
        // the command itself refuses it too, whoever sends it (egui's group window)
        assert!(execute(&mut d, "group.editPromoted", &json!({"group": g, "label": "times", "max": 7.25})).is_err());
    }

    #[test]
    fn a_bad_target_is_refused() {
        let (mut d, g, ..) = doc();
        for t in [
            json!({"promoted": {"group": g, "label": "times", "field": "step"}}),
            json!({"promoted": {"group": g, "label": "times", "field": 3}}),
            json!({"promoted": {"group": g, "label": "times", "range": "min"}}),
            json!({"promoted": {"group": g, "label": "nope", "field": "doc"}}),
            json!({"promoted": {"group": "g99", "label": "times", "field": "min"}}),
        ] {
            assert!(execute(&mut d, "name.edit", &t).is_err(), "{t}");
        }
        // no field is the label, as before
        let open = execute(&mut d, "name.edit", &json!({"promoted": {"group": g, "label": "times", "field": null}})).unwrap();
        assert_eq!(open["label"], "Parameter label");
        assert_eq!(open["target"], json!({"promoted": {"group": g, "label": "times"}}));
    }

    #[test]
    fn the_groups_parameters_submenu_has_each_parameters_items() {
        let (d, g, rep, _) = doc();
        let items = context(&Parts::of(&d.session), &Facts::default(), &Context::Proxy { group: GroupId::from(g.as_str()) });
        let params = items.iter().find(|i| i.label == "Parameters of Words").unwrap_or_else(|| panic!("{:?}", summary(&items)));
        let labels: Vec<&str> = params.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["times", "find"]);
        assert_eq!(summary(&params.items[0].items), summary(&row_menu(&d, &rep, "times")));
        assert!(params.items[1].items.iter().find(|i| i.label == "Minimum…").is_some_and(|i| !i.enabled));
    }

    #[test]
    fn the_help_line_and_range_are_saved_with_the_graph() {
        let (mut d, g, ..) = doc();
        set(&mut d, &g, "times", "doc", "Copies").unwrap();
        set(&mut d, &g, "times", "min", "1").unwrap();
        set(&mut d, &g, "times", "max", "8").unwrap();
        let file = serde_json::to_value(d.session.graph()).unwrap();
        let p = file["groups"][&g]["promoted"].as_array().unwrap().iter().find(|p| p["label"] == "times").unwrap().clone();
        assert_eq!((&p["doc"], &p["min"], &p["max"]), (&json!("Copies"), &json!(1.0), &json!(8.0)), "{p}");
    }
}
