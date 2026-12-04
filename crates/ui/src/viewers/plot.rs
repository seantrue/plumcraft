//! Tables plotted by the core's chart layout (note 26 slice 5; the maintainer's decision 4A: the
//! egui editor paints the same display list as the native shells, its own egui_plot plot retired).
//! What plots is the core's rule ([`plumcraft_editor_core::chart::plotted`]): an (N, k) table array
//! whose columns name points (`x`, `y`), segments (`x0 y0 x1 y1`), a histogram (`centre`,
//! `count`: columns), or any (N, 2) table. The core lays the chart out at the view's size
//! ([`plumcraft_editor_core::chart::layout`]); here it is painted, nothing computed.
//!
//! Laid out again only when the value or the size changes.
//!
//! In a pop-out the pointer works on the chart through the core (decision 5A, as the Mac's
//! `ChartView`): a drag brushes x (`viewer.select {brush}`, the value's rows there selected), a
//! scroll or pinch zooms x about the pointer (`viewer.range {x}`; a double-click or Reset Zoom:
//! `{reset}`), the pointer reads the mark under it by the core's hit test
//! ([`plumcraft_editor_core::viewers::hit`]), and a table's chart kind and columns are chosen with
//! `viewer.chart`. What is drawn is the core's range and selection, whoever set them.

use plumcraft_editor_core::chart::{self, Kind};
use plumcraft_proto::data::Form;
use plumcraft_proto::display::Display;
use serde_json::{Value, json};

use super::{ViewInput, Viewer};
use crate::canvas::Action;
use crate::media::key_of;
use crate::theme::Tokens;

/// What a display plots as, and its columns' names.
fn plotted(d: &Display) -> Option<(Kind, Vec<String>)> {
    let f = &d.full.as_ref()?.meta.form;
    // any array that plots, flagged a table or not (FR6, note 30)
    let kind = chart::plottable(f)?;
    let names = match f {
        Form::Array { names, .. } => names.clone(),
        _ => Vec::new(),
    };
    Some((kind, names))
}

/// Whether this viewer shows `d`: what the core offers (FR6: its registry decides).
pub fn accepts(d: &Display) -> bool {
    plumcraft_editor_core::viewers::offered(d).iter().any(|(id, _)| *id == "array.plot")
}

/// The plot viewer: the core's display list for the value, at the size last drawn.
#[derive(Default)]
pub struct TablePlot {
    key: Option<String>,
    plot: Option<(Kind, Vec<String>)>,
    /// The laid-out list, the size it was laid out for, and the range and selection drawn.
    list: Option<(Value, (u32, u32))>,
    seen: String,
    error: Option<String>,
    pointer: ChartPointer,
}

/// The core's view of a chart from a viewer's input (its range and its value's selection).
fn seen_of(v: &ViewInput<'_>) -> String {
    format!("{:?}{:?}", v.chart_range, v.selection)
}

impl TablePlot {
    /// The display list at `size`, laid out again when the size changed.
    fn list_at(&mut self, v: &ViewInput<'_>, size: egui::Vec2) -> Option<&Value> {
        let want = (size.x.round().max(1.0) as u32, size.y.round().max(1.0) as u32);
        let seen = seen_of(v);
        if self.list.as_ref().is_none_or(|(_, s)| *s != want) || self.seen != seen {
            self.seen = seen;
            let (kind, names) = self.plot.as_ref()?;
            let b = v.full?;
            use plumcraft_session::chart_view::Selection;
            let selected = v.selection.map(|s| match s {
                Selection::Rows { rows } => {
                    let n = b.shape.first().copied().unwrap_or(0) as usize;
                    let mut m = vec![false; n.min(50_000_000)];
                    for r in rows {
                        if let Some(x) = m.get_mut(*r as usize) {
                            *x = true;
                        }
                    }
                    m
                }
                Selection::Brush { column, span } => chart::column_values(kind, names, &b.dtype, &b.shape, &b.bytes, column.as_deref())
                    .map(|vals| vals.iter().map(|x| span.contains(*x)).collect())
                    .unwrap_or_default(),
            });
            let view = chart::View { range: v.chart_range, selected };
            match chart::layout_in(kind, names, &b.dtype, &b.shape, &b.bytes, (f64::from(want.0), f64::from(want.1)), &view) {
                Ok(l) => {
                    self.list = Some((l, want));
                    self.error = None;
                }
                Err(e) => {
                    self.error = Some(e);
                    self.list = None;
                }
            }
        }
        self.list.as_ref().map(|(l, _)| l)
    }
}

