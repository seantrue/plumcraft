//! FR9 in the egui editor: a Share Result node (`core.share`, the maintainer: "warning on \"share
//! result\" for unsupported"). egui has no share sheet, so the node's Share Result… button is drawn
//! disabled with the core's reason, the node shows a warning, its format row offers the formats
//! Save Result… offers for the value wired in, and a run is not failed by it.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{add, session, shot};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use plumcraft_engine::host::Host;
use plumcraft_host::{Connection, InProc};
use plumcraft_ui::EditorApp;
use plumcraft_ui::link::Link;
use serde_json::json;

/// Text ("corgi") wired into a Share Result, on the text engine in this process.
fn rig() -> (Harness<'static, EditorApp>, String) {
    let mut s = session();
    let t = add(&mut s, "text.literal", 20.0, 20.0);
    s.execute("node.set", &json!({"node": t, "port": "text", "value": "corgi"})).unwrap();
    let sh = add(&mut s, plumcraft_proto::share::KIND, 420.0, 20.0);
    s.execute("wire.connect", &json!({"from": {"node": t, "port": "text"}, "to": {"node": sh, "port": plumcraft_proto::share::PORT}})).unwrap();
    let host = Host::start(Box::new(|| Ok(plumcraft_text::engine())), None);
    host.wait_ready(Duration::from_secs(5));
    let conn: Arc<dyn Connection> = Arc::new(InProc(host));
    let app = EditorApp::new(s).with_link(Link::start(conn, "in-process", None).unwrap());
    let h = common::harness_pictured(app, egui::vec2(1200.0, 700.0));
    (h, sh)
}

fn until(h: &mut Harness<'static, EditorApp>, what: &str, done: impl Fn(&EditorApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(h.state()) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
    h.run_steps(3);
}

#[test]
fn a_share_result_warns_and_its_button_is_disabled_with_the_cores_reason() {
    let (mut h, sh) = rig();
    h.run_steps(4);
    let reason = plumcraft_editor_core::canvas_cmds::SHARE_UNAVAILABLE;
    // the button, drawn disabled; a click shares nothing
    let button = h.get_by_label(plumcraft_editor_core::menu::SHARE_RESULT);
    assert!(button.accesskit_node().is_disabled(), "Share Result… is disabled in egui");
    button.click();
    h.run_steps(4);
    assert!(h.state().doc.asks.first(plumcraft_editor_core::asks::Kind::Share).is_none(), "no share ask");
    assert!(h.state().doc.session.save.pending.is_none(), "nothing saved");
    // the warning, on the node
    let warning = format!("{reason}: Share Result can't share here");
    assert!(h.query_by_label(&warning).is_some(), "the node warns: {warning}");
    // the format row: Save Result's formats for the text wired in, the default picked
    let ctx = h.ctx.clone();
    let scene = h.state_mut().control_now(&ctx, "scene.get", &json!({}));
    let face = scene["result"]["nodes"].as_array().unwrap().iter().find(|f| f["id"] == json!(sh)).cloned().unwrap();
    let row = face["inputs"].as_array().unwrap().iter().find(|r| r["key"] == json!("format")).cloned().unwrap();
    let t = h.state().doc.session.graph().nodes.keys().find(|k| k.0 != sh).cloned().unwrap();
    let save: Vec<String> = plumcraft_session::save_cmds::formats_for(&h.state().doc.session, &t, "text").iter().map(|f| f.id.clone()).collect();
    let offered: Vec<String> = row["widget"]["choices"].as_array().unwrap().iter().map(|c| c["value"].as_str().unwrap().to_owned()).collect();
    assert!(!save.is_empty());
    assert_eq!(offered, save, "Save Result's formats");
    assert_eq!(row["widget"]["value"], json!(save[0]), "its default");
    // a script is refused with the reason; the node's menu says it too
    let r = h.state_mut().control_now(&ctx, "ui.invoke", &json!({"command": "node.share", "params": {"node": sh}}));
    assert_eq!(r["error"], json!(format!("node.share is not available: {reason}")), "{r}");
    let menu = h.state_mut().control_now(&ctx, "menu.get", &json!({"context": {"kind": "node", "node": sh}}));
    let item = menu["result"]["items"].as_array().unwrap().iter().find(|i| i["command"] == json!("node.share")).cloned().unwrap();
    assert_eq!((item["enabled"].clone(), item["reason"].clone()), (json!(false), json!(reason)), "{item}");
    // a run is not failed by it: the value it holds is worked out
    h.state_mut().start_run_if_enabled();
    until(&mut h, "the run", |a| !a.session.run.running && a.session.run.node(&t.0).is_some_and(|n| n.state.is_some()));
    assert_eq!(h.state().session.run.errors(), 0);
    shot(&mut h, "share_node_warns");
}
