//! The `curves` value editor (note 24 section 27, decision 2A): the egui counterpart of the Apple
//! shells' `CurvesEditorView`, on the same Rust model ([`plumcraft_proto::curves`]) and the core's
//! commands (`crates/session/src/curve_cmds.rs`), so every shell draws and edits a curves value
//! alike.
//!
//! - **Tabs:** All (the master curve), then the channels the last run names (Red, Green, Blue
//!   before a run; none for one channel), each marked when its curve is edited.
//! - **On, Presets, Equalize, Reset:** `curves.edit {enabled}`, `curves.preset`, `curves.equalize`
//!   (needs the run's histogram), `curves.reset`.
//! - **The plot:** the tab's histogram behind, the diagonal, the other edited curves as ghosts,
//!   then the tab's curve and its points. Press adds a point (or takes the one under it), drag
//!   moves it between its neighbours, drag well off the plot removes it, double-click removes the
//!   point under the pointer. A gesture is the editor's until it ends, then one `curves.edit`:
//!   one undo step.
//! - **The preview:** the run's picture through the curves' 8-bit tables when the run says that
//!   shows what they do (`live`), else the last result as it is.

use egui::{Color32, ColorImage, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2};
use plumcraft_graph::NodeId;
use plumcraft_proto::curves::{self, CHANNEL_KEYS, Curve, CurveSet, EQUALIZE_POINTS, PRESETS};
use plumcraft_proto::display::Rendition;
use serde_json::{Value, json};

use crate::canvas::Action;
use crate::theme::Tokens;
use crate::value_editors::{Context, EditorKind, ValueEditor};

/// `editor.kind`.
pub const KIND: &str = "curves";
/// The plot's side, in points.
pub const PLOT: f32 = 300.0;
/// The plot's margin inside its square, so the end points show whole.
const INSET: f32 = 10.0;
/// How near (points) a press must be to take a point.
const GRAB: f32 = 10.0;
/// How far past the plot a drag removes its point, in points.
const REMOVE_BEYOND: f32 = 24.0;

/// The kind, as the registry takes it.
pub fn kind() -> EditorKind {
    EditorKind {
        kind: KIND,
        title: "Curves",
        label: "Edit Curves…",
        help: "Draw the curves in a window of their own",
        summary,
        make: || Box::<CurvesEditor>::default(),
    }
}

/// A short word on a curves value, for where there is no room for the curves.
pub fn summary(value: &Value) -> String {
    let Ok(set) = curves::parse_value(value) else { return "not curves".to_owned() };
    let changed: Vec<&str> = ["all", "red", "green", "blue"].iter().zip(&set).filter(|(_, c)| c.applies()).map(|(n, _)| *n).collect();
    if changed.is_empty() { "identity".to_owned() } else { format!("{} changed", changed.join(", ")) }
}

/// What the last run sent the editor (`NodeReport.editor.curves`), read leniently: hostile input.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RunData {
    pub names: Vec<String>,
    pub histograms: Vec<Vec<u64>>,
    pub live: bool,
    pub picture: Option<Rendition>,
    pub error: Option<String>,
}