impl Viewer for TablePlot {
    fn sync(&mut self, _: &egui::Context, v: &ViewInput<'_>) {
        let key = key_of(v.display);
        if self.key.as_ref() == Some(&key) && self.plot.is_some() {
            return;
        }
        self.key = Some(key);
        self.plot = plotted(v.display);
        self.list = None;
    }

    fn preview(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, max: egui::Vec2, tokens: &Tokens) {
        if v.full.is_none() || self.plot.is_none() {
            return super::preview_default(ui, v, max, tokens);
        }
        let size = egui::vec2(max.x.max(chart::MIN_SIDE as f32), max.y.max(chart::MIN_SIDE as f32));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        if let Some(list) = self.list_at(v, size).cloned() {
            paint(ui, rect, &list, tokens);
        }
    }

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        if v.full.is_none() || self.plot.is_none() {
            let text = if v.missing { "the values are gone (reaped); rerun to publish them" } else { "no numbers to plot" };
            ui.label(egui::RichText::new(text).color(tokens.text_dim));
            return Vec::new();
        }
        let w = ui.available_width().max(chart::MIN_SIDE as f32);
        let h = (w * 0.75).clamp(chart::MIN_SIDE as f32, ui.available_height().max(chart::MIN_SIDE as f32));
        match self.list_at(v, egui::vec2(w, h)).cloned() {
            Some(list) => {
                let what = match list["kind"].as_str() {
                    Some("columns") => "columns",
                    Some("segments") => "segments",
                    _ => "points",
                };
                let mut asks = Vec::new();
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(format!("{} {what} of {} rows", list["drawn"], list["rows"])).small().color(tokens.text_dim));
                    tools(ui, v, &list, &self.pointer, &mut asks, tokens);
                });
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), sense(v));
                paint(ui, rect, &list, tokens);
                self.pointer.handle(ui, &resp, rect, &list, v.state.is_some(), true, &mut asks);
                self.pointer.paint(ui, rect, &list, tokens);
                asks
            }
            None => {
                ui.label(egui::RichText::new(self.error.clone().unwrap_or_else(|| "no numbers to plot".into())).color(tokens.text_dim));
                Vec::new()
            }
        }
    }

    fn inspect(&self) -> Value {
        let l = self.list.as_ref().map(|(l, _)| l);
        json!({"kind": "plot", "drawn": l.map(|l| l["drawn"].clone()), "rows": l.map(|l| l["rows"].clone()), "marks": l.map(|l| l["kind"].clone()),
               "sameScale": l.map(|l| l["sameScale"].clone()), "selected": l.map(|l| l["selected"].clone()), "scale": l.map(|l| l["scale"].clone()),
               "hit": self.pointer.readout})
    }
}

/// Whether `d` is a table-flagged array.
pub fn table_array(d: &Display) -> bool {
    d.full.as_ref().is_some_and(|f| matches!(f.meta.form, Form::Array { table: true, .. }))
}

/// Whether the table chart shows `d`: what the core offers (a TABLE, a CSV, rows, or any numeric
/// array that reads as a table: FR6).
pub fn accepts_table(d: &Display) -> bool {
    plumcraft_editor_core::viewers::offered(d).iter().any(|(id, _)| *id == "table.chart")
}

/// A table's chart (note 26 slices 5 to 7): the spec the core keeps for the port (`viewer.chart`),
/// or the one it picks from the columns, laid out by the core ([`plumcraft_editor_core::chart_kinds`]).
#[derive(Default)]
pub struct TableChart {
    key: Option<String>,
    table: Option<plumcraft_media::table::Table>,
    list: Option<(Value, (u32, u32), Value)>,
    seen: String,
    error: Option<String>,
    pointer: ChartPointer,
}

