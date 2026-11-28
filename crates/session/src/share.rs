//! The core Share Result node in the session (FR9, [`plumcraft_proto::share`]): what it shares
//! and in which format. No engine runs it ([`crate::convert::expand`] leaves it out of every
//! run, with its wire); the editor's `node.share` has the engine that made its value write it,
//! as Save Result… does, then opens the share sheet on the file.
//!
//! **The format** is Save Result…'s for the value wired in ([`crate::save_cmds::formats_for`] of
//! the wire's source), its default first. The node keeps a format's id; one that isn't among
//! them (a value of another type wired in since, a graph file's hostile value) is the default,
//! never an error.

use plumcraft_graph::{Graph, NodeId, PortRef};
use plumcraft_proto::catalogue::{SaveFormat, SchemaReply};
use plumcraft_proto::share::{FORMAT, KIND, PORT};

use crate::Session;

/// Is node `id` a Share Result node?
pub fn is_share(graph: &Graph, id: &NodeId) -> bool {
    graph.node(id).is_some_and(|n| n.kind == KIND)
}

/// The output wired into Share Result `id`, if one is.
pub fn source(graph: &Graph, id: &NodeId) -> Option<PortRef> {
    if !is_share(graph, id) {
        return None;
    }
    graph.wire_into(&PortRef::new(id.clone(), PORT)).map(|w| w.from.clone())
}

/// The formats Share Result `id` offers: Save Result…'s for the value wired in, its default
/// first. Empty while nothing is wired in, or nothing its engine saves takes the value.
pub fn formats<'a>(s: &'a Session, id: &NodeId) -> Vec<&'a SaveFormat> {
    formats_in(s.graph(), s.catalog(), id)
}

/// [`formats`] in `graph` with `catalog` (the scene's).
pub fn formats_in<'a>(graph: &Graph, catalog: &'a SchemaReply, id: &NodeId) -> Vec<&'a SaveFormat> {
    match source(graph, id) {
        Some(from) => crate::save_cmds::formats_in(graph, catalog, &from.node, &from.port),
        None => Vec::new(),
    }
}

/// The format id Share Result `id` keeps, if it keeps one (a string).
pub fn kept<'a>(graph: &'a Graph, id: &NodeId) -> Option<&'a str> {
    graph.node(id)?.values.get(FORMAT)?.as_str()
}

/// The format Share Result `id` shares in: `asked` (a format's id) or the one it keeps, when
/// that is among [`formats`], else the default (the first). None when there are none.
pub fn chosen<'a>(s: &'a Session, id: &NodeId, asked: Option<&str>) -> Option<&'a SaveFormat> {
    let offered = formats(s, id);
    let want = asked.or_else(|| kept(s.graph(), id));
    want.and_then(|w| offered.iter().find(|f| f.id == w).copied()).or_else(|| offered.first().copied())
}

/// Why Share Result `id` can't share now, if it can't (beside the shell's share sheet and the
/// engine's own rules, which `run.save` checks): nothing wired in, or no format takes it.
pub fn problem(s: &Session, id: &NodeId) -> Option<String> {
    problem_in(s.graph(), s.catalog(), id)
}

