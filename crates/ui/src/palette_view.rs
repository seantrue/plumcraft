//! Palettes in egui (`docs/research/31-palettes.md`): the strip a PALETTE input shows in the
//! parameter editor and on a node's face, and the palette editor's window (value editor kind
//! `palette`, decision 3C). Every change is a `palette.*` command, one undo step: a swatch clicked
//! opens a picker whose colour is sent once, when it closes; a swatch dragged onto another moves it;
//! `+` adds one.
//!
//! The colours shown are the core's (`scene::Widget.colors`, here worked out the same way): the
//! port's own, or, while it is blank, the palette the last run says was wired in (decision 2B),
//! drawn faded, which the first edit copies.

use egui::containers::{Popup, PopupCloseBehavior, SetOpenCommand};
use egui::{Color32, Id, RichText, Sense, Stroke, StrokeKind, Vec2};
use plumcraft_graph::NodeId;
use plumcraft_proto::palette::{self, Rgb};
use plumcraft_session::RunState;
use serde_json::{Value, json};

use crate::canvas::Action;
use crate::theme::Tokens;
use crate::value_editors::{Context, EditorKind, ValueEditor};

/// The kind the palette editor draws (`NodeDef.editor.kind`).
pub const KIND: &str = plumcraft_session::palette_cmds::KIND;

/// The colours a strip shows, and whether they are the palette wired in (faded): the port's own,
/// else the last run's `start` (2B), else none.
pub fn shown(value: &Value, run: &RunState, node: &NodeId) -> (Vec<Rgb>, bool) {
    if !value.is_null() {
        return (palette::parse_value(value), false);
    }
    let start = run.node(&node.0).and_then(|n| n.editor.get(KIND)).and_then(|d| d.get("start")).filter(|v| !v.is_null());
    match start {
        Some(s) => (palette::parse_value(s), true),
        None => (Vec::new(), false),
    }
}

fn color32(c: Rgb) -> Color32 {
    let [r, g, b] = c.0;
    Color32::from_rgb(r, g, b)
}

/// A picker open on one swatch: the colour being picked and its hex text, sent when it closes.
#[derive(Clone, Default)]
struct Pick {
    color: Color32,
    start: Color32,
    hex: String,
}

