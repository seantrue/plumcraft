//! The palette viewer (note 31, decision 6A): a value's colours as swatches, each with its place and
//! hex, and its r, g, b on hover. A PALETTE, or any `(N, 3 | 4)` array read as a row a colour; the
//! swatches are the core's (`plumcraft_editor_core::viewers::palette_swatches`), as every shell
//! draws them.

use egui::{Color32, RichText, Sense, Stroke, StrokeKind, Vec2};
use serde_json::Value;

use super::{ViewInput, Viewer, basic::dim};
use crate::canvas::Action;
use crate::theme::Tokens;

#[derive(Default)]
pub struct PaletteView {
    page: Value,
}

fn colour(hex: &str) -> Color32 {
    plumcraft_proto::palette::Rgb::parse_hex(hex).map_or(Color32::TRANSPARENT, |c| Color32::from_rgb(c.0[0], c.0[1], c.0[2]))
}

impl PaletteView {
    fn swatches(&self, ui: &mut egui::Ui, side: f32, labelled: bool, tokens: &Tokens) {
        let Some(colors) = self.page.get("colors").and_then(Value::as_array) else {
            let why = self.page.get("error").and_then(Value::as_str).unwrap_or("reading the colours…");
            dim(ui, why, tokens);
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            for c in colors {
                let hex = c["hex"].as_str().unwrap_or_default();
                let size = if labelled { Vec2::new(side * 1.6, side) } else { Vec2::splat(side) };
                let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().rect_filled(rect, 4.0, colour(hex));
                ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, tokens.field_border), StrokeKind::Inside);
                if labelled {
                    let ink = colour(c["ink"].as_str().unwrap_or("#000000"));
                    let place = c["index"].as_u64().unwrap_or(0) + 1;
                    ui.painter().text(rect.left_top() + Vec2::new(5.0, 4.0), egui::Align2::LEFT_TOP, place.to_string(), egui::FontId::proportional(10.0), ink);
                    ui.painter().text(rect.left_bottom() + Vec2::new(5.0, -4.0), egui::Align2::LEFT_BOTTOM, hex, egui::FontId::monospace(11.0), ink);
                }
                let ch = |k: usize| c["rgb"].get(k).and_then(Value::as_str).unwrap_or("?").to_owned();
                let alpha = c.get("alpha").and_then(Value::as_str).map(|a| format!(", a {a}")).unwrap_or_default();
                let place = c["index"].as_u64().unwrap_or(0) + 1;
                r.on_hover_text(format!("{place}: {hex}\nr {}, g {}, b {}{alpha}", ch(0), ch(1), ch(2)));
            }
        });
    }
}

impl Viewer for PaletteView {
    fn sync(&mut self, _: &egui::Context, v: &ViewInput<'_>) {
        self.page = plumcraft_editor_core::viewers::palette_swatches(v.display, None, v.full.map(|b| b.as_ref()));
    }

    fn preview(&mut self, ui: &mut egui::Ui, _: &ViewInput<'_>, max: Vec2, tokens: &Tokens) {
        let n = self.page.get("count").and_then(Value::as_u64).unwrap_or(1).max(1) as f32;
        self.swatches(ui, (max.x / n).clamp(8.0, 24.0), false, tokens);
    }

    fn full(&mut self, ui: &mut egui::Ui, _: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        if let Some(n) = self.page.get("clipped").and_then(Value::as_u64).filter(|n| *n > 0) {
            ui.label(RichText::new(format!("{n} channel values were outside 0-1 and are shown clamped")).small().color(tokens.warning));
        }
        egui::ScrollArea::vertical().show(ui, |ui| self.swatches(ui, 44.0, true, tokens));
        Vec::new()
    }

    fn inspect(&self) -> Value {
        self.page.clone()
    }
}
