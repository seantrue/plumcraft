//! Parity with the Mac (note 24 section 27): a file ask whose purpose has no dialog of its own is
//! answered by its kind, as the Mac's panels answer any ask. Before, Move To, Save a Copy and the
//! folder for mask files were cancelled without a dialog.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::{add, harness, session};
use egui_kittest::kittest::Queryable;
use plumcraft_proto::catalogue::PathHint;
use plumcraft_ui::{By, EditorApp, FileDialogs};
use serde_json::json;

/// What the fake dialogs answer, and the titles they were shown with.
#[derive(Default)]
struct Answers {
    folder: Option<PathBuf>,
    save: Option<PathBuf>,
    titles: Vec<String>,
}

struct Fake(Arc<Mutex<Answers>>);

impl FileDialogs for Fake {
    fn pick_path(&mut self, _: &PathHint, _: &str) -> Option<PathBuf> {
        None
    }
    fn pick_folder(&mut self, title: &str) -> Option<PathBuf> {
        let mut a = self.0.lock().unwrap();
        a.titles.push(title.to_owned());
        a.folder.clone()
    }
    fn save_file(&mut self, title: &str, name: &str, current: Option<&Path>) -> Option<PathBuf> {
        let mut a = self.0.lock().unwrap();
        a.titles.push(format!("{title} [{name}] {}", current.is_some()));
        a.save.clone()
    }
}

fn folder(name: &str) -> PathBuf {
    let d = plumcraft_scratch::root().join(format!("file-asks-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn save_a_copy_and_move_to_ask_through_the_dialogs_by_kind() {
    let dir = folder("copy-move");
    let mut s = session();
    add(&mut s, "text.literal", 20.0, 20.0);
    s.execute("graph.saveAs", &json!({"path": dir.join("g.plum")})).unwrap();
    let answers = Arc::new(Mutex::new(Answers::default()));
    let mut app = EditorApp::new(s);
    app.dialogs = Box::new(Fake(Arc::clone(&answers)));
    let mut h = harness(app);

    // Save a Copy…: the save dialog, offered the core's name, starting beside the file
    answers.lock().unwrap().save = Some(dir.join("kept copy.plum"));
    h.state_mut().invoke_by("graph.saveCopy", By::Person);
    h.run_steps(3);
    assert!(dir.join("kept copy.plum").exists(), "the copy was written");
    assert!(dir.join("g.plum").exists(), "the document stays on its own file");

    // Move To…: the folder dialog, and the file moves there
    let into = dir.join("moved");
    std::fs::create_dir_all(&into).unwrap();
    answers.lock().unwrap().folder = Some(into.clone());
    h.state_mut().invoke_by("graph.move", By::Person);
    h.run_steps(3);
    assert!(into.join("g.plum").exists() && !dir.join("g.plum").exists(), "moved");

    let titles = answers.lock().unwrap().titles.clone();
    assert_eq!(titles.len(), 2, "{titles:?}");
    assert!(titles[0].starts_with("Save a Copy [g copy") && titles[0].ends_with("true"), "{titles:?}");
    assert_eq!(titles[1], "Move To");
}

#[test]
fn a_dismissed_folder_dialog_cancels_and_moves_nothing() {
    let dir = folder("dismissed");
    let mut s = session();
    s.execute("graph.saveAs", &json!({"path": dir.join("g.plum")})).unwrap();
    let answers = Arc::new(Mutex::new(Answers::default()));
    let mut app = EditorApp::new(s);
    app.dialogs = Box::new(Fake(Arc::clone(&answers)));
    let mut h = harness(app);
    h.state_mut().invoke_by("graph.move", By::Person);
    h.run_steps(3);
    assert_eq!(answers.lock().unwrap().titles, vec!["Move To".to_owned()], "the dialog was shown");
    assert!(dir.join("g.plum").exists());
    assert!(h.state().inspect(&h.ctx)["asks"].as_array().is_none_or(Vec::is_empty), "the ask ended");
}

/// File › Revert to Saved (note 24 section 27, decision 6A): the core's command, asked first.
#[test]
fn revert_to_saved_asks_then_reads_the_file_again() {
    let dir = folder("revert");
    let mut s = session();
    add(&mut s, "text.literal", 20.0, 20.0);
    s.execute("graph.saveAs", &json!({"path": dir.join("g.plum")})).unwrap();
    let mut h = harness(EditorApp::new(s));
    h.get_by_label("File").click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("Revert to Saved").is_some(), "in the File menu");
    h.state_mut().run("node.add", &json!({"kind": "text.literal", "pos": [200.0, 20.0]})).unwrap();
    assert_eq!(h.state().session.graph().nodes.len(), 2);
    h.state_mut().invoke_by("graph.revert", By::Person);
    h.run_steps(3);
    assert_eq!(h.state().prompt, Some(plumcraft_ui::Prompt::Revert), "asked first");
    h.get_by_label("Revert").click();
    h.run_steps(3);
    assert_eq!(h.state().session.graph().nodes.len(), 1, "the file's graph again");
    assert!(!h.state().session.is_dirty());
}
