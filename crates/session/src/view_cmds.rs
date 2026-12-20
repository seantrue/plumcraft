//! Viewer commands (menu "View"; docs/research/16-viewers.md): pop-out windows, the viewer each
//! uses, and a wire's peek. None is journaled: they don't change the graph.
//!
//! A pop-out follows a port: `view.popout` adds a watch entry for it (role
//! [`WatchRole::Popout`]), so every run sends its display, and `view.close` drops it. The panel's
//! entry and the others are kept. A peek ([`WatchRole::Peek`], one at a time) asks for a port's
//! value for a wire's hover without changing what the panel shows. Each asks for a run when an
//! engine is connected (memo hits make it quick), as `run.view` does.

use std::time::Instant;

use plumcraft_graph::{GraphError, NodeId};
use plumcraft_proto::display::WatchRequest;
use serde::Serialize;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, opt_str_param, str_param};
use crate::run::WatchRole;
use crate::run_cmds::{default_output, role_param};
use crate::viewer_cmds::{Compare, Tools};
use crate::{Result, Session, SessionError};

/// The most pop-outs open at once.
pub const MAX_POPOUTS: usize = 16;
/// The longest viewer id taken.
const MAX_VIEWER_ID: usize = 64;

/// A pop-out window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Popout {
    pub id: u64,
    /// The viewer asked for (`array.grid`); `None`: the value's default.
    pub viewer: Option<String>,
    /// Its probe and zoom.
    #[serde(skip)]
    pub tools: Tools,
    /// How many times it was asked for while open (`view.popout` of a port already out): a
    /// shell brings its window to the front each time this rises (N4 slice 3).
    pub raised: u64,
    /// How a text viewer shows it (`viewer.text`).
    pub text: TextView,
    /// The last whole-view zoom asked for (`viewer.zoom {to: "fit" | "1:1"}`): a picture viewer
    /// keeps showing it that way until another is asked for.
    pub fit: Option<crate::viewer_cmds::Zoom>,
    /// Its viewer's state: a table's sort and page, an outline's open members, play, a channel
    /// (`viewer_state`, N4 slice 5).
    pub state: crate::viewer_state::ViewerState,
    /// Rises with every zoom asked of it (`viewer.zoom {to?, at?}`): a native shell, which keeps
    /// its picture's zoom and view itself, applies the ask in `tools.zoom` once when this rises
    /// (B159; `popout.get`'s `zoomAsk`).
    pub zoom_seq: u64,
    /// The latest zoom asked of it, kept for a native shell (egui's viewer takes `tools.zoom`).
    #[serde(skip)]
    pub zoom_asked: Option<crate::viewer_cmds::ZoomAsk>,
}

/// How a text or scalar viewer shows its value (`viewer.text`, `docs/shell-interface.md` 13.2;
/// N4 slice 3): wrapped at the window's width, in a monospaced face, and all of it rather than
/// the excerpt a run sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TextView {
    pub wrap: bool,
    pub mono: bool,
    pub all: bool,
}

impl Default for TextView {
    fn default() -> Self {
        TextView { wrap: true, mono: false, all: false }
    }
}

