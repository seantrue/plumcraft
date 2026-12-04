//! Pop-out viewers on the core's viewer state (the maintainer's decision 5A, research note 24
//! section 27; the egui audit's items 13 and 14), driven as a person would and by script:
//!
//! - **Table**: a header click sorts (`viewer.table {sort, desc}`), the pager pages (`{page}`),
//!   colour by value is `{colored}`; a script's sort and page show.
//! - **Outline**: a click opens or closes a member (`viewer.tree {expand | collapse}` by JSON
//!   pointer), Collapse All is `{collapseAll}`; a script's open member shows.
//! - **Audio**: Play, Pause, Loop, the level and a click on the waveform are `viewer.audio`; the
//!   player follows a script's play, seek and level.
//! - **Chart**: a drag brushes x (`viewer.select {brush}`), a pinch zooms x (`viewer.range {x}`,
//!   Reset Zoom `{reset}`), the pointer reads the core's hit test, and the chart's kind is
//!   `viewer.chart`; a script's range and selection show.
//!
//! The state asserted is the core's (`session.views.popouts[].state`, the value's selection, the
//! graph's chart spec), and what the viewer drew from it (`ui.inspect`'s pop-out state).

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::click_at;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use plumcraft_engine::host::Host;
use plumcraft_engine::{Array, Audio, Cx, Data, Engine, Inputs, Node, Outputs};
use plumcraft_host::{Connection, InProc};
use plumcraft_proto::catalogue::{NodeDef, Port, core_types};
use plumcraft_proto::error::NodeError;
use plumcraft_proto::session::EngineInfo;
use plumcraft_session::Session;
use plumcraft_session::viewer_state::ViewerState;
use plumcraft_ui::EditorApp;
use plumcraft_ui::link::Link;
use serde_json::{Value, json};

/// Rows of the table: more than two pages of 500.
const ROWS: usize = 1200;

/// `serial` counts up, `rank` down: a sort by either reverses the other.
fn table() -> Data {
    Data::Json(json!({"columns": [
        {"name": "serial", "type": "INT", "values": (0..ROWS).collect::<Vec<_>>()},
        {"name": "rank", "type": "INT", "values": (0..ROWS).map(|i| ROWS - 1 - i).collect::<Vec<_>>()},
    ]}))
}

fn outline() -> Data {
    Data::Json(json!({"name": "corgi", "toys": ["ball", "rope"], "vet": {"visits": [3, 5]}}))
}

/// Two seconds of a quiet tone at 8 kHz.
fn sound() -> Data {
    let samples: Vec<f32> = (0..16_000).map(|i| ((i as f32) * 0.05).sin() * 0.1).collect();
    Data::Audio(Audio { sample_rate: 8000, channels: 1, samples: Arc::from(samples) })
}

/// Forty points, `x` 0 to 39.
fn points() -> Data {
    let v: Vec<u8> = (0..40).flat_map(|i| [i as f32, ((i * 7) % 13) as f32]).flat_map(f32::to_le_bytes).collect();
    Data::Array(Array { names: vec!["x".into(), "y".into()], table: true, ..Array::new("<f4", vec![40, 2], v) })
}

/// A node that outputs a fixed value.
struct Fixed {
    id: &'static str,
    ty: &'static str,
    make: fn() -> Data,
}

impl Node for Fixed {
    fn def(&self) -> NodeDef {
        NodeDef {
            id: self.id.into(),
            display: self.id.into(),
            category: vec!["Testing".into()],
            family: "test".into(),
            outputs: vec![Port { name: "out".into(), ty: self.ty.into(), ..Default::default() }],
            ..Default::default()
        }
    }

    fn run(&self, _: &Inputs, _: &mut Cx) -> Result<Outputs, NodeError> {
        Ok(Outputs::from([("out".to_owned(), (self.make)())]))
    }
}

