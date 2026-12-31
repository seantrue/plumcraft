//! Run state: what the last runs said about each node, what is stale since, and the requests
//! waiting to go to the engine.
//!
//! Lifted from the research software's `run.rs` and rebuilt on protocol 2: the normative [`Reducer`] orders
//! status records, requests are [`RunRequest`]s with [`WatchRequest`]s, and events arrive as
//! [`Envelope`]s from a `Connection`. The session owns a [`RunState`]; `run.start` builds a
//! request and leaves it in the outbox; the host sends it and feeds every event back with
//! [`RunState::apply_event`]. Each request has a fresh `run_id` and a higher `generation`, and
//! only the latest request's records and reply are taken: anything older is ignored.
//!
//! Pure apart from the clock, which every time-dependent method takes as a parameter, so the
//! debounce and the timings are tested without sleeping.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use plumcraft_graph::{Graph, NodeId, PortRef, Wire};
use plumcraft_proto::data::{DataRef, PortValue};
use plumcraft_proto::display::{Display, Rendition, WatchRequest};
use plumcraft_proto::error::NodeError;
use plumcraft_proto::event::{Envelope, Event, NodeState};
use plumcraft_proto::reducer::Reducer;
use plumcraft_proto::run::{GraphRef, PeekRequest, RunReply, RunRequest, RunStats};
use serde::Serialize;
use serde_json::{Value, json};

/// How long the graph must be quiet after an edit before auto-run starts a run.
pub const AUTO_RUN_DELAY: Duration = Duration::from_millis(150);

/// The most "why stale" reasons a node keeps (the newest).
pub const MAX_STALE_REASONS: usize = 8;

/// One node's run state.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct NodeRun {
    /// `None` when the node hasn't run (or wasn't part of the latest run).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<NodeState>,
    /// The generation of the request this state belongs to.
    pub generation: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<NodeError>,
    /// The latest thumbnail (kept while a new run computes, so previews don't blink).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb: Option<Rendition>,
    /// The generation of the run `thumb` came from: older than `generation` while a newer run
    /// hasn't reached the node yet, so the editor can show it as the earlier run's.
    #[serde(skip_serializing_if = "is_zero")]
    pub thumb_generation: u64,
    /// The edit count when an edit made this node stale (it, or something upstream, changed
    /// since its result was computed). `None`: fresh.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale_since: Option<u64>,
    /// Where the latest run took each input from: wire, bundle, widget or default.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub provenance: BTreeMap<String, String>,
    /// Why it is stale: the edits since its last run that changed it or something upstream,
    /// oldest first. Empty when fresh.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale_why: Vec<String>,
    /// Where a cached result came from: `memory`, `store` or `content`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What computing its result took (for a cached node, `ms` is only the fetch).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computed_ms: Option<f64>,
    /// What the engine has to say on the node (a summary, a warning about an unused override).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// What its editor needs from a run, by `editor.kind` (`NodeReport.editor`): the last run that
    /// sent any, so a failed run leaves an editor something to repair the node with. Opaque here.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub editor: BTreeMap<String, Value>,
    /// A run has completed this node (done or cached) at least once. Until then it has no result
    /// for an edit to make stale: it is "not run", not stale.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub completed: bool,
}

/// What the caches did: the latest run, and every run since the session began (spec 14.7).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct CacheStats {
    /// The latest run that reported.
    pub last: Option<RunStats>,
    /// Runs that reported.
    pub runs: u64,
    /// Every one of them.
    pub session: RunStats,
    /// The same by engine, with several connected.
    pub by_engine: BTreeMap<String, RunStats>,
}

impl CacheStats {
    fn add(&mut self, reply: &RunReply) {
        let Some(s) = &reply.stats else { return };
        self.runs += 1;
        self.session.add(s);
        self.last = Some(s.clone());
        for (engine, part) in &reply.engine_stats {
            self.by_engine.entry(engine.clone()).or_default().add(part);
        }
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl NodeRun {
    pub fn is_stale(&self) -> bool {
        self.stale_since.is_some()
    }

    /// Has no run completed this node yet, and none is computing it now? Such a node shows
    /// "not run": stale is for a result an edit has made out of date, and it has none. One that
    /// failed, was skipped or cancelled says so until an edit, then it is not run too.
    pub fn is_not_run(&self) -> bool {
        !self.completed && !self.is_active() && (self.state.is_none() || self.is_stale())
    }

    /// Queued or running.
    pub fn is_active(&self) -> bool {
        matches!(self.state, Some(NodeState::Queued | NodeState::Started | NodeState::Progress | NodeState::Preview))
    }

    /// Is its thumbnail from an earlier run than the one now computing it? Shown side by side
    /// with thumbnails this run has made, it has to look like what it is.
    pub fn thumb_is_older(&self) -> bool {
        self.thumb.is_some() && self.is_active() && self.thumb_generation < self.generation
    }

    /// Done, cached, failed, skipped or cancelled.
    pub fn is_finished(&self) -> bool {
        self.state.is_some_and(NodeState::is_terminal)
    }
}

/// Who asked for a watch entry (docs/research/16-viewers.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "role", content = "id", rename_all = "snake_case")]
pub enum WatchRole {
    /// The Watched panel.
    Panel,
    /// A pop-out window, by its id.
    Popout(u64),
    /// A wire's hover: for one run.
    Peek,
    /// The value pinned as A or B for comparing ([`crate::viewer_cmds`]).
    PinA,
    PinB,
}

/// Something for the host to send to the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum Outgoing {
    /// A graph's life ended: what the engine kept for it can go (`graph.release`).
    Release(String),
    Run(Box<RunRequest>),
    /// Cancel a run (`run.cancel`): the engine stops it between nodes or inside a long one.
    Cancel(String),
    /// Show a watch entry from a run that already computed its node (`run.peek`, spec 8.6;
    /// B203): the answer goes back through [`crate::run_cmds::apply_peek`].
    Peek(Box<PeekAsk>),
}

/// A `run.peek` for watch entry `index`, which asked for `watch` (as the open graph names it).
#[derive(Debug, Clone, PartialEq)]
pub struct PeekAsk {
    pub index: usize,
    pub watch: WatchRequest,
    /// What goes to the engine: the run, and the entry as the run's graph names it.
    pub req: PeekRequest,
    /// Asked again for a value the run in flight already showed, now that it has ended, for what
    /// only the finished run gives (its recipe): when the engine no longer holds the value, what
    /// is shown stays, and nothing runs for it.
    pub refresh: bool,
}

/// The run state of a session. Fields may be added: outside this crate, start from
/// `RunState::default()` and set the fields.
#[non_exhaustive]
#[derive(Debug, Clone, Default)]
pub struct RunState {
    /// The engine keeps each run's list apart when a step runs once per item (capability
    /// `lists.nested`, spec 7.6 rule 2): set with the engine's state. Without it the engine joins
    /// the runs' lists into one, and the core says so where a wire reads such a list (B164).
    pub nested_lists: bool,
    /// The open graph's life, from its opening or making to the next, sent with every run: what
    /// the engine keeps for it goes when it ends. Empty: unscoped.
    pub scope: String,
    pub nodes: BTreeMap<String, NodeRun>,
    /// The nodes the latest request computes ([`needed`], a Convert's steps left out).
    pub needed: BTreeSet<String>,
    /// The latest request's state changes as they arrived: node, state and when, for the run
    /// animation to replay (capped at [`MAX_LOG`]).
    pub log: Vec<(String, NodeState, Instant)>,
    /// The generation of the latest request (0: none yet).
    pub generation: u64,
    /// The latest request's run id.
    pub run_id: Option<String>,
    /// A run is in flight (requested, no reply yet).
    pub running: bool,
    /// Run after every edit (debounced by [`AUTO_RUN_DELAY`]).
    pub auto: bool,
    /// This graph came from elsewhere and nobody has approved it ([`crate::trust`]): what
    /// [`RunState::request`] builds waits in `held` and isn't sent.
    pub(crate) review_due: bool,
    /// The run waiting for that approval.
    held: Option<Box<RunRequest>>,
    /// Something other than a run (a save) asked for the approval.
    review_asked: bool,
    /// Open editors whose node has been run once for their data since they opened
    /// ([`crate::run_cmds::fetch_editor_data`]): not again until they open again.
    pub(crate) editors_fetched: BTreeSet<String>,
    /// What the Watched panel shows; sent with every run.
    pub watch: Vec<WatchRequest>,
    /// Who asked for each watch entry ([`WatchRole`]): the Watched panel, a pop-out window, a
    /// wire's peek. Missing entries read as the panel for the first, a peek after.
    pub roles: Vec<WatchRole>,
    /// The latest display for each watch entry, as it streams in (`preview` records) and then
    /// from the reply.
    pub watched: Vec<Option<Display>>,
    /// The latest accepted reply.
    pub last_reply: Option<RunReply>,
    /// Documents edited in their app, by the (node, port) they replace: every request binds
    /// them on the inputs wired from that output (`inputs`, spec 7.6 rule 10;
    /// [`crate::doc_edits`]).
    pub doc_edits: BTreeMap<(String, String), DataRef>,
    /// What the caches did.
    pub cache: CacheStats,
    /// The run each node last finished in (done or cached), whose values `run.peek` reads.
    pub(crate) computed_in: BTreeMap<String, String>,
    /// `run.peek`s asked and not answered yet.
    pub peeking: usize,
    /// Watch entries to show with `run.peek` once the run in flight ends (B204): a peek that
    /// found nothing while it ran (an engine that shows a run's values only once it ends), or
    /// failed.
    pub(crate) peek_after_run: Vec<WatchRequest>,
    /// Watch entries shown from the run in flight, asked for again once it ends: what an engine
    /// shows mid-run may lack what only the finished run gives (the value's recipe).
    pub(crate) refresh_after_run: Vec<WatchRequest>,

