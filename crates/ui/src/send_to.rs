//! **Send To**: the platform's places for a file (Photos, Files, Mail, Messages, Copy, the share
//! sheet on iOS; Mail, Messages, AirDrop on the Mac), offered beside Save Result… for a result
//! and in File for the workflow. The application gives the editor a [`SendTo`]; without one the
//! menus don't show.
//!
//! A result is sent by saving it first, through the engine's own save (`run.save`), to a file
//! in a folder of its own under the temporary folder, then handing that file over once the
//! save's reply says it was written. A workflow is sent as a bundle (`graph.bundle`).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The platform's places to send a file.
pub trait SendTo {
    /// What the menu offers, in order: `(id, label)`. Asked once, when the editor starts.
    fn targets(&self) -> Vec<(String, String)>;
    /// Send `file` to `target` (one of [`Self::targets`]'s ids); `subject` names it, for Mail.
    /// It may show the platform's own sheet and return before it closes.
    fn send(&mut self, target: &str, file: &Path, subject: &str);
    /// What a send said afterwards, for the status bar: `Ok("Copied")`, `Err(why)`.
    fn take_notice(&mut self) -> Option<Result<String, String>> {
        None
    }
    /// The editor's context, to repaint when a notice comes.
    fn attach(&mut self, _ctx: &egui::Context) {}
}

static TARGETS: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// Set the menus' targets (the editor does, from its [`SendTo`]). Once per process.
pub fn set_targets(targets: Vec<(String, String)>) {
    let _ = TARGETS.set(targets);
}

/// The targets the menus offer; empty when there is nowhere to send.
pub fn targets() -> &'static [(String, String)] {
    TARGETS.get().map_or(&[], Vec::as_slice)
}

/// The "Send To" submenu: the target chosen, if one was.
pub fn menu(ui: &mut egui::Ui, enabled: bool) -> Option<String> {
    let targets = targets();
    if targets.is_empty() {
        return None;
    }
    let mut chosen = None;
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button("Send To", |ui| {
            for (i, (id, label)) in targets.iter().enumerate() {
                // the share sheet ("More…") after a rule, as VirtImp has it
                if id == "more" && i > 0 {
                    ui.separator();
                }
                if ui.button(label).clicked() {
                    chosen = Some(id.clone());
                    ui.close();
                }
            }
        });
    });
    chosen
}

/// A result being saved for sending: send `path` to `target` once its save is answered.
#[derive(Debug, Clone)]
pub struct Pending {
    pub path: PathBuf,
    pub target: String,
    pub subject: String,
}

/// A fresh folder for one file to send, under the temporary folder.
pub fn outbox() -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir().join("plumcraft-send");
    std::fs::create_dir_all(&base)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    let dir = base.join(format!("{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
