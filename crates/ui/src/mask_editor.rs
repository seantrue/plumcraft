//! The `mask` value editor (note 24 section 27, decision 2A; docs/shell-interface.md 12.22): the
//! egui counterpart of the Apple shells' `MaskEditorView`. A picture from the node's last run with
//! its mask painted over it.
//!
//! - **Painting:** the pointer paints with the core's own brush ([`plumcraft_proto::masks`]), so
//!   what shows during a stroke is what the core will write; only the pixels the new dabs touched
//!   are sent to the texture. When the pointer lifts, one `mask.stroke` goes to the core, as the
//!   person's (`ui.invoke`: a document with nowhere to write asks for a folder once), and the file
//!   the core wrote is read back ([`mask_cmds::read_edit`]) in place of the view's own canvas.
//! - **Brush:** Mask (towards Level), Erase, Paint (a grey into the picture); Size, Hardness, Flow,
//!   Density. Keys over the canvas, as the Mac's: `[` `]` size, `\` cycles the view, `x` swaps Mask
//!   and Erase, 1-9 and 0 set the level (0.1-0.9, 1).
//! - **View:** Alpha (the mask as the picture's alpha over black, Unmasked of the picture where it
//!   is 0), Mask (the mask alone), Picture (the picture alone). The scroll wheel pans; with Ctrl or
//!   Command, or a pinch, it zooms about the pointer; Fit puts the canvas back whole.
//! - **Clear:** `mask.clear`. Undo and Redo are the document's.

use egui::{Color32, ColorImage, Pos2, Rect, Sense, Stroke as Line, TextureHandle, TextureOptions, Vec2};
use plumcraft_editor_core::mask_cmds;
use plumcraft_proto::display::Rendition;
use plumcraft_proto::masks::{self, Brush, MaskCanvas, Tool};
use serde_json::{Value, json};

use crate::canvas::Action;
use crate::value_editors::{Context, EditorKind, ValueEditor};

/// `editor.kind`.
pub const KIND: &str = "mask";
/// The canvas area, in points.
pub const AREA: Vec2 = Vec2::new(720.0, 480.0);
/// The canvas's margin when fitted, in points.
const MARGIN: f32 = 12.0;
const MIN_SCALE: f32 = 0.02;
const MAX_SCALE: f32 = 64.0;

/// The kind, as the registry takes it.
pub fn kind() -> EditorKind {
    EditorKind {
        kind: KIND,
        title: "Mask",
        label: "Edit Mask…",
        help: "Paint the mask on the run's picture in a window of its own",
        summary,
        make: || Box::<MaskEditor>::default(),
    }
}

/// A short word on a mask value: its file's name, or that nothing is painted.
pub fn summary(value: &Value) -> String {
    match value.as_str().map(str::trim) {
        Some(v) if !v.is_empty() => std::path::Path::new(v).file_name().map_or_else(|| v.to_owned(), |n| n.to_string_lossy().into_owned()),
        _ => "nothing painted".to_owned(),
    }
}

/// One of the brush's sliders, drawn into the grid's cell.
type Slider<'a> = Box<dyn FnOnce(&mut egui::Ui) -> egui::Response + 'a>;

/// What the canvas shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Alpha,
    Mask,
    Picture,
}

impl View {
    pub const ALL: [View; 3] = [View::Alpha, View::Mask, View::Picture];

    pub fn label(self) -> &'static str {
        match self {
            View::Alpha => "Alpha",
            View::Mask => "Mask",
            View::Picture => "Picture",
        }
    }

    /// The next view, for the key that cycles them.
    pub fn next(self) -> View {
        match self {
            View::Alpha => View::Mask,
            View::Mask => View::Picture,
            View::Picture => View::Alpha,
        }
    }
}

/// The picture the last run sent (and the mask it starts from), read once per run.
struct RunPicture {
    key: String,
    w: usize,
    h: usize,
    picture: Vec<[u8; 4]>,
    base: Option<Vec<f32>>,
}

impl RunPicture {
    fn start(&self) -> MaskCanvas {
        match &self.base {
            Some(b) => MaskCanvas::on_base(self.w, self.h, &self.picture, b),
            None => MaskCanvas::new(self.w, self.h, &self.picture),
        }
    }
}

/// Where the canvas sits in the area: `scale` points a canvas pixel, its top left `origin` from
/// the area's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub scale: f32,
    pub origin: Vec2,
}

