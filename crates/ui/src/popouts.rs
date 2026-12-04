//! Pop-out windows (docs/research/16-viewers.md): a viewer in a window of its own that follows a
//! port's value. The session holds what is open (`view.popout`, `view.close`; each a watch entry
//! with role `Popout(id)`); this module keeps a [`Pane`] per window, syncs it every frame from
//! the newest display (so every run, and every `preview` record while one runs, updates it),
//! and draws it in its own viewport.
//!
//! **Never modal.** Each pop-out is an egui viewport drawn with the editor's frame: a native
//! window where the backend has several, an in-editor window where it has one (kittests). The
//! editor keeps taking input while any are open. Closing the window runs `view.close`.
//!
//! **Above the editor while it is in use** (B19). A click into the main window would bring it in
//! front of its pop-outs, so while one of the editor's windows has focus every pop-out is
//! `AlwaysOnTop`. When another application takes the focus they go back to `Normal`, so they don't
//! float over other programs' windows.

use plumcraft_session::run::WatchRole;
use serde_json::json;

use crate::EditorApp;
use crate::viewers::Pane;

/// One open pop-out.
pub struct PopoutWindow {
    pub id: u64,
    pub pane: Pane,
    /// Its title: `node.port`.
    pub title: String,
    /// The core's `raised` count this window last followed: a rise brings it forward (B194,
    /// the same port and item asked for again).
    pub raised: u64,
    /// Brought forward on the next frame.
    pub raise: bool,
}

impl EditorApp {
    /// Match the windows to the session's pop-outs, and give each its port's newest display.
    pub fn sync_popouts(&mut self, ctx: &egui::Context) {
        let open: Vec<(u64, Option<String>, _, _, _)> = self
            .session
            .views
            .popouts
            .iter_mut()
            .map(|o| (o.id, o.viewer.clone(), plumcraft_session::viewer_cmds::Tools { zoom: o.tools.zoom.take(), ..o.tools }, o.state.channel, o.state.col))
            .collect();
        self.popouts.retain(|w| open.iter().any(|(id, ..)| *id == w.id));
        let source = self.source();
        for (id, viewer, tools, channel, col) in open {
            let role = WatchRole::Popout(id);
            let (title, display) = match self.doc.session.run.entry(role) {
                Some((w, d)) => (format!("{}.{}", w.node, w.port), d.cloned()),
                None => continue,
            };
            let offered = plumcraft_session::run_cmds::offered_views_for(&self.doc.session, role);
            let chart = match self.doc.session.run.entry(role) {
                Some((w, _)) => plumcraft_session::chart_cmds::spec_of(self.doc.session.graph(), &w.node, &w.port),
                None => None,
            };
            let histogram =
                self.doc.session.run.entry(role).map(|(w, _)| plumcraft_session::derive_cmds::histogram_of(self.doc.session.graph(), &w.node, &w.port));
            let w = match self.popouts.iter_mut().position(|w| w.id == id) {
                Some(i) => &mut self.popouts[i],
                None => {
                    let raised = self.doc.session.views.popout(id).map_or(0, |o| o.raised);
                    self.popouts.push(PopoutWindow { id, pane: Pane::default(), title: title.clone(), raised, raise: false });
                    let last = self.popouts.len() - 1;
                    &mut self.popouts[last]
                }
            };
            w.title = title;
            let raised = self.doc.session.views.popout(id).map_or(0, |o| o.raised);
            if raised > w.raised {
                w.raise = true;
            }
            w.raised = raised;
            w.pane.chosen = viewer;
            w.pane.channel = Some(channel);
            w.pane.grid_col = Some(col);
            w.pane.chart = chart;
            w.pane.histogram = histogram;
            w.pane.chart_range = self.doc.session.views.popout(id).map(|o| o.state.chart_range).unwrap_or_default();
            // the whole viewer state, the core's: the table's sort and page, the outline's open
            // members, the sound's play, position, loop and level
            w.pane.state = self.doc.session.views.popout(id).map(|o| o.state.clone());
            w.pane.selection = plumcraft_session::chart_view::port_of(&self.doc.session, id).and_then(|k| self.doc.session.views.selections.get(&k).cloned());
            if w.pane.sync(ctx, display.as_ref(), offered, &mut self.thumbs, &source, tools) {
                self.doc.rerun_pending = true;
            }
        }
    }