impl RunData {
    pub fn read(v: Option<&Value>) -> Option<RunData> {
        let v = v?.as_object()?;
        let names = v.get("names").and_then(Value::as_array).map(|a| a.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect()).unwrap_or_default();
        let histograms = v
            .get("histograms")
            .and_then(Value::as_array)
            .map(|hs| {
                hs.iter()
                    .map(|h| {
                        h.as_array()
                            .map(|b| b.iter().map(|c| c.as_f64().filter(|c| c.is_finite() && *c >= 0.0).unwrap_or(0.0) as u64).collect())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let picture = v.get("picture").and_then(|p| serde_json::from_value::<Rendition>(p.clone()).ok());
        Some(RunData {
            names,
            histograms,
            live: v.get("live").and_then(Value::as_bool).unwrap_or(false),
            picture,
            error: v.get("error").and_then(Value::as_str).map(str::to_owned),
        })
    }
}

/// The tabs: All, then the channels the data names (Red, Green and Blue without data; none for one).
pub fn tabs(data: Option<&RunData>) -> Vec<String> {
    let mut out = vec!["All".to_owned()];
    match data.map(|d| d.names.as_slice()) {
        None | Some([]) => out.extend(["Red", "Green", "Blue"].map(str::to_owned)),
        Some([_]) => {}
        Some(names) => out.extend(names.iter().take(3).map(|n| capitalized(n))),
    }
    out
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A point being dragged: its index in the tab's curve, and whether letting go removes it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    index: usize,
    removing: bool,
}

/// The live preview: the picture as the run sent it, and its texture through the curves shown.
struct Preview {
    key: String,
    source: ColorImage,
    texture: Option<TextureHandle>,
    shown_for: Option<CurveSet>,
}

/// One open curves editor.
pub struct CurvesEditor {
    /// 0: All (the master curve); 1 to 3: a channel's own.
    pub tab: usize,
    /// The curves as drawn: the core's, or as a gesture leaves them until it ends.
    pub set: CurveSet,
    /// The tab's curve when the gesture began.
    before: Option<Curve>,
    drag: Option<Drag>,
    preview: Option<Preview>,
    preview_miss: Option<String>,
    /// The commands sent, for `ui.inspect`.
    sent: u64,
}

impl Default for CurvesEditor {
    fn default() -> Self {
        CurvesEditor { tab: 0, set: curves::identity_set(), before: None, drag: None, preview: None, preview_miss: None, sent: 0 }
    }
}

fn channel_color(k: usize, tokens: &Tokens) -> Color32 {
    match k {
        1 => Color32::from_rgb(220, 80, 80),
        2 => Color32::from_rgb(90, 190, 100),
        3 => Color32::from_rgb(90, 140, 230),
        _ => tokens.text,
    }
}

impl CurvesEditor {
    fn curve(&self) -> &Curve {
        &self.set[self.tab.min(3)]
    }

    fn curve_mut(&mut self) -> &mut Curve {
        &mut self.set[self.tab.min(3)]
    }

    /// Edited: not the identity, or turned off.
    fn edited(&self, k: usize) -> bool {
        self.set.get(k).is_some_and(|c| !c.is_identity() || !c.enabled)
    }

    /// Follow the core's value (an undo, an edit elsewhere) unless a gesture is under way.
    pub fn sync(&mut self, value: &Value) {
        if self.drag.is_some() {
            return;
        }
        if let Ok(set) = curves::parse_value(value) {
            self.set = set;
        }
    }

    fn command(&mut self, id: &'static str, node: &NodeId, extra: Value) -> Action {
        let mut p = json!({"node": node, "channel": self.tab.min(3)});
        if let (Some(o), Value::Object(e)) = (p.as_object_mut(), extra) {
            o.extend(e);
        }
        self.sent += 1;
        (id, p)
    }

    /// The tab's curve as it is now: one `curves.edit`.
    fn commit(&mut self, node: &NodeId) -> Action {
        let c = self.curve().clone();
        let points: Vec<[f64; 2]> = c.points.iter().map(|&(x, y)| [x, y]).collect();
        self.command("curves.edit", node, json!({"points": points, "enabled": c.enabled}))
    }

    /// A press at unit (x, y): the point it takes, one added on empty space, or none.
    pub fn press(&mut self, x: f64, y: f64, reach: f64) -> Option<usize> {
        self.before = Some(self.curve().clone());
        let i = self.curve().hit(x, y, reach).or_else(|| self.curve_mut().insert(x, y));
        self.drag = i.map(|index| Drag { index, removing: false });
        i
    }

    /// The pointer at unit (x, y); `outside` when it is well off the plot.
    pub fn drag_to(&mut self, x: f64, y: f64, outside: bool) {
        let Some(d) = self.drag else { return };
        let removing = outside && self.curve().points.len() > 2;
        if !removing {
            self.curve_mut().move_point(d.index, x, y);
        }
        self.drag = Some(Drag { removing, ..d });
    }

    /// The gesture ends: one `curves.edit` when the curve changed.
    pub fn lift(&mut self, node: &NodeId) -> Option<Action> {
        let d = self.drag.take()?;
        if d.removing {
            self.curve_mut().remove(d.index);
        }
        let before = self.before.take();
        (before.as_ref() != Some(self.curve())).then(|| self.commit(node))
    }

    /// Remove point `i` (a double-click): one `curves.edit`.
    pub fn remove(&mut self, i: usize, node: &NodeId) -> Option<Action> {
        self.curve_mut().remove(i).then(|| self.commit(node))
    }

    fn header(&mut self, ui: &mut egui::Ui, cx: &Context<'_>, data: Option<&RunData>, actions: &mut Vec<Action>) {
        let names = tabs(data);
        self.tab = self.tab.min(names.len() - 1);
        ui.horizontal(|ui| {
            for (k, name) in names.iter().enumerate() {
                let label = if self.edited(k) { format!("{name} •") } else { name.clone() };
                let tip = if k == 0 { "Every channel, before its own curve" } else { "This channel, after the All curve" };
                if ui.selectable_label(self.tab == k, label).on_hover_text(tip).clicked() {
                    self.tab = k;
                }
            }
        });
        ui.horizontal(|ui| {
            let mut on = self.curve().enabled;
            if ui.checkbox(&mut on, "On").on_hover_text("Apply this curve").changed() {
                self.curve_mut().enabled = on;
                actions.push(self.commit(cx.node));
            }
            ui.separator();
            ui.menu_button("Presets", |ui| {
                for (name, help, _) in PRESETS {
                    if ui.button(name).on_hover_text(help).clicked() {
                        actions.push(self.command("curves.preset", cx.node, json!({"preset": name})));
                        ui.close();
                    }
                }
            });
            let hist = data.map(|d| curves::tab_histogram(&d.histograms, self.tab)).unwrap_or_default();
            let can = curves::equalize_points(&hist, EQUALIZE_POINTS).is_some();
            if ui
                .add_enabled(can, egui::Button::new("Equalize"))
                .on_hover_text("Points at the quantiles of the channel's values")
                .on_disabled_hover_text("Run the graph first: equalizing needs the channel's histogram")
                .clicked()
            {
                actions.push(self.command("curves.equalize", cx.node, json!({})));
            }
            if ui.add_enabled(!self.curve().is_identity(), egui::Button::new("Reset")).on_hover_text("Back to a straight line").clicked() {
                actions.push(self.command("curves.reset", cx.node, json!({})));
            }
        });
    }

    fn plot(&mut self, ui: &mut egui::Ui, cx: &Context<'_>, data: Option<&RunData>, actions: &mut Vec<Action>) {
        let tokens = cx.tokens;
        let (resp, painter) = ui.allocate_painter(Vec2::splat(PLOT), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Curve plot"));
        let r = resp.rect.shrink(INSET);
        let to_screen = |(x, y): (f64, f64)| Pos2::new(r.left() + x as f32 * r.width(), r.bottom() - y as f32 * r.height());
        let to_unit = |s: Pos2| (f64::from((s.x - r.left()) / r.width().max(1.0)), f64::from((r.bottom() - s.y) / r.height().max(1.0)));
        let reach = f64::from(GRAB / r.width().max(1.0));
        painter.rect_filled(resp.rect, 6.0, tokens.field);
        // the tab's histogram behind
        if let Some(d) = data {
            let hist = curves::tab_histogram(&d.histograms, self.tab);
            let top = hist.iter().copied().fold(0.0, f64::max);
            if top > 0.0 {
                let bw = r.width() / hist.len() as f32;
                let color = channel_color(self.tab, tokens).gamma_multiply(0.22);
                for (i, c) in hist.iter().enumerate() {
                    let h = (c / top).sqrt() as f32 * r.height() * 0.9;
                    let x = r.left() + i as f32 * bw;
                    painter.rect_filled(Rect::from_min_max(Pos2::new(x, r.bottom() - h), Pos2::new(x + bw + 0.75, r.bottom())), 0.0, color);
                }
            }
        }
        // the grid in quarters, and the diagonal
        let grid = Stroke::new(0.5, tokens.text_dim.gamma_multiply(0.4));
        for q in [0.25, 0.5, 0.75] {
            painter.line_segment([to_screen((q, 0.0)), to_screen((q, 1.0))], grid);
            painter.line_segment([to_screen((0.0, q)), to_screen((1.0, q))], grid);
        }
        painter.line_segment([to_screen((0.0, 0.0)), to_screen((1.0, 1.0))], Stroke::new(0.5, tokens.text_dim.gamma_multiply(0.6)));
        // the other edited curves as ghosts, then the tab's
        let line = |c: &Curve| -> Vec<Pos2> {
            (0..=128).map(|i| f64::from(i) / 128.0).map(|x| to_screen((x, if c.enabled { curves::evaluate(&c.points, x) } else { x }))).collect()
        };
        for k in 0..tabs(data).len().min(4) {
            if k != self.tab && self.edited(k) {
                painter.add(egui::Shape::line(line(&self.set[k]), Stroke::new(1.0, channel_color(k, tokens).gamma_multiply(0.35))));
            }
        }
        let tab = self.tab.min(3);
        let c = self.curve().clone();
        let color = if c.enabled { channel_color(tab, tokens) } else { tokens.text_dim };
        painter.add(egui::Shape::line(line(&c), Stroke::new(2.0, color)));

        // gestures: press adds or takes, drag moves, drag well off removes, double-click removes
        if resp.drag_started()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let (x, y) = to_unit(p);
            self.press(x, y, reach);
        }
        if resp.dragged()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let (x, y) = to_unit(p);
            self.drag_to(x, y, !resp.rect.expand(REMOVE_BEYOND).contains(p));
        }
        if resp.drag_stopped() {
            actions.extend(self.lift(cx.node));
        }
        if resp.double_clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let (x, y) = to_unit(p);
            if let Some(i) = self.curve().hit(x, y, reach) {
                actions.extend(self.remove(i, cx.node));
            }
        } else if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            // a press and release in place: a point added there, as a press does
            let (x, y) = to_unit(p);
            if self.curve().hit(x, y, reach).is_none() && self.press(x, y, reach).is_some() {
                actions.extend(self.lift(cx.node));
            }
        }
        // the points over the line
        let hover = resp.hover_pos();
        for (i, &q) in self.curve().points.iter().enumerate() {
            let s = to_screen(q);
            let held = self.drag.is_some_and(|d| d.index == i);
            let removing = self.drag.is_some_and(|d| d.index == i && d.removing);
            let radius = if held || hover.is_some_and(|h| h.distance(s) <= GRAB) { 7.0 } else { 5.0 };
            if removing {
                painter.circle_stroke(s, radius, Stroke::new(1.5, tokens.error));
            } else {
                painter.circle(s, radius, Color32::WHITE, Stroke::new(1.5, tokens.accent));
            }
        }
        let tip = if self.drag.is_some_and(|d| d.removing) {
            "Let go to remove the point"
        } else {
            "Press to add a point; drag one to move it; drag it well off the plot, or double-click it, to remove it"
        };
        resp.on_hover_text(tip);
    }

    fn preview_panel(&mut self, ui: &mut egui::Ui, cx: &Context<'_>, data: Option<&RunData>) {
        let Some(d) = data.filter(|d| !d.histograms.is_empty() || d.picture.is_some()) else {
            ui.weak("Run the graph to see the values' histogram and a preview.");
            return;
        };
        if let Some(e) = &d.error {
            ui.colored_label(cx.tokens.error, e);
        }
        let Some(Rendition::Rgba8 { data: picture, .. }) = &d.picture else { return };
        let key = serde_json::to_string(picture).unwrap_or_default();
        if self.preview.as_ref().is_none_or(|p| p.key != key) {
            // the resolver doesn't block: None until the bytes are read, off this thread
            let Some(blob) = (cx.resolve)(picture) else {
                ui.spinner();
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                return;
            };
            match crate::run_view::rgba_image(&blob).map_err(|e| format!("{e:?}")) {
                Ok(source) => {
                    self.preview = Some(Preview { key, source, texture: None, shown_for: None });
                    self.preview_miss = None;
                }
                Err(e) => {
                    self.preview = None;
                    self.preview_miss = Some(e);
                }
            }
        }
        let Some(p) = self.preview.as_mut() else {
            ui.weak(format!("No preview: {}", self.preview_miss.as_deref().unwrap_or("the picture didn't load")));
            return;
        };
        // live: the picture through the curves now; otherwise the last result as it is
        let want = d.live.then(|| self.set.clone());
        if p.texture.is_none() || p.shown_for != want {
            let image = match &want {
                Some(set) => through_luts(&p.source, set, d.names.len() == 1),
                None => p.source.clone(),
            };
            p.texture = Some(ui.ctx().load_texture(format!("plumcraft-curves-{}", cx.node.0), image, egui::TextureOptions::LINEAR));
            p.shown_for = want;
        }
        if let Some(t) = &p.texture {
            let size = t.size_vec2();
            let scale = (PLOT / size.x.max(size.y)).min(1.0);
            ui.image((t.id(), size * scale));
        }
        ui.weak(if d.live { "Live preview" } else { "The last result: the curves show in it on the next run" });
    }
}

impl ValueEditor for CurvesEditor {
    fn show(&mut self, ui: &mut egui::Ui, cx: &Context<'_>) -> Vec<Action> {
        let data = RunData::read(cx.data);
        self.sync(cx.value);
        let mut actions = Vec::new();
        self.header(ui, cx, data.as_ref(), &mut actions);
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            self.plot(ui, cx, data.as_ref(), &mut actions);
            ui.add_space(8.0);
            ui.vertical(|ui| self.preview_panel(ui, cx, data.as_ref()));
        });
        actions
    }

    fn forget_textures(&mut self) {
        if let Some(p) = &mut self.preview {
            p.texture = None;
        }
    }

    fn inspect(&self) -> Value {
        let c = self.curve();
        json!({"kind": KIND, "tab": self.tab, "channel": CHANNEL_KEYS[self.tab.min(3)], "points": c.points.iter().map(|&(x, y)| [x, y]).collect::<Vec<_>>(),
               "enabled": c.enabled, "dragging": self.drag.is_some(), "preview": self.preview.is_some(), "previewMiss": self.preview_miss, "sent": self.sent})
    }
}