impl Transform {
    /// The canvas (`w × h`) whole and centred in `view`.
    pub fn fit(w: usize, h: usize, view: Vec2) -> Transform {
        if w == 0 || h == 0 {
            return Transform { scale: 1.0, origin: Vec2::ZERO };
        }
        let s = ((view.x - 2.0 * MARGIN) / w as f32).min((view.y - 2.0 * MARGIN) / h as f32).clamp(MIN_SCALE, MAX_SCALE);
        Transform { scale: s, origin: (view - Vec2::new(w as f32, h as f32) * s) / 2.0 }
    }

    /// Zoomed by `k` about `at` (area points).
    pub fn zoomed(self, k: f32, at: Vec2) -> Transform {
        let s = (self.scale * k).clamp(MIN_SCALE, MAX_SCALE);
        let k = s / self.scale;
        Transform { scale: s, origin: at - (at - self.origin) * k }
    }
}

/// One open mask editor.
pub struct MaskEditor {
    pub tool: Tool,
    pub radius: f64,
    pub hardness: f64,
    pub flow: f32,
    pub density: f32,
    /// The grey Paint lays down, 0-255.
    pub grey: f32,
    /// The mask value the Mask brush paints towards.
    pub level: f32,
    pub view: View,
    /// How much of the picture shows where nothing is masked (the Alpha view).
    pub unmasked: f32,
    run: Option<RunPicture>,
    canvas: Option<MaskCanvas>,
    /// The value the canvas shows (its file, or "" for where painting starts).
    shown_value: Option<String>,
    stroke: Option<(masks::Stroke, Vec<[f64; 2]>)>,
    texture: Option<TextureHandle>,
    /// The texture wants making again whole (a new canvas, another view).
    stale: bool,
    transform: Option<Transform>,
    error: Option<String>,
    /// The commands sent, for `ui.inspect`.
    sent: u64,
}

impl Default for MaskEditor {
    fn default() -> Self {
        let b = Brush::default();
        MaskEditor {
            tool: Tool::Mask,
            radius: 24.0,
            hardness: 0.5,
            flow: 0.6,
            density: 1.0,
            grey: 0.0,
            level: 1.0,
            view: View::Alpha,
            unmasked: 0.0,
            run: None,
            canvas: None,
            shown_value: None,
            stroke: None,
            texture: None,
            stale: true,
            transform: None,
            error: None,
            sent: 0,
        }
        .with_brush(b)
    }
}

impl MaskEditor {
    fn with_brush(mut self, b: Brush) -> Self {
        self.hardness = b.hardness;
        self.flow = b.flow;
        self.density = b.density;
        self
    }

    pub fn brush(&self) -> Brush {
        Brush {
            tool: self.tool,
            radius: self.radius.clamp(masks::MIN_RADIUS, masks::MAX_RADIUS),
            hardness: self.hardness.clamp(0.0, 1.0),
            flow: self.flow.clamp(0.0, 1.0),
            density: self.density.clamp(0.0, 1.0),
            value: self.grey.round().clamp(0.0, 255.0) as u8,
            level: self.level.clamp(0.0, 1.0),
        }
    }

    /// The run's picture and base, when the run sent new ones; false while their bytes are on the
    /// way (the resolver doesn't block).
    fn follow_run(&mut self, cx: &Context<'_>) -> bool {
        let Some(data) = cx.data.and_then(Value::as_object) else {
            self.run = None;
            self.canvas = None;
            return true;
        };
        self.error = data.get("error").and_then(Value::as_str).map(str::to_owned);
        let picture = data.get("picture").and_then(|p| serde_json::from_value::<Rendition>(p.clone()).ok());
        let base = data.get("base").and_then(|p| serde_json::from_value::<Rendition>(p.clone()).ok());
        let Some(Rendition::Rgba8 { data: pref, w, h, .. }) = picture else {
            self.run = None;
            self.canvas = None;
            return true;
        };
        let key = format!(
            "{}|{}",
            serde_json::to_string(&pref).unwrap_or_default(),
            base.as_ref().map(|b| serde_json::to_string(b).unwrap_or_default()).unwrap_or_default()
        );
        if self.run.as_ref().is_some_and(|r| r.key == key) {
            return true;
        }
        let (w, h) = (w as usize, h as usize);
        let Some(blob) = (cx.resolve)(&pref) else { return false };
        let Some(px) = mask_cmds::pixels(&blob.bytes, w, h) else {
            self.error = Some(format!("the run's picture isn't {w} × {h} RGBA"));
            return true;
        };
        let base = match base {
            Some(Rendition::Rgba8 { data: bref, w: bw, h: bh, .. }) if (bw as usize, bh as usize) == (w, h) => {
                let Some(b) = (cx.resolve)(&bref) else { return false };
                mask_cmds::pixels(&b.bytes, w, h).map(|p| p.iter().map(|q| f32::from(q[0]) / 255.0).collect())
            }
            _ => None,
        };
        let fresh_size = self.run.as_ref().is_none_or(|r| (r.w, r.h) != (w, h));
        self.run = Some(RunPicture { key, w, h, picture: px, base });
        self.shown_value = None;
        if fresh_size {
            self.transform = None;
        }
        true
    }