/// The pop-outs open, and the viewer the panel uses.
#[derive(Debug, Clone, Default)]
pub struct Views {
    pub popouts: Vec<Popout>,
    /// The viewer the Watched panel uses; `None`: the value's default.
    pub panel_viewer: Option<String>,
    /// The Cache Report window is open.
    pub cache_report: bool,
    /// The About window is open.
    pub about: bool,
    /// The Parameters window (the graph's named ports, `view.params`) is open.
    pub graph_params: bool,
    /// The Messages window (the status bar's messages in full) is open (`view.messages`).
    pub messages: bool,
    /// The Acknowledgements window (the licences of what the editor and its engines are built
    /// from) is open (`app.acknowledgements`, FR4).
    pub acknowledgements: bool,
    /// The node the parameter editor is open on.
    pub parameters: Option<NodeId>,
    /// The node whose help is shown (`node.help`, B189): its description and every port's help,
    /// the stand-in for hover where there is none (the iPad's info button).
    pub help: Option<NodeId>,
    /// The nodes whose own editors are open (`node.editor`), oldest first.
    pub editors: Vec<NodeId>,
    /// Rises for an open editor each time it is asked for again (`node.editor` on a node whose
    /// editor is open): its shell brings the window forward, as a pop-out's `raised` (B194).
    pub editors_raised: std::collections::BTreeMap<String, u64>,
    /// The panel's probe and zoom.
    pub tools: Tools,
    /// The compare view (the panel's).
    pub compare: Compare,
    /// A theme asked for, until the window applies it.
    pub theme_asked: Option<String>,
    /// The Settings window's tab, while it is open (`app.settings`).
    pub settings: Option<String>,
    /// Appearance commands (`view.textSize`, `theme.*`) for the window to carry out, with
    /// their parameters ([`crate::settings_cmds`]).
    pub ui_asks: Vec<(String, Value)>,
    /// Run colours are off (`view.runColors`): node bodies keep their family colour while a
    /// run computes them.
    pub run_colors_off: bool,
    /// The status line is hidden (`view.statusLine`, research note 28): on by default.
    pub status_line_off: bool,
    /// The animation speed (`view.animationSpeed`): the least time, in milliseconds, each node
    /// is shown running when the last run is animated; 0 is real time, with no least time.
    /// `None`: [`DEFAULT_ANIM_MS`].
    pub anim_ms: Option<u32>,
    /// View › Animate Last Run was asked for, until the window starts it.
    pub animate_asked: bool,
    /// The rows selected of each value, by `node.port` (note 26 slice 8, decision 7A).
    pub selections: crate::chart_view::Selections,
    /// Rises with every selection made or cleared: a shell's table shows a new one's first row.
    pub selection_seq: u64,
    next: u64,
}

impl Views {
    pub fn popout(&self, id: u64) -> Option<&Popout> {
        self.popouts.iter().find(|p| p.id == id)
    }
}

fn target(s: &Session, p: &Value) -> Result<WatchRequest> {
    let node = NodeId(str_param(p, "node")?.to_owned());
    if s.graph().node(&node).is_none() {
        return Err(GraphError::UnknownNode(node).into());
    }
    let port = match opt_str_param(p, "port")? {
        Some(port) => port.to_owned(),
        None => default_output(s, &node).ok_or_else(|| SessionError::Params(format!("{node} has no outputs")))?,
    };
    let index = match p.get("index") {
        None | Some(Value::Null) => 0,
        Some(v) => v.as_i64().ok_or_else(|| SessionError::Params("\"index\" must be a whole number".into()))?,
    };
    Ok({
        let mut x = WatchRequest::new(node.0, port);
        x.index = index;
        x
    })
}

fn viewer_param(p: &Value) -> Result<Option<String>> {
    match opt_str_param(p, "viewer")? {
        None | Some("") => Ok(None),
        Some(v) if v.chars().count() <= MAX_VIEWER_ID && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-') => {
            Ok(Some(v.to_owned()))
        }
        Some(_) => Err(SessionError::Params("\"viewer\" is a viewer id (array.grid, table.grid, …)".into())),
    }
}

/// Bring every watched display, when an engine is connected: from the runs that computed them
/// (`run.peek`, B203) when every entry's node is computed and unchanged, and no run id comes
/// back; otherwise from a run (cached), whose id comes back.
pub(crate) fn refresh(s: &mut Session) -> Option<String> {
    if !s.connected {
        return None;
    }
    let all: Vec<usize> = (0..s.run.watch.len()).collect();
    if crate::run_cmds::peek_entries(s, &all) {
        return None;
    }
    let base = crate::paths::base_folder(s.path());
    let graph = crate::convert::runnable(s, base.as_deref());
    let watch = s.run.watch.clone();
    Some(s.run.request(&graph, Vec::new(), watch, Instant::now()).run_id)
}