/// [`problem`] in `graph` with `catalog` (the scene's).
pub fn problem_in(graph: &Graph, catalog: &SchemaReply, id: &NodeId) -> Option<String> {
    let Some(from) = source(graph, id) else { return Some("wire a value into it to share".into()) };
    if formats_in(graph, catalog, id).is_empty() {
        let title = crate::node_title(graph, catalog, &from.node);
        return Some(format!("nothing its engine saves takes {title}'s {}", from.port));
    }
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn catalog() -> SchemaReply {
        let mut c: SchemaReply = serde_json::from_value(json!({"nodes": [
            {"id": "t.pic", "display": "Picture", "outputs": [{"name": "picture", "type": "ARRAY"}]},
            {"id": "t.note", "display": "Note", "outputs": [{"name": "text", "type": "TEXT"}]},
            {"id": "t.doc", "display": "Doc", "outputs": [{"name": "doc", "type": "x.t.doc"}]}]}))
        .unwrap();
        c.save_formats = serde_json::from_value(json!([
            {"id": "png", "label": "PNG Image", "extensions": ["png"], "media": ["ndarray"]},
            {"id": "npy", "label": "NumPy Array", "extensions": ["npy"], "media": ["ndarray"]},
            {"id": "txt", "label": "Plain Text", "extensions": ["txt"], "media": ["text"]}]))
        .unwrap();
        c
    }

    #[test]
    fn its_formats_are_save_results_for_the_value_wired_in() {
        let mut s = Session::new(catalog());
        let pic = NodeId::from(s.execute("node.add", &json!({"kind": "t.pic"})).unwrap()["id"].as_str().unwrap());
        let note = NodeId::from(s.execute("node.add", &json!({"kind": "t.note"})).unwrap()["id"].as_str().unwrap());
        let doc = NodeId::from(s.execute("node.add", &json!({"kind": "t.doc"})).unwrap()["id"].as_str().unwrap());
        let sh = NodeId::from(s.execute("node.add", &json!({"kind": KIND})).unwrap()["id"].as_str().unwrap());
        assert!(formats(&s, &sh).is_empty() && chosen(&s, &sh, None).is_none());
        assert_eq!(problem(&s, &sh).unwrap(), "wire a value into it to share");
        // any type wires in
        s.execute("wire.connect", &json!({"from": {"node": pic, "port": "picture"}, "to": {"node": sh, "port": PORT}})).unwrap();
        let ids = |s: &Session| formats(s, &sh).iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        let save: Vec<String> = crate::save_cmds::formats_for(&s, &pic, "picture").iter().map(|f| f.id.clone()).collect();
        assert_eq!(ids(&s), save, "exactly Save Result's, in its order");
        assert_eq!(ids(&s), ["png", "npy"]);
        assert_eq!(chosen(&s, &sh, None).unwrap().id, "png", "the same default");
        s.execute("node.set", &json!({"node": sh, "port": FORMAT, "value": "npy"})).unwrap();
        assert_eq!(chosen(&s, &sh, None).unwrap().id, "npy");
        assert_eq!(chosen(&s, &sh, Some("png")).unwrap().id, "png", "asked for beats kept");
        // a text wired in instead: the kept npy no longer fits, so the default
        s.execute("wire.connect", &json!({"from": {"node": note, "port": "text"}, "to": {"node": sh, "port": PORT}})).unwrap();
        assert_eq!(ids(&s), ["txt"]);
        assert_eq!(chosen(&s, &sh, None).unwrap().id, "txt");
        // hostile kept values are the default, never an error
        for bad in [json!(3), json!({"x": 1}), json!("nope"), json!(null)] {
            s.execute("node.set", &json!({"node": sh, "port": FORMAT, "value": bad})).unwrap();
            assert_eq!(chosen(&s, &sh, None).unwrap().id, "txt", "{bad}");
        }
        // a value no format takes
        s.execute("wire.connect", &json!({"from": {"node": doc, "port": "doc"}, "to": {"node": sh, "port": PORT}})).unwrap();
        assert!(problem(&s, &sh).unwrap().contains("nothing its engine saves takes"), "{:?}", problem(&s, &sh));
        assert!(source(s.graph(), &pic).is_none(), "only a Share Result has a source here");
    }

    /// A graph file keeps a Share Result, its wire and its format; one naming it with hostile
    /// values still opens, and shares in the default.
    #[test]
    fn a_share_result_round_trips_in_a_graph_file() {
        let dir = plumcraft_scratch::dir("share-node-file");
        let mut s = Session::new(catalog());
        let pic = s.execute("node.add", &json!({"kind": "t.pic"})).unwrap()["id"].as_str().unwrap().to_owned();
        let sh = s.execute("node.add", &json!({"kind": KIND, "pos": [300, 0]})).unwrap()["id"].as_str().unwrap().to_owned();
        s.execute("wire.connect", &json!({"from": {"node": pic, "port": "picture"}, "to": {"node": sh, "port": PORT}})).unwrap();
        s.execute("node.set", &json!({"node": sh, "port": FORMAT, "value": "npy"})).unwrap();
        let path = dir.join("shares.plum");
        s.execute("graph.saveAs", &json!({"path": path})).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(KIND), "{text}");
        let mut back = Session::new(catalog());
        back.execute("graph.open", &json!({"path": path})).unwrap();
        let id = NodeId::from(sh.as_str());
        assert_eq!(back.graph().node(&id).map(|n| n.kind.as_str()), Some(KIND));
        assert_eq!(source(back.graph(), &id).map(|p| p.node.0), Some(pic.clone()));
        assert_eq!(chosen(&back, &id, None).unwrap().id, "npy");
        assert!(back.graph().wire_problems(back.catalog()).is_empty(), "{:?}", back.graph().wire_problems(back.catalog()));
        // hostile: the format a number, an unknown field, the wire from a port that isn't there
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["nodes"][&sh]["values"][FORMAT] = json!({"not": "a format"});
        v["nodes"][&sh]["values"]["junk"] = json!([1, 2]);
        let bad = dir.join("hostile.plum");
        std::fs::write(&bad, serde_json::to_string(&v).unwrap()).unwrap();
        let mut h = Session::new(catalog());
        h.execute("graph.open", &json!({"path": bad})).unwrap();
        assert_eq!(chosen(&h, &id, None).unwrap().id, "png", "a hostile format is the default");
    }
}
