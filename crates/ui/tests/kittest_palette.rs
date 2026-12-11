//! Palettes in egui (note 31), driven by pointer on the array engine in-process: the parameter
//! editor's strip shows the palette wired in, faded, until the first edit copies it (2B); `+`, a
//! drag and the picker each send one `palette.*` command; the palette editor's window (3C) adds,
//! moves and resets; the Palette viewer shows the swatches (6A).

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

/// Two Edit Palette nodes, the first's palette wired into the second's `start`, run once.
fn wired() -> (Harness<'static, EditorApp>, String, String) {
    let mut s = Session::new(plumcraft_array::engine().schema());
    let src = add(&mut s, "array.edit_palette", 0.0, 0.0);
    let p = add(&mut s, "array.edit_palette", 400.0, 0.0);
    s.execute("palette.replace", &json!({"node": src, "colors": ["#ff0000", "#00ff00", "#0000ff"]})).unwrap();
    s.execute("wire.connect", &json!({"from": {"node": src, "port": "palette"}, "to": {"node": p, "port": "start"}})).unwrap();
    s.execute("node.parameters", &json!({"node": p})).unwrap();
    let host = Host::start(Box::new(|| Ok(plumcraft_array::engine())), None);
    host.wait_ready(Duration::from_secs(5));
    let conn: Arc<dyn Connection> = Arc::new(InProc(host));
    let app = EditorApp::new(s).with_link(Link::start(conn, "in-process", None).unwrap());
    let mut h = common::harness_pictured(app, egui::vec2(1400.0, 900.0));
    h.state_mut().try_run("run.start", &json!({})).unwrap();
    let node = p.clone();
    until(&mut h, "the run's start palette", move |h| {
        h.state().session.run.node(&node).and_then(|n| n.editor.get("palette")).is_some_and(|d| !d["start"].is_null())
    });
    h.run_steps(3);
    (h, src, p)
}

#[test]
fn the_strip_starts_from_the_wired_palette_and_every_change_is_a_command() {
    let (mut h, _, p) = wired();
    // the wired palette, faded, in the parameter editor's strip
    assert!(h.query_all_by_label("Colour 3: #0000ff").count() >= 2, "the palette wired in is shown, on the face and in the parameter editor");
    assert_eq!(common::value(&h, &p, "colors"), Value::Null, "nothing edited yet");
    // the source's own palette has its Reset; this one has none before an edit
    let resets = h.query_all_by_label("Reset Palette").count();
    common::shot(&mut h, "palette-strip-wired");

    // `+`: the first edit copies the wired palette and adds a copy of its last colour
    let plus = h.get_all_by_label("+").last().unwrap().rect();
    common::click_at(&mut h, plus.center());
    h.run_steps(2);
    assert_eq!(common::value(&h, &p, "colors"), json!(["#ff0000", "#00ff00", "#0000ff", "#0000ff"]));

    // a drag of the first swatch onto the third: one palette.move
    let first = h.get_all_by_label("Colour 1: #ff0000").last().unwrap().rect().center();
    let third = h.get_all_by_label("Colour 3: #0000ff").last().unwrap().rect().center();
    drag(&mut h, first, third);
    assert_eq!(common::value(&h, &p, "colors"), json!(["#00ff00", "#0000ff", "#ff0000", "#0000ff"]));

    // undo is the core's: the move, then the add
    h.state_mut().try_run("edit.undo", &json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(common::value(&h, &p, "colors"), json!(["#ff0000", "#00ff00", "#0000ff", "#0000ff"]));

    // the strip's Reset: back to the palette wired in, one palette.reset
    assert!(h.query_all_by_label("Reset Palette").count() > resets, "an edit can be reset");
    let reset = h.get_all_by_label("Reset Palette").last().unwrap().rect();
    common::click_at(&mut h, reset.center());
    h.run_steps(3);
    assert_eq!(common::value(&h, &p, "colors"), Value::Null, "Reset: the wired palette passes through again");
    assert!(h.query_all_by_label("Colour 3: #0000ff").count() >= 2, "the wired palette shown again");
    assert_eq!(h.query_all_by_label("Reset Palette").count(), resets, "nothing left to reset");
}

#[test]
fn the_palette_editor_adds_moves_and_resets() {
    let (mut h, _, p) = wired();
    h.state_mut().try_run("node.editor", &json!({"node": p})).unwrap();
    h.run_steps(3);
    let ctx = h.ctx.clone();
    let editors = h.state_mut().control_now(&ctx, "ui.inspect", &Value::Null)["result"]["editors"].clone();
    assert_eq!(editors[0]["kind"], "palette", "egui's own palette editor: {editors}");
    assert!(h.query_by_label_contains("The palette wired in").is_some());
    common::click(&mut h, "Add Colour");
    assert_eq!(common::value(&h, &p, "colors"), json!(["#ff0000", "#00ff00", "#0000ff", "#0000ff"]));
    let down = h.get_all_by_label("Move down").next().unwrap();
    assert!(!down.accesskit_node().is_disabled());
    down.click();
    h.run_steps(2);
    assert_eq!(common::value(&h, &p, "colors"), json!(["#00ff00", "#ff0000", "#0000ff", "#0000ff"]));
    common::shot(&mut h, "palette-editor");
    common::click(&mut h, "Reset");
    assert_eq!(common::value(&h, &p, "colors"), Value::Null, "Reset: the wired palette passes through again");
}

#[test]
fn the_palette_viewer_shows_the_swatches() {
    let (mut h, src, _) = wired();
    let r = h.state_mut().try_run("view.popout", &json!({"node": src, "port": "palette"})).unwrap();
    h.run_steps(4);
    let ctx = h.ctx.clone();
    let ui = h.state_mut().control_now(&ctx, "ui.inspect", &Value::Null)["result"].clone();
    let pane = &ui["popouts"][0]["pane"];
    assert_eq!((pane["viewer"].clone(), pane["viewers"][0].clone()), (json!("palette"), json!("palette")), "the Palette viewer is the default: {r} {pane}");
    let hexes: Vec<&str> = pane["state"]["colors"].as_array().unwrap().iter().filter_map(|c| c["hex"].as_str()).collect();
    assert_eq!(hexes, ["#ff0000", "#00ff00", "#0000ff"]);
    common::shot(&mut h, "palette-viewer");
}