/// The kinds of a table's chart offered: label, `mark`, `stack` (as the Mac's chart choices).
pub const CHART_KINDS: &[(&str, &str, bool)] = &[
    ("Column", "column", false),
    ("Stacked Column", "column", true),
    ("Line", "line", false),
    ("Stacked Line", "line", true),
    ("Histogram", "histogram", false),
    ("Treemap", "treemap", false),
];

impl TableChart {
    /// The chart's choices, each the core's `viewer.chart` (kept in the graph's meta): the kind,
    /// and which columns are x, y and colour (a treemap's groups and size). Each sends the spec
    /// drawn with the one choice changed, so a first choice changes only what it names.
    fn choices(&self, ui: &mut egui::Ui, spec: &Value, asks: &mut Vec<Action>) {
        let Some(t) = self.table.as_ref() else { return };
        let all: Vec<&str> = t.columns.iter().map(|c| c.name.as_str()).collect();
        let numbers: Vec<&str> = t.columns.iter().filter(|c| c.numeric()).map(|c| c.name.as_str()).collect();
        let mark = spec["mark"].as_str().unwrap_or("column");
        let stack = spec["stack"].as_bool().unwrap_or(false);
        let mut send = |change: Value| {
            let mut all = spec.as_object().cloned().unwrap_or_default();
            for (k, v) in change.as_object().into_iter().flatten() {
                all.insert(k.clone(), v.clone());
            }
            asks.push(("viewer.chart", Value::Object(all)));
        };
        ui.horizontal_wrapped(|ui| {
            let shown = CHART_KINDS.iter().find(|k| k.1 == mark && k.2 == stack).map_or(mark, |k| k.0);
            egui::ComboBox::from_id_salt("chart-kind").selected_text(shown).show_ui(ui, |ui| {
                for (label, m, st) in CHART_KINDS {
                    if ui.selectable_label(*m == mark && *st == stack, *label).clicked() {
                        send(json!({"mark": m, "stack": st}));
                    }
                }
            });
            let mut pick = |ui: &mut egui::Ui, role: &str, shown: Option<&str>, names: &[&str], none: Option<&str>, set: &dyn Fn(Option<&str>) -> Value| {
                let text = format!("{role}: {}", shown.or(none).unwrap_or("–"));
                egui::ComboBox::from_id_salt(("chart-pick", role)).selected_text(text).show_ui(ui, |ui| {
                    if let Some(n) = none
                        && ui.selectable_label(shown.is_none(), n).clicked()
                    {
                        send(set(None));
                    }
                    for n in names {
                        if ui.selectable_label(shown == Some(*n), *n).clicked() {
                            send(set(Some(n)));
                        }
                    }
                });
            };
            if mark == "treemap" {
                pick(ui, "Groups", spec["path"][0].as_str(), &all, None, &|c| json!({"path": c.map(|c| vec![c])}));
                pick(ui, "Size", spec["size"].as_str(), &numbers, Some("Rows"), &|c| json!({"size": c}));
            } else {
                let xs = if mark == "histogram" || mark == "line" { &numbers } else { &all };
                pick(ui, "X", spec["x"].as_str(), xs, (mark == "line").then_some("Row"), &|c| json!({"x": c}));
                if mark != "histogram" {
                    pick(ui, "Y", spec["y"][0].as_str(), &numbers, (mark == "column").then_some("Count"), &|c| json!({"y": c.map(|c| vec![c])}));
                }
                pick(ui, "Colour", spec["color"].as_str(), &all, Some("None"), &|c| json!({"color": c}));
            }
        });
    }

    fn list_at(&mut self, v: &ViewInput<'_>, size: egui::Vec2) -> Option<&Value> {
        let want = (size.x.round().max(1.0) as u32, size.y.round().max(1.0) as u32);
        let t = self.table.as_ref()?;
        let spec = v.chart.cloned().unwrap_or_else(|| plumcraft_editor_core::chart_kinds::auto_spec(t));
        let seen = seen_of(v);
        if self.list.as_ref().is_none_or(|(_, s, sp)| *s != want || *sp != spec) || self.seen != seen {
            self.seen = seen;
            let x = spec.get("x").and_then(Value::as_str);
            let selected = v.selection.map(|s| plumcraft_editor_core::viewers::mask_of(s, t, x));
            let view = chart::View { range: v.chart_range, selected };
            match plumcraft_editor_core::chart_kinds::layout_in(&spec, t, (f64::from(want.0), f64::from(want.1)), &view) {
                Ok(l) => {
                    self.list = Some((l, want, spec));
                    self.error = None;
                }
                Err(e) => {
                    self.error = Some(e);
                    self.list = None;
                }
            }
        }
        self.list.as_ref().map(|(l, ..)| l)
    }
}