/// The 8-bit picture through the curves' lookup tables: red, green and blue through their own
/// channel's, or (one channel, shown grey) every colour through channel 0's.
pub fn through_luts(source: &ColorImage, set: &CurveSet, single: bool) -> ColorImage {
    let luts: [[u8; 256]; 3] = if single { [curves::lut8(set, 0); 3] } else { [curves::lut8(set, 0), curves::lut8(set, 1), curves::lut8(set, 2)] };
    let pixels = source
        .pixels
        .iter()
        .map(|c| {
            let [r, g, b, a] = c.to_srgba_unmultiplied();
            Color32::from_rgba_unmultiplied(luts[0][usize::from(r)], luts[1][usize::from(g)], luts[2][usize::from(b)], a)
        })
        .collect();
    ColorImage { size: source.size, pixels, source_size: source.source_size }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node() -> NodeId {
        NodeId::from("n")
    }

    #[test]
    fn the_tabs_follow_the_runs_channels() {
        assert_eq!(tabs(None), ["All", "Red", "Green", "Blue"]);
        let one = RunData { names: vec!["value".into()], ..RunData::default() };
        assert_eq!(tabs(Some(&one)), ["All"]);
        let lab = RunData { names: vec!["l".into(), "a".into(), "b".into(), "alpha".into()], ..RunData::default() };
        assert_eq!(tabs(Some(&lab)), ["All", "L", "A", "B"]);
    }

    #[test]
    fn a_gesture_is_one_edit_and_a_press_in_place_on_a_point_is_none() {
        let mut e = CurvesEditor { tab: 1, ..CurvesEditor::default() };
        // press on empty space adds a point there; dragging it and letting go is one curves.edit
        assert_eq!(e.press(0.5, 0.5, 0.03), Some(1));
        e.drag_to(0.5, 0.8, false);
        let (id, p) = e.lift(&node()).unwrap();
        assert_eq!((id, &p["channel"], &p["points"]), ("curves.edit", &json!(1), &json!([[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]])));
        // taking a point and letting it go where it was changes nothing: no command
        e.press(0.5, 0.8, 0.03);
        assert!(e.lift(&node()).is_none());
        // dragged well off the plot, it goes on letting go
        e.press(0.5, 0.8, 0.03);
        e.drag_to(2.0, 2.0, true);
        let (_, p) = e.lift(&node()).unwrap();
        assert_eq!(p["points"], json!([[0.0, 0.0], [1.0, 1.0]]));
        // but a curve keeps two points
        e.press(0.0, 0.0, 0.03);
        e.drag_to(-1.0, -1.0, true);
        assert!(e.drag.is_some_and(|d| !d.removing));
        assert_eq!(e.sent, 2);
    }

    #[test]
    fn the_editor_follows_the_core_but_not_under_a_gesture() {
        let mut e = CurvesEditor::default();
        let mut set = curves::identity_set();
        set[2].points = vec![(0.0, 0.2), (1.0, 1.0)];
        e.sync(&Value::String(curves::to_json(&set)));
        assert_eq!(e.set, set);
        e.press(0.5, 0.5, 0.03);
        e.sync(&Value::String(curves::default_json()));
        assert_eq!(e.set[0].points.len(), 3, "a gesture keeps its points until it ends");
    }

    #[test]
    fn the_summary_and_the_run_data_are_read_leniently() {
        assert_eq!(summary(&Value::String(curves::default_json())), "identity");
        let mut set = curves::identity_set();
        set[0].points = vec![(0.0, 0.2), (1.0, 1.0)];
        assert_eq!(summary(&Value::String(curves::to_json(&set))), "all changed");
        let d = RunData::read(Some(&json!({"names": ["r", 3], "histograms": [[1, -2, "x", 4.0]], "live": true}))).unwrap();
        assert_eq!((d.names, d.histograms, d.live, d.picture), (vec!["r".to_owned()], vec![vec![1, 0, 0, 4]], true, None));
        assert!(RunData::read(Some(&json!([1, 2]))).is_none());
    }

    #[test]
    fn the_preview_goes_through_each_channels_lookup_table() {
        let source = ColorImage::from_rgba_unmultiplied([2, 1], &[0, 128, 255, 255, 10, 20, 30, 255]);
        let mut set = curves::identity_set();
        set[1].points = vec![(0.0, 1.0), (1.0, 0.0)];
        let out = through_luts(&source, &set, false);
        assert_eq!(out.pixels[0], Color32::from_rgba_unmultiplied(255, 128, 255, 255));
        assert_eq!(out.pixels[1], Color32::from_rgba_unmultiplied(245, 20, 30, 255));
        let grey = ColorImage::from_rgba_unmultiplied([1, 1], &[40, 40, 40, 255]);
        let v = curves::lut8(&set, 0)[40];
        assert_eq!(through_luts(&grey, &set, true).pixels[0], Color32::from_rgba_unmultiplied(v, v, v, 255));
    }
}
