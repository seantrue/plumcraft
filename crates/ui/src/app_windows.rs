//! Windows of an application's own: what it draws that belongs to no node (a library to pick
//! from, say). The application registers each [`WindowKind`] by id, in the style of
//! [`crate::value_editors::register`]; `view.window {id}` opens and closes one
//! (`views.windows`), so the control channel opens it as the menus do.
//!
//! A window changes nothing itself: [`AppWindow::show`] returns commands by id, the
//! application's own or PlumCraft's, so what it does is as open to the control channel as to
//! the pointer. [`INVOKE`] (`{"command": id}`) runs one as its menu item does, with its form
//! and prompts.

use std::sync::{Mutex, OnceLock};

use egui::RichText;
use plumcraft_session::Session;
use serde_json::{Value, json};

pub use crate::INVOKE;
use crate::canvas::Action;
use crate::theme::Tokens;

/// What a window reads, each frame.
pub struct Context<'a> {
    pub session: &'a Session,
    pub tokens: &'a Tokens,
}

/// One open window. It lives as long as it is open.
pub trait AppWindow {
    /// Draw inside the window. Returns the commands its controls ask for.
    fn show(&mut self, ui: &mut egui::Ui, cx: &Context<'_>) -> Vec<Action>;
    /// Its state, for `ui.inspect`.
    fn inspect(&self) -> Value {
        Value::Null
    }
    /// Let go of its textures (as [`crate::value_editors::ValueEditor::forget_textures`]).
    fn forget_textures(&mut self) {}
}

/// A kind of window.
pub struct WindowKind {
    /// What `view.window` names.
    pub id: &'static str,
    pub title: &'static str,
    /// Its size as it first opens, in points.
    pub size: [f32; 2],
    /// A fresh one, as it opens.
    pub make: fn() -> Box<dyn AppWindow>,
}

static KINDS: OnceLock<Vec<WindowKind>> = OnceLock::new();
/// What an application adds, until the registry is built.
static ADDED: Mutex<Vec<WindowKind>> = Mutex::new(Vec::new());

/// Add an application's windows. Before anything reads the registry; an id already taken is
/// left out.
pub fn register(kinds: Vec<WindowKind>) -> Result<(), String> {
    if KINDS.get().is_some() {
        return Err("application windows are registered at startup".into());
    }
    ADDED.lock().map_err(|_| "the window registry is poisoned".to_owned())?.extend(kinds);
    Ok(())
}

/// Every window this application has. PlumCraft itself has none.
pub fn registry() -> &'static [WindowKind] {
    KINDS.get_or_init(|| {
        let added = ADDED.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
        let mut kinds: Vec<WindowKind> = Vec::with_capacity(added.len());
        for k in added {
            if kinds.iter().any(|x| x.id == k.id) {
                eprintln!("application window {}: the id is taken", k.id);
            } else {
                kinds.push(k);
            }
        }
        kinds
    })
}

pub fn find(id: &str) -> Option<&'static WindowKind> {
    registry().iter().find(|k| k.id == id)
}

struct Open {
    kind: &'static WindowKind,
    window: Box<dyn AppWindow>,
}

/// The windows open.
#[derive(Default)]
pub struct AppWindows {
    open: Vec<Open>,
}

impl AppWindows {
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Follow `views.windows`, and draw each. Returns the commands to run, and anything to say
    /// of a window this application hasn't.
    pub fn show(&mut self, ctx: &egui::Context, session: &Session, tokens: &Tokens) -> (Vec<Action>, Option<String>) {
        let mut actions = Vec::new();
        let mut note = None;
        let wanted = &session.views.windows;
        self.open.retain(|o| wanted.iter().any(|w| w == o.kind.id));
        for id in wanted {
            let Some(kind) = find(id) else {
                note = Some(format!("this application has no window {id}"));
                actions.push(("view.window", json!({"id": id, "open": false})));
                continue;
            };
            if !self.open.iter().any(|o| o.kind.id == kind.id) {
                self.open.push(Open { kind, window: (kind.make)() });
            }
            let Some(open) = self.open.iter_mut().find(|o| o.kind.id == kind.id) else { continue };
            let mut still = true;
            let cx = Context { session, tokens };
            egui::Window::new(RichText::new(kind.title).strong())
                .id(egui::Id::new(("plumcraft-app-window", kind.id)))
                .open(&mut still)
                .collapsible(false)
                .resizable(true)
                .default_size(kind.size)
                .frame(egui::Frame::window(&ctx.global_style()).fill(tokens.panel))
                .show(ctx, |ui| actions.extend(open.window.show(ui, &cx)));
            if !still {
                actions.push(("view.window", json!({"id": id, "open": false})));
            }
        }
        (actions, note)
    }

    pub fn forget_textures(&mut self) {
        self.open.iter_mut().for_each(|o| o.window.forget_textures());
    }

    /// For `ui.inspect`.
    pub fn inspect(&self) -> Value {
        self.open.iter().map(|o| json!({"id": o.kind.id, "state": o.window.inspect()})).collect()
    }
}
