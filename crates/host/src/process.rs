//! Mode 2 (spec 16.3): an engine in its own process, on a Unix socket in a private directory
//! (loopback TCP on Windows, [`plumcraft_engine::local`]).
//!
//! - **Launch:** the host listens, spawns the engine with `PLUMCRAFT_ENGINE_SOCKET` and a 256-bit
//!   `PLUMCRAFT_ENGINE_TOKEN`, and the engine connects back and presents the token in `hello`.
//!   Stdout is ignored; stderr goes to a 64 KiB tail shown when the engine dies.
//! - **Events** arrive as pushed notifications and are re-sequenced into the host's own ring, so
//!   `events.poll` and resume survive a restart.
//! - **Supervision:** a crash (`kill -9` included) fails every run in flight with
//!   `kind: engine` (spec 12.3: exactly one outcome per request), reports `engine_down` with the
//!   stderr tail, and restarts with backoff; five crashes in a minute stop it.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use plumcraft_engine::local::{Endpoint, Listener, Stream};
use plumcraft_engine::rpc::{self, Frame, Request};
use plumcraft_engine::serve::{ENV_SOCKET, ENV_TOKEN};
use plumcraft_proto::PROTOCOL;
use plumcraft_proto::data::DataRef;
use plumcraft_proto::error::{ErrorCode, NodeError, ProtoError};
use plumcraft_proto::event::{Envelope, Event};
use plumcraft_proto::run::{Phase, RunReply, RunSnapshot};
use plumcraft_proto::session::{EngineState, Proof};
use plumcraft_store::{Blob, Store};
use serde_json::{Value, json};

use crate::Connection;
use crate::ring::Ring;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// `output.save` runs the graph for its node (spec 6.1: 300 s; the engine's own limit answers
/// first).
const SAVE_TIMEOUT: Duration = Duration::from_secs(310);
const STDERR_TAIL: usize = 64 << 10;
const MAX_CRASHES: usize = 5;
const CRASH_WINDOW: Duration = Duration::from_secs(60);

/// How to start an engine process.
#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub name: String,
    /// The program and its arguments.
    pub command: Vec<String>,
    pub env: Vec<(String, String)>,
    /// The banner hint when the engine is down.
    pub hint: String,
    /// A commonkit store root for both sides (the engine gets `COMMONKIT_STORE_ROOT`); `None`
    /// uses the shared default. Tests use a private root.
    pub store: Option<PathBuf>,
    /// Where it runs; `None` is here.
    pub cwd: Option<PathBuf>,
}

type Reply = Result<Value, ProtoError>;

struct Inner {
    manifest: Manifest,
    token: String,
    writer: Mutex<Option<Stream>>,
    pending: Mutex<HashMap<u64, Sender<Reply>>>,
    next_id: AtomicU64,
    ring: Ring,
    /// Runs sent and not yet answered: failed for the UI if the engine dies.
    live: Mutex<BTreeMap<String, u64>>,
    /// Replies the host synthesised, for `run.get` after a restart.
    synthesised: Mutex<BTreeMap<String, RunReply>>,
    state: Mutex<EngineState>,
    state_cv: Condvar,
    child: Mutex<Option<Child>>,
    stderr: Arc<Mutex<VecDeque<u8>>>,
    stop: AtomicBool,
    /// The engine has been `Connected` at least once.
    connected_once: AtomicBool,
    /// Why supervision stopped for good: the engine exited before it ever connected (B72), or
    /// crashed too often. Nothing restarts it, so nobody should wait for it.
    gave_up: Mutex<Option<String>>,
    /// The UI's store, for its proof file and for reading blobs.
    store: Store,
    /// This connection's same-host verdicts and the engine's declared store roots.
    data: Mutex<DataSession>,
}

/// What the same-host proof established for the current engine process (spec 5.4).
#[derive(Debug, Clone, Default)]
pub struct DataSession {
    /// The UI read the engine's nonce: its `commonkit` and `path` locators are usable.
    pub shm: bool,
    /// The engine read the UI's nonce.
    pub path: bool,
    /// The engine's store roots (`hello.data.stores`).
    pub stores: Vec<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    fn set_state(&self, s: EngineState) {
        *lock(&self.state) = s.clone();
        self.state_cv.notify_all();
        self.ring.push_event(None, Event::EngineState(s));
    }