impl Viewer for TableChart {
    fn sync(&mut self, _: &egui::Context, v: &ViewInput<'_>) {
        let key = key_of(v.display);
        if self.key.as_ref() == Some(&key) && self.table.is_some() {
            return;
        }
        use plumcraft_media::table::Table;
        let t = match (&v.display.value, v.full, v.display.full.as_ref()) {
            (Some(val), _, _) => Table::from_value(val),
            // the core's one rule: a numeric array of any rank, a CSV, or a TABLE's JSON
            (None, Some(b), Some(f)) => Table::of(&f.meta.form, &f.meta.media, &b.bytes),
            (None, Some(b), None) => Table::from_bytes(&b.bytes),
            (None, None, _) => return,
        };
        self.key = Some(key);
        self.list = None;
        match t {
            Ok(t) => {
                self.table = Some(t);
                self.error = None;
            }
            Err(e) => {
                self.table = None;
                self.error = Some(e);
            }
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, max: egui::Vec2, tokens: &Tokens) {
        if self.table.is_none() {
            return super::preview_default(ui, v, max, tokens);
        }
        let size = egui::vec2(max.x.max(chart::MIN_SIDE as f32), max.y.max(chart::MIN_SIDE as f32));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        if let Some(list) = self.list_at(v, size).cloned() {
            paint(ui, rect, &list, tokens);
        }
    }

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        let mut asks = Vec::new();
        if v.state.is_some()
            && let Some(t) = self.table.as_ref()
        {
            let spec = v.chart.cloned().unwrap_or_else(|| plumcraft_editor_core::chart_kinds::auto_spec(t));
            self.choices(ui, &spec, &mut asks);
        }
        // the summary and the tools take a row whether or not the chart is laid out yet, so the
        // size asked for doesn't change when it is
        let row = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
        let w = ui.available_width().max(chart::MIN_SIDE as f32);
        let h = (w * 0.66).clamp(chart::MIN_SIDE as f32, (ui.available_height() - row).max(chart::MIN_SIDE as f32));
        match self.list_at(v, egui::vec2(w, h)).cloned() {
            Some(list) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(list["a11y"]["summary"].as_str().unwrap_or_default()).small().color(tokens.text_dim));
                    tools(ui, v, &list, &self.pointer, &mut asks, tokens);
                });
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), sense(v));
                paint(ui, rect, &list, tokens);
                self.pointer.handle(ui, &resp, rect, &list, v.state.is_some(), true, &mut asks);
                self.pointer.paint(ui, rect, &list, tokens);
            }
            None => {
                ui.label(egui::RichText::new(self.error.clone().unwrap_or_else(|| "no table to chart".into())).color(tokens.text_dim));
            }
        }
        asks
    }

    fn inspect(&self) -> Value {
        let l = self.list.as_ref();
        json!({"kind": "chart", "chart": l.map(|l| l.0["kind"].clone()), "spec": l.map(|l| l.2.clone()), "marks": l.map(|l| l.0["marks"].as_array().map_or(0, Vec::len)),
               "selected": l.map(|l| l.0["selected"].clone()), "scale": l.map(|l| l.0["scale"].clone()), "hit": self.pointer.readout, "error": self.error})
    }
}