    /// A graph-level failure of the latest run (a cycle, an unknown kind, the engine gone).
    pub run_error: Option<String>,
    /// Wall time of the latest finished run, request to reply.
    pub last_wall: Option<Duration>,
    /// Nodes in the latest request (for "n of m").
    pub total: usize,
    started: Option<Instant>,
    first_record: Option<Duration>,
    /// Edits so far.
    edits: u64,
    /// `edits` when the latest request was made.
    edits_at_request: u64,
    /// When the last edit happened, while an auto-run is pending.
    edited_at: Option<Instant>,
    /// Requests at or below this generation were cancelled.
    cancelled_through: u64,
    /// Runs cancelled because a newer one replaced them while in flight.
    pub superseded: u64,
    outbox: Vec<Outgoing>,
    reducer: Reducer,
    /// How the last request's Converts were expanded: what comes back is put back through it
    /// ([`crate::convert`]).
    pub(crate) convert: crate::convert::Expanded,
}

/// The nodes whose results an edit from `before` to `after` invalidates: nodes added, or whose
/// kind, values, inherited set or incoming wires changed, and everything downstream of them.
/// Positions don't count.
pub fn changed_nodes(before: &Graph, after: &Graph) -> BTreeSet<NodeId> {
    stale_reasons(before, after).into_keys().collect()
}

/// A short form of a widget value for a reason ("2.5", "\"Lab\"", "…" for long ones).
fn short_value(v: Option<&Value>) -> String {
    let text = v.map_or_else(|| "unset".to_owned(), Value::to_string);
    if text.chars().count() > 24 { format!("{}…", text.chars().take(23).collect::<String>()) } else { text }
}

/// [`changed_nodes`] with the reasons: for each node an edit invalidates, what changed on it (a
/// widget, an input's wire, its type) or which edited nodes upstream reach it.
pub fn stale_reasons(before: &Graph, after: &Graph) -> BTreeMap<NodeId, Vec<String>> {
    // Each graph's wires indexed once by the node and port they feed (a later wire to the same
    // port wins, as before). Scanning every wire per node made an edit O(nodes × wires):
    // 30 ms for one `node.add` on a 2,000-node graph (N0(b), claude-debug/native-n0-ffi.md).
    let (in_before, in_after) = (incoming_by_node(before), incoming_by_node(after));
    let none = BTreeMap::new();
    let mut out: BTreeMap<NodeId, Vec<String>> = BTreeMap::new();
    for (id, n) in &after.nodes {
        let Some(b) = before.nodes.get(id) else {
            out.insert(id.clone(), vec!["added since the last run".into()]);
            continue;
        };
        let mut why = Vec::new();
        if b.kind != n.kind {
            why.push(format!("its type changed ({} → {})", b.kind, n.kind));
        }
        if b.engine != n.engine {
            let name = |e: &Option<String>| e.clone().unwrap_or_else(|| "any".into());
            why.push(format!("its engine changed ({} → {})", name(&b.engine), name(&n.engine)));
        }
        let keys: BTreeSet<&String> = b.values.keys().chain(n.values.keys()).collect();
        for k in keys {
            let (old, new) = (b.values.get(k), n.values.get(k));
            if old != new {
                why.push(format!("widget {k} changed: {} → {}", short_value(old), short_value(new)));
            }
        }
        let (wb, wa) = (in_before.get(id).unwrap_or(&none), in_after.get(id).unwrap_or(&none));
        let ports: BTreeSet<&str> = wb.keys().chain(wa.keys()).copied().collect();
        for port in ports {
            match (wb.get(port), wa.get(port)) {
                (None, Some(w)) => why.push(format!("input {port} wired from {}", w.from)),
                (Some(w), None) => why.push(format!("input {port} disconnected (was {})", w.from)),
                (Some(x), Some(y)) if x.from != y.from => why.push(format!("input {port} now from {} (was {})", y.from, x.from)),
                (Some(x), Some(y)) if x.slice != y.slice => {
                    let s = |w: &Wire| w.slice.as_deref().map_or_else(|| "none".to_owned(), |t| format!("[{t}]"));
                    why.push(format!("input {port} slice changed: {} → {}", s(x), s(y)));
                }
                _ => {}
            }
        }
        if why.is_empty() && b.inherited != n.inherited {
            why.push("which inputs are wired changed".into());
        }
        if !why.is_empty() {
            out.insert(id.clone(), why);
        }
    }
    // Everything downstream, naming the edited nodes that reach it.
    let roots: Vec<NodeId> = out.keys().cloned().collect();
    let next = outgoing_by_node(after);
    let mut reached: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
    for root in &roots {
        let mut set = BTreeSet::from([root.clone()]);
        downstream_indexed(&next, &mut set);
        set.remove(root);
        for n in set {
            reached.entry(n).or_default().insert(root.clone());
        }
    }
    for (n, from) in reached {
        let names: Vec<String> = from
            .iter()
            .map(|r| match after.node(r).map(|x| x.kind.rsplit('.').next().unwrap_or(&x.kind).to_owned()) {
                Some(kind) => format!("{r} ({kind})"),
                None => r.to_string(),
            })
            .collect();
        out.entry(n).or_default().push(format!("upstream {} changed", names.join(", ")));
    }
    out
}

/// The wires into each node, by input port (a later wire to the same port wins).
fn incoming_by_node(g: &Graph) -> BTreeMap<&NodeId, BTreeMap<&str, &Wire>> {
    let mut idx: BTreeMap<&NodeId, BTreeMap<&str, &Wire>> = BTreeMap::new();
    for w in &g.wires {
        idx.entry(&w.to.node).or_default().insert(w.to.port.as_str(), w);
    }
    idx
}

/// The nodes each node's wires feed.
fn outgoing_by_node(g: &Graph) -> BTreeMap<&NodeId, Vec<&NodeId>> {
    let mut idx: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
    for w in &g.wires {
        idx.entry(&w.from.node).or_default().push(&w.to.node);
    }
    idx
}

/// Add everything downstream of `set` (in `graph`) to it.
pub fn downstream(graph: &Graph, set: &mut BTreeSet<NodeId>) {
    downstream_indexed(&outgoing_by_node(graph), set);
}

/// [`downstream`] over a prebuilt [`outgoing_by_node`] index.
fn downstream_indexed(next: &BTreeMap<&NodeId, Vec<&NodeId>>, set: &mut BTreeSet<NodeId>) {
    let mut frontier: Vec<NodeId> = set.iter().cloned().collect();
    while let Some(id) = frontier.pop() {
        for &to in next.get(&id).map(Vec::as_slice).unwrap_or_default() {
            if set.insert(to.clone()) {
                frontier.push(to.clone());
            }
        }
    }
}

/// The most state changes kept for one run's [`RunState::log`].
pub const MAX_LOG: usize = 100_000;

/// A run id unique per client: an engine may outlive this editor and remember its runs.
fn new_run_id(generation: u64) -> String {
    // Strictly increasing within the process: two documents sharing an engine (one engine
    // compiled in serves every document) never give it the same id, even in the same tick.
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
    let mut last = LAST.load(std::sync::atomic::Ordering::Acquire);
    let nanos = loop {
        let next = now.max(last.saturating_add(1));
        match LAST.compare_exchange_weak(last, next, std::sync::atomic::Ordering::AcqRel, std::sync::atomic::Ordering::Acquire) {
            Ok(_) => break next,
            Err(seen) => last = seen,
        }
    };
    format!("ed-{}-{generation}-{nanos:x}", std::process::id())
}

impl RunState {
    /// The run state of a session's first graph, its life begun.
    pub fn for_new_graph() -> Self {
        RunState { scope: new_run_id(0), ..RunState::default() }
    }