    /// Send a request and wait for its reply.
    fn request(&self, method: &str, params: Value, timeout: Duration) -> Reply {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        lock(&self.pending).insert(id, tx);
        let sent = {
            let mut w = lock(&self.writer);
            match w.as_mut() {
                Some(s) => rpc::write_frame(s, &Request::call(id, method, params)).is_ok(),
                None => false,
            }
        };
        if !sent {
            lock(&self.pending).remove(&id);
            return Err(ProtoError::new(ErrorCode::Unavailable, "the engine is not connected"));
        }
        let out = rx.recv_timeout(timeout).unwrap_or_else(|_| Err(ProtoError::new(ErrorCode::Unavailable, format!("{method}: no answer in {timeout:?}"))));
        lock(&self.pending).remove(&id);
        out
    }

    /// [`Inner::request`], giving up as soon as `alive` says the engine is gone.
    fn request_while(&self, method: &str, params: Value, timeout: Duration, alive: impl Fn() -> bool) -> Reply {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        lock(&self.pending).insert(id, tx);
        let sent = {
            let mut w = lock(&self.writer);
            match w.as_mut() {
                Some(s) => rpc::write_frame(s, &Request::call(id, method, params)).is_ok(),
                None => false,
            }
        };
        let deadline = Instant::now() + timeout;
        let out = loop {
            if !sent {
                break Err(ProtoError::new(ErrorCode::Unavailable, "the engine is not connected"));
            }
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(r) => break r,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break Err(ProtoError::new(ErrorCode::Unavailable, "the engine is not connected")),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if !alive() {
                        break Err(ProtoError::new(ErrorCode::Unavailable, format!("{method}: the engine exited")));
                    }
                    if Instant::now() > deadline {
                        break Err(ProtoError::new(ErrorCode::Unavailable, format!("{method}: no answer in {timeout:?}")));
                    }
                }
            }
        };
        lock(&self.pending).remove(&id);
        out
    }

    /// The engine is gone: every pending call and every live run gets its one outcome.
    fn fail_everything(&self, why: &str) {
        for (_, tx) in lock(&self.pending).drain() {
            let _ = tx.send(Err(ProtoError::new(ErrorCode::Unavailable, why.to_owned())));
        }
        let live: Vec<(String, u64)> = std::mem::take(&mut *lock(&self.live)).into_iter().collect();
        for (run_id, generation) in live {
            let reply = RunReply::failed(&run_id, generation, NodeError::engine(why));
            lock(&self.synthesised).insert(run_id.clone(), reply.clone());
            self.ring.push_event(Some((&run_id, generation)), Event::RunReply(Box::new(reply)));
        }
    }

    /// The engine is down: the state says so before any call or run hears of it. A caller that
    /// gets its failure and then asks for the state (or waits to be ready again) must never find
    /// the dead connection's `Connected`: it would send its next call to no one.
    fn went_down(&self, why: &str) {
        self.set_state(EngineState::EngineDown {
            reason: why.to_owned(),
            queues: None,
            stderr_tail: Some(self.stderr_tail()),
            hint: self.manifest.hint.clone(),
        });
        self.fail_everything(why);
    }

    fn stderr_tail(&self) -> String {
        last_lines(&self.stderr, 20)
    }

    /// Supervision has stopped for good, saying why.
    fn give_up(&self, why: &str) {
        *lock(&self.gave_up) = Some(why.to_owned());
        self.set_state(EngineState::EngineDown {
            reason: why.to_owned(),
            queues: None,
            stderr_tail: Some(self.stderr_tail()),
            hint: self.manifest.hint.clone(),
        });
    }
}

/// The last `n` lines of a captured stderr.
pub(crate) fn last_lines(tail: &Mutex<VecDeque<u8>>, n: usize) -> String {
    let bytes: Vec<u8> = lock(tail).iter().copied().collect();
    let text = String::from_utf8_lossy(&bytes);
    text.lines().rev().take(n).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
}

