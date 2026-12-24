//! An application's own engine compiled in (`plumcraft_ffi::app::register`,
//! `docs/shell-interface.md` 4.5): registered before the first core opens, it is offered in
//! process like the built-in engines, a document can start on it, its graph runs, and the files
//! its opener takes open as workflows. The public test engine (`crates/ports`) stands in for an
//! application's engine. One test, since registration is once per process and before any core.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{Client, store_root};
use plumcraft_ffi::app::{App, CommandForm, CommandSpec, FileOpener, PackEngine, register, registered};
use plumcraft_session::commands::{FieldKind, FormField, always};
use plumcraft_session::{Session, SessionError};
use serde_json::{Value, json};

fn ports() -> Result<plumcraft_engine::Engine, String> {
    Ok(plumcraft_ports::engine())
}

fn pack(id: &'static str, worker: bool) -> PackEngine {
    PackEngine { id, label: "Ports (an application's engine)", engine: ports, demo: None, worker }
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

const PTXT: FileOpener = FileOpener { extensions: &["ptxt"], label: "Traced Text", read: read_ptxt };

/// The application's command: what it was given, as its result, and a notice.
fn note(_: &mut Session, p: &Value) -> Result<Value, SessionError> {
    if p["text"] == "bad" {
        return Err(SessionError::Params("not that text".into()));
    }
    Ok(json!({"given": p, "notice": format!("noted {}", p["group"].as_str().unwrap_or("no group"))}))
}

fn command(id: &'static str, label: &'static str) -> CommandSpec {
    CommandSpec { id, label, menu: &["Group"], shortcut: None, params: "{group?, text?}", enabled: always, run: note, journal: false }
}

/// One that runs from its menu, one that asks first, and one whose id is PlumCraft's.
fn commands() -> Vec<CommandSpec> {
    vec![command("ports.mark", "Mark Group"), command("ports.note", "Note Group…"), command("group.create", "Not PlumCraft's")]
}

fn note_form() -> CommandForm {
    let text = FormField { key: "text", label: "Text", hint: "", kind: FieldKind::Line, required: true };
    CommandForm { command: "ports.note", title: "Note", intro: "", fields: vec![text], submit: "Note", prefill: None }
}

#[test]
fn an_applications_engine_registered_before_the_core_opens_is_offered_in_process_and_runs() {
    // refused, and nothing registered: a worker (a shell's process starts no copy of itself), an
    // id an engine already has, a workflow's extension
    assert!(register(App { packs: vec![pack("ports", true)], openers: vec![], ..App::default() }).unwrap_err().contains("in process"));
    assert!(register(App { packs: vec![pack("text", false)], openers: vec![], ..App::default() }).unwrap_err().contains("taken"));
    assert!(register(App { packs: vec![pack("a.b", false)], openers: vec![], ..App::default() }).unwrap_err().contains("plain name"));
    let json_opener = FileOpener { extensions: &["JSON"], label: "Not a workflow", read: read_ptxt };
    assert!(register(App { packs: vec![pack("ports", false)], openers: vec![json_opener], ..App::default() }).unwrap_err().contains(".JSON is taken"));
    // a command with no prefix, one given twice, a form of no command of the application's, two of one
    let refused = |commands: Vec<CommandSpec>, forms: Vec<CommandForm>| register(App { commands, forms, ..App::default() }).unwrap_err();
    assert!(refused(vec![command("export", "Export")], vec![]).contains("prefix"));
    assert!(refused(vec![command("ports.", "Export")], vec![]).contains("prefix"));
    assert!(refused(vec![command("ports.note", "A"), command("ports.note", "B")], vec![]).contains("taken"));
    assert!(refused(vec![], vec![note_form()]).contains("no such command"));
    assert!(refused(vec![command("ports.note", "A")], vec![note_form(), note_form()]).contains("one already"));
    assert!(registered().is_empty());
    assert!(plumcraft_session::file_cmds::openers().is_empty());

    // taken; and only once
    register(App { packs: vec![pack("ports", false)], openers: vec![PTXT], commands: commands(), forms: vec![note_form()] }).unwrap();
    assert_eq!(registered(), vec!["ports".to_owned()]);
    assert!(register(App { packs: vec![], openers: vec![], ..App::default() }).unwrap_err().contains("once"));

    // a platform that starts no programs (the iPad's): the engine is offered, in process
    let root = store_root("app-engines");
    let platform = json!({"os": "ios", "subprocess": false, "craft_apps": false, "python": false});
    let mut c = Client::open(&json!({"store_root": root, "platform": platform, "engines": {"default": "ports", "mode": "inproc"}}));
    assert!(register(App::default()).unwrap_err().contains("before the first core opens"));
    let list = c.run("engine.list", json!({}));
    let offered: Vec<&Value> = list["choices"].as_array().unwrap().iter().filter(|o| o["engine"] == "ports").collect();
    assert_eq!(offered.len(), 1, "{list}");
    assert_eq!((offered[0]["mode"].as_str(), offered[0]["engineLabel"].as_str()), (Some("inproc"), Some("Ports (an application's engine)")));
    assert_eq!(list["current"]["engine"], "ports", "{list}");

    its_commands_are_the_shells(&mut c);

    // its opener: a .ptxt file opens as its graph, unsaved, and runs on the engine
    let file = Path::new(&root).join("seed.ptxt");
    std::fs::write(&file, "plum and pear\n").unwrap();
    let opened = c.run("graph.open", json!({"path": file.display().to_string(), "discard": true}));
    assert_eq!(opened["nodes"].as_u64(), Some(2), "{opened}");
    let info = c.run("graph.info", json!({}));
    assert_eq!(info["problemCount"].as_u64(), Some(0), "{info}");
    c.run("run.watch", json!({"node": "r", "port": "text"}));
    // a file from elsewhere, as every graph read from a file is (B185): held until approved
    let held = c.run("run.start", json!({}));
    assert!(held.get("held").is_some(), "{held}");
    c.run("graph.trust", json!({}));
    c.run("run.start", json!({}));
    let done = c.call("ui.waitRun", json!({"timeout": 25}));
    assert_eq!(done["ok"], true, "{done}");
    let run = &done["result"];
    assert_eq!(run["errors"].as_u64().unwrap_or(0), 0, "{run}");
    let watched = poll_watched(&mut c);
    // Traced's output, through Result: computed by the engine, not the seed echoed
    assert!(watched.contains("traced plum and pear"), "the result is the engine's: {watched}");
    c.close();
}

/// The application's commands: on the Group menu and in `command.list`, run by `command.run`, and
/// from the menu (`ui.invoke`) with the selection's group; one with a form asks first.
fn its_commands_are_the_shells(c: &mut Client) {
    let listed = c.call("command.list", json!({}))["result"].to_string();
    assert!(listed.contains("ports.mark") && listed.contains("ports.note"), "{listed}");
    assert!(!listed.contains("Not PlumCraft's"), "an application can't replace a command: {listed}");
    let menus = c.call("menu.get", json!({})).to_string();
    assert!(menus.contains("Mark Group") && menus.contains("Note Group…"), "{menus}");
    assert_eq!(c.run("ports.mark", json!({"group": "g7"}))["given"]["group"], "g7");

    let node = c.run("node.add", json!({"kind": "ports.traced", "pos": [0, 0]}))["id"].clone();
    let group = c.run("group.create", json!({"nodes": [node]}))["id"].as_str().unwrap().to_owned();
    c.run("canvas.focus", json!({"group": group}));
    let r = c.call("ui.invoke", json!({"command": "ports.mark"}));
    assert_eq!(r["ok"], true, "{r}");
    let said = c.call("ui.inspect", json!({})).to_string();
    assert!(said.contains(&format!("noted {group}")), "the menu names the group: {said}");

    let r = c.call("ui.invoke", json!({"command": "ports.note"}));
    assert_eq!(r["ok"], true, "{r}");
    let ask = &r["result"]["asks"][0];
    assert_eq!((ask["kind"].as_str(), ask["params"]["command"].as_str()), (Some("form"), Some("ports.note")), "it asks with its form: {r}");
    // refused by the command: the form stays, saying why; then taken
    let answer = |text: &str| json!({"ask": ask["ask"], "answer": {"values": {"text": text}}});
    let r = c.call("ask.answer", answer("bad"));
    assert!(r.to_string().contains("not that text"), "{r}");
    let r = c.call("ask.answer", answer("plum"));
    assert_eq!(r["ok"], true, "{r}");
}

/// The watched value's text, as `ui.inspect` gives it, once the run has published it.
fn poll_watched(c: &mut Client) -> String {
    let t0 = std::time::Instant::now();
    loop {
        let i = c.call("ui.inspect", json!({}));
        let text = i["result"]["watched"].to_string();
        if text.contains("traced plum") || t0.elapsed() > Duration::from_secs(20) {
            return text;
        }
        c.wait_wake(Duration::from_millis(100));
    }
}