fn engine() -> Engine {
    let info = EngineInfo { id: "states".into(), name: "States".into(), version: "1".into(), salt: "states".into(), ..Default::default() };
    let mut e = Engine::new(info)
        .with_wire_type(core_types::table())
        .with_wire_type(core_types::json())
        .with_wire_type(core_types::audio())
        .with_wire_type(core_types::array());
    for (id, ty, make) in [
        ("s.table", core_types::TABLE, table as fn() -> Data),
        ("s.outline", core_types::JSON, outline),
        ("s.sound", core_types::AUDIO, sound),
        ("s.points", core_types::ARRAY, points),
    ] {
        e = e.with_node(Box::new(Fixed { id, ty, make }));
    }
    e
}

/// The editor with one node of `kind`, its pop-out in `viewer` open and its value read.
fn popped(kind: &str, viewer: &str) -> (Harness<'static, EditorApp>, String, u64) {
    plumcraft_ui::playback::use_silent_output();
    let host = Host::start(Box::new(|| Ok(engine())), None);
    host.wait_ready(Duration::from_secs(5));
    let catalog = serde_json::from_value(host.schema(None).unwrap()).unwrap();
    let mut s = Session::new(catalog);
    let node = s.execute("node.add", &json!({"kind": kind, "pos": [40, 40]})).unwrap()["id"].as_str().unwrap().to_owned();
    let conn: Arc<dyn Connection> = Arc::new(InProc(host));
    let app = EditorApp::new(s).with_link(Link::start(conn, "in-process", None).unwrap());
    let mut h = common::harness_pictured(app, egui::vec2(1400.0, 900.0));
    let id = cmd(&mut h, "view.popout", json!({"node": node, "viewer": viewer}))["id"].as_u64().unwrap();
    h.state_mut().start_run_if_enabled();
    until(&mut h, "the pop-out's value", |h| idle(h) && h.state().popouts.iter().any(|w| w.pane.display().is_some()));
    (h, node, id)
}

fn cmd(h: &mut Harness<'static, EditorApp>, id: &str, p: Value) -> Value {
    let r = h.state_mut().try_run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
    h.run_steps(3);
    r
}

fn until(h: &mut Harness<'static, EditorApp>, what: &str, done: impl Fn(&Harness<'static, EditorApp>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(h) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}: {}", pane(h));
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
    h.run_steps(3);
}

fn idle(h: &Harness<'static, EditorApp>) -> bool {
    let s = h.state();
    !s.session.run.running && s.session.run.outbox_is_empty()
}

/// The core's state of pop-out `id`.
fn state(h: &Harness<'static, EditorApp>, id: u64) -> ViewerState {
    h.state().session.views.popout(id).unwrap().state.clone()
}

/// What the pop-out's viewer drew (`ui.inspect`).
fn pane(h: &Harness<'static, EditorApp>) -> Value {
    h.state().inspect(&h.ctx)["popouts"][0]["pane"]["state"].clone()
}

/// Click the widget labelled `label` (the last, when there are several).
fn click(h: &mut Harness<'static, EditorApp>, label: &str) {
    let at = h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no {label:?}: {}", pane(h))).rect().center();
    click_at(h, at);
}

/// A drag with the primary button from `a` to `b`, in steps.
fn drag(h: &mut Harness<'static, EditorApp>, a: egui::Pos2, b: egui::Pos2) {
    let none = egui::Modifiers::NONE;
    h.hover_at(a);
    h.run_steps(2);
    h.event(egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: none });
    h.run_steps(1);
    for k in 1..=8 {
        h.hover_at(a + (b - a) * (k as f32 / 8.0));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: none });
    h.run_steps(3);
}

fn first_row(h: &Harness<'static, EditorApp>) -> Value {
    pane(h)["first"].clone()
}

