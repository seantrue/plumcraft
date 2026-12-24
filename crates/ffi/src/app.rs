//! An application's own engines and file openers, compiled into the library its shell links
//! (`docs/shell-interface.md` 4.5). PlumCraft's own apps link this library as it is; an
//! application with an engine of its own builds a static library of its own around this crate,
//! which links both, calls [`register`] from an entry of its own, and has its shell call that
//! entry before the first `plum_open`. Its shell is PlumCraft's, built around that library
//! instead of this one (the Apple kit's `PLUMCRAFT_FFI_XCFRAMEWORK`, whose `AppLibrary` hook
//! calls the entry; the Windows kit's `PlumFfiDir`, which calls the entry [`plum_app_entry!`]
//! makes, by its name [`ENTRY`]).
//!
//! What is registered is what the egui editor's `AppConfig` takes for the same things: the
//! engines as [`PackEngine`]s (`plumcraft_editor_core::engines::set_packs`), the files they open
//! as workflows as [`FileOpener`]s (`plumcraft_session::file_cmds::register_openers`), its commands
//! as [`CommandSpec`]s with the [`CommandForm`]s they ask with (`plumcraft_session::commands`), which
//! the shells' menus, `command.list` and `command.run` then have beside PlumCraft's. Once per
//! process, and only before a core opens: a core reads the engines once, as it opens.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

pub use plumcraft_editor_core::engines::PackEngine;
use plumcraft_editor_core::engines::{EngineKind, set_packs};
pub use plumcraft_session::commands::{CommandForm, CommandSpec};
use plumcraft_session::commands::{register as register_commands, register_forms};
pub use plumcraft_session::file_cmds::FileOpener;
use plumcraft_session::file_cmds::register_openers;

/// What an application compiles in beside PlumCraft's engines.
#[derive(Debug, Clone, Default)]
pub struct App {
    /// Its engines, each hosted in process (`worker: false`): a shell's process starts no copy
    /// of itself. Each `id` is the engine's (`--engine`, `engines.default`, `engine.switch`) and
    /// its node kinds' prefix.
    pub packs: Vec<PackEngine>,
    /// What opens other files as workflows (File › Open, `graph.open`), by extension.
    pub openers: Vec<FileOpener>,
    /// Commands it adds, on the menus they name, after PlumCraft's. Their ids take the
    /// application's prefix (`myapp.group.export`).
    pub commands: Vec<CommandSpec>,
    /// Forms its commands ask with from a menu or a shortcut.
    pub forms: Vec<CommandForm>,
}

/// Set once [`register`] has run (whether it took the engines or not): one try per process.
static REGISTERED: LazyLock<Mutex<bool>> = LazyLock::new(Mutex::default);
/// The application's own build stamp ([`set_build`], B151).
static BUILD: LazyLock<Mutex<Option<plumcraft_build_stamp::Stamp>>> = LazyLock::new(Mutex::default);

/// Set by the first `plum_open`: engines are read as a core opens.
static OPENED: AtomicBool = AtomicBool::new(false);

/// Called by `plum_open` before it opens a core.
pub(crate) fn opening() {
    // under the registration's lock, so a core never opens halfway through one
    let _registering = REGISTERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    OPENED.store(true, Ordering::SeqCst);
}