/// The app a document at `w` opens in, when PlumCraft has no view of its own for it.
fn opens_in_app(s: &Session, w: &WatchRequest) -> Option<String> {
    let n = s.graph().node(&NodeId(w.node.clone()))?;
    let out = s.catalog().node(&n.kind)?.output(&w.port)?;
    s.docs.for_wire(&out.ty).filter(|a| !a.viewer).map(|a| a.label.clone())
}

fn popout(s: &mut Session, p: &Value) -> Result<Value> {
    let w = target(s, p)?;
    // A craft document PlumCraft can't show opens in its app, whose saves flow downstream
    // (doc_edits); `window: true` asks for PlumCraft's window anyway.
    if p.get("window").and_then(Value::as_bool) != Some(true)
        && let Some(app) = opens_in_app(s, &w)
    {
        let mut out = crate::doc_cmds::open(s, &json!({"node": w.node, "port": w.port}))?;
        out["in_app"] = json!(app);
        return Ok(out);
    }
    let viewer = viewer_param(p)?;
    // The same port and item already open: bring that one forward, unless another window of it
    // is asked for (`another: true`, note 26 slice 8: its table beside its chart)
    let another = p.get("another").and_then(Value::as_bool) == Some(true);
    if !another
        && let Some(open) = s
            .views
            .popouts
            .iter()
            .find(|o| s.run.entry(WatchRole::Popout(o.id)).is_some_and(|(x, _)| x.node == w.node && x.port == w.port && x.index == w.index))
    {
        let id = open.id;
        if let Some(o) = s.views.popouts.iter_mut().find(|o| o.id == id) {
            o.raised = o.raised.saturating_add(1);
        }
        return Ok(json!({"id": id, "node": w.node, "port": w.port, "existing": true}));
    }
    if s.views.popouts.len() >= MAX_POPOUTS {
        return Err(SessionError::Params(format!("at most {MAX_POPOUTS} pop-outs; close one first")));
    }
    s.views.next = s.views.next.saturating_add(1);
    let id = s.views.next;
    s.views.popouts.push(Popout {
        id,
        viewer,
        tools: Tools::default(),
        raised: 0,
        text: TextView::default(),
        fit: None,
        state: Default::default(),
        zoom_seq: 0,
        zoom_asked: None,
    });
    let mut out = json!({"id": id, "node": w.node, "port": w.port, "index": w.index});
    s.run.set_watch(WatchRole::Popout(id), Some(w));
    out["run_id"] = json!(refresh(s));
    Ok(out)
}

fn close(s: &mut Session, p: &Value) -> Result<Value> {
    let id = p.get("id").and_then(Value::as_u64).ok_or_else(|| SessionError::Params("\"id\" (a pop-out's id) is required".into()))?;
    if s.views.popout(id).is_none() {
        return Err(SessionError::Params(format!("no pop-out {id}")));
    }
    s.views.popouts.retain(|o| o.id != id);
    s.run.set_watch(WatchRole::Popout(id), None);
    Ok(json!({"closed": id}))
}

fn list(s: &mut Session, _: &Value) -> Result<Value> {
    let popouts: Vec<Value> = s
        .views
        .popouts
        .iter()
        .map(|o| {
            let (w, d) = s.run.entry(WatchRole::Popout(o.id)).map_or((None, None), |(w, d)| (Some(w), d));
            json!({"id": o.id, "node": w.map(|w| &w.node), "port": w.map(|w| &w.port), "index": w.map(|w| w.index), "viewer": o.viewer, "summary": d.map(|d| &d.summary)})
        })
        .collect();
    Ok(json!({"popouts": popouts, "panelViewer": s.views.panel_viewer}))
}