/// A mark's colour: the list's (`#rrggbb`), else the theme's accent.
fn colour_of(m: &Value, tokens: &Tokens) -> egui::Color32 {
    m["color"]
        .as_str()
        .and_then(|c| c.strip_prefix('#'))
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .map_or(tokens.accent, |n| egui::Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn nums(v: &Value) -> Vec<f32> {
    v.as_array().map(|a| a.iter().filter_map(Value::as_f64).map(|x| x as f32).collect()).unwrap_or_default()
}

/// The core's display list painted in `rect` (its points are the list's own, from `rect.min`).
pub fn paint(ui: &egui::Ui, rect: egui::Rect, list: &Value, tokens: &Tokens) {
    let p = ui.painter_at(rect);
    let o = rect.min.to_vec2();
    let at = |x: f32, y: f32| egui::pos2(x, y) + o;
    let [px, py, pw, ph] = nums(&list["plot"])[..] else { return };
    let font = egui::FontId::proportional(list["font"].as_f64().unwrap_or(11.0) as f32);
    let grid = egui::Stroke::new(0.5, tokens.separator);
    for x in nums(&list["grid"]["x"]) {
        p.line_segment([at(x, py), at(x, py + ph)], grid);
    }
    for y in nums(&list["grid"]["y"]) {
        p.line_segment([at(px, y), at(px + pw, y)], grid);
    }
    // the marks inside the plot when the list says so (a zoomed chart's run past it), over the
    // value's brushed span (note 26 slice 8)
    let outer = p.clone();
    let p = if list["clip"].as_bool() == Some(true) { p.with_clip_rect(egui::Rect::from_min_size(at(px, py), egui::vec2(pw, ph))) } else { p };
    if let [a, b] = nums(&list["selection"]["x"])[..] {
        p.rect_filled(egui::Rect::from_min_max(at(a, py), at(b, py + ph)), 0.0, egui::Color32::from_rgba_unmultiplied(255, 127, 14, 30));
    }
    for m in list["marks"].as_array().into_iter().flatten() {
        let colour = colour_of(m, tokens);
        match m["kind"].as_str() {
            Some("points") => {
                let r = m["r"].as_f64().unwrap_or(2.0) as f32;
                for c in nums(&m["xy"]).as_chunks::<2>().0.iter() {
                    p.circle_filled(at(c[0], c[1]), r, colour);
                }
            }
            Some("segments") => {
                let s = egui::Stroke::new(m["width"].as_f64().unwrap_or(1.0) as f32, colour);
                for c in nums(&m["xy"]).as_chunks::<4>().0.iter() {
                    p.line_segment([at(c[0], c[1]), at(c[2], c[3])], s);
                }
            }
            Some("rects") => {
                for c in nums(&m["rects"]).as_chunks::<4>().0.iter() {
                    p.rect_filled(egui::Rect::from_min_size(at(c[0], c[1]), egui::vec2(c[2], c[3])), 0.0, colour.gamma_multiply(0.85));
                }
            }
            Some("line") => {
                let pts: Vec<egui::Pos2> = nums(&m["xy"]).as_chunks::<2>().0.iter().map(|c| at(c[0], c[1])).collect();
                p.add(egui::Shape::line(pts, egui::Stroke::new(m["width"].as_f64().unwrap_or(1.5) as f32, colour)));
            }
            // a stacked band: its top left to right, then its base back (not convex: drawn as
            // a quad between each pair of x, which egui fills without a tessellator of its own)
            Some("area") => {
                let pts: Vec<egui::Pos2> = nums(&m["xy"]).as_chunks::<2>().0.iter().map(|c| at(c[0], c[1])).collect();
                let n = pts.len() / 2;
                let fill = colour.gamma_multiply(0.8);
                for i in 0..n.saturating_sub(1) {
                    let quad = vec![pts[i], pts[i + 1], pts[2 * n - 2 - i], pts[2 * n - 1 - i]];
                    p.add(egui::Shape::convex_polygon(quad, fill, egui::Stroke::NONE));
                }
                let top: Vec<egui::Pos2> = pts.iter().take(n).copied().collect();
                p.add(egui::Shape::line(top, egui::Stroke::new(1.0, colour)));
            }
            Some("labels") => {
                for l in m["labels"].as_array().into_iter().flatten() {
                    let (Some(x), Some(y)) = (l["x"].as_f64(), l["y"].as_f64()) else { continue };
                    let pos = at(x as f32, y as f32);
                    p.text(pos, egui::Align2::LEFT_TOP, l["text"].as_str().unwrap_or_default(), font.clone(), egui::Color32::WHITE);
                    if let Some(d) = l["detail"].as_str() {
                        p.text(pos + egui::vec2(0.0, font.size + 2.0), egui::Align2::LEFT_TOP, d, font.clone(), egui::Color32::from_white_alpha(200));
                    }
                }
            }
            _ => {}
        }
    }
    let p = outer;
    for l in list["legend"].as_array().into_iter().flatten() {
        let (Some(x), Some(y)) = (l["x"].as_f64(), l["y"].as_f64()) else { continue };
        let pos = at(x as f32, y as f32);
        p.rect_filled(egui::Rect::from_min_size(pos, egui::vec2(10.0, 10.0)), 2.0, colour_of(l, tokens));
        p.text(pos + egui::vec2(15.0, 5.0), egui::Align2::LEFT_CENTER, l["text"].as_str().unwrap_or_default(), font.clone(), tokens.text);
    }
    if list["axes"].as_array().is_none_or(Vec::is_empty) {
        return;
    }
    let axis = egui::Stroke::new(1.0, tokens.text_faint);
    p.line_segment([at(px, py), at(px, py + ph)], axis);
    p.line_segment([at(px, py + ph), at(px + pw, py + ph)], axis);
    for a in list["axes"].as_array().into_iter().flatten() {
        let bottom = a["side"].as_str() == Some("bottom");
        for t in a["ticks"].as_array().into_iter().flatten() {
            let (Some(v), Some(text)) = (t["at"].as_f64(), t["text"].as_str()) else { continue };
            let v = v as f32;
            if bottom {
                p.text(at(v, py + ph + 4.0), egui::Align2::CENTER_TOP, text, font.clone(), tokens.text_dim);
            } else {
                p.text(at(px - 5.0, v), egui::Align2::RIGHT_CENTER, text, font.clone(), tokens.text_dim);
            }
        }
        let title = a["title"].as_str().unwrap_or_default();
        if bottom {
            p.text(at(px + pw / 2.0, py + ph + font.size + 10.0), egui::Align2::CENTER_TOP, title, font.clone(), tokens.text);
        } else {
            // the y axis's title beside its top (egui's painter draws no turned text)
            p.text(at(px + 4.0, py + 2.0), egui::Align2::LEFT_TOP, title, font.clone(), tokens.text_dim);
        }
    }
}

/// Whether the Histogram viewer shows `d`: what the core offers (FR6).
pub fn accepts_histogram(d: &Display) -> bool {
    plumcraft_editor_core::viewers::offered(d).iter().any(|(id, _)| *id == "view.histogram")
}

/// Every value of a numeric array binned (FR6, note 30): the pop-out's kept histogram
/// (`viewer.histogram`), else every value in the default bins, made from the bytes the editor
/// holds (`plumcraft-views`, the editor's own deriver) and laid out by the core
/// ([`plumcraft_editor_core::viewers::histogram_list`]), as the native shells draw it.
#[derive(Default)]
pub struct Histogram {
    /// The value and spec the view was made for, and the view.
    made: Option<(String, Value, Result<Value, String>)>,
    list: Option<(Value, (u32, u32))>,
    seen: String,
    pointer: ChartPointer,
}

impl Histogram {
    fn spec(v: &ViewInput<'_>) -> (Value, bool) {
        v.histogram.cloned().unwrap_or_else(|| (json!({"kind": "histogram", "params": {}}), false))
    }

    fn list_at(&mut self, v: &ViewInput<'_>, size: egui::Vec2) -> Result<&Value, String> {
        let want = (size.x.round().max(1.0) as u32, size.y.round().max(1.0) as u32);
        let (spec, log) = Self::spec(v);
        let (_, _, made) = self.made.as_ref().ok_or("no numbers yet")?;
        let made = made.clone()?;
        let seen = format!("{:?}{log}{spec}", v.chart_range);
        if self.list.as_ref().is_none_or(|(_, s)| *s != want) || self.seen != seen {
            self.seen = seen;
            let l = plumcraft_editor_core::viewers::histogram_list(&made, &spec, log, (f64::from(want.0), f64::from(want.1)), v.chart_range)?;
            self.list = Some((l, want));
        }
        self.list.as_ref().map(|(l, _)| l).ok_or_else(|| "no numbers yet".into())
    }
}

impl Viewer for Histogram {
    fn sync(&mut self, _: &egui::Context, v: &ViewInput<'_>) {
        let (spec, _) = Self::spec(v);
        let key = key_of(v.display);
        if self.made.as_ref().is_some_and(|(k, s, _)| *k == key && *s == spec) {
            return;
        }
        let Some(b) = v.full else { return };
        let made = plumcraft_editor_core::media::service::derive_here(&spec, b);
        self.made = Some((key, spec, made));
        self.list = None;
    }

    fn preview(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, max: egui::Vec2, tokens: &Tokens) {
        let size = egui::vec2(max.x.max(chart::MIN_SIDE as f32), max.y.max(chart::MIN_SIDE as f32));
        match self.list_at(v, size).cloned() {
            Ok(list) => {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                paint(ui, rect, &list, tokens);
            }
            Err(_) => super::preview_default(ui, v, max, tokens),
        }
    }

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        let w = ui.available_width().max(chart::MIN_SIDE as f32);
        let h = (w * 0.75).clamp(chart::MIN_SIDE as f32, ui.available_height().max(chart::MIN_SIDE as f32));
        match self.list_at(v, egui::vec2(w, h)).cloned() {
            Ok(list) => {
                let line = list["derived"]["caption"].as_str().unwrap_or_default().to_owned();
                let mut asks = Vec::new();
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(line).small().color(tokens.text_dim));
                    tools(ui, v, &list, &self.pointer, &mut asks, tokens);
                });
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), sense(v));
                paint(ui, rect, &list, tokens);
                // a histogram's bins are no rows of the value: it zooms and reads, it doesn't brush
                self.pointer.handle(ui, &resp, rect, &list, v.state.is_some(), false, &mut asks);
                asks
            }
            Err(e) => {
                let text = if v.missing { "the values are gone (reaped); rerun to publish them".to_owned() } else { e };
                ui.label(egui::RichText::new(text).color(tokens.text_dim));
                Vec::new()
            }
        }
    }

    fn inspect(&self) -> Value {
        let l = self.list.as_ref().map(|(l, _)| l);
        json!({"kind": "histogram", "drawn": l.map(|l| l["drawn"].clone()), "derived": l.map(|l| l["derived"].clone())})
    }
}

