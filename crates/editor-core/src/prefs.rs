//! Preferences kept between runs: the theme and the rest of the look ([`crate::appearance`]), and the folder each kind of file dialog last used.
//! Read and write folders are remembered apart, and pictures apart from workflows, so opening a
//! picture from one place and saving results to another needs no re-navigating.
//!
//! Each application has its own file, by the name it runs under (`AppConfig.name`):
//! `~/Library/Application Support/<name>/prefs.json` on macOS and
//! `$XDG_CONFIG_HOME/<name>/prefs.json` elsewhere. `<NAME>_PREFS` (`MY_APP_PREFS`,
//! `PLUMCRAFT_EDITOR_PREFS`) names another.
//!
//! The file is input like any other: one that is missing, too big or doesn't parse is the
//! defaults, and a failed write costs the preference and not the editor. Fields it doesn't know are
//! kept, so a newer build's survive an older one.
//!
//! Lifted from the research software's `crates/ui-egui/src/prefs.rs` (`8480c03`), where the name and file were
//! The research software's own; an editor (`plumcraft_ui::EditorApp`) that isn't given a file keeps them in
//! memory, so tests never touch the real one. Moved from `plumcraft-ui` to the core (stage N1).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use plumcraft_proto::catalogue::PathHint;
use plumcraft_session::paths::home_dir;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest preferences file read.
const MAX_BYTES: u64 = 1024 * 1024;

/// How many recent graphs File › Open Recent keeps (B166): AppKit's own default.
pub const RECENT_MAX: usize = 10;

/// The dialog kinds whose folders are remembered.
pub mod keys {
    /// File › Open, Insert: a workflow or bundle to read.
    pub const WORKFLOW_READ: &str = "workflow.read";
    /// Save, Save As: where a workflow is written.
    pub const WORKFLOW_WRITE: &str = "workflow.write";
    /// Export Bundle.
    pub const BUNDLE_WRITE: &str = "bundle.write";
    /// Save Result…, Contact Sheet…: where the engine writes a value.
    pub const RESULT_WRITE: &str = "result.write";
    /// A picture a path input reads.
    pub const PICTURE_READ: &str = "picture.read";
    /// A picture a path input writes.
    pub const PICTURE_WRITE: &str = "picture.write";
    /// Any other file a path input reads or writes, and a folder.
    pub const FILE_READ: &str = "file.read";
    pub const FILE_WRITE: &str = "file.write";
    pub const FOLDER: &str = "folder";
}

const PICTURE_EXTS: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "psd", "webp", "bmp", "gif", "heic"];

/// What is remembered.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The theme's name ([`crate::theme::by_name`]); none means the default. Older builds
    /// wrote `medium` and `dark`, read as Pewter and Dusk.
    pub theme: Option<String>,
    /// Text size, zoom, colour overrides and pinned families (Settings › Appearance). Junk here
    /// is the defaults, and costs nothing else in the file.
    #[serde(default, deserialize_with = "crate::appearance::lenient", skip_serializing_if = "crate::appearance::Appearance::is_default")]
    pub appearance: crate::appearance::Appearance,
    /// The last folder by dialog kind ([`keys`]).
    pub dirs: BTreeMap<String, PathBuf>,
    /// Settings › Engines › Pick Engines Automatically (`engine.auto`); off when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_engines: Option<bool>,
    /// View › Colour Nodes While Running (`view.runColors`); on when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_colors: Option<bool>,
    /// View › Status Line (`view.statusLine`, research note 28); on when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_line: Option<bool>,
    /// View › Animation Speed (`view.animationSpeed`), in milliseconds per node, 0 for real
    /// time; 500 when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_ms: Option<u32>,
    /// File › Open Recent (B166): the graphs last opened or saved, newest first, at most
    /// [`RECENT_MAX`]. Each shell's menu is built from it by the core.
    #[serde(default, deserialize_with = "lenient_paths", skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<PathBuf>,
    /// The shared commonkit store's folder for this application's launches (note 24 section
    /// 27, the Mac's `CommonkitStoreRoot`): what a launch from a desktop entry, with no
    /// `COMMONKIT_STORE_ROOT`, is pointed at. A leading `~` is the home folder. Unset: commonkit's
    /// own default root. `COMMONKIT_STORE_ROOT` and `--store-root` win.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_root: Option<PathBuf>,
    /// Fields this build doesn't know, kept for the file.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A list of paths as the file holds it: anything that isn't a path (a number, an object, a
