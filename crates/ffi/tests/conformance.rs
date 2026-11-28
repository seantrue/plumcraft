//! The shell conformance suite (`plumcraft_editor_core::conformance`, N2 slice 4) through the C
//! ABI, headless, as a native shell drives it: requests and replies through `plum_request` and
//! `plum_poll` after a wake, measurements reported typed (`plum_geometry_set`), and the drag's
//! move through the typed hot call (`plum_gesture_move`). A second driver runs the same cases
//! over the core's own control port, as a script (or a shell's test harness) would.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use common::{Client, store_root};
use plumcraft_editor_core::conformance::{self, Driver};
use plumcraft_ffi::{PLUM_OK, PlumFace, plum_geometry_set, plum_gesture_move};
use serde_json::{Value, json};

/// The C ABI headless, on a core whose engine is `engine` (`text` unless named).
struct Abi(Client, &'static str);

/// A config's `dirs` naming the suite's engines folder (B71: the case about manifests), never
/// the person's own.
fn engines() -> Value {
    json!({"engines": conformance::suite_engines_folder()})
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().into_iter().flatten().map(|x| x.as_f64().map_or(f32::NAN, |f| f as f32)).collect()
}

impl Driver for Abi {
    fn name(&self) -> String {
        "the C ABI, headless".into()
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.0.call(method, params)
    }
    fn reports(&self) -> bool {
        true
    }
    fn report_geometry(&mut self, faces: &Value) -> Result<(), String> {
        let scene = self.0.call("scene.get", json!({}));
        let nid = |id: &str| scene["result"]["nodes"].as_array().into_iter().flatten().find(|f| f["id"] == id).and_then(|f| f["nid"].as_u64());
        let list = faces.as_array().ok_or("faces must be a list")?;
        let pins: Vec<(Vec<f32>, Vec<f32>)> = list.iter().map(|f| (floats(&f["pins"]["in"]), floats(&f["pins"]["out"]))).collect();
        // rows' widget rects, four floats a row (NaN for a row without one), as a shell sends them
        let rows: Vec<Vec<f32>> = list
            .iter()
            .map(|f| f["rows"].as_array().into_iter().flatten().flat_map(|r| if r.is_null() { vec![f32::NAN; 4] } else { floats(r) }).collect())
            .collect();
        let mut typed = Vec::new();
        for ((f, (ins, outs)), rs) in list.iter().zip(&pins).zip(&rows) {
            let id = f["node"].as_str().ok_or("a face's node must be an id")?;
            let size = floats(&f["size"]);
            typed.push(PlumFace {
                face: nid(id).ok_or_else(|| format!("no face {id} in the scene"))?,
                rev: 0,
                w: size.first().copied().unwrap_or(0.0),
                h: size.get(1).copied().unwrap_or(0.0),
                header: f["header"].as_f64().map_or(f32::NAN, |h| h as f32),
                inputs: ins.as_ptr(),
                n_inputs: ins.len(),
                outputs: outs.as_ptr(),
                n_outputs: outs.len(),
                rows: if rs.is_empty() { std::ptr::null() } else { rs.as_ptr() },
                n_rows: rs.len() / 4,
            });
        }
        // SAFETY: the faces and the pins they point at are live for the call.
        let status = unsafe { plum_geometry_set(self.0.core, 0, typed.as_ptr(), typed.len()) };
        if status != PLUM_OK {
            return Err(format!("plum_geometry_set: {status}"));
        }
        // the header's parts after it, as the Apple canvas sends them (the typed call has none)
        let parts: Vec<Value> = list.iter().filter(|f| f.get("parts").is_some()).map(|f| json!({"node": f["node"], "parts": f["parts"]})).collect();
        if !parts.is_empty() {
            let r = self.0.call("command.run", json!({"command": "geometry.parts", "params": {"faces": parts}}));
            if r["ok"] != true {
                return Err(format!("geometry.parts: {r}"));
            }
        }
        // the core has them once a request after them sees them measured (they are applied in order)
        let t0 = Instant::now();
        for f in list {
            loop {
                let r = self.0.call("geometry.locate", json!({"node": f["node"]}));
                if r["result"]["measured"] == true {
                    break;
                }
                if t0.elapsed() > Duration::from_secs(20) {
                    return Err(format!("never measured: {}", f["node"]));
                }
                self.0.wait_wake(Duration::from_millis(20));
            }
        }
        Ok(())
    }
    /// The engine it was opened on, `media.get` (the C ABI serves it), and the suite's engines
    /// folder (every core here is opened with it, [`engines`]).
    fn has(&self, capability: &str) -> bool {
        // the audio engine is compiled into the C ABI's library (2026-11-21): every core has it
        // `saves`: the core is in this process, so it writes the case's $scratch folder
        capability == "media"
            || capability == "manifests"
            || capability == "saves"
            || capability == "engine:audio"
            || capability.strip_prefix("engine:") == Some(self.1)
    }
    /// Wait for the core's wake (at most 50 ms), then poll it.
    fn pause(&mut self) {
        self.0.wait_wake(Duration::from_millis(50));
    }
    fn hot_move(&mut self, at: [f32; 2], slop: f32) -> Option<Value> {
        let d = plum_gesture_move(self.0.core, 0, at[0], at[1], slop);
        if d.status != PLUM_OK {
            return Some(json!({"status": d.status}));
        }
        let kinds = ["none", "node", "pin", "wire", "bend", "tag", "frame", "group"];
        let t = d.target;
        let mut v = json!({"status": d.status, "kind": d.kind, "serial": d.serial, "dx": d.dx, "dy": d.dy,
                           "target": {"kind": kinds.get(t.kind as usize).copied().unwrap_or("?"), "nid": t.node, "pin": t.pin, "fits": t.fits, "at": [t.x, t.y]}});
        if d.kind == 3 {
            v["rect"] = json!(d.rect);
        }
        if d.kind == 8 {
            // a scrub's value: an f64 in rect[0] (low bits) and rect[1] (high bits)
            let bits = u64::from(d.rect[0].to_bits()) | (u64::from(d.rect[1].to_bits()) << 32);
            v["value"] = json!(f64::from_bits(bits));
        }
        Some(v)
    }
}

#[test]
fn the_suite_passes_through_the_c_abi() {
    let mut d = Abi(Client::open(&json!({"store_root": store_root("conformance"), "dirs": engines()})), "text");
    let out = conformance::run_all(&mut d).unwrap();
    let all = out.iter().all(|o| o.error.is_none());
    assert!(all, "{}", conformance::summary(&d.name(), &out));
    assert!(out.len() >= 15);
    // every case runs here but the ones for another engine's values
    let skipped: Vec<&str> = out.iter().filter(|o| o.skipped.is_some()).map(|o| o.name.as_str()).collect();
    // the array engine's cases run on a core opened on it (below)
    let arrays: Vec<String> = conformance::cases()
        .unwrap()
        .into_iter()
        // and those for Install Engine…'s form (`install`: this core is not on a platform that installs engines)
        // and the test engine's (`engine:ports`: the launched Mac app and egui run them)
        .filter(|c| {
            c["needs"].as_array().is_some_and(|n| {
                n.contains(&serde_json::json!("engine:array")) || n.contains(&serde_json::json!("install")) || n.contains(&serde_json::json!("engine:ports"))
            })
        })
        .filter_map(|c| c["name"].as_str().map(str::to_owned))
        .collect();
    assert!(arrays.len() >= 5);
    assert_eq!(skipped, arrays.iter().map(String::as_str).collect::<Vec<_>>(), "{}", conformance::summary(&d.name(), &out));
    d.0.close();
}

/// N3's gate is the read-only half (`conformance::Half::Read`), run alone: it needs nothing the
/// editing half leaves behind.
#[test]
fn the_read_half_passes_alone_through_the_c_abi() {
    let mut d = Abi(Client::open(&json!({"store_root": store_root("conformance-read"), "dirs": engines()})), "text");
    let out = conformance::run_half(&mut d, conformance::Half::Read).unwrap();
    assert!(out.iter().all(|o| o.error.is_none()), "{}", conformance::summary(&d.name(), &out));
    assert!(out.len() >= 10, "{}", out.len());
    d.0.close();
}

/// The cases for the array engine's values (a picture), on a core opened on it.
#[test]
fn the_array_cases_pass_through_the_c_abi() {
    let mut d = Abi(Client::open(&json!({"store_root": store_root("conformance-array"), "engine": "array", "dirs": engines()})), "array");
    let cases: Vec<Value> =
        conformance::cases().unwrap().into_iter().filter(|c| c["needs"].as_array().is_some_and(|n| n.contains(&json!("engine:array")))).collect();
    assert!(!cases.is_empty());
    let out: Vec<conformance::Outcome> = cases.iter().map(|c| conformance::run_case(&mut d, c)).collect();
    assert!(out.iter().all(|o| o.error.is_none() && o.skipped.is_none()), "{}", conformance::summary(&d.name(), &out));
    d.0.close();
}

/// The C ABI headless with `copied_manifest` (docs/interface.md 16.6): its engines folder is the
/// scratch one `conformance::copied_manifest_folder` makes, a copy of a project's manifest in it.
struct Copied(Abi);

impl Driver for Copied {
    fn name(&self) -> String {
        "the C ABI, headless, with a copied manifest".into()
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.0.call(method, params)
    }
    fn reports(&self) -> bool {
        true
    }
    fn report_geometry(&mut self, faces: &Value) -> Result<(), String> {
        self.0.report_geometry(faces)
    }
    fn has(&self, capability: &str) -> bool {
        capability == "copied_manifest" || self.0.has(capability)
    }
    fn pause(&mut self) {
        self.0.pause();
    }
}

/// The manifests case with its `copied_manifest` steps: the warning in `engine.list`,
/// `ui.inspect`'s engine and the Engine menu, through the real exported functions.
#[test]
fn a_copied_manifest_is_marked_through_the_c_abi() {
    let root = std::fs::canonicalize(store_root("conformance-copied")).unwrap();
    let folder = conformance::copied_manifest_folder(&root).unwrap();
    let mut d = Copied(Abi(Client::open(&json!({"store_root": root.join("store"), "dirs": {"engines": folder}, "platform": {"subprocess": true}})), "text"));
    let case = conformance::cases().unwrap().into_iter().find(|c| c["name"].as_str().is_some_and(|n| n.starts_with("an engine a manifest"))).unwrap();
    let o = conformance::run_case(&mut d, &case);
    assert!(o.error.is_none() && o.skipped.is_none() && o.steps >= 9, "{o:?}");
    d.0.0.close();
}

/// The C ABI headless with the test engine (`crates/ports`) installed from its engines folder: an
/// HTTP engine this test serves on loopback (mode 3, its token in a file), which the case starts
/// with `engine.use` (`ports_installed`). `saves`: the case's `$scratch` is this machine's.
struct Ports(Abi);

impl Driver for Ports {
    fn name(&self) -> String {
        "the C ABI, headless, with the test engine over HTTP".into()
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.0.call(method, params)
    }
    fn reports(&self) -> bool {
        true
    }
    fn report_geometry(&mut self, faces: &Value) -> Result<(), String> {
        self.0.report_geometry(faces)
    }
    fn has(&self, capability: &str) -> bool {
        // `share`: its config leaves platform.share on (FR9: a Share Result's share ask is raised)
        matches!(capability, "engine:ports" | "ports_installed" | "saves" | "share")
    }
    fn pause(&mut self) {
        self.0.pause();
    }
}

/// Save Result (F19) through the real exported functions: the test engine's result node saved in
/// both its formats, its options asked for with the core's form, the bytes read back by the
/// engine. The engine is a separate binding (HTTP), so the save crosses the protocol.
#[test]
fn save_result_passes_through_the_c_abi() {
    let root = std::fs::canonicalize(store_root("conformance-ports")).unwrap();
    let folder = root.join("engines");
    std::fs::create_dir_all(&folder).unwrap();
    let token_file = root.join("token");
    std::fs::write(&token_file, "conformance-ports-token").unwrap();
    let port_file = root.join("port");
    let pf = port_file.display().to_string();
    std::thread::spawn(move || {
        let _ = plumcraft_engine::http::serve_http(Box::new(|| Ok(plumcraft_ports::engine())), "127.0.0.1:0", "conformance-ports-token", Some(&pf), false);
    });
    let t0 = Instant::now();
    let addr = loop {
        if let Ok(a) = std::fs::read_to_string(&port_file) {
            break a;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "the test engine never listened");
        std::thread::sleep(Duration::from_millis(20));
    };
    std::fs::write(
        folder.join("ports.toml"),
        format!("id = \"ports\"\nname = \"Ports (test engine)\"\nmode = \"http\"\nurl = \"http://{addr}\"\ntoken_file = \"{}\"\n", token_file.display()),
    )
    .unwrap();
    let mut d = Ports(Abi(Client::open(&json!({"store_root": root.join("store"), "dirs": {"engines": folder}, "platform": {"subprocess": true}})), "text"));
    let cases: Vec<Value> =
        conformance::cases().unwrap().into_iter().filter(|c| c["needs"].as_array().is_some_and(|n| n.contains(&json!("engine:ports")))).collect();
    assert!(!cases.is_empty());
    let out: Vec<conformance::Outcome> = cases.iter().map(|c| conformance::run_case(&mut d, c)).collect();
    assert!(out.iter().all(|o| o.error.is_none() && o.skipped.is_none()), "{}", conformance::summary(&d.name(), &out));
    d.0.0.close();
}

/// A script on the core's control port: the protocol's JSON lines, as a Swift or Kotlin shell's
/// test harness would drive its own core.
struct Port {
    stream: BufReader<TcpStream>,
    next: u64,
}

impl Port {
    fn send(&mut self, v: &Value) -> Value {
        let mut line = v.to_string();
        line.push('\n');
        self.stream.get_mut().write_all(line.as_bytes()).unwrap();
        let mut reply = String::new();
        self.stream.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap_or_else(|e| json!({"ok": false, "error": format!("not JSON: {e}: {reply}")}))
    }
}

impl Driver for Port {
    fn name(&self) -> String {
        "the C ABI's control port".into()
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let v = json!({"id": self.next, "method": method, "params": params});
        self.send(&v)
    }
    fn reports(&self) -> bool {
        true
    }
    fn report_geometry(&mut self, faces: &Value) -> Result<(), String> {
        let r = self.call("command.run", json!({"command": "geometry.set", "params": {"faces": faces}}));
        if r["ok"] == true { Ok(()) } else { Err(format!("geometry.set: {r}")) }
    }
    /// The text engine (the core's default), the suite's engines folder, and `media.get`, which the
    /// port serves since N5 slice 4.
    fn has(&self, capability: &str) -> bool {
        capability == "engine:text" || capability == "engine:audio" || capability == "manifests" || capability == "media"
    }
    /// The typed move's JSON form (`geometry.dragMove`, N5 slice 4): the suite's `hot` steps run
    /// over the port too.
    fn hot_move(&mut self, at: [f32; 2], slop: f32) -> Option<Value> {
        let r = self.call("geometry.dragMove", json!({"at": at, "slop": slop}));
        Some(if r["ok"] == true { r["result"].clone() } else { json!({"status": -1, "error": r["error"]}) })
    }
    /// A script on a socket has no wake to wait for: a moment before it asks again.
    fn pause(&mut self) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_suite_passes_over_the_control_port() {
    let dir = plumcraft_scratch::dir("ffi-conformance-port");
    let token_file = dir.join("token");
    let mut c = Client::open(&json!({"store_root": store_root("conformance-port"), "control": {"port": 0, "token_file": token_file}, "dirs": engines()}));
    let port = c.call("core.control", json!({}))["result"]["port"].as_u64().expect("a control port");
    let token = std::fs::read_to_string(&token_file).unwrap().trim().to_owned();
    let stream = TcpStream::connect(("127.0.0.1", u16::try_from(port).unwrap())).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let mut d = Port { stream: BufReader::new(stream), next: 0 };
    let auth = d.send(&json!({"id": "auth", "method": "auth", "params": {"token": token}}));
    assert_eq!(auth["ok"], true, "{auth}");
    let out = conformance::run_all(&mut d).unwrap();
    assert!(out.iter().all(|o| o.error.is_none()), "{}", conformance::summary(&d.name(), &out));
    drop(d);
    c.close();
}