// ---------- the pointer on a chart ----------

/// The tools beside a chart (a pop-out's, the core's state): Reset Zoom while a range is shown
/// (`viewer.range {reset}`), the rows selected and Clear Selection (`viewer.select {clear}`), and
/// what is under the pointer.
fn tools(ui: &mut egui::Ui, v: &ViewInput<'_>, list: &Value, pointer: &ChartPointer, asks: &mut Vec<Action>, tokens: &Tokens) {
    if v.state.is_some() {
        if (v.chart_range.x.is_some() || v.chart_range.y.is_some()) && ui.small_button(RESET_ZOOM).on_hover_text("viewer.range {reset: true}").clicked() {
            asks.push(("viewer.range", json!({"reset": true})));
        }
        if let Some(n) = list["selected"].as_u64().filter(|_| v.selection.is_some()) {
            ui.label(egui::RichText::new(format!("{n} selected")).small().color(egui::Color32::from_rgb(255, 127, 14)));
            if ui.small_button(CLEAR_SELECTION).on_hover_text("viewer.select {clear: true}").clicked() {
                asks.push(("viewer.select", json!({"clear": true})));
            }
        }
    }
    if let Some(r) = &pointer.readout {
        ui.label(egui::RichText::new(r).small().color(tokens.text));
    }
}