    /// A new graph's life begins (one was opened or made): the last one's is released.
    pub fn new_graph_life(&mut self) {
        let old = std::mem::replace(&mut self.scope, new_run_id(self.generation));
        if !old.is_empty() {
            self.outbox.push(Outgoing::Release(old));
        }
    }

    /// Take the requests waiting to go to the engine.
    pub fn take_outbox(&mut self) -> Vec<Outgoing> {
        if crate::commands::hooks().hold_runs.is_some_and(|hold| hold()) {
            return Vec::new();
        }
        std::mem::take(&mut self.outbox)
    }

    pub fn outbox_is_empty(&self) -> bool {
        self.outbox.is_empty()
    }

    pub fn node(&self, id: &str) -> Option<&NodeRun> {
        self.nodes.get(id)
    }

    /// Edits so far (each journaled change to the graph counts one).
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// Build the next request for `graph` and queue it. The nodes it computes are marked
    /// queued ([`needed`]); thumbnails stay until new ones arrive.
    ///
    /// **Latest wins:** a run still in flight is superseded, so a [`Outgoing::Cancel`] for it
    /// goes out first; its late records and reply are ignored by generation either way.
    pub fn request(&mut self, graph: &Graph, targets: Vec<String>, watch: Vec<WatchRequest>, now: Instant) -> RunRequest {
        self.request_with(graph, targets, Some(watch), now)
    }

    /// [`RunState::request`] for `targets` alone, what is watched left as it is: the watch
    /// entries on nodes the run computes go with it, and the others keep their displays and are
    /// not computed (B195: a node run for its editor's data, not the slow node the panel shows).
    pub fn request_quietly(&mut self, graph: &Graph, targets: Vec<String>, now: Instant) -> RunRequest {
        self.request_with(graph, targets, None, now)
    }

    /// `watch`: the request's watch list, which becomes what is watched; `None`, what is
    /// watched now, as far as the targets reach.
    fn request_with(&mut self, graph: &Graph, targets: Vec<String>, watch: Option<Vec<WatchRequest>>, now: Instant) -> RunRequest {
        if self.running
            && self.held.is_none()
            && self.generation > self.cancelled_through
            && let Some(old) = &self.run_id
        {
            self.outbox.push(Outgoing::Cancel(old.clone()));
            self.superseded = self.superseded.saturating_add(1);
        }
        self.generation = self.generation.saturating_add(1);
        let run_id = new_run_id(self.generation);
        let inputs = graph
            .wires
            .iter()
            .filter(|w| w.slice.is_none())
            .filter_map(|w| {
                let d = self.doc_edits.get(&(w.from.node.0.clone(), w.from.port.clone()))?;
                Some((format!("{}.{}", w.to.node.0, w.to.port), PortValue::Blob { data: d.clone() }))
            })
            .collect::<BTreeMap<String, PortValue>>();
        // the targets as the expanded graph names them (a Share Result's is what it shares)
        let targets = self.convert.targets_out(targets);
        let bound: BTreeSet<&str> = inputs.keys().map(String::as_str).collect();
        let (sent, keep_watch) = match watch {
            Some(w) => (w, false),
            None => {
                let reach = needed(graph, &targets, &[], &bound);
                (self.watch.iter().filter(|w| reach.contains(&w.node)).cloned().collect(), true)
            }
        };
        // Only what the run computes waits for it (B23): the rest keeps what it showed.
        let needed = needed(graph, &targets, &sent, &bound);
        drop(bound);
        let req = RunRequest {
            run_id: run_id.clone(),
            generation: self.generation,
            graph: GraphRef::Inline { graph: serde_json::to_value(graph).unwrap_or(Value::Null) },
            targets,
            watch: self.convert.watch_out(&sent),
            scope: self.scope.clone(),
            inputs,
            ..Default::default()
        };
        self.reducer = Reducer::new(&run_id, self.generation);
        self.run_id = Some(run_id);
        if !keep_watch {
            if sent != self.watch {
                // A watch list from elsewhere (run.start's `watch`): the panel first, peeks after.
                self.roles = (0..sent.len()).map(|i| if i == 0 { WatchRole::Panel } else { WatchRole::Peek }).collect();
            }
            self.watch = sent;
            self.watched = vec![None; self.watch.len()];
        }
        self.running = true;
        self.started = Some(now);
        self.first_record = None;
        self.edits_at_request = self.edits;
        self.edited_at = None;
        self.run_error = None;
        // a Convert's steps are the Convert's: not counted, not shown
        let steps = &self.convert.steps;
        self.nodes.retain(|id, _| graph.nodes.contains_key(&NodeId(id.clone())) && !steps.contains_key(id));
        self.needed = needed.iter().filter(|id| !steps.contains_key(*id)).cloned().collect();
        self.total = self.needed.len();
        self.log.clear();
        for id in graph.nodes.keys().filter(|id| !steps.contains_key(&id.0) && needed.contains(&id.0)) {
            let n = self.nodes.entry(id.0.clone()).or_default();
            n.state = Some(NodeState::Queued);
            n.generation = self.generation;
            n.fraction = None;
            n.stage = None;
            // what went wrong last time is not this run's (B172: a node not reached yet said
            // "skipped: upstream … did not finish" from an earlier run while its upstream was
            // cached and done in this one); this run says its own when it reaches the node
            n.error = None;
        }
        if self.review_due {
            self.held = Some(Box::new(req.clone()));
        } else {
            self.outbox.push(Outgoing::Run(Box::new(req.clone())));
        }
        req
    }

    /// Send `req` again: it waited for something the host had to ask about.
    pub fn resend(&mut self, req: Box<RunRequest>) {
        self.outbox.push(Outgoing::Run(req));
    }

    /// Is something waiting for this graph to be approved?
    pub fn awaiting_review(&self) -> bool {
        self.review_due && (self.held.is_some() || self.review_asked)
    }

    /// A save wants to go: ask for the approval, as a held run does.
    pub(crate) fn ask_review(&mut self) {
        self.review_asked = true;
    }

    /// The graph is approved. What was held is dropped, not sent: trusting a workflow says it may
    /// run, not that it should run now (the maintainer: "Trust foreign graph should not immediately
    /// run graph"). Its nodes go back to not run, and the next run goes out as any other.
    pub(crate) fn release(&mut self) {
        self.review_due = false;
        self.review_asked = false;
        if self.held.take().is_some() {
            self.running = false;
            self.started = None;
            for n in self.nodes.values_mut().filter(|n| n.generation == self.generation && n.is_active()) {
                n.state = None;
            }
        }
    }

    /// Nobody approved it: what was held is dropped, and the next run asks again.
    pub fn decline_review(&mut self) {
        self.review_asked = false;
        if self.held.is_some() {
            self.cancel();
        }
    }

    /// Is `run_id`/`generation` the latest live request?
    fn is_current(&self, run_id: &str, generation: u64) -> bool {
        self.run_id.as_deref() == Some(run_id) && generation == self.generation && self.generation > self.cancelled_through
    }

    /// Apply one event from the engine. Events of older or cancelled requests are ignored.
    /// Returns whether anything changed.
    pub fn apply_event(&mut self, e: &Envelope, now: Instant) -> bool {
        let (Some(run_id), Some(generation)) = (e.run_id.as_deref(), e.generation) else { return false };
        match &e.event {
            Event::Status(rec) => {
                if !self.is_current(run_id, generation) || rec.node_id.is_empty() {
                    return false;
                }
                // a Convert's steps speak as the Convert
                let Some(rec) = self.convert.record_back(rec) else { return false };
                let rec = &rec;
                if self.first_record.is_none() {
                    self.first_record = self.started.map(|s| now.saturating_duration_since(s));
                }
                self.reducer.apply(run_id, generation, rec);
                if matches!(rec.state, NodeState::Done | NodeState::Cached) {
                    self.computed_in.insert(rec.node_id.clone(), run_id.to_owned());
                }
                for d in &rec.display {
                    self.take_display(d);
                }
                let mut changed = self.sync_node(&rec.node_id, now);
                // The node's editor data as it finishes, not when the whole run replies (B195):
                // the last run that sent any wins, as from the reply.
                if matches!(rec.state, NodeState::Done | NodeState::Cached)
                    && !rec.editor.is_empty()
                    && let Some(n) = self.nodes.get_mut(&rec.node_id)
                    && n.editor != rec.editor
                {
                    n.editor.clone_from(&rec.editor);
                    changed = true;
                }
                changed
            }
            Event::RunReply(reply) => self.apply_reply(reply, now),
            _ => false,
        }
    }