    /// The canvas the value names: its file read back, or where painting starts.
    fn follow_value(&mut self, cx: &Context<'_>) {
        if self.stroke.is_some() {
            return;
        }
        let Some(run) = &self.run else { return };
        let value = cx.value.as_str().unwrap_or_default().trim().to_owned();
        if self.shown_value.as_deref() == Some(value.as_str()) && self.canvas.is_some() {
            return;
        }
        self.canvas = Some(if value.is_empty() {
            run.start()
        } else {
            match mask_cmds::read_edit(&mask_cmds::edit_file(&value, cx.path), run.w, run.h) {
                Ok(c) => c,
                Err(e) => {
                    self.error = Some(e);
                    run.start()
                }
            }
        });
        self.shown_value = Some(value);
        self.stale = true;
    }

    // ---------- a stroke (canvas pixels) ----------

    /// Begin a stroke at `q`.
    pub fn begin(&mut self, q: [f64; 2]) -> Option<[usize; 4]> {
        let c = self.canvas.as_ref()?;
        self.stroke = Some((c.begin(self.brush()), Vec::new()));
        self.extend(q)
    }

    /// The pointer at `q`: the pixels the new dabs may have touched (x0, y0, x1, y1).
    pub fn extend(&mut self, q: [f64; 2]) -> Option<[usize; 4]> {
        let (s, points) = self.stroke.as_mut()?;
        let c = self.canvas.as_mut()?;
        let prev = points.last().copied().unwrap_or(q);
        points.push(q);
        c.stroke_to(s, q, 1.0);
        let r = s.brush().radius + 2.0;
        let (w, h) = (c.w as f64, c.h as f64);
        let x0 = (prev[0].min(q[0]) - r).floor().clamp(0.0, w - 1.0) as usize;
        let y0 = (prev[1].min(q[1]) - r).floor().clamp(0.0, h - 1.0) as usize;
        let x1 = (prev[0].max(q[0]) + r).ceil().clamp(0.0, w - 1.0) as usize;
        let y1 = (prev[1].max(q[1]) + r).ceil().clamp(0.0, h - 1.0) as usize;
        Some([x0, y0, x1, y1])
    }

    /// Lift: one `mask.stroke`, invoked as the person's.
    pub fn end(&mut self, node: &plumcraft_graph::NodeId) -> Option<Action> {
        let (s, points) = self.stroke.take()?;
        if points.is_empty() {
            return None;
        }
        let b = s.brush();
        self.sent += 1;
        let params = json!({"node": node, "points": points, "tool": b.tool.name(), "radius": b.radius, "hardness": b.hardness,
                            "flow": b.flow, "density": b.density, "value": b.value, "level": b.level});
        Some(("ui.invoke", json!({"command": "mask.stroke", "params": params})))
    }

    // ---------- drawing ----------

    fn pixel(&self, c: &MaskCanvas, i: usize) -> Color32 {
        let m = c.mask.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let rgb = c.rgb.get(i).copied().unwrap_or([0, 0, 0]);
        let floor = self.unmasked.clamp(0.0, 1.0);
        let v = |p: u8| -> u8 {
            let p = f32::from(p);
            let v = match self.view {
                View::Alpha => p * (floor + (1.0 - floor) * m),
                View::Mask => m * 255.0,
                View::Picture => p,
            };
            v.round().clamp(0.0, 255.0) as u8
        };
        Color32::from_rgb(v(rgb[0]), v(rgb[1]), v(rgb[2]))
    }