/// The strip: a swatch a colour (`side` points square), then `+`, and Reset when `own` (the node's
/// own edit, which palette.reset clears). Pushes `palette.*` commands.
#[allow(clippy::too_many_arguments)]
pub fn strip(ui: &mut egui::Ui, tokens: &Tokens, node: &NodeId, port: &str, colors: &[Rgb], faded: bool, own: bool, side: f32, actions: &mut Vec<Action>) {
    let at = |extra: Value| {
        let mut p = json!({"node": node, "port": port});
        if let (Some(o), Value::Object(e)) = (p.as_object_mut(), extra) {
            o.extend(e);
        }
        p
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, c) in colors.iter().enumerate() {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
            let fill = if faded { color32(*c).gamma_multiply(0.45) } else { color32(*c) };
            let stroke = if r.hovered() { Stroke::new(1.5, tokens.accent) } else { Stroke::new(1.0, tokens.field_border) };
            ui.painter().rect_filled(rect, 3.0, fill);
            ui.painter().rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
            let what = format!("Colour {}: {}", i + 1, c.hex());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &what));
            let help = if faded {
                format!("{what}\nFrom the palette wired in: a change copies it into this node")
            } else {
                format!("{what}\nClick to change it, drag it onto another to move it")
            };
            let r = r.on_hover_text(help);
            // a drag onto another swatch moves it there (one palette.move)
            r.dnd_set_drag_payload(i);
            if let Some(from) = r.dnd_release_payload::<usize>()
                && *from != i
            {
                actions.push(("palette.move", at(json!({"from": *from, "to": i}))));
            }
            let id = Id::new(("plumcraft-palette-pick", node, port, i));
            let pick_id = id.with("pick");
            if r.clicked() {
                let shown = color32(*c);
                ui.data_mut(|d| d.insert_temp(pick_id, Pick { color: shown, start: shown, hex: c.hex() }));
            }
            Popup::from_response(&r)
                .id(id)
                .open_memory(r.clicked().then_some(SetOpenCommand::Toggle))
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    let Some(mut p) = ui.data(|d| d.get_temp::<Pick>(pick_id)) else { return };
                    if egui::color_picker::color_picker_color32(ui, &mut p.color, egui::color_picker::Alpha::Opaque) {
                        let [r, g, b, _] = p.color.to_array();
                        p.hex = Rgb([r, g, b]).hex();
                    }
                    ui.horizontal(|ui| {
                        ui.label("Hex");
                        let t = ui.add(egui::TextEdit::singleline(&mut p.hex).desired_width(80.0).font(egui::TextStyle::Monospace));
                        if t.changed()
                            && let Some(c) = Rgb::parse_hex(&p.hex)
                        {
                            p.color = color32(c);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Insert After").on_hover_text("A copy of this colour after it").clicked() {
                            actions.push(("palette.add", at(json!({"at": i + 1, "color": c.hex()}))));
                            Popup::close_id(ui.ctx(), id);
                        }
                        if ui.button("Remove").clicked() {
                            actions.push(("palette.remove", at(json!({"index": i}))));
                            p.color = p.start;
                            Popup::close_id(ui.ctx(), id);
                        }
                    });
                    ui.data_mut(|d| d.insert_temp(pick_id, p));
                });
            // the picker closed: its colour is one palette.set
            if !Popup::is_id_open(ui.ctx(), id)
                && let Some(p) = ui.data_mut(|d| d.remove_temp::<Pick>(pick_id))
                && p.color != p.start
            {
                let [r, g, b, _] = p.color.to_array();
                actions.push(("palette.set", at(json!({"index": i, "color": Rgb([r, g, b]).hex()}))));
            }
        }
        let add = ui.add_sized(Vec2::splat(side), egui::Button::new("+").small()).on_hover_text("Add a colour: a copy of the last");
        if add.clicked() {
            actions.push(("palette.add", at(json!({}))));
        }
        // the node's own edit cleared: the palette wired in again (one palette.reset)
        if own {
            let r = ui.add(egui::Button::new("Reset").small());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Reset Palette"));
            if r.on_hover_text("Reset: back to the palette wired in (empty when none is)").clicked() {
                actions.push(("palette.reset", at(json!({}))));
            }
        }
        if colors.is_empty() {
            ui.label(RichText::new("no colours").small().color(tokens.text_dim));
        }
    });
}

/// A row's Move Up or Move Down: the chevron icon (turned over for up; the UI font has no arrows),
/// named for accessibility tools and tests.
fn mover(ui: &mut egui::Ui, enabled: bool, up: bool) -> egui::Response {
    let ink = ui.visuals().widgets.inactive.fg_stroke.color;
    let mut image = crate::icons::image("chevron-down", 12.0, ink);
    if up {
        image = image.rotate(std::f32::consts::PI, Vec2::splat(0.5));
    }
    let label = if up { "Move up" } else { "Move down" };
    let r = ui.add_enabled(enabled, egui::Button::image(image).small());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    r.on_hover_text(label)
}

/// The palette editor's kind (3C): a window of larger swatches and a row a colour.
pub fn kind() -> EditorKind {
    EditorKind {
        kind: KIND,
        title: "Palette",
        label: "Edit Palette…",
        help: "Edit the palette in a window of its own: add, remove, reorder and change colours, or paste a list",
        summary: |v| if v.is_null() { "the palette wired in".to_owned() } else { palette::summary(&palette::parse_value(v)) },
        make: || Box::<PaletteEditor>::default(),
    }
}

/// The palette editor's window.
#[derive(Default)]
pub struct PaletteEditor {
    /// The hex text typed per row, until it is sent.
    hex: Vec<String>,
    /// What the rows' text was made from, so an undo refreshes it.
    from: Vec<Rgb>,
    /// A list being pasted.
    paste: String,
    sent: u64,
}