/// Register the application's engines, file openers, commands and forms, before the first `plum_open`. Refused,
/// with why, once a core has opened, on a second call, for an engine hosted as a worker, for an
/// id that is empty, not a plain name, or already an engine's (`text`, `array`, `audio`, a craft's, another of the
/// application's), for an extension already taken (a workflow's `json` or `zip`, or another
/// opener's), for a command id with no prefix or given twice, for a form of a command that isn't
/// the application's or has one already, and once anything has read the commands. Nothing is
/// registered when anything is refused. A command whose id is PlumCraft's is left out, as in the
/// egui editor (the registry isn't built yet, so it can't be refused here).
pub fn register(app: App) -> Result<(), String> {
    let mut done = REGISTERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if OPENED.load(Ordering::SeqCst) {
        return Err("an application's engines are registered before the first core opens".into());
    }
    if *done {
        return Err("an application's engines are registered once".into());
    }
    let mut seen: Vec<&str> = Vec::new();
    for p in &app.packs {
        let id = p.id.trim();
        if id.is_empty() || id != p.id || id.contains(['.', ',', '/']) {
            return Err(format!("the engine {:?}: an engine's id is a plain name", p.id));
        }
        if p.worker {
            return Err(format!("the engine {id:?}: a native shell hosts an application's engine in process (worker: false)"));
        }
        if seen.contains(&id) || EngineKind::from_id(id).is_some() {
            return Err(format!("the engine {id:?}: that id is taken"));
        }
        seen.push(id);
    }
    // the openers' extensions are checked as they are added; check them all first, so a refusal
    // leaves nothing half registered
    let taken = plumcraft_session::file_cmds::openers();
    let mut exts: Vec<&str> = taken.iter().flat_map(|o| o.extensions.iter().copied()).collect();
    for o in &app.openers {
        for e in o.extensions {
            if e.is_empty() || e.eq_ignore_ascii_case("json") || e.eq_ignore_ascii_case("zip") || exts.iter().any(|x| x.eq_ignore_ascii_case(e)) {
                return Err(format!("the file opener {:?}: .{e} is taken", o.label));
            }
            exts.push(e);
        }
    }
    let mut ids: Vec<&str> = Vec::new();
    for c in &app.commands {
        if c.id.split('.').count() < 2 || c.id.split('.').any(str::is_empty) {
            return Err(format!("the command {:?}: a command's id is its application's prefix, a dot and a name", c.id));
        }
        if ids.contains(&c.id) {
            return Err(format!("the command {:?}: that id is taken", c.id));
        }
        ids.push(c.id);
    }
    let mut asked: Vec<&str> = Vec::new();
    for f in &app.forms {
        if !ids.contains(&f.command) {
            return Err(format!("the form for {:?}: the application has no such command", f.command));
        }
        if asked.contains(&f.command) {
            return Err(format!("the form for {:?}: it has one already", f.command));
        }
        asked.push(f.command);
    }
    // first, since it is refused once anything has read the commands
    register_commands(app.commands)?;
    *done = true;
    register_forms(app.forms)?;
    register_openers(app.openers)?;
    if !app.packs.is_empty() {
        set_packs(app.packs)?;
    }
    Ok(())
}

/// The application's own build stamp (B151), shown in About beside the shell's: its library's
/// build script calls `plumcraft_build_stamp::capture::emit`, and its entry calls
/// `set_build(plumcraft_build_stamp::stamp!())`, before the first `plum_open` (a core reads it as
/// a document opens; a later call reaches documents opened after it). The last call wins.
pub fn set_build(stamp: plumcraft_build_stamp::Stamp) {
    *BUILD.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(stamp);
}

/// The application's build stamp, if it set one.
pub fn build() -> Option<plumcraft_build_stamp::Stamp> {
    BUILD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// The name of the entry [`plum_app_entry!`] makes, which the Windows kit looks for in the library
/// it loads (`PlumCraft.Core.AppLibrary`) and calls before it opens a core. PlumCraft's own
/// library has none, so nothing is registered.
pub const ENTRY: &str = "plum_app_register";

/// Run an application's registration as its entry does: `f` registers (and may set the build
/// stamp); a panic is caught. Nothing (an empty buffer) when it registered, else why not, as
/// UTF-8 text, freed with `plum_free`.
pub fn entry(f: impl FnOnce() -> Result<(), String>) -> crate::PlumBuf {
    let why = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(())) => return crate::PlumBuf::from_vec(Vec::new()),
        Ok(Err(e)) if e.is_empty() => "the application's registration failed".to_owned(),
        Ok(Err(e)) => e,
        Err(_) => "the application's registration panicked".to_owned(),
    };
    crate::PlumBuf::from_vec(why.into_bytes())
}

/// The application's entry, for a shell that finds it by name (the Windows kit: [`ENTRY`]).
/// In the application's own library, around this crate:
///
/// ```ignore
/// plumcraft_ffi::plum_app_entry!(|| {
///     plumcraft_ffi::app::set_build(plumcraft_build_stamp::stamp!());
///     plumcraft_ffi::app::register(App { packs: vec![...], openers: vec![...], ..App::default() })
/// });
/// ```
///
/// It exports `plum_app_register(void) -> PlumBuf`: an empty buffer when the application
/// registered, else why not (UTF-8, freed with `plum_free`). Only an application's library has
/// it: this crate never invokes the macro, so its own C ABI is unchanged.
#[macro_export]
macro_rules! plum_app_entry {
    ($f:expr) => {
        /// The application's registration (`plumcraft_ffi::app::ENTRY`), called by its shell
        /// before the first `plum_open`.
        #[unsafe(no_mangle)]
        pub extern "C" fn plum_app_register() -> $crate::PlumBuf {
            $crate::app::entry($f)
        }
    };
}

/// The ids of the engines the application registered, in order (none before [`register`]).
pub fn registered() -> Vec<String> {
    EngineKind::all().into_iter().filter(|k| matches!(k, EngineKind::Pack(_))).map(EngineKind::id).collect()
}
