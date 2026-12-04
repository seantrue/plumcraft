//! Parity with the Mac (note 24 section 27, decisions 4A and the drop): with a way to open a
//! window of its own (`open_elsewhere`, a second process in the editor application), New, Open
//! and graphs dropped on the window leave a document in use alone, as the Mac's windows do.

mod common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use common::{add, harness, session};
use plumcraft_ui::{By, EditorApp};
use serde_json::json;

type Opened = Arc<Mutex<Vec<Option<PathBuf>>>>;

fn folder(name: &str) -> PathBuf {
    let d = plumcraft_scratch::root().join(format!("doc-windows-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A graph file with one node, at `dir/name`.
fn graph_file(dir: &std::path::Path, name: &str) -> PathBuf {
    let mut s = session();
    add(&mut s, "text.literal", 20.0, 20.0);
    let p = dir.join(name);
    s.execute("graph.saveAs", &json!({"path": p})).unwrap();
    p
}

fn app(in_use: bool) -> (EditorApp, Opened) {
    let mut s = session();
    if in_use {
        add(&mut s, "text.literal", 20.0, 20.0);
    }
    let mut app = EditorApp::new(s);
    let opened: Opened = Arc::default();
    let rec = Arc::clone(&opened);
    app.open_elsewhere = Some(Box::new(move |p| rec.lock().unwrap().push(p)));
    (app, opened)
}

#[test]
fn a_graph_dropped_on_an_untouched_window_opens_there() {
    let dir = folder("untouched");
    let file = graph_file(&dir, "dropped.plum");
    let (app, opened) = app(false);
    let mut h = harness(app);
    h.state_mut().open_paths(vec![file.clone()]);
    h.run_steps(3);
    assert_eq!(h.state().session.path(), Some(file.as_path()), "opened in this window");
    assert!(opened.lock().unwrap().is_empty(), "no other window");
}

#[test]
fn graphs_dropped_on_a_window_in_use_each_get_a_window_and_other_files_are_said() {
    let dir = folder("in-use");
    let (a, b) = (graph_file(&dir, "a.plum"), graph_file(&dir, "b.json"));
    let text = dir.join("notes.txt");
    std::fs::write(&text, "hello").unwrap();
    let (app, opened) = app(true);
    let mut h = harness(app);
    h.state_mut().open_paths(vec![a.clone(), text, b.clone()]);
    h.run_steps(3);
    assert_eq!(*opened.lock().unwrap(), vec![Some(a), Some(b)]);
    assert_eq!(h.state().session.path(), None, "this document is left as it was");
    assert_eq!(h.state().session.graph().nodes.len(), 1);
    assert!(h.state().doc.last_error.text().is_some_and(|e| e.contains("notes.txt")), "the text file is said");
}

#[test]
fn new_with_a_document_in_use_opens_an_untitled_window_of_its_own() {
    let (app, opened) = app(true);
    let mut h = harness(app);
    h.state_mut().invoke_by("graph.new", By::Person);
    h.run_steps(3);
    assert_eq!(*opened.lock().unwrap(), vec![None]);
    assert_eq!(h.state().session.graph().nodes.len(), 1, "nothing replaced, nothing asked");
    assert!(h.state().prompt.is_none());
}

#[test]
fn without_a_way_to_open_windows_new_replaces_the_graph_as_before() {
    let mut s = session();
    add(&mut s, "text.literal", 20.0, 20.0);
    let mut h = harness(EditorApp::new(s));
    h.state_mut().invoke_by("graph.new", By::Person);
    h.run_steps(3);
    assert!(h.state().prompt.is_some(), "the unsaved-changes prompt, as before");
}
