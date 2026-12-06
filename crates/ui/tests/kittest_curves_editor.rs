//! The curves editor (note 24 section 27, decision 2A): Apply Curve's `curves` input edited in
//! egui's own editor, as the Mac's, on the array engine in-process: the run's histogram and
//! preview arrive, a drag on the plot is one `curves.edit` (one undo step), and Equalize and Reset
//! are the core's commands.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::add;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use plumcraft_engine::host::Host;
use plumcraft_host::{Connection, InProc};
use plumcraft_session::Session;
use plumcraft_ui::EditorApp;
use plumcraft_ui::link::Link;
use serde_json::{Value, json};

fn until(h: &mut Harness<'static, EditorApp>, what: &str, done: impl Fn(&mut Harness<'static, EditorApp>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(h) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
}

fn editor_state(h: &mut Harness<'static, EditorApp>) -> Value {
    let ctx = h.ctx.clone();
    let r = h.state_mut().control_now(&ctx, "ui.inspect", &Value::Null)["result"].clone();
    r["editors"].as_array().and_then(|a| a.first()).map(|e| e["state"].clone()).unwrap_or(Value::Null)
}

fn points(h: &Harness<'static, EditorApp>, node: &str, channel: usize) -> Vec<(f64, f64)> {
    let v = common::value(h, node, "curves");
    plumcraft_proto::curves::parse_value(&v).unwrap()[channel].points.clone()
}

fn drag(h: &mut Harness<'static, EditorApp>, from: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
    for k in 1..=8 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 8.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn the_curves_editor_draws_the_run_and_edits_through_the_core() {
    let mut s = Session::new(plumcraft_array::engine().schema());
    let m = add(&mut s, "array.mandelbrot", 0.0, 0.0);
    let c = add(&mut s, "array.apply_curve", 400.0, 0.0);
    s.execute("wire.connect", &json!({"from": {"node": m, "port": "escape"}, "to": {"node": c, "port": "array"}})).unwrap();
    let host = Host::start(Box::new(|| Ok(plumcraft_array::engine())), None);
    host.wait_ready(Duration::from_secs(5));
    let conn: Arc<dyn Connection> = Arc::new(InProc(host));
    let app = EditorApp::new(s).with_link(Link::start(conn, "in-process", None).unwrap());
    let mut h = common::harness_pictured(app, egui::vec2(1400.0, 900.0));
    // opened with nothing from a run, it has its node run on its own for its data (B195)
    let opened = h.state_mut().try_run("node.editor", &json!({"node": c})).unwrap();
    assert!(opened.get("fetching").is_some(), "a run for the editor's data: {opened}");
    h.run_steps(1);
    assert_eq!(editor_state(&mut h)["kind"], "curves", "egui's own editor, not the value window");

    // the node's own run: the histogram and the live preview of the one channel
    until(&mut h, "the preview", |h| editor_state(h)["preview"] == true);
    h.run_steps(2);
    assert!(h.query_by_label("Red").is_none(), "one channel: All only");
    assert!(!h.get_by_label("Equalize").accesskit_node().is_disabled(), "the run's histogram is there");
    common::shot(&mut h, "curves-editor-after-run");

    // a drag from the middle of the plot upward: a point added and moved, one curves.edit
    let plot = h.get_by_label("Curve plot").rect();
    let mid = plot.center();
    drag(&mut h, mid, mid - egui::vec2(0.0, plot.height() * 0.25));
    let p = points(&h, &c, 0);
    assert_eq!(p.len(), 3, "{p:?}");
    assert!((p[1].0 - 0.5).abs() < 0.05 && p[1].1 > 0.65, "moved up: {p:?}");
    assert_eq!(editor_state(&mut h)["sent"], 1, "one command for the gesture");
    common::shot(&mut h, "curves-editor-dragged");

    // one undo step takes the whole gesture back
    h.state_mut().try_run("edit.undo", &json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(points(&h, &c, 0), vec![(0.0, 0.0), (1.0, 1.0)]);

    // Equalize: points at the histogram's quantiles; Reset: the straight line again
    h.get_by_label("Equalize").click();
    h.run_steps(3);
    assert!(points(&h, &c, 0).len() > 2, "equalized");
    h.get_by_label("Reset").click();
    h.run_steps(3);
    assert_eq!(points(&h, &c, 0), vec![(0.0, 0.0), (1.0, 1.0)]);
}
