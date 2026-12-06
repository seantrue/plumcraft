//! B195: the mask editor (any value editor) gets its node's data as the node finishes, not when
//! the whole run replies, and an editor opened with nothing from a run has its node run on its own
//! for it. On the array engine in this process, with Paint Mask feeding a node held back until the
//! test lets it go (the slow stroke simulation of the report).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use plumcraft_editor_core::document::{Document, execute, turn};
use plumcraft_engine::{Cx, Inputs, Node, Outputs};
use plumcraft_proto::catalogue::{NodeDef, Port};
use plumcraft_proto::error::NodeError;
use plumcraft_proto::event::NodeState;
use plumcraft_session::Session;
use serde_json::{Value, json};

/// Takes an array and gives it back once `open` is set (or the run is cancelled); counts its
/// runs.
struct Hold {
    open: Arc<AtomicBool>,
    runs: Arc<AtomicUsize>,
}

impl Node for Hold {
    fn def(&self) -> NodeDef {
        NodeDef {
            id: "test.hold".into(),
            display: "Hold".into(),
            inputs: vec![Port { name: "in".into(), ty: "ARRAY".into(), ..Default::default() }],
            outputs: vec![Port { name: "out".into(), ty: "ARRAY".into(), ..Default::default() }],
            ..Default::default()
        }
    }

    fn run(&self, i: &Inputs, cx: &mut Cx) -> Result<Outputs, NodeError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        let t0 = Instant::now();
        while !self.open.load(Ordering::SeqCst) && !cx.cancelled() && t0.elapsed() < Duration::from_secs(120) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let v = i.get("in").cloned().ok_or_else(|| NodeError::new(NodeError::OP, "no input"))?;
        Ok(Outputs::from([("out".to_owned(), v)]))
    }
}

struct Scene {
    d: Document,
    paint: String,
    hold: String,
    open: Arc<AtomicBool>,
    runs: Arc<AtomicUsize>,
}

impl Drop for Scene {
    fn drop(&mut self) {
        // never leave the engine's thread waiting
        self.open.store(true, Ordering::SeqCst);
    }
}

/// Mandelbrot → Paint Mask → Hold, on the array engine with Hold added, in this process.
fn scene() -> Scene {
    let (open, runs) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let make = {
        let (open, runs) = (open.clone(), runs.clone());
        move || plumcraft_array::engine().with_node(Box::new(Hold { open: open.clone(), runs: runs.clone() }))
    };
    let schema = make().schema();
    let host = plumcraft_engine::host::Host::start(Box::new(move || Ok(make())), None);
    host.wait_ready(Duration::from_secs(20));
    let conn: Arc<dyn plumcraft_host::Connection> = Arc::new(plumcraft_host::InProc(host));
    let mut d = Document::new(Session::new(schema));
    d.link_now(plumcraft_editor_core::link::Link::start(conn, "in-process", None).unwrap());
    let add = |d: &mut Document, kind: &str, x: f64| execute(d, "node.add", &json!({"kind": kind, "pos": [x, 0]})).unwrap()["id"].as_str().unwrap().to_owned();
    let m = add(&mut d, "array.mandelbrot", 0.0);
    let paint = add(&mut d, "array.paint_mask", 300.0);
    let hold = add(&mut d, "test.hold", 600.0);
    execute(&mut d, "wire.connect", &json!({"from": {"node": m, "port": "escape"}, "to": {"node": paint, "port": "picture"}})).unwrap();
    execute(&mut d, "wire.connect", &json!({"from": {"node": paint, "port": "mask"}, "to": {"node": hold, "port": "in"}})).unwrap();
    Scene { d, paint, hold, open, runs }
}