/// Keep the last [`STDERR_TAIL`] bytes of a child's stderr in `tail` (copying them to this
/// process's stderr too when `echo`), on a thread of its own. The receiver hears once the pipe
/// has closed, so a caller can wait (boundedly) for the last words of a program that exited.
pub(crate) fn capture_stderr(err: std::process::ChildStderr, tail: Arc<Mutex<VecDeque<u8>>>, echo: bool) -> std::sync::mpsc::Receiver<()> {
    let (done, closed) = channel();
    let mut err = err;
    // (no thread, no capture: `done` is dropped with the closure, so the receiver hears at once)
    let _ = std::thread::Builder::new().name("plumcraft-stderr".into()).spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = err.read(&mut buf) {
            if n == 0 {
                break;
            }
            let chunk = buf.get(..n).unwrap_or_default();
            if echo {
                let _ = std::io::Write::write_all(&mut std::io::stderr(), chunk);
            }
            let mut t = lock(&tail);
            t.extend(chunk.iter());
            let excess = t.len().saturating_sub(STDERR_TAIL);
            t.drain(..excess);
        }
        let _ = done.send(());
    });
    closed
}

/// What a person reads when an engine exits before it starts: `why`, then the last few lines
/// it wrote to stderr, if any.
pub(crate) fn with_last_words(why: &str, tail: &Mutex<VecDeque<u8>>) -> String {
    let words = last_lines(tail, 5);
    let words = words.trim();
    if words.is_empty() { format!("{why}; it wrote nothing to stderr") } else { format!("{why}. Its stderr ends:\n{words}") }
}

/// How long to wait for the stderr of a program that has exited to close: a program it started
/// may still hold the pipe.
pub(crate) const LAST_WORDS_WAIT: Duration = Duration::from_secs(1);

/// An engine process, supervised.
pub struct ProcessHost {
    inner: Arc<Inner>,
    supervisor: Option<JoinHandle<()>>,
    dir: PathBuf,
}

impl ProcessHost {
    pub fn start(manifest: Manifest) -> std::io::Result<ProcessHost> {
        let manifest_store = manifest.store.clone();
        let dir = private_dir("plumcraft")?;
        let (listener, socket) = Listener::bind_private(&dir)?;
        listener.set_nonblocking(true)?;
        let inner = Arc::new(Inner {
            manifest,
            token: plumcraft_proto::random::hex(32)?,
            writer: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            ring: Ring::default(),
            live: Mutex::new(BTreeMap::new()),
            synthesised: Mutex::new(BTreeMap::new()),
            state: Mutex::new(EngineState::Connecting { url: socket.locator() }),
            state_cv: Condvar::new(),
            child: Mutex::new(None),
            stderr: Arc::new(Mutex::new(VecDeque::new())),
            stop: AtomicBool::new(false),
            connected_once: AtomicBool::new(false),
            gave_up: Mutex::new(None),
            store: Store::new(manifest_store.unwrap_or_else(plumcraft_store::default_root)),
            data: Mutex::new(DataSession::default()),
        });
        let sup = Arc::clone(&inner);
        let supervisor = std::thread::Builder::new().name("plumcraft-supervisor".into()).spawn(move || supervise(&sup, &listener, &socket))?;
        Ok(ProcessHost { inner, supervisor: Some(supervisor), dir })
    }

    /// Wait until connected (or failed), up to `timeout`.
    pub fn wait_ready(&self, timeout: Duration) -> EngineState {
        let deadline = Instant::now() + timeout;
        let mut s = lock(&self.inner.state);
        while matches!(*s, EngineState::Connecting { .. } | EngineState::EngineDown { .. })
            && !self.inner.stop.load(Ordering::SeqCst)
            && lock(&self.inner.gave_up).is_none()
        {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            s = self.inner.state_cv.wait_timeout(s, left).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
        }
        s.clone()
    }

    /// [`ProcessHost::wait_ready`], failing at once with the reason when supervision has given
    /// up: an engine that exited before it ever connected (its exit status and the end of its
    /// stderr), or one that crashed too often. A start that is still connecting at `timeout` is
    /// not a failure: the engine may connect later.
    pub fn wait_started(&self, timeout: Duration) -> Result<EngineState, String> {
        let state = self.wait_ready(timeout);
        match lock(&self.inner.gave_up).clone() {
            Some(why) => Err(why),
            None => Ok(state),
        }
    }

    /// The engine's process id, while it runs.
    pub fn pid(&self) -> Option<u32> {
        lock(&self.inner.child).as_ref().map(Child::id)
    }