#[test]
fn a_popout_table_sorts_and_pages_through_the_core() {
    let (mut h, _, id) = popped("s.table", "table.grid");
    until(&mut h, "the table's page", |h| pane(h)["rows"] == ROWS);
    assert_eq!(pane(&h)["core"], true, "a pop-out's table draws the core's state: {}", pane(&h));
    assert_eq!((pane(&h)["pages"].clone(), first_row(&h)), (json!(3), json!(["0", "1199"])));
    // a header click sorts by it, ascending, through the core
    click(&mut h, "rank");
    assert_eq!((state(&h, id).sort, state(&h, id).desc), (Some(1), false));
    assert_eq!(first_row(&h), json!(["1199", "0"]), "the core's order drawn");
    // again: descending; a third time: as they came
    click(&mut h, "rank ^");
    assert_eq!((state(&h, id).sort, state(&h, id).desc), (Some(1), true));
    assert_eq!(first_row(&h), json!(["0", "1199"]));
    click(&mut h, "rank v");
    assert_eq!(state(&h, id).sort, None);
    // the pager is the core's page
    click(&mut h, plumcraft_ui::viewers::basic::NEXT_PAGE);
    assert_eq!(state(&h, id).page, 1);
    assert_eq!(first_row(&h), json!(["500", "699"]));
    h.get_by_label("rows 501–1000 of 1200 · page 2 of 3");
    click(&mut h, plumcraft_ui::viewers::basic::PREVIOUS_PAGE);
    assert_eq!(state(&h, id).page, 0);
    // colour by value is the core's too
    click(&mut h, "Colour by value");
    assert!(state(&h, id).table_colored);
    // a script's sort and page show, as a person's do
    cmd(&mut h, "viewer.table", json!({"popout": id, "sort": 0, "desc": true, "page": 2}));
    h.get_by_label("serial v");
    h.get_by_label("rows 1001–1200 of 1200 · page 3 of 3");
    assert_eq!(first_row(&h), json!(["199", "1000"]), "serial descending, from row 1001");
    common::shot(&mut h, "egui-viewers-table-sorted-paged");
}

#[test]
fn a_popout_outline_opens_members_through_the_core() {
    let (mut h, _, id) = popped("s.outline", "tree");
    until(&mut h, "the outline", |h| pane(h)["core"] == true);
    let open = |h: &Harness<'static, EditorApp>| state(h, id).expanded.into_iter().collect::<Vec<_>>();
    assert_eq!(open(&h), vec![""], "the root, as the core starts it");
    click(&mut h, "+ toys  [2 items]");
    assert_eq!(open(&h), vec!["", "/toys"]);
    h.get_by_label("\"rope\"");
    click(&mut h, "+ vet  {1 key}");
    click(&mut h, "+ visits  [2 items]");
    assert_eq!(open(&h), vec!["", "/toys", "/vet", "/vet/visits"]);
    assert_eq!(pane(&h)["expanded"], json!(["", "/toys", "/vet", "/vet/visits"]), "what was drawn is what the core has open");
    common::shot(&mut h, "egui-viewers-outline-open");
    // closing a member closes what is open inside it (the core's rule)
    click(&mut h, "- vet  {1 key}");
    assert_eq!(open(&h), vec!["", "/toys"]);
    assert!(h.query_by_label("+ visits  [2 items]").is_none());
    // a script's member opens in the viewer
    cmd(&mut h, "viewer.tree", json!({"popout": id, "expand": "/vet"}));
    h.get_by_label("- vet  {1 key}");
    h.get_by_label("+ visits  [2 items]");
    click(&mut h, plumcraft_ui::viewers::basic::COLLAPSE_ALL);
    assert_eq!(open(&h), vec![""]);
    assert!(h.query_by_label("\"rope\"").is_none());
}