    /// Draw every pop-out in its own viewport; run what their controls ask for.
    pub fn show_popouts(&mut self, ctx: &egui::Context) {
        let mut asks = Vec::new();
        let mut invoked = Vec::new();
        let mut closed = Vec::new();
        let tokens = self.tokens.clone();
        // the core says whether this shell can share (egui can't: the maintainer's "Disable")
        let share_refused = plumcraft_editor_core::canvas_cmds::shell_refuses(
            &plumcraft_editor_core::menu::Facts { no_share: !self.doc.share, ..Default::default() },
            "value.share",
        );
        // This frame's focus is known only after the viewports have run; the level follows it a
        // frame later, which a focus change repaints anyway.
        let mut focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
        let level = level(self.popouts_float);
        for w in &mut self.popouts {
            let (id, title) = (w.id, w.title.clone());
            let vid = egui::ViewportId::from_hash_of(("plumcraft-popout", id));
            let builder = egui::ViewportBuilder::default()
                .with_title(format!("{title} — PlumCraft"))
                .with_inner_size([760.0, 560.0])
                .with_min_inner_size([320.0, 220.0])
                .with_window_level(level);
            if std::mem::take(&mut w.raise) {
                // asked for again while open, perhaps behind the editor: bring it forward
                ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
            }
            let pane = &mut w.pane;
            ctx.show_viewport_immediate(vid, builder, |ui, class| {
                let mut draw = |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&title).monospace().color(tokens.text));
                        if ui.small_button("Close").on_hover_text(format!("view.close {{id: {id}}}")).clicked() {
                            closed.push(id);
                        }
                        ui.separator();
                        bar(ui, id, share_refused, &mut asks, &mut invoked);
                    });
                    asks.extend(pane.full_ui(ui, WatchRole::Popout(id), &tokens));
                };
                if class == egui::ViewportClass::EmbeddedWindow {
                    // One window only (a kittest, an offscreen picture): egui has already put it
                    // in an in-editor window, which isn't modal either; kept above the canvas's
                    // nodes, which are areas of their own.
                    ui.ctx().move_to_top(ui.layer_id());
                    draw(ui);
                } else {
                    let frame = egui::Frame::new().fill(tokens.panel).inner_margin(egui::Margin::same(8));
                    egui::CentralPanel::default().frame(frame).show(ui, |ui| draw(ui));
                    if ui.ctx().input(|i| i.viewport().close_requested()) {
                        closed.push(id);
                    }
                    focused |= ui.ctx().input(|i| i.viewport().focused.unwrap_or(false));
                }
            });
        }
        self.popouts_float = focused;
        for id in closed {
            self.run("view.close", &json!({"id": id}));
        }
        self.run_all(asks);
        // the person's Copy, Share… and Save As…: the core raises the ask each needs
        for (command, params) in invoked {
            plumcraft_editor_core::invoke::invoke_with(self, command, &params, plumcraft_editor_core::asks::By::Person);
            self.present_asks();
        }
    }

    /// The pop-outs' state, for `ui.inspect`: each with `on_top`, whether it floats above the
    /// editor now.
    pub fn popouts_inspect(&self) -> serde_json::Value {
        let on_top = self.popouts_float;
        serde_json::Value::Array(self.popouts.iter().map(|w| json!({"id": w.id, "title": w.title, "on_top": on_top, "pane": w.pane.inspect()})).collect())
    }
}

/// The pop-out's bar (N4 slices 5 and 6, as the Apple apps' viewers have it): Copy, Save As…,
/// Share…, and Pin as A or B for Compare. Each is the core's command for pop-out `id`: Copy, Save
/// As… and Share… invoked for the person (`invoked`: the core raises the clipboard, file and
/// share asks), the pins run (`run`). egui has no share sheet, so it tells the core so
/// (`Document::share` false) and Share… is drawn disabled with the core's reason (`share_refused`,
/// [`plumcraft_editor_core::canvas_cmds::shell_refuses`]). No drag out: egui and winit can't start
/// a drag of a file out of a window.
fn bar(ui: &mut egui::Ui, id: u64, share_refused: Option<&str>, run: &mut Vec<crate::canvas::Action>, invoked: &mut Vec<(&'static str, serde_json::Value)>) {
    let at = json!({"popout": id});
    if ui.small_button(COPY).on_hover_text("Copy the value (value.copy)").clicked() {
        invoked.push(("value.copy", at.clone()));
    }
    if ui.small_button(SAVE_AS).on_hover_text("Save the value to a file (value.saveAs)").clicked() {
        invoked.push(("value.saveAs", at.clone()));
    }
    let share = ui.add_enabled(share_refused.is_none(), egui::Button::new(SHARE).small());
    let share = match share_refused {
        Some(why) => share.on_disabled_hover_text(format!("{why} (value.share)")),
        None => share.on_hover_text("Send the value with the platform's share sheet (value.share)"),
    };
    if share.clicked() {
        invoked.push(("value.share", at.clone()));
    }
    for (label, slot) in [(PIN_A, "a"), (PIN_B, "b")] {
        if ui.small_button(label).on_hover_text(format!("Keep this value as {} and compare (viewer.pin)", slot.to_uppercase())).clicked() {
            run.push(("viewer.pin", json!({"slot": slot, "popout": id})));
        }
    }
}

/// The pop-out bar's buttons (tests find them by these labels).
pub const COPY: &str = "Copy";
pub const SAVE_AS: &str = "Save As…";
pub const SHARE: &str = "Share…";
pub const PIN_A: &str = "Pin as A";
pub const PIN_B: &str = "Pin as B";

/// A pop-out's window level: above the editor while one of the editor's windows has focus,
/// normal when another application has it.
fn level(editor_focused: bool) -> egui::WindowLevel {
    if editor_focused { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pop_outs_float_only_while_the_editor_has_focus() {
        assert_eq!(level(true), egui::WindowLevel::AlwaysOnTop);
        assert_eq!(level(false), egui::WindowLevel::Normal);
    }
}