    /// What the same-host proof established for the current engine process.
    pub fn data_session(&self) -> DataSession {
        lock(&self.inner.data).clone()
    }

    /// Kill the engine process with SIGKILL (tests, and a stuck engine).
    pub fn kill_engine(&self) {
        if let Some(c) = lock(&self.inner.child).as_mut() {
            plumcraft_proto::programs::kill_tree(c);
        }
    }
}

impl Connection for ProcessHost {
    fn readable_roots(&self) -> Vec<String> {
        let data = self.data_session();
        if data.shm { data.stores } else { Vec::new() }
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, ProtoError> {
        let inner = &self.inner;
        match method {
            "events.poll" => {
                let n = |k: &str| params.get(k).and_then(Value::as_u64).unwrap_or(0);
                let p = inner.ring.poll(n("since"), n("wait_ms"), params.get("run_id").and_then(Value::as_str));
                serde_json::to_value(p).map_err(|e| ProtoError::new(ErrorCode::Internal, e.to_string()))
            }
            "run.get" => {
                let run_id = params.get("run_id").and_then(Value::as_str).unwrap_or_default().to_owned();
                if let Some(reply) = lock(&inner.synthesised).get(&run_id).cloned() {
                    let snap =
                        RunSnapshot { v: PROTOCOL, run_id, generation: reply.generation, phase: Phase::Failed, reply: Some(reply), ..Default::default() };
                    return serde_json::to_value(snap).map_err(|e| ProtoError::new(ErrorCode::Internal, e.to_string()));
                }
                inner.request(method, params, CALL_TIMEOUT)
            }
            "run" => {
                let run_id = params.get("run_id").and_then(Value::as_str).unwrap_or_default().to_owned();
                let generation = params.get("generation").and_then(Value::as_u64).unwrap_or(0);
                lock(&inner.live).insert(run_id.clone(), generation);
                let out = inner.request(method, params, CALL_TIMEOUT);
                if out.is_err() {
                    // Not accepted: it will never have a reply from the engine.
                    lock(&inner.live).remove(&run_id);
                }
                out
            }
            "output.save" => inner.request(method, params, SAVE_TIMEOUT),
            "hello" => {
                let mut p = params;
                if let Some(o) = p.as_object_mut() {
                    o.insert("token".into(), json!(inner.token));
                }
                inner.request(method, p, CALL_TIMEOUT)
            }
            _ => inner.request(method, params, CALL_TIMEOUT),
        }
    }

    fn state(&self) -> EngineState {
        lock(&self.inner.state).clone()
    }

    fn resolve(&self, r: &DataRef) -> Option<Blob> {
        let d = lock(&self.inner.data).clone();
        self.inner.store.resolve_in(r, d.shm, &d.stores)
    }
}

impl Drop for ProcessHost {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        if let Some(w) = lock(&self.inner.writer).as_mut() {
            let _ = rpc::write_frame(w, &Request::notify("shutdown", Value::Null));
            let _ = w.shutdown(std::net::Shutdown::Both);
        }
        // Shutdown: 2 s grace, then SIGKILL (spec 16.3, without SIGTERM: std has no signal API).
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let exited = lock(&self.inner.child).as_mut().is_none_or(|c| matches!(c.try_wait(), Ok(Some(_))));
            if exited {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.kill_engine();
        if let Some(s) = self.supervisor.take() {
            let _ = s.join();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn supervise(inner: &Arc<Inner>, listener: &Listener, socket: &Endpoint) {
    let mut crashes: VecDeque<Instant> = VecDeque::new();
    while !inner.stop.load(Ordering::SeqCst) {
        let (why, ended) = match connect_once(inner, listener, socket) {
            Ok(ended) => ended,
            Err(e) => (format!("could not start the engine: {e}"), Ended::Exited),
        };
        if inner.stop.load(Ordering::SeqCst) {
            break;
        }
        if ended == Ended::Refused {
            // B197: refused on its hello (another hash algorithm, or none stated); the next
            // start says the same, so it is not a crash to retry.
            inner.give_up(&why);
            inner.fail_everything(&why);
            break;
        }
        // B72: an engine that exited (or couldn't be started) before it ever connected will do
        // the same again. Say so now, with its own last words, rather than restart it.
        if ended == Ended::Exited && !inner.connected_once.load(Ordering::SeqCst) {
            let why = match known_cause(&inner.stderr_tail()) {
                Some(cause) => format!("{why}: {cause}"),
                None => why,
            };
            let why = with_last_words(&why, &inner.stderr);
            inner.give_up(&why);
            inner.fail_everything(&why);
            break;
        }
        // what stderr says, when it is a cause we know (an engine built on an SDK too old for
        // this platform's binding, say)
        let why = match known_cause(&inner.stderr_tail()) {
            Some(cause) => format!("{why}: {cause}"),
            None => why,
        };
        inner.went_down(&why);
        let now = Instant::now();
        crashes.push_back(now);
        while crashes.front().is_some_and(|t| now.duration_since(*t) > CRASH_WINDOW) {
            crashes.pop_front();
        }
        if crashes.len() >= MAX_CRASHES {
            inner.give_up(&format!("{} crashes in a minute; stopped. Last: {why}", crashes.len()));
            break;
        }
        // Backoff: 100 ms, 200, 400 … up to 2 s.
        let shift = u32::try_from(crashes.len().saturating_sub(1)).unwrap_or(4).min(4);
        std::thread::sleep(Duration::from_millis(100u64 << shift).min(Duration::from_secs(2)));
        inner.set_state(EngineState::Connecting { url: format!("{} (restarting)", socket.locator()) });
    }
}

/// A cause an engine's stderr shows that its own words don't make plain. An engine built on a
/// Python SDK from before PlumCraft ran on Windows asks for a Unix socket, which Windows Python
/// doesn't have, and dies with an `AttributeError` about `AF_UNIX`; the cure is a newer SDK.
fn known_cause(stderr: &str) -> Option<&'static str> {
    (stderr.contains("AF_UNIX") && stderr.contains("AttributeError")).then_some(
        "its plumcraft-engine SDK is from before PlumCraft ran on Windows (it asks for a Unix socket, which Windows Python lacks). Reinstall the engine, or update its SDK pin to PlumCraft 81dd28f (2026-11-04) or later",
    )
}

/// Spawn, accept, read until the connection ends. Returns why it ended, and whether the engine
/// ended it by exiting before it was connected (not killed here for being too slow).
/// How a connection ended: the process exited, the connection dropped (or never came) with it
/// still running, or its hello was refused, which another start can't change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    Exited,
    Dropped,
    Refused,
}

fn connect_once(inner: &Arc<Inner>, listener: &Listener, socket: &Endpoint) -> std::io::Result<(String, Ended)> {
    let m = &inner.manifest;
    let (program, args) = m.command.split_first().ok_or_else(|| std::io::Error::other("the manifest has no command"))?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        // the shell's PATH and the usual folders, for an editor opened from the Finder
        .env("PATH", plumcraft_proto::programs::search_path())
        .envs(m.env.iter().cloned())
        .env(ENV_SOCKET, socket.locator())
        .env(ENV_TOKEN, &inner.token)
        .env(plumcraft_store::ROOT_ENV, inner.store.root())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    plumcraft_proto::programs::own_group(&mut cmd); // so supervision can stop all of it
    if let Some(dir) = &m.cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn()?;
    let stderr_closed = child.stderr.take().map(|err| capture_stderr(err, Arc::clone(&inner.stderr), false));
    *lock(&inner.child) = Some(child);
    let exited = || lock(&inner.child).as_mut().and_then(|c| c.try_wait().ok().flatten());
    // its last words, once it has exited (a program it started may hold the pipe: bounded)
    let last_words = || {
        if let Some(closed) = &stderr_closed {
            let _ = closed.recv_timeout(LAST_WORDS_WAIT);
        }
    };

    // Accept within the connect timeout, or notice the engine died first.
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let stream = loop {
        match listener.accept() {
            Ok(s) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if let Some(status) = exited() {
                    last_words();
                    return Ok((format!("the engine exited before connecting ({})", describe(status)), Ended::Exited));
                }
                if Instant::now() > deadline || inner.stop.load(Ordering::SeqCst) {
                    kill(inner);
                    return Ok(("the engine didn't connect within 10 s".into(), Ended::Dropped));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e),
        }
    };
    stream.set_nonblocking(false)?;
    *lock(&inner.writer) = Some(stream.try_clone()?);

    // Read on its own thread; this one says hello and then watches.
    let reader_inner = Arc::clone(inner);
    let reader = std::thread::Builder::new().name("plumcraft-reader".into()).spawn(move || read_loop(&reader_inner, stream))?;
    *lock(&inner.data) = DataSession::default();
    let ours = plumcraft_store::write_nonce(inner.store.root(), "u").ok();
    let mut hello_req = json!({"v": PROTOCOL, "op": "hello", "token": inner.token, "caps": ["events.push", "events.poll", "data.shm", "data.path"],
                               "host": {"stores": [inner.store.root().display().to_string()]}});
    if let Some((path, nonce)) = &ours {
        hello_req["proof"] = json!({"path": path, "nonce": nonce});
    }
    // an engine that exits before it answers fails the hello at once, not after the timeout
    let hello = inner.request_while("hello", hello_req, CONNECT_TIMEOUT, || exited().is_none());
    if let Some((path, _)) = &ours {
        let _ = std::fs::remove_file(path); // read or not, it has done its job
    }
    match hello {
        Ok(h) => {
            // One algorithm on both ends (D8): refused before anything crosses.
            let data: plumcraft_proto::session::DataInfo = h.get("data").cloned().and_then(|d| serde_json::from_value(d).ok()).unwrap_or_default();
            if let Some(why) = data.refusal() {
                kill(inner);
                let _ = reader.join();
                return Ok((why, Ended::Refused));
            }
            // The proof, both directions (spec 5.4), then tell the engine.
            let proof = h.get("proof").cloned().and_then(|p| serde_json::from_value::<Proof>(p).ok()).unwrap_or_default();
            let shm = plumcraft_store::check_nonce(&proof.path, &proof.nonce);
            let mut stores: Vec<String> = h.get("data").and_then(|d| d.get("stores")).cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            // The work root's files are the engine's own, readable after the proof (spec 4.4).
            stores.extend(h.get("data").and_then(|d| d.get("work_root")).and_then(Value::as_str).filter(|w| !w.is_empty()).map(str::to_owned));
            *lock(&inner.data) = DataSession { shm, path: proof.client_proof_read, stores };
            let _ = inner.request_while("session.confirm", json!({"shm": shm, "path": proof.client_proof_read}), CONNECT_TIMEOUT, || exited().is_none());
            let schema = inner.request_while("schema", json!({}), CONNECT_TIMEOUT, || exited().is_none()).ok();
            let nodes = schema.as_ref().and_then(|s| s.get("nodes")).and_then(Value::as_array).map_or(0, |n| n.len() as u64);
            let version = h.get("engine").and_then(|e| e.get("version")).and_then(Value::as_str).unwrap_or_default().to_owned();
            let caps = h.get("caps").cloned().and_then(|c| serde_json::from_value(c).ok()).unwrap_or_default();
            inner.connected_once.store(true, Ordering::SeqCst);
            inner.set_state(EngineState::Connected { version, nodes, caps });
        }
        Err(e) => {
            let gone = exited();
            kill(inner);
            let _ = reader.join();
            if let Some(status) = gone {
                last_words();
                return Ok((format!("the engine exited before it answered hello ({})", describe(status)), Ended::Exited));
            }
            return Ok((format!("hello failed: {}", e.message), Ended::Dropped));
        }
    }
    let _ = reader.join();
    *lock(&inner.writer) = None;
    // The connection ended: reap the process and say how it ended.
    let status = {
        let mut c = lock(&inner.child);
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut status = None;
        while let Some(child) = c.as_mut() {
            if let Ok(Some(s)) = child.try_wait() {
                status = Some(s);
                break;
            }
            if Instant::now() > deadline {
                plumcraft_proto::programs::kill_tree(child);
                status = child.wait().ok();
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        *c = None;
        status
    };
    Ok((
        match status {
            Some(s) => format!("the engine stopped ({}); restarting", describe(s)),
            None => "the engine closed its connection; restarting".into(),
        },
        Ended::Dropped,
    ))
}

fn kill(inner: &Inner) {
    if let Some(c) = lock(&inner.child).as_mut() {
        plumcraft_proto::programs::kill_tree(c);
        let _ = c.wait();
    }
}

fn describe(s: std::process::ExitStatus) -> String {
    plumcraft_proto::programs::describe_exit(s)
}

fn read_loop(inner: &Inner, stream: Stream) {
    let mut r = BufReader::new(stream);
    while let Ok(Some(line)) = rpc::read_frame(&mut r, rpc::MAX_FRAME) {
        match rpc::parse(&line) {
            Ok(Frame::Response(resp)) => {
                if let Some(tx) = resp.id.and_then(|id| lock(&inner.pending).remove(&id)) {
                    let _ = tx.send(resp.into_result());
                }
            }
            Ok(Frame::Request(note)) if note.method == "event" => {
                let Ok(env) = serde_json::from_value::<Envelope>(note.params) else { continue };
                if let Event::RunReply(r) = &env.event {
                    lock(&inner.live).remove(&r.run_id);
                }
                // The engine's own state is its own; the host reports engine states.
                if !matches!(env.event, Event::EngineState(_)) {
                    inner.ring.push(env);
                }
            }
            _ => {}
        }
    }
}

/// A new folder only this user can enter (0700 on Unix; on Windows the user's own temp folder
/// already is), `<prefix>-<pid>-<n>`. It must be new: one already there may be someone else's,
/// with files planted in it.
pub(crate) fn private_dir(prefix: &str) -> std::io::Result<PathBuf> {
    static N: AtomicU64 = AtomicU64::new(0);
    // the directories of hosts whose process died before dropping them
    plumcraft_scratch::sweep_once();
    let mut tries = 0;
    loop {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        match b.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 64 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected() -> Inner {
        Inner {
            manifest: Manifest::default(),
            token: String::new(),
            writer: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            ring: Ring::default(),
            live: Mutex::new(BTreeMap::new()),
            synthesised: Mutex::new(BTreeMap::new()),
            state: Mutex::new(EngineState::Connected { version: String::new(), nodes: 1, caps: Default::default() }),
            state_cv: Condvar::new(),
            child: Mutex::new(None),
            stderr: Arc::new(Mutex::new(VecDeque::new())),
            stop: AtomicBool::new(false),
            connected_once: AtomicBool::new(true),
            gave_up: Mutex::new(None),
            store: Store::new(PathBuf::from("unused")),
            data: Mutex::new(DataSession::default()),
        }
    }

    /// B29: a run in flight was failed while the state still said `Connected`, so a caller that
    /// then waited to be ready went straight on and sent its next run to a closed connection
    /// ("the engine is not connected"), on a slow machine. Whoever hears of the failure, by a
    /// pending call or by a run's reply in the ring, finds the engine down already.
    #[test]
    fn the_state_is_down_before_anyone_hears_of_the_failure() {
        for _ in 0..200 {
            let inner = Arc::new(connected());
            let (tx, rx) = channel();
            lock(&inner.pending).insert(1, tx);
            lock(&inner.live).insert("r".into(), 1);
            let (a, b) = (Arc::clone(&inner), Arc::clone(&inner));
            let call = std::thread::spawn(move || {
                let reply = rx.recv();
                (reply, lock(&a.state).clone())
            });
            let run = std::thread::spawn(move || {
                let page = b.ring.poll(0, 5_000, Some("r"));
                (page.events.len(), lock(&b.state).clone())
            });
            inner.went_down("the engine stopped (signal 9); restarting");
            let (reply, at_reply) = call.join().unwrap();
            assert!(matches!(reply, Ok(Err(_))), "{reply:?}");
            assert!(matches!(at_reply, EngineState::EngineDown { .. }), "a failed call saw {at_reply:?}");
            let (events, at_event) = run.join().unwrap();
            assert!(events >= 1);
            assert!(matches!(at_event, EngineState::EngineDown { .. }), "a failed run saw {at_event:?}");
        }
    }

    /// The maintainer's report: the OpenCV engine, installed on Windows with an SDK pinned before
    /// the Windows port, died with this, and the banner showed only the traceback.
    #[test]
    fn an_sdk_too_old_for_windows_is_named() {
        let tail = "  File \"...\\plumcraft_engine\\serve.py\", line 102, in serve_unix\n    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)\nAttributeError: module 'socket' has no attribute 'AF_UNIX'";
        assert!(known_cause(tail).is_some_and(|c| c.contains("SDK") && c.contains("Reinstall")));
        assert_eq!(known_cause("Traceback ...\nValueError: no models found"), None);
        assert_eq!(known_cause(""), None);
    }
}
