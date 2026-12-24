//! An application built on PlumCraft's native shells, as small as one can be
//! (`docs/shell-interface.md` 4.5): its library is `plumcraft-ffi` with an engine of its own
//! compiled in (the public test engine, `crates/ports`, standing in for one) and a file opener,
//! registered by the entry [`plumcraft_ffi::plum_app_entry!`] makes. A shell built around this
//! library calls that entry before it opens a core: the Windows kit finds it by name
//! (`PlumCraft.Core.AppLibrary`; the app built with `-p:PlumFfiFile=` naming this crate's DLL).

use std::path::Path;

use plumcraft_ffi::app::{App, FileOpener, PackEngine, register, set_build};
use serde_json::json;

/// The engine's id, its node kinds' prefix.
pub const ENGINE: &str = "ports";

/// The build stamp this application sets (About's line names it beside the shell's).
pub const COMMIT: &str = "a99a5e1";

fn ports() -> Result<plumcraft_engine::Engine, String> {
    Ok(plumcraft_ports::engine())
}

/// A `.ptxt` file opens as a graph that traces its text: Traced, seeded with the file's first
/// line, into Result.
fn read_ptxt(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let seed = text.lines().next().unwrap_or_default();
    Ok(json!({"version": 1, "nodes": {
        "t": {"kind": "ports.traced", "values": {"seed": seed}, "pos": [0, 0]},
        "r": {"kind": "ports.result", "pos": [300, 0]},
    }, "wires": [{"from": {"node": "t", "port": "text"}, "to": {"node": "r", "port": "text"}}]})
    .to_string())
}

/// What the application registers.
pub fn app() -> App {
    App {
        packs: vec![PackEngine { id: ENGINE, label: "Ports (a sample application's engine)", engine: ports, demo: None, worker: false }],
        openers: vec![FileOpener { extensions: &["ptxt"], label: "Traced Text", read: read_ptxt }],
        ..App::default()
    }
}

plumcraft_ffi::plum_app_entry!(|| {
    set_build(plumcraft_build_stamp::Stamp::from_env(COMMIT, "no", "2026-12-04T00:00:00Z"));
    register(app())
});