/// relative or empty path) is left out, and the list is cut to [`RECENT_MAX`], so a hand-edited
/// file costs at most its junk.
fn lenient_paths<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PathBuf>, D::Error> {
    let v = Value::deserialize(d)?;
    let mut out: Vec<PathBuf> = Vec::new();
    for p in v.as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from) {
        if p.is_absolute() && !out.contains(&p) && out.len() < RECENT_MAX {
            out.push(p);
        }
    }
    Ok(out)
}

impl Prefs {
    /// The folder remembered for `key`, if it still exists.
    pub fn dir(&self, key: &str) -> Option<&Path> {
        self.dirs.get(key).map(PathBuf::as_path).filter(|d| d.is_dir())
    }

    /// The preferences at `path`, or the defaults when there are none or they can't be read.
    pub fn load_from(path: &Path) -> Prefs {
        let Ok(file) = std::fs::File::open(path) else { return Prefs::default() };
        let mut text = String::new();
        if file.take(MAX_BYTES + 1).read_to_string(&mut text).is_err() || text.len() as u64 > MAX_BYTES {
            return Prefs::default();
        }
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        plumcraft_session::file_cmds::write_atomic(path, &text).map_err(|e| e.to_string())
    }
}

/// Where application `name`'s preferences live.
pub fn path_for(name: &str) -> Option<PathBuf> {
    let var: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    if let Some(p) = std::env::var_os(format!("{var}_PREFS")).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    // a test never reads or writes a person's preferences: its own, under its scratch root
    if plumcraft_scratch::testing() {
        return Some(plumcraft_scratch::dir("prefs").join(name).join("prefs.json"));
    }
    let home = home_dir()?;
    // an Apple app writes inside its container's Library, never at its root (B42)
    Some(if cfg!(any(target_os = "macos", target_os = "ios")) {
        home.join("Library/Application Support").join(name).join("prefs.json")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").filter(|p| !p.is_empty()).map_or_else(|| home.join(".config"), PathBuf::from).join(name).join("prefs.json")
    })
}

/// Where application `name` keeps the workflows it trusts: beside its preferences, so
/// `<NAME>_PREFS` moves both.
pub fn trust_path_for(name: &str) -> Option<PathBuf> {
    path_for(name).map(|p| p.with_file_name("trusted.json"))
}

/// The preferences and the file they live in. Without a file they last as long as the window.
#[derive(Debug, Clone, Default)]
pub struct Store {
    path: Option<PathBuf>,
    prefs: Prefs,
}

impl Store {
    /// The preferences at `path`.
    pub fn at(path: PathBuf) -> Self {
        Store { prefs: Prefs::load_from(&path), path: Some(path) }
    }

    /// Application `name`'s own preferences ([`path_for`]).
    pub fn for_app(name: &str) -> Self {
        path_for(name).map_or_else(Store::default, Store::at)
    }