#[test]
fn a_popout_sound_plays_seeks_loops_and_levels_through_the_core() {
    let (mut h, _, id) = popped("s.sound", "audio");
    until(&mut h, "the samples decoded", |h| pane(h)["clip"]["seconds"] == 2.0);
    let st = state(&h, id);
    assert!(!st.playing && st.seq == 0);
    // Play: the core is asked, and the player follows it
    click(&mut h, plumcraft_ui::audio::PLAY);
    let st = state(&h, id);
    assert!(st.playing && st.seq == 1, "{st:?}");
    assert_eq!(pane(&h)["playback"]["playing"], true, "{}", pane(&h));
    h.get_by_label(plumcraft_ui::audio::PAUSE);
    // Loop
    click(&mut h, plumcraft_ui::audio::LOOP);
    assert!(state(&h, id).looped);
    assert_eq!(pane(&h)["playback"]["loop"], true);
    // a click halfway along the waveform seeks there: the core's position, the player restarted
    let wave = h.get_by_label("Watched waveform").rect();
    click_at(&mut h, egui::pos2(wave.center().x, wave.center().y));
    let st = state(&h, id);
    assert!((st.at_ms as i64 - 1000).abs() <= 20 && st.seq == 2, "{st:?}");
    let at = pane(&h)["playback"]["position"].as_f64().unwrap();
    assert!((at - st.at_ms as f64 / 1000.0).abs() < 1e-3, "the player restarted from the core's position: {at}");
    // Pause: stopped where it was
    click(&mut h, plumcraft_ui::audio::PAUSE);
    let st = state(&h, id);
    assert!(!st.playing && (st.at_ms as i64 - 1000).abs() <= 20, "{st:?}");
    assert_eq!(pane(&h)["playback"]["playing"], false);
    // the level slider, near its left end
    // (the slider, then the label beside it)
    let level = h.query_all_by_label("Level").next().unwrap().rect();
    click_at(&mut h, egui::pos2(level.left() + 4.0, level.center().y));
    let l = state(&h, id).level;
    assert!(l < 20, "the level asked is the core's: {l}");
    assert!((pane(&h)["playback"]["level"].as_f64().unwrap() - f64::from(l) / 100.0).abs() < 1e-6, "{}", pane(&h));
    // a script plays from a position at a level, and the player follows
    cmd(&mut h, "viewer.audio", json!({"popout": id, "play": true, "at": 0.5, "level": 0.75}));
    h.run_steps(2);
    let p = pane(&h)["playback"].clone();
    assert_eq!((p["playing"].clone(), p["position"].clone(), p["level"].clone()), (json!(true), json!(0.5), json!(0.75)), "{p}");
    common::shot(&mut h, "egui-viewers-audio-playing");
    cmd(&mut h, "viewer.audio", json!({"popout": id, "play": false}));
    assert_eq!(pane(&h)["playback"]["playing"], false);
}

/// The plot's point (x, y) on screen, by the scales the core laid it out with.
fn screen(h: &Harness<'static, EditorApp>, x: f64, y: f64) -> egui::Pos2 {
    let rect = h.get_by_label(plumcraft_ui::viewers::plot::CHART_PLOT).rect();
    let s = pane(h)["scale"].clone();
    let at = |axis: &str, v: f64| {
        let k: Vec<f64> = serde_json::from_value(s[axis].clone()).unwrap();
        (k[2] + (v - k[0]) / (k[1] - k[0]) * (k[3] - k[2])) as f32
    };
    rect.min + egui::vec2(at("x", x), at("y", y))
}