    /// Who asked for watch entry `i`.
    pub fn role(&self, i: usize) -> WatchRole {
        self.roles.get(i).copied().unwrap_or(if i == 0 { WatchRole::Panel } else { WatchRole::Peek })
    }

    /// The index of the entry `role` asked for.
    pub fn index_of(&self, role: WatchRole) -> Option<usize> {
        (0..self.watch.len()).find(|i| self.role(*i) == role)
    }

    /// What the Watched panel shows, and its latest display.
    pub fn panel(&self) -> Option<(&WatchRequest, Option<&Display>)> {
        let i = self.index_of(WatchRole::Panel)?;
        Some((self.watch.get(i)?, self.watched.get(i).and_then(Option::as_ref)))
    }

    /// The entry `role` asked for, and its latest display.
    pub fn entry(&self, role: WatchRole) -> Option<(&WatchRequest, Option<&Display>)> {
        let i = self.index_of(role)?;
        Some((self.watch.get(i)?, self.watched.get(i).and_then(Option::as_ref)))
    }

    /// The entry `role` asked for, to change it.
    pub fn entry_mut(&mut self, role: WatchRole) -> Option<&mut WatchRequest> {
        let i = self.index_of(role)?;
        self.watch.get_mut(i)
    }

    /// Set (or, with `None`, drop) the entry for `role`, keeping the others and their displays.
    /// The panel's entry stays first.
    pub fn set_watch(&mut self, role: WatchRole, w: Option<WatchRequest>) {
        // Roles for every entry (a list set before roles: the panel first, peeks after).
        self.roles = (0..self.watch.len()).map(|i| self.role(i)).collect();
        self.watched.resize(self.watch.len(), None);
        match (self.index_of(role), w) {
            (Some(i), Some(w)) => {
                if self.watch.get(i) != Some(&w) {
                    self.watch[i] = w;
                    self.watched[i] = None;
                }
            }
            (Some(i), None) => {
                self.watch.remove(i);
                self.watched.remove(i);
                self.roles.remove(i);
            }
            (None, Some(w)) => {
                let at = if role == WatchRole::Panel { 0 } else { self.watch.len() };
                self.watch.insert(at, w);
                self.watched.insert(at, None);
                self.roles.insert(at, role);
            }
            (None, None) => {}
        }
    }

    /// Give the entry for `role` a display it already has (a pin of what the panel shows).
    pub fn set_display(&mut self, role: WatchRole, d: Option<Display>) {
        if let Some(slot) = self.index_of(role).and_then(|i| self.watched.get_mut(i)) {
            *slot = d;
        }
    }

    /// Drop the peeks (after the run that answered them).
    pub fn drop_peeks(&mut self) {
        while let Some(i) = self.index_of(WatchRole::Peek) {
            self.watch.remove(i);
            self.watched.remove(i);
            self.roles.remove(i);
        }
    }

    /// A display for one of the watch entries (matched by node and port, and item: A and B can
    /// be two items of one list).
    fn take_display(&mut self, d: &Display) {
        for (w, slot) in self.watch.iter().zip(self.watched.iter_mut()) {
            if w.node == d.node && w.port == d.port && (d.items <= 1 || w.index < 0 || w.index == d.index) {
                *slot = Some(d.clone());
            }
        }
    }

    /// Copy the reducer's view of `id` into the node's run state.
    fn sync_node(&mut self, id: &str, now: Instant) -> bool {
        let Some(view) = self.reducer.node(id).cloned() else { return false };
        let generation = self.generation;
        let n = self.nodes.entry(id.to_owned()).or_default();
        let before = n.clone();
        if before.state != Some(view.state) && self.log.len() < MAX_LOG {
            self.log.push((id.to_owned(), view.state, now));
        }
        n.generation = generation;
        n.state = Some(view.state);
        n.fraction = view.fraction;
        n.stage = view.stage;
        if let Some(ms) = view.ms.filter(|m| m.is_finite()) {
            n.ms = Some(ms);
        }
        n.error = view.error;
        n.completed |= matches!(view.state, NodeState::Done | NodeState::Cached);
        if view.thumb.is_some() {
            n.thumb = view.thumb;
            n.thumb_generation = generation;
        }
        // Up to date the moment it finishes, not when the whole run replies: a run made after
        // the edit has computed it (an edit since then keeps it stale).
        if n.stale_since.is_some_and(|since| since < self.edits_at_request) && n.is_finished() {
            n.stale_since = None;
            n.stale_why.clear();
        }
        *n != before
    }

    /// Apply a run's reply. Returns false (and changes nothing) for a reply to an older or
    /// cancelled request.
    pub fn apply_reply(&mut self, reply: &RunReply, now: Instant) -> bool {
        if !self.is_current(&reply.run_id, reply.generation) {
            return false;
        }
        let reply = &self.convert.reply_back(reply);
        self.running = false;
        for (id, r) in &reply.nodes {
            if matches!(r.state, NodeState::Done | NodeState::Cached) {
                self.computed_in.insert(id.clone(), reply.run_id.clone());
            } else if r.state == NodeState::Error {
                self.computed_in.remove(id);
            }
        }
        self.last_wall = self.started.map(|s| now.saturating_duration_since(s));
        self.run_error = reply.error.as_ref().map(|e| e.message.clone());
        self.reducer.finish(reply);
        let ids: Vec<String> = self.nodes.keys().cloned().collect();
        for id in ids {
            if reply.nodes.contains_key(&id) {
                self.sync_node(&id, now);
                if let Some(n) = self.nodes.get_mut(&id) {
                    n.fraction = None;
                    let memo = reply.nodes.get(&id).and_then(|r| r.memo.as_ref());
                    n.source = memo.and_then(|m| m.source.clone());
                    // an engine that doesn't report it: the node's own last compute
                    let computed = match n.state {
                        Some(NodeState::Done) => n.ms,
                        Some(NodeState::Cached) => n.computed_ms,
                        _ => None,
                    };
                    n.computed_ms = memo.and_then(|m| m.computed_ms).or(computed);
                    n.provenance = reply.nodes.get(&id).map(|r| r.provenance.clone()).unwrap_or_default();
                    n.text = reply.nodes.get(&id).and_then(|r| r.text.clone());
                    if let Some(payload) = reply.nodes.get(&id).map(|r| &r.editor).filter(|e| !e.is_empty()) {
                        n.editor = payload.clone();
                    }
                    // The run's own thumbnail (its preview, or the reply's), or none: an earlier
                    // run's would lag behind the node's result.
                    n.thumb = self.reducer.node(&id).and_then(|v| v.thumb.clone());
                    n.thumb_generation = self.generation;
                }
            }
            // The run is over, so nothing more comes for a node still marked active. Queued
            // only: not part of the run (the engine ran only what the targets needed), or the run
            // failed as a whole: unmarked. Working (started, progress, preview) when a failed
            // run's reply came: its engine went away mid-node (a coordinator's reply carries
            // the engines that answered), and the face would show its last progress for good
            // (B110): the run's error stands in for the node's own (F35, "failure stands in for
            // a reply").
            if let Some(n) = self.nodes.get_mut(&id).filter(|n| n.is_active()) {
                n.fraction = None;
                match (&reply.error, n.state) {
                    (Some(e), Some(NodeState::Started | NodeState::Progress | NodeState::Preview)) => {
                        n.state = Some(NodeState::Error);
                        n.error = Some(NodeError::new(NodeError::ENGINE, e.message.clone()));
                    }
                    _ => n.state = None,
                }
            }
            if let Some(n) = self.nodes.get_mut(&id)
                && n.stale_since.is_some_and(|since| since < self.edits_at_request)
                && n.is_finished()
            {
                n.stale_since = None;
                n.stale_why.clear();
            }
        }
        // The reply's displays are in request order: by position, so two entries on one port
        // (the panel's heat view, a pop-out's colour view) each get their own.
        if reply.watch.len() == self.watched.len() {
            for (slot, d) in self.watched.iter_mut().zip(&reply.watch) {
                *slot = Some(d.clone());
            }
        } else {
            for d in &reply.watch {
                self.take_display(d);
            }
        }
        self.last_reply = Some(reply.clone());
        self.cache.add(reply);
        self.release_peeks();
        true
    }