    /// The file, when there is one.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn prefs(&self) -> &Prefs {
        &self.prefs
    }

    /// The folder remembered for `key`, if it still exists.
    pub fn dir(&self, key: &str) -> Option<PathBuf> {
        self.prefs.dir(key).map(Path::to_path_buf)
    }

    /// A failed write loses the preference, and is said; it never stops the editor.
    fn save(&self) {
        if let Some(path) = &self.path
            && let Err(e) = self.prefs.save_to(path)
        {
            crate::log::say(crate::log::Level::Warn, "core", &format!("preferences not saved to {}: {e}", path.display()));
        }
    }

    /// Remember the folder of `chosen` (a file's parent, or the folder itself) for `key`.
    pub fn remember(&mut self, key: &str, chosen: &Path) {
        let dir = if chosen.is_dir() { Some(chosen) } else { chosen.parent().filter(|p| !p.as_os_str().is_empty()) };
        if let Some(dir) = dir
            && self.prefs.dirs.get(key).map(PathBuf::as_path) != Some(dir)
        {
            self.prefs.dirs.insert(key.to_owned(), dir.to_path_buf());
            self.save();
        }
    }

    pub fn set_auto_engines(&mut self, on: bool) {
        if self.prefs.auto_engines != Some(on) {
            self.prefs.auto_engines = Some(on);
            self.save();
        }
    }

    pub fn set_run_anim(&mut self, colors: bool, anim_ms: Option<u32>) {
        self.prefs.run_colors = Some(colors);
        self.prefs.anim_ms = anim_ms;
        self.save();
    }

    /// View › Status Line, kept.
    pub fn set_status_line(&mut self, on: bool) {
        if self.prefs.status_line != Some(on) {
            self.prefs.status_line = Some(on);
            self.save();
        }
    }

    /// View › Colour Nodes While Running, kept.
    pub fn set_run_colors(&mut self, on: bool) {
        if self.prefs.run_colors != Some(on) {
            self.prefs.run_colors = Some(on);
            self.save();
        }
    }

    /// View › Animation Speed, kept (`None`: the default).
    pub fn set_anim_ms(&mut self, ms: Option<u32>) {
        if self.prefs.anim_ms != ms {
            self.prefs.anim_ms = ms;
            self.save();
        }
    }

    /// Change the appearance settings, and keep them.
    pub fn set_appearance(&mut self, appearance: crate::appearance::Appearance) {
        if self.prefs.appearance != appearance {
            self.prefs.appearance = appearance;
            self.save();
        }
    }

    /// The recent graphs, newest first (B166).
    pub fn recent(&self) -> &[PathBuf] {
        &self.prefs.recent
    }

    /// `path` was opened or saved: first in the recent graphs, once, at most [`RECENT_MAX`] kept.
    /// `was`: the file it was before (a rename or a move), which leaves the list.
    pub fn note_recent(&mut self, path: &Path, was: Option<&Path>) {
        if !path.is_absolute() {
            return;
        }
        let mut list: Vec<PathBuf> = vec![path.to_path_buf()];
        list.extend(self.prefs.recent.iter().filter(|p| p.as_path() != path && Some(p.as_path()) != was).cloned());
        list.truncate(RECENT_MAX);
        if list != self.prefs.recent {
            self.prefs.recent = list;
            self.save();
        }
    }

    /// File › Open Recent › Clear Menu.
    pub fn clear_recent(&mut self) {
        if !self.prefs.recent.is_empty() {
            self.prefs.recent.clear();
            self.save();
        }
    }

    pub fn set_theme(&mut self, name: &str) {
        if self.prefs.theme.as_deref() != Some(name) {
            self.prefs.theme = Some(name.to_owned());
            self.save();
        }
    }
}