#[test]
fn a_popout_chart_brushes_zooms_and_reads_through_the_core() {
    let (mut h, node, id) = popped("s.points", "array.plot");
    until(&mut h, "the plot", |h| pane(h)["drawn"] == 40);
    // hovering a point reads it, by the core's hit test
    let at = screen(&h, 10.0, 5.0);
    h.hover_at(at);
    h.run_steps(3);
    assert!(pane(&h)["hit"].as_str().is_some_and(|t| t.contains("10")), "{}", pane(&h));
    // a drag across x from 5 to 15 brushes those rows: the value's selection, the core's
    let (a, b) = (screen(&h, 5.0, 0.0), screen(&h, 15.0, 0.0));
    let y = h.get_by_label(plumcraft_ui::viewers::plot::CHART_PLOT).rect().center().y;
    drag(&mut h, egui::pos2(a.x, y), egui::pos2(b.x, y));
    let sel = h.state().session.views.selections.get(&format!("{node}.out")).cloned();
    let Some(plumcraft_session::chart_view::Selection::Brush { span, .. }) = sel else { panic!("a brush: {sel:?}") };
    assert!((span.lo() - 5.0).abs() < 0.3 && (span.hi() - 15.0).abs() < 0.3, "{span:?}");
    assert_eq!(pane(&h)["selected"], 11, "rows 5 to 15 drawn selected");
    common::shot(&mut h, "egui-viewers-plot-brushed");
    click(&mut h, plumcraft_ui::viewers::plot::CLEAR_SELECTION);
    assert!(h.state().session.views.selections.is_empty());
    // a pinch over the plot zooms x about the pointer: the core's range
    let mid = screen(&h, 20.0, 0.0);
    h.hover_at(egui::pos2(mid.x, y));
    h.run_steps(2);
    h.event(egui::Event::Zoom(2.0));
    h.run_steps(3);
    let r = state(&h, id).chart_range.x.unwrap_or_else(|| panic!("zoomed: {:?}", state(&h, id).chart_range));
    assert!(r.hi() - r.lo() < 30.0 && r.lo() < 20.0 && r.hi() > 20.0, "{r:?}");
    click(&mut h, plumcraft_ui::viewers::plot::RESET_ZOOM);
    assert_eq!(state(&h, id).chart_range, Default::default());
    // a script's range and selection are drawn
    cmd(&mut h, "viewer.range", json!({"popout": id, "x": [10, 20]}));
    let s: Vec<f64> = serde_json::from_value(pane(&h)["scale"]["x"].clone()).unwrap();
    assert!((s[0] - 10.0).abs() < 1.5 && (s[1] - 20.0).abs() < 1.5, "the core's range drawn: {s:?}");
    cmd(&mut h, "viewer.select", json!({"popout": id, "rows": [1, 2, 3]}));
    assert_eq!(pane(&h)["selected"], 3);
    h.get_by_label("3 selected");
}

#[test]
fn a_popout_table_chart_kind_is_the_cores() {
    let (mut h, node, id) = popped("s.table", "table.chart");
    until(&mut h, "the chart", |h| pane(h)["marks"].as_u64().is_some_and(|n| n > 0));
    let spec = |h: &Harness<'static, EditorApp>| plumcraft_session::chart_cmds::spec_of(h.state().session.graph(), &node, "out");
    assert_eq!(spec(&h), None, "the core's own pick, none kept yet");
    let shown = pane(&h)["spec"]["mark"].as_str().unwrap().to_owned();
    let label = plumcraft_ui::viewers::plot::CHART_KINDS.iter().find(|k| k.1 == shown && !k.2).unwrap().0;
    // the kind menu: Line, kept in the graph by viewer.chart
    let at = h.get_by_value(label).rect().center();
    click_at(&mut h, at);
    click(&mut h, "Line");
    assert_eq!(spec(&h).unwrap()["mark"], "line");
    // a line needs a y: the core says so, and the Y menu gives it one
    assert!(pane(&h)["error"].as_str().is_some_and(|e| e.contains("needs y")), "{}", pane(&h));
    let at = h.get_by_value("Y: –").rect().center();
    click_at(&mut h, at);
    click(&mut h, "rank");
    assert_eq!(spec(&h).unwrap()["y"], json!(["rank"]));
    assert_eq!((pane(&h)["spec"]["mark"].clone(), pane(&h)["chart"].clone()), (json!("line"), json!("line")), "drawn as the core keeps it: {}", pane(&h));
    common::shot(&mut h, "egui-viewers-chart-line");
    // a script's choice is drawn too
    cmd(&mut h, "viewer.chart", json!({"popout": id, "mark": "histogram", "x": "rank"}));
    assert_eq!(pane(&h)["spec"]["mark"], "histogram");
    h.get_by_value("Histogram");
    h.get_by_value("X: rank");
}