    fn region(&self, c: &MaskCanvas, [x0, y0, x1, y1]: [usize; 4]) -> ColorImage {
        let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut pixels = Vec::with_capacity(w * h);
        for y in y0..=y1 {
            for x in x0..=x1 {
                pixels.push(self.pixel(c, y * c.w + x));
            }
        }
        ColorImage::new([w, h], pixels)
    }

    fn texture_for(&mut self, ui: &egui::Ui, node: &str, dirty: Option<[usize; 4]>) {
        let Some(c) = &self.canvas else { return };
        if c.w == 0 || c.h == 0 {
            return;
        }
        let options = TextureOptions { magnification: egui::TextureFilter::Nearest, ..TextureOptions::LINEAR };
        if self.stale || self.texture.is_none() {
            let whole = self.region(c, [0, 0, c.w - 1, c.h - 1]);
            self.texture = Some(ui.ctx().load_texture(format!("plumcraft-mask-{node}"), whole, options));
            self.stale = false;
        } else if let Some(d) = dirty {
            let part = self.region(c, d);
            if let Some(t) = &mut self.texture {
                t.set_partial([d[0], d[1]], part, options);
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, cx: &Context<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            for (t, name, tip) in [
                (Tool::Mask, "Mask", "Paint the mask towards Level (x swaps with Erase; 1-9, 0 set the level)"),
                (Tool::Erase, "Erase", "Take away from the mask (x swaps with Mask)"),
                (Tool::Paint, "Paint", "Paint Grey into the picture"),
            ] {
                if ui.selectable_label(self.tool == t, name).on_hover_text(tip).clicked() {
                    self.tool = t;
                }
            }
            ui.separator();
            for v in View::ALL {
                let tip = "What the canvas shows: the mask as the picture's alpha, the mask alone, or the picture alone (\\ cycles them)";
                if ui.selectable_label(self.view == v, v.label()).on_hover_text(tip).clicked() && self.view != v {
                    self.view = v;
                    self.stale = true;
                }
            }
            ui.separator();
            if ui.button("Fit").on_hover_text("The whole picture in the window").clicked() {
                self.transform = None;
            }
            let painted = cx.value.as_str().is_some_and(|v| !v.trim().is_empty());
            if ui.add_enabled(painted, egui::Button::new("Clear")).on_hover_text("Nothing painted: the mask as it starts").clicked() {
                self.sent += 1;
                actions.push(("mask.clear", json!({"node": cx.node})));
            }
        });
        // the brush's sliders, three a row
        let mut sliders: Vec<Slider<'_>> = vec![
            Box::new(|ui| {
                ui.add(egui::Slider::new(&mut self.radius, 1.0..=200.0).logarithmic(true).text("Size"))
                    .on_hover_text("The brush's radius, in picture pixels ([ and ])")
            }),
            Box::new(|ui| ui.add(egui::Slider::new(&mut self.hardness, 0.0..=1.0).text("Hardness"))),
            Box::new(|ui| ui.add(egui::Slider::new(&mut self.flow, 0.0..=1.0).text("Flow"))),
            Box::new(|ui| ui.add(egui::Slider::new(&mut self.density, 0.0..=1.0).text("Density"))),
        ];
        if self.tool == Tool::Mask {
            sliders.push(Box::new(|ui| ui.add(egui::Slider::new(&mut self.level, 0.0..=1.0).text("Level"))));
        }
        let mut unmasked_changed = false;
        if self.view == View::Alpha {
            let changed = &mut unmasked_changed;
            sliders.push(Box::new(|ui| {
                let r = ui.add(egui::Slider::new(&mut self.unmasked, 0.0..=1.0).text("Unmasked"));
                *changed = r.changed();
                r
            }));
        }
        if self.tool == Tool::Paint {
            sliders.push(Box::new(|ui| ui.add(egui::Slider::new(&mut self.grey, 0.0..=255.0).text("Grey"))));
        }
        egui::Grid::new(("plumcraft-mask-sliders", &cx.node.0)).num_columns(3).spacing([16.0, 4.0]).show(ui, |ui| {
            for (k, add) in sliders.into_iter().enumerate() {
                add(ui);
                if k % 3 == 2 {
                    ui.end_row();
                }
            }
        });
        if unmasked_changed {
            self.stale = true;
        }
    }

    fn keys(&mut self, ui: &egui::Ui) {
        let typed: Vec<String> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) if !i.modifiers.command && !i.modifiers.ctrl && !i.modifiers.alt => Some(t.clone()),
                    _ => None,
                })
                .collect()
        });
        for t in typed {
            match t.as_str() {
                "[" => self.radius = (self.radius / 1.25).max(1.0),
                "]" => self.radius = (self.radius * 1.25).min(200.0),
                "\\" => {
                    self.view = self.view.next();
                    self.stale = true;
                }
                "x" => self.tool = if self.tool == Tool::Erase { Tool::Mask } else { Tool::Erase },
                d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
                    let n = f32::from(d.as_bytes()[0] - b'0');
                    self.level = if n == 0.0 { 1.0 } else { n / 10.0 };
                    self.tool = Tool::Mask;
                }
                _ => {}
            }
        }
    }

    fn area(&mut self, ui: &mut egui::Ui, cx: &Context<'_>, actions: &mut Vec<Action>) {
        let (resp, painter) = ui.allocate_painter(AREA, Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Mask canvas"));
        painter.rect_filled(resp.rect, 4.0, cx.tokens.canvas);
        let Some((w, h)) = self.canvas.as_ref().map(|c| (c.w, c.h)) else { return };
        let t = *self.transform.get_or_insert_with(|| Transform::fit(w, h, AREA));
        let to_canvas = |p: Pos2| -> [f64; 2] {
            let v = (p - resp.rect.min - t.origin) / t.scale;
            [f64::from(v.x), f64::from(v.y)]
        };
        // a stroke: press begins, drag extends, lift sends it; a click is one dab
        let mut dirty: Option<[usize; 4]> = None;
        let mut grow = |d: Option<[usize; 4]>| {
            if let Some(d) = d {
                dirty = Some(dirty.map_or(d, |o: [usize; 4]| [o[0].min(d[0]), o[1].min(d[1]), o[2].max(d[2]), o[3].max(d[3])]));
            }
        };
        if resp.drag_started()
            && let Some(p) = resp.interact_pointer_pos()
        {
            grow(self.begin(to_canvas(p)));
        }
        if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            grow(self.extend(to_canvas(p)));
        }
        if resp.drag_stopped() {
            actions.extend(self.end(cx.node));
        }
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            grow(self.begin(to_canvas(p)));
            actions.extend(self.end(cx.node));
        }
        // the wheel pans; with Ctrl or Command, or a pinch, it zooms about the pointer
        if resp.hovered() {
            let (scroll, zoom, cmd, at) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.command || i.modifiers.ctrl, i.pointer.hover_pos()));
            let at = at.map_or(AREA / 2.0, |p| p - resp.rect.min);
            let mut nt = t;
            if zoom != 1.0 {
                nt = nt.zoomed(zoom, at);
            } else if cmd && scroll.y != 0.0 {
                nt = nt.zoomed((scroll.y * 0.01).exp(), at);
            } else if scroll != Vec2::ZERO {
                nt.origin += scroll;
            }
            self.transform = Some(nt);
            self.keys(ui);
        }
        self.texture_for(ui, &cx.node.0, dirty);
        let t = self.transform.unwrap_or(t);
        if let Some(tex) = &self.texture {
            let r = Rect::from_min_size(resp.rect.min + t.origin, Vec2::new(w as f32, h as f32) * t.scale);
            painter.with_clip_rect(resp.rect).image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        // the brush under the pointer
        if let Some(p) = resp.hover_pos() {
            let r = (self.radius as f32 * t.scale).max(1.0);
            painter.with_clip_rect(resp.rect).circle_stroke(p, r, Line::new(1.0, Color32::from_white_alpha(200)));
            painter.with_clip_rect(resp.rect).circle_stroke(p, r + 1.0, Line::new(1.0, Color32::from_black_alpha(160)));
        }
        if self.stroke.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

impl ValueEditor for MaskEditor {
    fn show(&mut self, ui: &mut egui::Ui, cx: &Context<'_>) -> Vec<Action> {
        let mut actions = Vec::new();
        // the controls wrap at the canvas's width
        ui.set_max_width(AREA.x);
        if !self.follow_run(cx) {
            ui.spinner();
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            return actions;
        }
        self.follow_value(cx);
        self.controls(ui, cx, &mut actions);
        if self.canvas.is_some() {
            self.area(ui, cx, &mut actions);
        } else {
            ui.allocate_ui(AREA, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(AREA.y / 2.0 - 30.0);
                    ui.weak("Run the graph to paint on its picture.");
                    if ui.button("Run").clicked() {
                        actions.push(("run.start", json!({})));
                    }
                });
            });
        }
        if let Some(e) = &self.error {
            ui.colored_label(cx.tokens.error, e);
        }
        actions
    }

    fn forget_textures(&mut self) {
        self.texture = None;
        self.stale = true;
    }

    fn inspect(&self) -> Value {
        let (w, h) = self.run.as_ref().map_or((0, 0), |r| (r.w, r.h));
        json!({"kind": KIND, "w": w, "h": h, "value": self.shown_value, "tool": self.tool.name(), "radius": self.radius, "view": self.view.label().to_lowercase(),
               "unmasked": self.unmasked, "level": self.level, "base": self.run.as_ref().is_some_and(|r| r.base.is_some()),
               "picture": self.run.is_some(), "stroking": self.stroke.is_some(), "sent": self.sent, "scale": self.transform.map(|t| t.scale),
               "masked": self.canvas.as_ref().map_or(0, |c| c.mask.iter().filter(|m| **m > 0.0).count()),
               "mean": self.canvas.as_ref().filter(|c| !c.mask.is_empty()).map(|c| c.mask.iter().map(|m| f64::from(*m)).sum::<f64>() / c.mask.len() as f64),
               "error": self.error})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_on(w: usize, h: usize) -> MaskEditor {
        let picture = vec![[200, 100, 50, 255]; w * h];
        let run = RunPicture { key: "k".into(), w, h, picture, base: None };
        let canvas = run.start();
        MaskEditor { run: Some(run), canvas: Some(canvas), shown_value: Some(String::new()), ..MaskEditor::default() }
    }

    #[test]
    fn a_stroke_paints_as_the_core_and_is_one_command() {
        let mut e = editor_on(64, 48);
        e.radius = 6.0;
        let d = e.begin([10.0, 10.0]).unwrap();
        assert!(d[0] <= 2 && d[2] >= 18, "{d:?}");
        let d = e.extend([40.0, 10.0]).unwrap();
        assert!(d[0] <= 2 && d[2] >= 48 && d[3] <= 20, "the segment's box grown by the radius: {d:?}");
        let (id, p) = e.end(&plumcraft_graph::NodeId::from("n")).unwrap();
        assert_eq!((id, &p["command"]), ("ui.invoke", &json!("mask.stroke")));
        assert_eq!(p["params"]["points"], json!([[10.0, 10.0], [40.0, 10.0]]));
        // the canvas painted here is the one the core paints from those points
        let spec = masks::parse_stroke(&p["params"]).unwrap();
        let mut core = editor_on(64, 48).canvas.unwrap();
        core.paint(&spec);
        assert_eq!(e.canvas.as_ref().unwrap().mask, core.mask);
        assert_eq!(e.sent, 1);
    }

    #[test]
    fn the_views_composite_the_mask_over_the_picture() {
        let mut e = editor_on(2, 1);
        e.canvas.as_mut().unwrap().mask = vec![1.0, 0.0];
        let c = e.canvas.clone().unwrap();
        assert_eq!((e.pixel(&c, 0), e.pixel(&c, 1)), (Color32::from_rgb(200, 100, 50), Color32::BLACK));
        e.unmasked = 0.5;
        assert_eq!(e.pixel(&c, 1), Color32::from_rgb(100, 50, 25));
        e.view = View::Mask;
        assert_eq!((e.pixel(&c, 0), e.pixel(&c, 1)), (Color32::WHITE, Color32::BLACK));
        e.view = View::Picture;
        assert_eq!(e.pixel(&c, 1), Color32::from_rgb(200, 100, 50));
        assert_eq!(View::Picture.next(), View::Alpha);
    }

    #[test]
    fn fit_and_zoom_keep_the_point_under_the_pointer() {
        let t = Transform::fit(100, 50, Vec2::new(220.0, 220.0));
        assert_eq!(t.scale, 1.96);
        assert_eq!(t.origin, Vec2::new(12.0, 61.0));
        let at = Vec2::new(60.0, 80.0);
        let z = t.zoomed(2.0, at);
        let before = (at - t.origin) / t.scale;
        let after = (at - z.origin) / z.scale;
        assert!((before - after).length() < 1e-4);
        assert_eq!(summary(&json!("")), "nothing painted");
        assert_eq!(summary(&json!("a/b/n-00ff.png")), "n-00ff.png");
    }
}