/// The chart tools' buttons (tests find them by these labels).
pub const RESET_ZOOM: &str = "Reset Zoom";
pub const CLEAR_SELECTION: &str = "Clear Selection";
/// The chart itself, as accessibility names it.
pub const CHART_PLOT: &str = "Chart plot";

/// What a chart senses: a pop-out's is dragged, clicked and scrolled; elsewhere it is read only.
fn sense(v: &ViewInput<'_>) -> egui::Sense {
    if v.state.is_some() { egui::Sense::click_and_drag() } else { egui::Sense::hover() }
}

/// A point's data on the x axis by the list's own scale (`scale.x`: `[d0, d1, p0, p1]`), `x` in
/// the list's points.
pub fn data_x(list: &Value, x: f64) -> Option<f64> {
    let s: Vec<f64> = list["scale"]["x"].as_array()?.iter().filter_map(Value::as_f64).collect();
    match s.as_slice() {
        [d0, d1, p0, p1] if p1 != p0 => Some(d0 + (x - p0) / (p1 - p0) * (d1 - d0)),
        _ => None,
    }
}

/// The x range a zoom by `by` about `at` (the list's points) asks for: the span shown divided by
/// `by`, centred where the pointer is (as the Mac's pinch).
pub fn zoomed_x(list: &Value, by: f64, at: f64) -> Option<[f64; 2]> {
    let s: Vec<f64> = list["scale"]["x"].as_array()?.iter().filter_map(Value::as_f64).collect();
    let [d0, d1, ..] = s.as_slice() else { return None };
    let c = data_x(list, at)?;
    let half = (d1 - d0) / 2.0 / by;
    (by > 0.05 && half.is_finite() && half > 0.0).then_some([c - half, c + half])
}