/// The viewer the panel (or a pop-out) uses.
pub(crate) fn set_viewer_of(s: &mut Session, role: WatchRole, viewer: Option<String>) -> Result<()> {
    match role {
        WatchRole::Popout(id) => {
            let o = s.views.popouts.iter_mut().find(|o| o.id == id).ok_or_else(|| SessionError::Params(format!("no pop-out {id}")))?;
            o.viewer = viewer;
        }
        _ => s.views.panel_viewer = viewer,
    }
    Ok(())
}

fn set_viewer(s: &mut Session, p: &Value) -> Result<Value> {
    let viewer = viewer_param(p)?;
    set_viewer_of(s, role_param(p)?, viewer.clone())?;
    Ok(json!({"viewer": viewer}))
}

/// `viewer.text {popout, wrap?, mono?, all?}`: how a pop-out's text viewer shows its value. Each
/// field left out keeps what it was; `all` asks for the whole value rather than the excerpt.
fn text_view(s: &mut Session, p: &Value) -> Result<Value> {
    let id = p.get("popout").and_then(Value::as_u64).ok_or_else(|| SessionError::Params("\"popout\" (a pop-out's id) is required".into()))?;
    if let Some(Value::Object(o)) = Some(p)
        && let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "popout" | "wrap" | "mono" | "all"))
    {
        return Err(SessionError::Params(format!("viewer.text takes popout, wrap, mono and all, not {k:?}")));
    }
    let flag = |k: &str| -> Result<Option<bool>> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v.as_bool().map(Some).ok_or_else(|| SessionError::Params(format!("\"{k}\" must be true or false"))),
        }
    };
    let (wrap, mono, all) = (flag("wrap")?, flag("mono")?, flag("all")?);
    let o = s.views.popouts.iter_mut().find(|o| o.id == id).ok_or_else(|| SessionError::Params(format!("no pop-out {id}")))?;
    if let Some(b) = wrap {
        o.text.wrap = b;
    }
    if let Some(b) = mono {
        o.text.mono = b;
    }
    if let Some(b) = all {
        o.text.all = b;
    }
    Ok(json!({"popout": id, "wrap": o.text.wrap, "mono": o.text.mono, "all": o.text.all}))
}

fn peek(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("node").is_none_or(Value::is_null) {
        s.run.set_watch(WatchRole::Peek, None);
        return Ok(json!({"peek": null}));
    }
    let w = target(s, p)?;
    let already = s.run.entry(WatchRole::Peek).is_some_and(|(x, d)| x.node == w.node && x.port == w.port && d.is_some());
    let mut out = json!({"node": w.node, "port": w.port});
    if already {
        return Ok(out);
    }
    s.run.set_watch(WatchRole::Peek, Some(w));
    out["run_id"] = json!(refresh(s));
    Ok(out)
}

fn has_popouts(s: &Session) -> std::result::Result<(), String> {
    if s.views.popouts.is_empty() { Err("no pop-out is open".into()) } else { Ok(()) }
}

/// A pop-out's node went, and its watch with it.
pub(crate) fn prune(s: &mut Session) {
    let run = &s.run;
    s.views.popouts.retain(|p| run.entry(WatchRole::Popout(p.id)).is_some());
    let graph = &s.graph;
    s.views.editors.retain(|n| graph.node(n).is_some());
}

/// The window applies it: themes are the UI's.
fn theme(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_param(p, "name")?.chars().take(MAX_VIEWER_ID).collect::<String>();
    s.views.theme_asked = Some(name.clone());
    Ok(json!({"theme": name}))
}

/// `view.messages {open?}`: open or close the Messages window; without `open`, toggle it.
fn messages(s: &mut Session, p: &Value) -> Result<Value> {
    let open = match p.get("open") {
        None | Some(Value::Null) => !s.views.messages,
        Some(v) => v.as_bool().ok_or_else(|| SessionError::Params("\"open\" must be true or false".into()))?,
    };
    s.views.messages = open;
    Ok(json!({"open": open}))
}

/// The animation speeds taken, in milliseconds per node, besides 0 (real time).
pub const ANIM_MS: std::ops::RangeInclusive<u64> = 100..=5000;