/// Which remembered folder a path input's dialog uses: pictures apart from other files, and
/// reading apart from writing.
pub fn dir_key(hint: &PathHint) -> &'static str {
    let picture = hint.filters.iter().flat_map(|f| &f.extensions).any(|e| PICTURE_EXTS.contains(&e.trim_start_matches('.').to_ascii_lowercase().as_str()));
    match (hint.mode.as_str(), picture) {
        ("dir", _) => keys::FOLDER,
        ("save", true) => keys::PICTURE_WRITE,
        ("save", false) => keys::FILE_WRITE,
        (_, true) => keys::PICTURE_READ,
        (_, false) => keys::FILE_READ,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plumcraft_proto::catalogue::PathFilter;
    use serde_json::json;

    fn hint(mode: &str, exts: &[&str]) -> PathHint {
        PathHint { mode: mode.into(), filters: vec![PathFilter { name: "x".into(), extensions: exts.iter().map(|e| (*e).to_owned()).collect() }] }
    }

    fn folder(name: &str) -> PathBuf {
        let d = plumcraft_scratch::dir("prefs").join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// B166: the recent graphs are kept in the file, newest first, once each, at most ten; a
    /// rename takes the old name's place; Clear empties them; junk in the file is left out.
    #[test]
    fn recent_graphs_are_kept_newest_first_and_come_back() {
        let dir = folder("recent");
        let file = dir.join("prefs.json");
        let _ = std::fs::remove_file(&file);
        let mut s = Store::at(file.clone());
        let p = |n: &str| dir.join(n);
        s.note_recent(&p("a.plum"), None);
        s.note_recent(&p("b.json"), None);
        s.note_recent(&p("a.plum"), None);
        assert_eq!(s.recent(), [p("a.plum"), p("b.json")], "newest first, once each");
        s.note_recent(&p("c.plum"), Some(&p("b.json")));
        assert_eq!(s.recent(), [p("c.plum"), p("a.plum")], "a rename takes the old name's place");
        s.note_recent(Path::new("relative.plum"), None);
        assert_eq!(s.recent().len(), 2, "only a whole path");
        for k in 0..12 {
            s.note_recent(&p(&format!("g{k}.plum")), None);
        }
        assert_eq!(s.recent().len(), RECENT_MAX);
        assert_eq!(s.recent()[0], p("g11.plum"));
        let back = Store::at(file.clone());
        assert_eq!(back.recent(), s.recent(), "kept in the file");
        s.clear_recent();
        assert!(Store::at(file.clone()).recent().is_empty(), "Clear Menu, kept");
        std::fs::write(&file, json!({"recent": ["/x/a.plum", 7, "rel.plum", {"p": 1}, "/x/a.plum", "/x/b.plum"], "theme": "dusk"}).to_string()).unwrap();
        let junk = Store::at(file);
        assert_eq!(junk.recent(), [PathBuf::from("/x/a.plum"), PathBuf::from("/x/b.plum")], "junk left out");
        assert_eq!(junk.prefs().theme.as_deref(), Some("dusk"), "and costs nothing else");
    }

    #[test]
    fn read_and_write_folders_are_kept_apart_and_come_back() {
        let dir = folder("apart");
        let (a, b) = (dir.join("in"), dir.join("out"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let file = dir.join("nested/prefs.json");
        let mut s = Store::at(file.clone());
        s.remember(keys::PICTURE_READ, &a.join("corgi.jpg"));
        s.remember(keys::PICTURE_WRITE, &b);
        s.set_theme("dusk");
        let mut look = crate::appearance::Appearance { text_size: Some(16.0), ..Default::default() };
        look.set_token("dusk", "accent", Some("#123456"));
        look.pin("x.audio", Some("pear"));
        s.set_appearance(look);
        let back = Store::at(file.clone());
        assert_eq!(back.prefs(), s.prefs());
        assert_eq!(back.dir(keys::PICTURE_READ), Some(a));
        assert_eq!(back.dir(keys::PICTURE_WRITE), Some(b.clone()));
        assert_eq!(back.dir(keys::WORKFLOW_READ), None);
        std::fs::remove_dir(&b).unwrap();
        assert_eq!(Store::at(file).dir(keys::PICTURE_WRITE), None, "a folder that went away is forgotten");
    }

    #[test]
    fn a_bad_file_is_the_defaults_and_never_panics() {
        let dir = folder("bad");
        let file = dir.join("prefs.json");
        assert_eq!(Prefs::load_from(&file), Prefs::default(), "none there");
        let long = "x".repeat(MAX_BYTES as usize + 10);
        for junk in ["", "{nope", "[]", "null", "7", r#"{"theme": 7}"#, r#"{"dirs": []}"#, r#"{"dirs": {"a": 3}}"#, long.as_str()] {
            std::fs::write(&file, junk).unwrap();
            assert_eq!(Prefs::load_from(&file), Prefs::default(), "{}", junk.chars().take(32).collect::<String>());
        }
        // junk under appearance costs only the appearance
        for junk in [
            r#"{"appearance": 7}"#,
            r#"{"appearance": "paper"}"#,
            r#"{"appearance": {"text_size": "huge"}}"#,
            r#"{"appearance": {"zoom": -3}}"#,
            r##"{"appearance": {"overrides": {"paper": ["#000000"]}}}"##,
            r#"{"appearance": {"families": {"x": 3}}}"#,
            r#"{"appearance": {"fruits": 1}}"#,
        ] {
            std::fs::write(&file, junk).unwrap();
            let p = Prefs::load_from(&file);
            assert!(p.appearance.is_default(), "{junk}");
            assert_eq!(p.theme, None, "{junk}");
        }
        std::fs::write(&file, r#"{"theme": "medium", "appearance": {"text_size": "huge"}, "dirs": {}}"#).unwrap();
        assert_eq!(Prefs::load_from(&file).theme.as_deref(), Some("medium"), "the theme survives junk beside it");
        assert_eq!(crate::theme::by_name("medium").map(|t| t.name), Some("pewter"), "and reads as Pewter");
        std::fs::write(&file, [0xFF, 0xFE, 0x00]).unwrap();
        assert_eq!(Prefs::load_from(&file), Prefs::default(), "not text");
        assert_eq!(Prefs::load_from(&dir), Prefs::default(), "a folder");
    }

    #[test]
    fn a_field_this_build_does_not_know_survives_a_write() {
        let dir = folder("unknown");
        let file = dir.join("prefs.json");
        std::fs::write(&file, r#"{"theme": "medium", "zoom": {"x": 2}}"#).unwrap();
        let mut s = Store::at(file.clone());
        s.set_theme("dark");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["zoom"], json!({"x": 2}));
        assert_eq!(v["theme"], "dark");
    }

    #[test]
    fn a_file_that_cannot_be_written_costs_only_the_preference() {
        let dir = folder("nowrite");
        std::fs::write(dir.join("file"), "x").unwrap();
        let mut s = Store::at(dir.join("file/prefs.json"));
        s.set_theme("dark");
        assert_eq!(s.prefs().theme.as_deref(), Some("dark"), "it still holds for this run");
    }

    #[test]
    fn each_application_has_its_own_file() {
        let (a, b) = (path_for("another-app").unwrap(), path_for("plumcraft-editor").unwrap());
        assert_ne!(a, b);
        assert!(a.ends_with("another-app/prefs.json"), "{}", a.display());
        assert!(b.ends_with("plumcraft-editor/prefs.json"), "{}", b.display());
    }

    /// A test never reaches a person's preferences (the real file that appeared in the
    /// maintainer's Library, 2026-11-22): without `<NAME>_PREFS`, a test's are under its scratch
    /// root, and a setting saved goes there.
    #[test]
    fn a_test_keeps_its_preferences_under_its_scratch_root() {
        assert!(plumcraft_scratch::testing(), "a cargo test binary is a test");
        let p = path_for("PlumCraft").unwrap();
        assert!(p.starts_with(plumcraft_scratch::root()), "{}", p.display());
        if let Some(home) = home_dir() {
            assert!(!p.starts_with(&home) || plumcraft_scratch::root().starts_with(&home), "{}", p.display());
        }
        let mut s = Store::for_app("PlumCraft");
        s.set_auto_engines(true);
        assert!(p.is_file(), "the setting went to the scratch file");
        assert_eq!(trust_path_for("PlumCraft").unwrap(), p.with_file_name("trusted.json"));
    }

    #[test]
    fn path_inputs_pick_their_folder_by_kind() {
        assert_eq!(dir_key(&hint("open", &["png", "jpg"])), keys::PICTURE_READ);
        assert_eq!(dir_key(&hint("", &["png"])), keys::PICTURE_READ);
        assert_eq!(dir_key(&hint("files", &["jpg"])), keys::PICTURE_READ);
        assert_eq!(dir_key(&hint("save", &[".PNG"])), keys::PICTURE_WRITE);
        assert_eq!(dir_key(&hint("open", &["yaml"])), keys::FILE_READ);
        assert_eq!(dir_key(&hint("save", &[])), keys::FILE_WRITE);
        assert_eq!(dir_key(&hint("dir", &["png"])), keys::FOLDER);
    }
}