/// The pointer on a chart: a brush being dragged (its two x in the list's points), and the
/// core's reading of the mark under it.
#[derive(Default)]
pub struct ChartPointer {
    brushing: Option<(f32, f32)>,
    readout: Option<String>,
}

impl ChartPointer {
    /// Read the pointer over the chart drawn in `rect`: hover reads the core's hit test; in a
    /// pop-out (`popout`) a drag brushes x when `brush`, a scroll or pinch zooms x, and a
    /// double-click shows all of it again; each asks the core.
    #[allow(clippy::too_many_arguments)]
    fn handle(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect, list: &Value, popout: bool, brush: bool, asks: &mut Vec<Action>) {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, CHART_PLOT));
        let o = rect.min;
        self.readout = resp
            .hover_pos()
            .and_then(|p| plumcraft_editor_core::viewers::hit(list, f64::from(p.x - o.x), f64::from(p.y - o.y))["hit"]["text"].as_str().map(str::to_owned));
        if !popout {
            return;
        }
        if brush {
            // from where the button went down, not where the drag was first seen
            if resp.drag_started()
                && let Some(p) = ui.input(|i| i.pointer.press_origin()).or_else(|| resp.interact_pointer_pos())
            {
                self.brushing = Some((p.x - o.x, p.x - o.x));
            }
            if resp.dragged()
                && let (Some(b), Some(p)) = (self.brushing.as_mut(), resp.interact_pointer_pos())
            {
                b.1 = p.x - o.x;
            }
            if resp.drag_stopped()
                && let Some((a, b)) = self.brushing.take()
                && (a - b).abs() >= 6.0
                && let (Some(x0), Some(x1)) = (data_x(list, f64::from(a.min(b))), data_x(list, f64::from(a.max(b))))
                && x1 > x0
            {
                asks.push(("viewer.select", json!({"brush": {"x": [x0, x1]}})));
            }
        }
        if resp.double_clicked() {
            asks.push(("viewer.range", json!({"reset": true})));
        }
        if resp.hovered()
            && let Some(p) = resp.hover_pos()
        {
            let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta.y));
            let by = f64::from(zoom) * (f64::from(scroll) * 0.004).exp();
            if (by - 1.0).abs() > 1e-3
                && let Some(x) = zoomed_x(list, by, f64::from(p.x - o.x))
            {
                ui.ctx().input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
                asks.push(("viewer.range", json!({"x": x})));
            }
        }
    }

    /// A brush being dragged, over the chart.
    fn paint(&self, ui: &egui::Ui, rect: egui::Rect, list: &Value, tokens: &Tokens) {
        let Some((a, b)) = self.brushing else { return };
        let [_, py, _, ph] = nums(&list["plot"])[..] else { return };
        let o = rect.min.to_vec2();
        let band = egui::Rect::from_min_max(egui::pos2(a.min(b), py) + o, egui::pos2(a.max(b), py + ph) + o);
        ui.painter_at(rect).rect_filled(band, 0.0, tokens.accent.gamma_multiply(0.2));
    }
}