    /// The graph changed from `before` to `after` (a journaled edit). Marks what it invalidates
    /// stale and, with auto-run on, schedules a run. Returns whether anything changed.
    pub fn on_edit(&mut self, before: &Graph, after: &Graph, now: Instant) -> bool {
        let changed = stale_reasons(before, after);
        let wired = |g: &Graph| g.wires.iter().map(|w| (w.from.clone(), w.to.clone(), w.slice.clone())).collect::<Vec<_>>();
        let removed = before.nodes.keys().any(|id| !after.nodes.contains_key(id)) || wired(before) != wired(after);
        if changed.is_empty() && !removed {
            return false;
        }
        self.nodes.retain(|id, _| after.nodes.contains_key(&NodeId(id.clone())));
        self.forget_watches(after);
        for (id, why) in changed {
            if let Some(n) = self.nodes.get_mut(&id.0) {
                if n.stale_since.is_none() {
                    n.stale_since = Some(self.edits);
                }
                for line in why {
                    if !n.stale_why.contains(&line) {
                        n.stale_why.push(line);
                    }
                }
                // Keep the newest few: a long session of edits shouldn't grow a tooltip forever.
                let excess = n.stale_why.len().saturating_sub(MAX_STALE_REASONS);
                n.stale_why.drain(..excess);
            }
        }
        self.edits = self.edits.saturating_add(1);
        if self.auto {
            self.edited_at = Some(now);
        }
        true
    }

    /// The value of `node.port` changed outside the graph (an edit saved in its app): what it
    /// feeds, and everything downstream, goes stale saying `why`.
    pub fn mark_edited(&mut self, graph: &Graph, node: &str, port: &str, why: &str) {
        let mut set: BTreeSet<NodeId> = graph.wires.iter().filter(|w| w.from.node.0 == node && w.from.port == port).map(|w| w.to.node.clone()).collect();
        downstream(graph, &mut set);
        for id in set {
            if let Some(n) = self.nodes.get_mut(&id.0) {
                if n.stale_since.is_none() {
                    n.stale_since = Some(self.edits);
                }
                if !n.stale_why.iter().any(|w| w == why) {
                    n.stale_why.push(why.to_owned());
                }
                let excess = n.stale_why.len().saturating_sub(MAX_STALE_REASONS);
                n.stale_why.drain(..excess);
            }
        }
        // counted as an edit, so the next run's reply clears what it marked
        self.edits = self.edits.saturating_add(1);
    }

    /// A watch on a node that has gone goes too: an engine refuses a run watching what isn't there.
    fn forget_watches(&mut self, graph: &Graph) {
        let mut i = 0;
        while i < self.watch.len() {
            if self.watch.get(i).is_some_and(|w| graph.nodes.contains_key(&NodeId(w.node.clone()))) {
                i += 1;
                continue;
            }
            self.watch.remove(i);
            if i < self.watched.len() {
                self.watched.remove(i);
            }
            if i < self.roles.len() {
                self.roles.remove(i);
            }
        }
    }

    /// The watches on `port` of a node about to go read `to` from now on, its display gone until
    /// the next run.
    pub fn move_watches(&mut self, port: &PortRef, to: &PortRef) {
        for (i, w) in self.watch.iter_mut().enumerate() {
            if w.node == port.node.0 && w.port == port.port {
                w.node.clone_from(&to.node.0);
                w.port.clone_from(&to.port);
                if let Some(d) = self.watched.get_mut(i) {
                    *d = None;
                }
            }
        }
    }

    /// A different graph (new): forget every node's state.
    pub fn reset(&mut self, now: Instant) {
        self.doc_edits.clear();
        self.watch.clear();
        self.watched.clear();
        self.roles.clear();
        self.nodes.clear();
        self.computed_in.clear();
        self.peeking = 0;
        self.peek_after_run.clear();
        self.refresh_after_run.clear();
        self.last_reply = None;
        self.run_error = None;
        self.edits = self.edits.saturating_add(1);
        if self.auto {
            self.edited_at = Some(now);
        }
    }

    /// Switch auto-run; switching it on schedules a run at once.
    pub fn set_auto(&mut self, on: bool, now: Instant) {
        self.auto = on;
        self.edited_at = if on { Some(now.checked_sub(AUTO_RUN_DELAY).unwrap_or(now)) } else { None };
    }

    /// With auto-run on and an edit pending: how long until the run is due (zero: now).
    pub fn auto_due_in(&self, now: Instant) -> Option<Duration> {
        let at = self.edited_at?;
        if !self.auto {
            return None;
        }
        Some(AUTO_RUN_DELAY.saturating_sub(now.saturating_duration_since(at)))
    }

    /// Cancel the latest run: its records and reply will be ignored.
    pub fn cancel(&mut self) {
        self.cancelled_through = self.generation;
        self.running = false;
        for n in self.nodes.values_mut().filter(|n| n.is_active()) {
            n.state = Some(NodeState::Cancelled);
        }
        // a held run never went out, so there is nothing to tell the engine
        if self.held.take().is_none()
            && let Some(id) = &self.run_id
        {
            self.outbox.push(Outgoing::Cancel(id.clone()));
        }
        self.release_peeks();
    }

    /// The engine went away mid-run: the run ends with this error (the host has already been
    /// told; nothing more will arrive for it).
    pub fn fail(&mut self, why: &str) {
        if self.running {
            self.running = false;
            self.run_error = Some(why.to_owned());
            for n in self.nodes.values_mut().filter(|n| n.is_active()) {
                n.state = None;
            }
        }
        self.release_peeks();
    }

    /// (finished, total) nodes of the latest request.
    pub fn progress(&self) -> (usize, usize) {
        let finished = self.nodes.values().filter(|n| n.generation == self.generation && n.is_finished()).count();
        (finished, self.total.max(finished))
    }

    /// Time since the latest request was made.
    pub fn elapsed(&self, now: Instant) -> Option<Duration> {
        self.started.map(|s| now.saturating_duration_since(s))
    }

    /// Nodes in the error state.
    pub fn errors(&self) -> usize {
        self.nodes.values().filter(|n| n.state == Some(NodeState::Error)).count()
    }

    /// Is a run in flight or about to start?
    pub fn is_busy(&self, now: Instant) -> bool {
        self.running || self.peeking > 0 || !self.outbox.is_empty() || self.auto_due_in(now).is_some()
    }

    /// What to say for the entry `role` asked for while it has no display: `loading…` when its
    /// value is computed and only being fetched (`run.peek`), `computing…` when a run in flight
    /// makes it; `None` when neither (not run).
    pub fn waiting(&self, role: WatchRole) -> Option<&'static str> {
        let i = self.index_of(role)?;
        if self.watched.get(i).is_some_and(Option::is_some) {
            return None;
        }
        if self.peek_after_run.contains(&self.watch[i]) {
            return Some("shown when the run finishes");
        }
        if self.peekable(i).is_some() {
            return Some("loading…");
        }
        let node = &self.watch.get(i)?.node;
        (self.running && self.needed.contains(node)).then_some("computing…")
    }

    /// The run that computed watch entry `i`'s node, when its value there is still what the
    /// graph makes: the node finished (done or cached) and nothing it depends on changed since.
    pub fn peekable(&self, i: usize) -> Option<&str> {
        let w = self.watch.get(i)?;
        let n = self.nodes.get(&w.node)?;
        if !matches!(n.state, Some(NodeState::Done | NodeState::Cached)) || n.is_stale() {
            return None;
        }
        self.computed_in.get(&w.node).map(String::as_str)
    }

    /// Ask for watch entry `i` from run `run_id` (`run.peek`), its display kept until the answer.
    pub(crate) fn ask_peek(&mut self, i: usize, run_id: String) {
        self.ask_peek_as(i, run_id, false);
    }

    fn ask_peek_as(&mut self, i: usize, run_id: String, refresh: bool) {
        let Some(w) = self.watch.get(i).cloned() else { return };
        let Some(sent) = self.convert.watch_out(std::slice::from_ref(&w)).into_iter().next() else { return };
        self.peeking = self.peeking.saturating_add(1);
        self.outbox.push(Outgoing::Peek(Box::new(PeekAsk { index: i, watch: w, req: PeekRequest { run_id, watch: sent }, refresh })));
    }

    /// Show `watch` with `run.peek` when the run in flight ends (B204): a peek that found
    /// nothing during the run (an engine that doesn't show values mid-run, or gave up waiting),
    /// whose fallback run would cancel the run in flight.
    pub(crate) fn peek_after(&mut self, watch: WatchRequest) {
        if !self.peek_after_run.contains(&watch) {
            self.peek_after_run.push(watch);
        }
    }