impl ValueEditor for PaletteEditor {
    fn show(&mut self, ui: &mut egui::Ui, cx: &Context<'_>) -> Vec<Action> {
        let mut actions = Vec::new();
        let (colors, faded) = if cx.value.is_null() {
            match cx.data.and_then(|d| d.get("start")).filter(|v| !v.is_null()) {
                Some(s) => (palette::parse_value(s), true),
                None => (Vec::new(), false),
            }
        } else {
            (palette::parse_value(cx.value), false)
        };
        if self.from != colors {
            self.hex = colors.iter().map(|c| c.hex()).collect();
            self.from.clone_from(&colors);
        }
        let at = |extra: Value| {
            let mut p = json!({"node": cx.node, "port": cx.port});
            if let (Some(o), Value::Object(e)) = (p.as_object_mut(), extra) {
                o.extend(e);
            }
            p
        };
        ui.label(
            RichText::new(if faded {
                "The palette wired in: a change copies it into this node"
            } else if cx.value.is_null() {
                "No palette yet: add a colour, or wire one in"
            } else {
                "This node's palette, kept in the graph"
            })
            .color(cx.tokens.text_dim),
        );
        // the window has a Reset of its own below
        strip(ui, cx.tokens, cx.node, cx.port, &colors, faded, false, 36.0, &mut actions);
        ui.separator();
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (i, c) in colors.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{:>3}", i + 1)).monospace().color(cx.tokens.text_dim));
                    let mut rgb = c.0;
                    let r = egui::color_picker::color_edit_button_srgb(ui, &mut rgb);
                    if r.changed() && rgb != c.0 {
                        // the button's picker changes as it drags: sent as it stops (one step)
                        ui.data_mut(|d| d.insert_temp(Id::new(("palette-row", cx.node, i)), rgb));
                    }
                    let held = Id::new(("palette-row", cx.node, i));
                    if !ui.ctx().is_being_dragged(r.id)
                        && !Popup::is_id_open(ui.ctx(), Popup::default_response_id(&r))
                        && let Some(v) = ui.data_mut(|d| d.remove_temp::<[u8; 3]>(held))
                    {
                        actions.push(("palette.set", at(json!({"index": i, "color": Rgb(v).hex()}))));
                    }
                    if let Some(text) = self.hex.get_mut(i) {
                        let t = ui.add(egui::TextEdit::singleline(text).desired_width(76.0).font(egui::TextStyle::Monospace));
                        if t.lost_focus()
                            && let Some(v) = Rgb::parse_hex(text)
                            && v != *c
                        {
                            actions.push(("palette.set", at(json!({"index": i, "color": v.hex()}))));
                        }
                    }
                    if mover(ui, i > 0, true).clicked() {
                        actions.push(("palette.move", at(json!({"from": i, "to": i - 1}))));
                    }
                    if mover(ui, i + 1 < colors.len(), false).clicked() {
                        actions.push(("palette.move", at(json!({"from": i, "to": i + 1}))));
                    }
                    let remove = ui.small_button("×");
                    remove.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Remove colour"));
                    if remove.on_hover_text("Remove this colour").clicked() {
                        actions.push(("palette.remove", at(json!({"index": i}))));
                    }
                });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Add Colour").clicked() {
                actions.push(("palette.add", at(json!({}))));
            }
            if ui
                .add_enabled(!cx.value.is_null(), egui::Button::new("Reset"))
                .on_hover_text("Clear the edit: the palette wired in passes through again")
                .clicked()
            {
                actions.push(("palette.reset", at(json!({}))));
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.paste).hint_text("#1f77b4, #ff7f0e, …").desired_width(220.0));
            let list = palette::parse_text(&self.paste);
            if ui.add_enabled(!list.is_empty(), egui::Button::new("Replace")).on_hover_text("The palette becomes these colours").clicked() {
                actions.push(("palette.replace", at(json!({"colors": palette::to_value(&list)}))));
                self.paste.clear();
            }
        });
        self.sent += actions.len() as u64;
        actions
    }

    fn inspect(&self) -> Value {
        json!({"colors": self.from.iter().map(|c| c.hex()).collect::<Vec<_>>(), "sent": self.sent})
    }
}