/// Turn `d` until `until` holds, for at most 20 seconds: whether it did.
fn turn_until(d: &mut Document, until: impl Fn(&Document) -> bool) -> bool {
    let t0 = Instant::now();
    while !until(d) {
        if t0.elapsed() > Duration::from_secs(20) {
            return false;
        }
        turn(d);
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

fn mask_data(d: &Document, node: &str) -> Option<Value> {
    d.session.run.node(node).and_then(|n| n.editor.get("mask")).cloned()
}

/// The report's case: Paint Mask is done in milliseconds, the node below it holds the run, and
/// the editor has its picture all the same.
#[test]
fn the_editor_has_its_nodes_data_while_a_slow_node_downstream_holds_the_run() {
    let mut s = scene();
    let sent = execute(&mut s.d, "run.start", &json!({})).unwrap();
    assert!(sent.get("run_id").is_some(), "{sent}");
    let paint = s.paint.clone();
    let arrived = turn_until(&mut s.d, |d| mask_data(d, &paint).is_some());
    let hold = s.d.session.run.node(&s.hold).and_then(|n| n.state);
    assert!(arrived, "no editor data in 20 s while the run waits for the held node (it is {hold:?}): it waited for the reply");
    assert!(s.d.session.run.running, "the held node still holds the run");
    assert!(!hold.is_some_and(NodeState::is_terminal), "{hold:?}");
    let data = mask_data(&s.d, &s.paint).unwrap();
    assert_eq!(data["picture"]["kind"], "rgba8", "the picture to paint on: {data}");
    assert!(data["w"].as_u64().is_some_and(|w| w > 0), "{data}");
    // opened now, the editor has what it needs: no run of its own over the one in flight
    let opened = execute(&mut s.d, "node.editor", &json!({"node": s.paint})).unwrap();
    assert!(opened.get("fetching").is_none(), "{opened}");
    s.open.store(true, Ordering::SeqCst);
    assert!(turn_until(&mut s.d, |d| !d.session.run.running), "the run ends once let go");
    assert_eq!(mask_data(&s.d, &s.paint).unwrap(), data, "the reply's is the same");
}

/// A document no run has touched: opening the editor runs its node on its own (and what it needs
/// upstream), not the node below it, and the picture arrives.
#[test]
fn opening_an_editor_with_no_data_runs_its_node_on_its_own() {
    let mut s = scene();
    assert!(mask_data(&s.d, &s.paint).is_none());
    let opened = execute(&mut s.d, "node.editor", &json!({"node": s.paint})).unwrap();
    let fetching = opened.get("fetching").and_then(Value::as_str).map(str::to_owned);
    assert!(fetching.is_some(), "a run for the editor's data: {opened}");
    assert_eq!(s.d.session.run.needed.len(), 2, "Mandelbrot and Paint Mask, not Hold: {:?}", s.d.session.run.needed);
    let paint = s.paint.clone();
    assert!(turn_until(&mut s.d, |d| mask_data(d, &paint).is_some() && !d.session.run.running), "the picture arrived");
    assert_eq!(s.runs.load(Ordering::SeqCst), 0, "the node below wasn't run");
    assert!(s.d.session.run.node(&s.hold).is_none_or(|n| n.state.is_none()), "nor shown as running");
    // once only: open again, or turn on, and nothing more runs
    execute(&mut s.d, "node.editor", &json!({"node": s.paint, "open": false})).unwrap();
    let again = execute(&mut s.d, "node.editor", &json!({"node": s.paint})).unwrap();
    assert!(again.get("fetching").is_none(), "it has its data: {again}");
    turn(&mut s.d);
    assert!(!s.d.session.run.running);
}

/// Opened while a run that will compute the node is in flight: no run of its own (the data comes
/// with the node's record); opened while one that won't is in flight: its own once that ends.
#[test]
fn an_editor_opened_during_a_run_waits_for_it() {
    let mut s = scene();
    // a run of the held node's branch is in flight, holding: Paint Mask is part of it
    execute(&mut s.d, "run.start", &json!({})).unwrap();
    let opened = execute(&mut s.d, "node.editor", &json!({"node": s.paint})).unwrap();
    assert!(opened.get("fetching").is_none(), "the run in flight computes it: {opened}");
    let paint = s.paint.clone();
    assert!(turn_until(&mut s.d, |d| mask_data(d, &paint).is_some()), "from the run in flight");
    s.open.store(true, Ordering::SeqCst);
    assert!(turn_until(&mut s.d, |d| !d.session.run.running));
    assert_eq!(s.runs.load(Ordering::SeqCst), 1, "one run, the person's");
}