/// Is `ms` an animation speed: 0 (real time), or [`ANIM_MS`]?
pub fn is_anim_ms(ms: u64) -> bool {
    ms == 0 || ANIM_MS.contains(&ms)
}
/// The animation speed when none is set.
pub const DEFAULT_ANIM_MS: u32 = 500;

impl Views {
    /// The animation speed in effect, in milliseconds per node; 0 is real time.
    pub fn anim_ms(&self) -> u32 {
        self.anim_ms.unwrap_or(DEFAULT_ANIM_MS)
    }
}

/// `view.runColors {on?}`: colour node bodies by their run state while a run computes them.
fn run_colors(s: &mut Session, p: &Value) -> Result<Value> {
    let on = match p.get("on") {
        None | Some(Value::Null) => s.views.run_colors_off,
        Some(v) => v.as_bool().ok_or_else(|| SessionError::Params("\"on\" must be true or false".into()))?,
    };
    s.views.run_colors_off = !on;
    Ok(json!({"on": on}))
}

/// `view.statusLine {on?}`: show the status line, the core's model of what the editor is doing
/// (research note 28); a toggle when `on` is absent.
fn status_line(s: &mut Session, p: &Value) -> Result<Value> {
    let on = match p.get("on") {
        None | Some(Value::Null) => s.views.status_line_off,
        Some(v) => v.as_bool().ok_or_else(|| SessionError::Params("\"on\" must be true or false".into()))?,
    };
    s.views.status_line_off = !on;
    Ok(json!({"on": on}))
}

/// `view.animationSpeed {ms}`: the least time each node is shown running when the last run is
/// animated.
fn animation_speed(s: &mut Session, p: &Value) -> Result<Value> {
    let ms = match p.get("ms") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().filter(|ms| is_anim_ms(*ms)).ok_or_else(|| {
            SessionError::Params(format!(
                "\"ms\" must be 0 (real time), a whole number of milliseconds from {} to {}, or null for {DEFAULT_ANIM_MS}",
                ANIM_MS.start(),
                ANIM_MS.end()
            ))
        })?),
    };
    s.views.anim_ms = ms.and_then(|ms| u32::try_from(ms).ok());
    Ok(json!({"ms": s.views.anim_ms()}))
}

/// Is there a finished run to animate?
fn has_last_run(s: &Session) -> std::result::Result<(), String> {
    if s.run.running {
        Err("a run is in progress".into())
    } else if s.run.log.is_empty() {
        Err("no run to animate yet: run the graph first".into())
    } else {
        Ok(())
    }
}

