//! The mask editor (note 24 section 27, decision 2A): Paint Mask's edit painted in egui's own
//! editor, as the Mac's, on the array engine in-process: the run's picture arrives, a drag on the
//! canvas is one `mask.stroke` (one undo step) whose file is read back, and Clear is the core's.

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

fn drag(h: &mut Harness<'static, EditorApp>, from: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.run_steps(1);
    for k in 1..=10 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 10.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(3);
}

#[test]
fn the_mask_editor_paints_on_the_run_and_strokes_through_the_core() {
    let edits = plumcraft_scratch::dir("kittest-mask-editor");
    let mut s = Session::new(plumcraft_array::engine().schema());
    let m = add(&mut s, "array.mandelbrot", 0.0, 0.0);
    let p = add(&mut s, "array.paint_mask", 400.0, 0.0);
    s.execute("wire.connect", &json!({"from": {"node": m, "port": "escape"}, "to": {"node": p, "port": "picture"}})).unwrap();
    let host = Host::start(Box::new(|| Ok(plumcraft_array::engine())), None);
    host.wait_ready(Duration::from_secs(5));
    let conn: Arc<dyn Connection> = Arc::new(InProc(host));
    let app = EditorApp::new(s).with_link(Link::start(conn, "in-process", None).unwrap());
    let mut h = common::harness_pictured(app, egui::vec2(1400.0, 900.0));
    // an unsaved document's edits go to the folder the person chose (here, a scratch one)
    h.state_mut().try_run("mask.folder", &json!({"folder": edits})).unwrap();
    // opened with nothing from a run, it has its node run on its own for its picture (B195)
    let opened = h.state_mut().try_run("node.editor", &json!({"node": p})).unwrap();
    assert!(opened.get("fetching").is_some(), "a run for the editor's picture: {opened}");
    h.run_steps(1);
    assert_eq!(editor_state(&mut h)["kind"], "mask", "egui's own editor, not the value window");
    until(&mut h, "the node's own run's picture", |h| editor_state(h)["picture"] == true);
    h.run_steps(3);
    assert!(h.get_by_label("Clear").accesskit_node().is_disabled(), "nothing painted yet");
    common::shot(&mut h, "mask-editor-after-run");

    // a drag across the canvas: painted as the pointer goes, one mask.stroke on lift, its file read back
    let area = h.get_by_label("Mask canvas").rect();
    let mean_before = editor_state(&mut h)["mean"].as_f64().unwrap();
    drag(&mut h, area.center() - egui::vec2(150.0, 0.0), area.center() + egui::vec2(150.0, 40.0));
    let st = editor_state(&mut h);
    assert_eq!(st["sent"], 1, "{st}");
    let value = common::value(&h, &p, "edit");
    let file = value.as_str().unwrap_or_default().to_owned();
    assert!(file.ends_with(".png") && std::path::Path::new(&file).is_file(), "the stroke's file: {value}");
    assert_eq!(st["value"], value, "the editor shows the core's file");
    assert!(st["mean"].as_f64().unwrap() > mean_before, "painted towards 1: {st}");
    // `\` over the canvas cycles the view: the mask alone shows the stroke
    h.hover_at(area.center());
    h.run_steps(1);
    h.event(egui::Event::Text("\\".into()));
    h.run_steps(3);
    assert_eq!(editor_state(&mut h)["view"], "mask");
    common::shot(&mut h, "mask-editor-stroked");

    // one undo step takes the stroke back; Clear is the core's
    h.state_mut().try_run("edit.undo", &json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(common::value(&h, &p, "edit"), json!(""));
    assert!((editor_state(&mut h)["mean"].as_f64().unwrap() - mean_before).abs() < 1e-3, "the start again");
    h.state_mut().try_run("edit.redo", &json!({})).unwrap();
    h.run_steps(3);
    h.get_by_label("Clear").click();
    h.run_steps(3);
    assert_eq!(common::value(&h, &p, "edit"), json!(""));
}