    /// The run ended (replied, cancelled or failed): ask for what waited for it, each entry
    /// still asking for it and showing nothing yet, when its node's value is still current.
    fn release_peeks(&mut self) {
        for w in std::mem::take(&mut self.refresh_after_run) {
            // still asked for, showing what the run in flight showed, its value still current
            let Some(i) = (0..self.watch.len()).find(|&i| self.watch[i] == w) else { continue };
            if self.peek_after_run.contains(&w) {
                continue;
            }
            if let Some(run_id) = self.peekable(i).map(str::to_owned) {
                self.ask_peek_as(i, run_id, true);
            }
        }
        for w in std::mem::take(&mut self.peek_after_run) {
            let Some(i) = (0..self.watch.len()).find(|&i| self.watch[i] == w && self.watched.get(i).is_none_or(Option::is_none)) else {
                continue;
            };
            if let Some(run_id) = self.peekable(i).map(str::to_owned) {
                self.ask_peek(i, run_id);
            }
        }
    }

    /// A `run.peek`'s display for entry `index`, which still asks for `watch`.
    pub(crate) fn take_peeked(&mut self, index: usize, watch: &WatchRequest, mut d: Display) -> bool {
        // the entry that asked, and any other that asks for the same value and shows nothing yet:
        // one pinned or popped out from the panel while the peek was in flight (a run's reply
        // fills every entry; a peek answers for one)
        let fill: Vec<usize> =
            (0..self.watch.len()).filter(|&i| self.watch[i] == *watch && (i == index || self.watched.get(i).is_none_or(Option::is_none))).collect();
        if fill.is_empty() {
            return false;
        }
        self.convert.display_back(&mut d);
        self.watched.resize(self.watch.len(), None);
        for i in fill {
            self.watched[i] = Some(d.clone());
        }
        true
    }

    /// The state as JSON (`ui.inspect`, `ui.waitRun`).
    pub fn summary(&self, now: Instant) -> Value {
        let (done, total) = self.progress();
        let nodes: serde_json::Map<String, Value> = self
            .nodes
            .iter()
            .map(|(id, n)| {
                let mut v = json!({"state": n.state, "ms": n.ms, "thumb": n.thumb.is_some(), "stale": n.is_stale(), "notRun": n.is_not_run()});
                if !n.stale_why.is_empty() {
                    v["staleWhy"] = json!(n.stale_why);
                }
                if let Some(e) = &n.error {
                    v["error"] = json!(e.message);
                }
                (id.clone(), v)
            })
            .collect();
        json!({
            "generation": self.generation,
            "runId": self.run_id,
            "running": self.running,
            "auto": self.auto,
            "autoPending": self.auto_due_in(now).is_some(),
            "awaitingReview": self.awaiting_review(),
            "progress": [done, total],
            "elapsedMs": self.elapsed(now).map(|d| d.as_secs_f64() * 1e3),
            "lastRunMs": self.last_wall.map(|d| d.as_secs_f64() * 1e3),
            "engineMs": self.last_reply.as_ref().map(|r| r.elapsed_ms),
            "firstStatusMs": self.first_record.map(|d| d.as_secs_f64() * 1e3),
            "errors": self.errors(),
            "runError": self.run_error,
            "superseded": self.superseded,
            "watch": self.watch.iter().zip(&self.watched).map(|(w, d)| json!({"node": w.node, "port": w.port, "summary": d.as_ref().map(|d| d.summary.clone())})).collect::<Vec<_>>(),
            "nodes": nodes,
        })
    }
}

/// The nodes a run of `graph` computes, as the engines' scheduler works it out
/// (`docs/scheduler.md` section 1): the targets, or with none the graph's sinks, plus the
/// watched nodes, and every ancestor of those. A wire into a `bound` input (`node.port`, the
/// request's `inputs`) is dropped, so what fed it isn't needed.
pub fn needed(graph: &Graph, targets: &[String], watch: &[WatchRequest], bound: &BTreeSet<&str>) -> BTreeSet<String> {
    let live = |w: &&Wire| !bound.contains(format!("{}.{}", w.to.node.0, w.to.port).as_str());
    let start: Vec<String> = if targets.is_empty() {
        graph.nodes.keys().filter(|n| !graph.wires.iter().any(|w| &w.from.node == *n)).map(|n| n.0.clone()).collect()
    } else {
        targets.to_vec()
    };
    let mut want: Vec<String> =
        start.into_iter().chain(watch.iter().map(|w| w.node.clone())).filter(|n| graph.nodes.contains_key(&NodeId(n.clone()))).collect();
    let mut out = BTreeSet::new();
    while let Some(n) = want.pop() {
        if out.insert(n.clone()) {
            want.extend(graph.wires.iter().filter(live).filter(|w| w.to.node.0 == n).map(|w| w.from.node.0.clone()));
        }
    }
    out
}

#[cfg(test)]
mod editor_payload_tests {
    use std::time::Instant;

    use plumcraft_proto::event::NodeState;
    use plumcraft_proto::run::{NodeReport, RunReply};
    use serde_json::json;

    use super::*;

    fn finish(run: &mut RunState, report: NodeReport) {
        let now = Instant::now();
        let graph = Graph::from_json(r#"{"version": 1, "nodes": {"n1": {"kind": "k"}}, "wires": []}"#).unwrap();
        let req = run.request(&graph, Vec::new(), Vec::new(), now);
        let reply = RunReply { run_id: req.run_id.clone(), generation: req.generation, nodes: [("n1".to_owned(), report)].into(), ..Default::default() };
        assert!(run.apply_reply(&reply, now));
    }

    /// A failed run sends no editor data: an editor keeps what it has, to repair the node with.
    #[test]
    fn a_nodes_editor_data_is_the_last_run_that_sent_any() {
        let mut run = RunState::default();
        let mut sent = NodeReport { state: NodeState::Done, ..Default::default() };
        sent.editor.insert("kind".into(), json!({"bins": [1]}));
        finish(&mut run, sent);
        assert_eq!(run.node("n1").unwrap().editor["kind"], json!({"bins": [1]}));
        finish(&mut run, NodeReport { state: NodeState::Error, ..Default::default() });
        assert_eq!(run.node("n1").unwrap().editor["kind"], json!({"bins": [1]}), "kept");
        let mut newer = NodeReport { state: NodeState::Done, ..Default::default() };
        newer.editor.insert("kind".into(), json!({"bins": [2]}));
        finish(&mut run, newer);
        assert_eq!(run.node("n1").unwrap().editor["kind"], json!({"bins": [2]}), "replaced");
    }

    /// B195: a node's editor data counts from its `done` record, while a slow node downstream
    /// keeps the reply back; a reply then without any (an engine that sent it only with the
    /// record) keeps it, and one with newer data replaces it.
    #[test]
    fn a_nodes_editor_data_arrives_with_its_done_record_before_the_reply() {
        use plumcraft_proto::event::StatusRecord;
        let now = Instant::now();
        let graph = Graph::from_json(
            r#"{"version": 1, "nodes": {"n1": {"kind": "k"}, "slow": {"kind": "k"}}, "wires": [{"from": {"node": "n1", "port": "o"}, "to": {"node": "slow", "port": "i"}}]}"#,
        )
        .unwrap();
        let mut run = RunState::default();
        let req = run.request(&graph, Vec::new(), Vec::new(), now);
        let event = |seq: u64, rec: StatusRecord| Envelope::new(seq, 0.0, Some((&req.run_id, req.generation)), Event::Status(Box::new(rec)));
        let mut done = StatusRecord { node_id: "n1".into(), publisher: "p".into(), seq: 2, state: NodeState::Done, ..Default::default() };
        done.editor.insert("mask".into(), json!({"w": 4, "h": 3}));
        let started = StatusRecord { node_id: "slow".into(), publisher: "p".into(), seq: 3, state: NodeState::Started, ..Default::default() };
        assert!(run.apply_event(&event(1, done), now));
        run.apply_event(&event(2, started), now);
        assert!(run.running, "the slow node holds the run");
        assert_eq!(run.node("n1").unwrap().editor.get("mask"), Some(&json!({"w": 4, "h": 3})), "from the record, before the reply");
        let reply = RunReply {
            run_id: req.run_id.clone(),
            generation: req.generation,
            nodes: [("n1".to_owned(), NodeReport { state: NodeState::Done, ..Default::default() })].into(),
            ..Default::default()
        };
        assert!(run.apply_reply(&reply, now));
        assert_eq!(run.node("n1").unwrap().editor.get("mask"), Some(&json!({"w": 4, "h": 3})), "a reply without any keeps it");
        // a record of an older run counts for nothing
        let old = req;
        let req = run.request(&graph, Vec::new(), Vec::new(), now);
        let mut stale = StatusRecord { node_id: "n1".into(), publisher: "p".into(), seq: 9, state: NodeState::Done, ..Default::default() };
        stale.editor.insert("mask".into(), json!({"w": 1, "h": 1}));
        run.apply_event(&Envelope::new(3, 0.0, Some((&old.run_id, old.generation)), Event::Status(Box::new(stale))), now);
        assert_eq!(run.node("n1").unwrap().editor.get("mask"), Some(&json!({"w": 4, "h": 3})), "an older run's record is ignored");
        assert!(req.generation > old.generation);
    }

    /// B195: a run for an editor's data computes its node and what it needs, and leaves what is
    /// watched as it is: an entry downstream keeps its display and isn't computed.
    #[test]
    fn a_quiet_request_leaves_the_watch_and_its_displays_alone() {
        let now = Instant::now();
        let graph = Graph::from_json(
            r#"{"version": 1, "nodes": {"up": {"kind": "k"}, "n1": {"kind": "k"}, "slow": {"kind": "k"}},
                "wires": [{"from": {"node": "up", "port": "o"}, "to": {"node": "n1", "port": "i"}},
                          {"from": {"node": "n1", "port": "o"}, "to": {"node": "slow", "port": "i"}}]}"#,
        )
        .unwrap();
        let mut run = RunState::default();
        run.set_watch(WatchRole::Panel, Some(WatchRequest::new("slow", "o")));
        run.set_watch(WatchRole::Popout(1), Some(WatchRequest::new("up", "o")));
        let shown = Display::new("slow", "o");
        run.set_display(WatchRole::Panel, Some(shown.clone()));
        let req = run.request_quietly(&graph, vec!["n1".into()], now);
        assert_eq!(req.targets, vec!["n1".to_owned()]);
        assert_eq!(req.watch.iter().map(|w| w.node.as_str()).collect::<Vec<_>>(), vec!["up"], "only the entry on the way");
        assert_eq!(run.needed, BTreeSet::from(["up".to_owned(), "n1".to_owned()]), "not the slow node");
        assert_eq!(run.watch.len(), 2, "what is watched stays");
        assert_eq!(run.entry(WatchRole::Panel).and_then(|(_, d)| d), Some(&shown), "and its display");
        assert_eq!(run.role(0), WatchRole::Panel);
    }
}