/// `view.animateRun`: replay the last run slowly on the canvas.
fn animate_run(s: &mut Session, _: &Value) -> Result<Value> {
    s.views.animate_asked = true;
    Ok(json!({"generation": s.run.generation, "nodes": s.run.needed.len(), "ms": s.views.anim_ms()}))
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "view.runColors",
            label: "Colour Nodes While Running",
            menu: &["View"],
            shortcut: None,
            params: "{on?: bool (default: toggle)} -> {on}: while a run computes the graph, each node's body shows its state (waiting, running, done, cached, failed, skipped); the colours fade once the run is over. On by default, kept between runs",
            enabled: always,
            run: run_colors,
            journal: false,
        },
        CommandSpec {
            id: "view.statusLine",
            label: "Status Line",
            menu: &["View"],
            shortcut: None,
            params: "{on?: bool (default: toggle)} -> {on}: show the status line at the bottom of the window: the engine, the document, the hash, the run (its progress, its time, the cache), Auto-run, a save, the selection and the newest messages, as the core's model (`ui.inspect`'s and the feed's statusLine). On by default, kept in the preferences",
            enabled: always,
            run: status_line,
            journal: false,
        },
        CommandSpec {
            id: "view.animateRun",
            label: "Animate Last Run",
            menu: &["View"],
            shortcut: None,
            params: "{} -> {generation, nodes, ms}: replay the last run on the canvas slowly, each node shown waiting, then running for at least the animation speed (a cache hit a quarter of it), then done, cached, failed or skipped, in the run's own order; the graph isn't run again",
            enabled: has_last_run,
            run: animate_run,
            journal: false,
        },
        CommandSpec {
            id: "view.animationSpeed",
            label: "Animation Speed",
            menu: &[],
            shortcut: None,
            params: "{ms: 0 (real time) | 100 to 5000 | null (500)} -> {ms}: how long Animate Last Run shows each node running at least; 0 replays every node at its recorded timing. View › Animation Speed offers Real Time, 250, 500, 1000 and 2000. Kept between runs",
            enabled: always,
            run: animation_speed,
            journal: false,
        },
        CommandSpec {
            id: "view.messages",
            label: "Messages",
            menu: &["View"],
            shortcut: None,
            params: "{open?: bool (default: toggle)} -> {open}: the status bar's messages (the run's errors, the application's segment, a save's outcome, the last thing that went wrong) in full, in a window; clicking a message in the status bar, or its \"more…\" button, opens it",
            enabled: always,
            run: messages,
            journal: false,
        },
        CommandSpec {
            id: "view.popout",
            label: "Pop Out",
            menu: &[],
            shortcut: None,
            params: "{node, port?, index?, viewer?, window?, another?} -> {id, node, port, index, run_id?} (or {id, existing: true}): open a window that follows the port's value, updated by every run; it doesn't block the editor; a port already open is brought forward unless another: true asks for a second window of it (its table beside its chart, which share the value's selection). viewer picks one of the value's viewers (array.grid, table.grid, …). A craft document PlumCraft has no view of its own for opens in its app instead, as doc.open does ({in_app, path, …}, or {pending, in_app, run_id}), and a save there feeds the nodes downstream; window: true asks for PlumCraft's window anyway",
            enabled: always,
            run: popout,
            journal: false,
        },
        CommandSpec {
            id: "view.theme",
            label: "Theme",
            menu: &[],
            shortcut: None,
            params: "{name: a theme's name} -> {theme}: the theme of the window, kept between runs",
            enabled: always,
            run: theme,
            journal: false,
        },
        CommandSpec {
            id: "view.close",
            label: "Close Pop-Out",
            menu: &[],
            shortcut: None,
            params: "{id} -> {closed}: close a pop-out and stop watching its port",
            enabled: has_popouts,
            run: close,
            journal: false,
        },
        CommandSpec {
            id: "view.list",
            label: "Pop-Outs",
            menu: &[],
            shortcut: None,
            params: "{} -> {popouts: [{id, node, port, index, viewer, summary}], panelViewer}",
            enabled: always,
            run: list,
            journal: false,
        },
        CommandSpec {
            id: "view.viewer",
            label: "Choose Viewer",
            menu: &[],
            shortcut: None,
            params: "{viewer: id | null, popout?} -> {viewer}: the viewer the panel (or pop-out popout) uses; null: the value's default",
            enabled: always,
            run: set_viewer,
            journal: false,
        },
        CommandSpec {
            id: "viewer.text",
            label: "Text View",
            menu: &[],
            shortcut: None,
            params: "{popout, wrap?: bool, mono?: bool, all?: bool} -> {popout, wrap, mono, all}: how a pop-out's text viewer shows its value: wrapped at the window's width (default on), in a monospaced face (default off), all of it rather than the run's excerpt (default off); a field left out keeps what it was",
            enabled: has_popouts,
            run: text_view,
            journal: false,
        },
        CommandSpec {
            id: "view.peek",
            label: "Peek",
            menu: &[],
            shortcut: None,
            params: "{node, port?} | {} -> {node, port, run_id?}: ask for a port's value for a wire's hover, without changing the Watched panel; {} drops the peek",
            enabled: always,
            run: peek,
            journal: false,
        },
    ]
}