/// B21 (#69): a node no run has completed is "not run", not stale.
#[cfg(test)]
mod not_run_tests {
    use std::time::Instant;

    use plumcraft_proto::event::NodeState;
    use plumcraft_proto::run::{NodeReport, RunReply};

    use super::*;

    fn graph(text: &str) -> Graph {
        Graph::from_json(&format!(r#"{{"version": 1, "nodes": {{"n1": {{"kind": "k", "values": {{"v": "{text}"}}}}}}, "wires": []}}"#)).unwrap()
    }

    fn reply(run: &mut RunState, g: &Graph, state: NodeState) {
        let now = Instant::now();
        let req = run.request(g, Vec::new(), Vec::new(), now);
        let reply = RunReply {
            run_id: req.run_id.clone(),
            generation: req.generation,
            nodes: [("n1".to_owned(), NodeReport { state, ..Default::default() })].into(),
            ..Default::default()
        };
        assert!(run.apply_reply(&reply, now));
    }

    #[test]
    fn a_node_that_never_completed_is_not_run_after_an_edit() {
        let now = Instant::now();
        for state in [NodeState::Error, NodeState::Skipped, NodeState::Cancelled] {
            let mut run = RunState::default();
            let (a, b) = (graph("a"), graph("b"));
            reply(&mut run, &a, state);
            let n = run.node("n1").unwrap();
            assert!(!n.completed && !n.is_not_run(), "{state:?}: it says what happened until an edit");
            run.on_edit(&a, &b, now);
            let n = run.node("n1").unwrap();
            assert!(n.is_stale(), "{state:?}: the edit is still tracked");
            assert!(n.is_not_run(), "{state:?}: but it has no result to be stale: not run");
        }
    }

    /// B110 (F35, found by the person check's engine half): a failed run's reply that carries no
    /// final word for a node still working (its engine killed mid-node, the other engines'
    /// reply coming back) leaves it in error with the run's error, not in progress for good; a
    /// node only queued is unmarked; a node the reply finished keeps what it says.
    #[test]
    fn a_node_still_working_when_a_failed_run_ends_is_in_error() {
        let now = Instant::now();
        let g = Graph::from_json(r#"{"version": 1, "nodes": {"n1": {"kind": "k"}, "n2": {"kind": "k"}, "n3": {"kind": "k"}}, "wires": []}"#).unwrap();
        let mut run = RunState::default();
        let req = run.request(&g, Vec::new(), Vec::new(), now);
        run.nodes.get_mut("n1").unwrap().state = Some(NodeState::Progress);
        run.nodes.get_mut("n1").unwrap().fraction = Some(0.4);
        let reply = RunReply {
            run_id: req.run_id.clone(),
            generation: req.generation,
            nodes: [("n3".to_owned(), NodeReport { state: NodeState::Done, ..Default::default() })].into(),
            error: Some(NodeError::new(NodeError::ENGINE, "the engine person_text went away")),
            ..Default::default()
        };
        assert!(run.apply_reply(&reply, now));
        let n1 = run.node("n1").unwrap();
        assert_eq!((n1.state, n1.fraction), (Some(NodeState::Error), None));
        assert!(n1.error.as_ref().is_some_and(|e| e.message.contains("went away")), "{:?}", n1.error);
        assert_eq!(run.node("n2").unwrap().state, None, "only queued: unmarked");
        assert_eq!(run.node("n3").unwrap().state, Some(NodeState::Done));
        // a reply with no error leaves nothing working either, and marks nothing in error
        let req = run.request(&g, Vec::new(), Vec::new(), now);
        run.nodes.get_mut("n1").unwrap().state = Some(NodeState::Progress);
        let ok = RunReply { run_id: req.run_id.clone(), generation: req.generation, ..Default::default() };
        assert!(run.apply_reply(&ok, now));
        assert_eq!(run.node("n1").unwrap().state, None);
    }

    #[test]
    fn a_node_left_waiting_is_not_run_and_one_queued_is_not() {
        let now = Instant::now();
        let mut run = RunState::default();
        let a = graph("a");
        run.request(&a, Vec::new(), Vec::new(), now);
        assert!(!run.node("n1").unwrap().is_not_run(), "queued");
        run.fail("the engine went away");
        assert!(run.node("n1").unwrap().is_not_run(), "the run never reached it");
    }

    #[test]
    fn a_completed_node_is_stale_after_an_edit_and_stays_completed() {
        let now = Instant::now();
        for state in [NodeState::Done, NodeState::Cached] {
            let mut run = RunState::default();
            let (a, b) = (graph("a"), graph("b"));
            reply(&mut run, &a, state);
            assert!(run.node("n1").unwrap().completed, "{state:?}");
            run.on_edit(&a, &b, now);
            reply(&mut run, &b, NodeState::Error);
            run.on_edit(&b, &a, now);
            let n = run.node("n1").unwrap();
            assert!(n.completed && n.is_stale() && !n.is_not_run(), "{state:?}: its earlier result is stale");
        }
    }
}

/// B22 (#70): a node's thumbnail and staleness keep up with its latest run.
#[cfg(test)]
mod thumb_tests {
    use std::time::Instant;

    use plumcraft_proto::event::{NodeState, StatusRecord};
    use plumcraft_proto::run::{NodeReport, RunReply};

    use super::*;

    fn graph(text: &str) -> Graph {
        Graph::from_json(&format!(r#"{{"version": 1, "nodes": {{"n1": {{"kind": "k", "values": {{"v": "{text}"}}}}}}, "wires": []}}"#)).unwrap()
    }

    fn thumb(text: &str) -> Rendition {
        Rendition::Excerpt { text: text.into(), offset: 0, total_chars: text.len() as u64, lines: 1 }
    }

    fn envelope(run: &RunState, rec: StatusRecord) -> Envelope {
        Envelope::new(1, 0.0, Some((run.run_id.as_deref().unwrap(), run.generation)), Event::Status(Box::new(rec)))
    }

    fn reply(run: &mut RunState, report: NodeReport) {
        let reply = RunReply {
            run_id: run.run_id.clone().unwrap(),
            generation: run.generation,
            ok: true,
            nodes: [("n1".to_owned(), report)].into(),
            ..Default::default()
        };
        assert!(run.apply_reply(&reply, Instant::now()));
    }

    #[test]
    fn a_run_that_makes_no_thumbnail_drops_the_earlier_runs() {
        let mut run = RunState::default();
        let g = graph("a");
        run.request(&g, Vec::new(), Vec::new(), Instant::now());
        reply(&mut run, NodeReport { state: NodeState::Done, thumb: Some(thumb("old")), ..Default::default() });
        assert_eq!(run.node("n1").unwrap().thumb, Some(thumb("old")));
        run.request(&g, Vec::new(), Vec::new(), Instant::now());
        reply(&mut run, NodeReport { state: NodeState::Done, ..Default::default() });
        assert_eq!(run.node("n1").unwrap().thumb, None, "not the earlier run's picture under this run's result");
    }

    #[test]
    fn the_runs_preview_is_kept_when_the_reply_carries_no_thumbnail() {
        let mut run = RunState::default();
        let g = graph("a");
        run.request(&g, Vec::new(), Vec::new(), Instant::now());
        let mut pv = StatusRecord::new("n1", NodeState::Preview);
        pv.thumb = Some(thumb("new"));
        assert!(run.apply_event(&envelope(&run, pv), Instant::now()));
        reply(&mut run, NodeReport { state: NodeState::Done, ..Default::default() });
        assert_eq!(run.node("n1").unwrap().thumb, Some(thumb("new")));
    }

    #[test]
    fn a_thumbnail_from_the_previous_run_is_older_until_this_run_sends_one() {
        let mut run = RunState::default();
        let g = graph("a");
        run.request(&g, Vec::new(), Vec::new(), Instant::now());
        reply(&mut run, NodeReport { state: NodeState::Done, thumb: Some(thumb("old")), ..Default::default() });
        assert!(!run.node("n1").unwrap().thumb_is_older(), "the latest run's");
        run.request(&g, Vec::new(), Vec::new(), Instant::now());
        let n = run.node("n1").unwrap();
        assert!(n.thumb_is_older(), "kept while the new run computes, and marked as the earlier run's");
        let mut pv = StatusRecord::new("n1", NodeState::Preview);
        pv.thumb = Some(thumb("new"));
        assert!(run.apply_event(&envelope(&run, pv), Instant::now()));
        let n = run.node("n1").unwrap();
        assert!(!n.thumb_is_older() && n.thumb == Some(thumb("new")), "this run's, though it hasn't finished");
    }

    #[test]
    fn a_node_is_up_to_date_when_it_finishes_not_when_the_whole_run_does() {
        let now = Instant::now();
        let mut run = RunState::default();
        let (a, b) = (graph("a"), graph("b"));
        run.request(&a, Vec::new(), Vec::new(), now);
        reply(&mut run, NodeReport { state: NodeState::Done, ..Default::default() });
        run.on_edit(&a, &b, now);
        run.request(&b, Vec::new(), Vec::new(), now);
        assert!(run.node("n1").unwrap().is_stale(), "queued, not yet computed");
        assert!(run.apply_event(&envelope(&run, StatusRecord::new("n1", NodeState::Done)), now));
        assert!(!run.node("n1").unwrap().is_stale(), "its result is this run's, the run still going");

        // an edit after the request: the run in flight computes the graph before it
        run.request(&b, Vec::new(), Vec::new(), now);
        run.on_edit(&b, &a, now);
        assert!(run.apply_event(&envelope(&run, StatusRecord::new("n1", NodeState::Done)), now));
        assert!(run.node("n1").unwrap().is_stale(), "edited since this run was asked for");
    }
}

/// B23: only the nodes a run computes are queued; the rest keep what they showed.
#[cfg(test)]
mod queued_tests {
    use std::time::Instant;

    use plumcraft_proto::event::NodeState;
    use plumcraft_proto::run::{NodeReport, RunReply};

    use super::*;

    /// a → b, and c → d beside it.
    fn graph() -> Graph {
        Graph::from_json(
            r#"{"version": 1, "nodes": {"a": {"kind": "k"}, "b": {"kind": "k"}, "c": {"kind": "k"}, "d": {"kind": "k"}},
                "wires": [{"from": {"node": "a", "port": "out"}, "to": {"node": "b", "port": "in"}},
                          {"from": {"node": "c", "port": "out"}, "to": {"node": "d", "port": "in"}}]}"#,
        )
        .unwrap()
    }

    fn done(run: &mut RunState, req: &RunRequest, ids: &[&str]) {
        let reply = RunReply {
            run_id: req.run_id.clone(),
            generation: req.generation,
            nodes: ids.iter().map(|id| ((*id).to_owned(), NodeReport { state: NodeState::Done, ..Default::default() })).collect(),
            ..Default::default()
        };
        assert!(run.apply_reply(&reply, Instant::now()));
    }

    fn state(run: &RunState, id: &str) -> Option<NodeState> {
        run.node(id).and_then(|n| n.state)
    }

    /// B172: a node queued for a new run carries no error from the last one: in the middle of
    /// the run, before it is reached, it is queued and nothing else.
    #[test]
    fn a_queued_node_carries_no_error_from_the_last_run() {
        let g = graph();
        let mut run = RunState::default();
        let req = run.request(&g, Vec::new(), Vec::new(), Instant::now());
        let skipped = NodeError::new(NodeError::SKIPPED, "upstream a did not finish");
        let reply = RunReply {
            run_id: req.run_id.clone(),
            generation: req.generation,
            nodes: [
                ("a".to_owned(), NodeReport { state: NodeState::Error, error: Some(NodeError::new(NodeError::OP, "boom")), ..Default::default() }),
                ("b".to_owned(), NodeReport { state: NodeState::Skipped, error: Some(skipped), ..Default::default() }),
            ]
            .into(),
            ..Default::default()
        };
        assert!(run.apply_reply(&reply, Instant::now()));
        assert_eq!(run.node("b").and_then(|n| n.error.as_ref()).map(|e| e.kind.as_str()), Some(NodeError::SKIPPED));
        let req = run.request(&g, Vec::new(), Vec::new(), Instant::now());
        for id in ["a", "b"] {
            assert_eq!(state(&run, id), Some(NodeState::Queued), "{id}");
            assert!(run.node(id).and_then(|n| n.error.as_ref()).is_none(), "{id} still says the last run's error while queued");
        }
        // reached in this run: it says this run's state
        done(&mut run, &req, &["a", "b", "c", "d"]);
        assert!(run.node("b").and_then(|n| n.error.as_ref()).is_none());
    }

    #[test]
    fn a_whole_graph_run_queues_every_node() {
        let mut run = RunState::default();
        run.request(&graph(), Vec::new(), Vec::new(), Instant::now());
        for id in ["a", "b", "c", "d"] {
            assert_eq!(state(&run, id), Some(NodeState::Queued), "{id}");
        }
        assert_eq!(run.progress(), (0, 4));
    }

    #[test]
    fn a_target_run_queues_the_target_and_its_ancestors_only() {
        let g = graph();
        let mut run = RunState::default();
        let req = run.request(&g, Vec::new(), Vec::new(), Instant::now());
        done(&mut run, &req, &["a", "b", "c", "d"]);
        let req = run.request(&g, vec!["b".to_owned()], Vec::new(), Instant::now());
        assert_eq!(state(&run, "a"), Some(NodeState::Queued));
        assert_eq!(state(&run, "b"), Some(NodeState::Queued));
        assert_eq!(state(&run, "c"), Some(NodeState::Done), "not in the run: it keeps its result");
        assert_eq!(state(&run, "d"), Some(NodeState::Done));
        assert_eq!(run.progress(), (0, 2), "the run's own nodes");
        done(&mut run, &req, &["a", "b"]);
        assert_eq!(state(&run, "c"), Some(NodeState::Done), "and keeps it after the run");
    }

    #[test]
    fn the_log_keeps_each_change_in_order_for_the_latest_run() {
        let g = graph();
        let mut run = RunState::default();
        let req = run.request(&g, vec!["b".to_owned()], Vec::new(), Instant::now());
        assert_eq!(run.needed, ["a", "b"].map(str::to_owned).into());
        assert!(run.log.is_empty(), "queued isn't logged: every needed node starts so");
        done(&mut run, &req, &["a", "b"]);
        let got: Vec<(&str, NodeState)> = run.log.iter().map(|(n, s, _)| (n.as_str(), *s)).collect();
        assert_eq!(got, [("a", NodeState::Done), ("b", NodeState::Done)]);
        run.request(&g, Vec::new(), Vec::new(), Instant::now());
        assert!(run.log.is_empty(), "a new run starts a new log");
    }

    #[test]
    fn a_watched_node_joins_the_run() {
        let watch = vec![WatchRequest::new("c".to_owned(), "out".to_owned())];
        let got = needed(&graph(), &["b".to_owned()], &watch, &BTreeSet::new());
        assert_eq!(got, ["a", "b", "c"].map(str::to_owned).into());
    }

    #[test]
    fn a_bound_input_drops_what_fed_it() {
        let got = needed(&graph(), &["b".to_owned()], &[], &["b.in"].into());
        assert_eq!(got, ["b".to_owned()].into());
    }
}
