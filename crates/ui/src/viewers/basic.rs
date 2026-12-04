//! The simple viewers: a scalar, text, a table, a JSON tree, a list's items, and raw bytes.
//! Each draws only what is on screen (rows by `ScrollArea::show_rows`), so a big value scrolls
//! without slowing the editor, and each reads its value as hostile input.

use plumcraft_proto::display::Rendition;
use serde_json::{Value, json};

use super::{ViewInput, Viewer, fitted_image};
use crate::canvas::Action;
use crate::theme::Tokens;

/// The most JSON nodes the tree draws.
pub const MAX_TREE_NODES: usize = 5000;
/// The most bytes the hex view reads.
pub const MAX_HEX_BYTES: usize = 64 << 20;

pub(crate) fn dim(ui: &mut egui::Ui, text: impl Into<String>, tokens: &Tokens) {
    ui.label(egui::RichText::new(text.into()).color(tokens.text_dim));
}

/// The value's text: the full bytes when read, else the engine's excerpt.
pub(crate) fn text_of(v: &ViewInput<'_>) -> Option<String> {
    v.full.map(|b| String::from_utf8_lossy(&b.bytes).into_owned()).or_else(|| {
        v.display.renditions.iter().find_map(|r| match r {
            Rendition::Excerpt { text, .. } => Some(text.clone()),
            _ => None,
        })
    })
}

/// The value as JSON: its inline value, else its full bytes parsed.
fn json_of(v: &ViewInput<'_>) -> Option<Value> {
    // a numeric array (FR6): read as the core reads it, then as columns
    if v.display.value.is_none()
        && let (Some(b), Some(f)) = (v.full, v.display.full.as_ref())
        && matches!(f.meta.form, plumcraft_proto::data::Form::Array { .. })
    {
        let t = plumcraft_media::table::Table::of(&f.meta.form, &f.meta.media, &b.bytes).ok()?;
        let columns: Vec<Value> = t.columns.iter().map(|c| json!({"name": c.name, "values": c.cells.iter().map(|x| x.json()).collect::<Vec<_>>()})).collect();
        return Some(json!({"columns": columns}));
    }
    let csv = plumcraft_editor_core::viewers::is_csv(v.display);
    v.display.value.clone().or_else(|| {
        v.full.and_then(|b| {
            if csv {
                // a value typed text/csv: read by the CSV reader the text engine and the core use
                plumcraft_proto::csv::read_csv(&String::from_utf8_lossy(&b.bytes)).ok()
            } else {
                serde_json::from_slice(&b.bytes).ok()
            }
        })
    })
}

/// Whether a value is rows: a non-empty list of lists (Table to Rows', a spreadsheet's Read
/// range).
pub fn is_rows(v: &Value) -> bool {
    v.as_array().is_some_and(|r| !r.is_empty() && r.iter().all(Value::is_array))
}

/// A value as a table (`{"columns": [{name, values}]}`): a table as it is; rows with the first
/// row as the column names when it is all text (and there is more than one row), else `c1`,
/// `c2`, …. Anything else: `None`.
pub fn as_table(v: Value) -> Option<Value> {
    if v.get("columns").is_some_and(Value::is_array) {
        return Some(v);
    }
    if !is_rows(&v) {
        return None;
    }
    let rows: Vec<Vec<Value>> = v.as_array()?.iter().map(|r| r.as_array().cloned().unwrap_or_default()).collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let header = rows.len() > 1 && rows.first().is_some_and(|r| !r.is_empty() && r.iter().all(Value::is_string));
    let names: Vec<String> = (0..width)
        .map(|j| {
            if header {
                rows.first().and_then(|r| r.get(j)).and_then(Value::as_str).map_or_else(|| format!("c{}", j + 1), str::to_owned)
            } else {
                format!("c{}", j + 1)
            }
        })
        .collect();
    let body = if header { rows.get(1..).unwrap_or_default() } else { &rows[..] };
    let columns: Vec<Value> = names
        .into_iter()
        .enumerate()
        .map(|(j, name)| json!({"name": name, "values": body.iter().map(|r| r.get(j).cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()}))
        .collect();
    Some(json!({"columns": columns}))
}

// ---------- scalar ----------

/// A number, a string or a flag, large.
pub struct Scalar;

impl Viewer for Scalar {
    fn sync(&mut self, _: &egui::Context, _: &ViewInput<'_>) {}

    fn preview(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, _: egui::Vec2, tokens: &Tokens) {
        let shown = v.display.value.as_ref().map_or_else(|| v.display.summary.clone(), |x| x.as_str().map_or_else(|| x.to_string(), str::to_owned));
        ui.label(egui::RichText::new(shown).monospace().size(18.0).color(tokens.text));
    }

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        match &v.display.value {
            Some(x) => {
                let shown = x.as_str().map_or_else(|| x.to_string(), str::to_owned);
                ui.label(egui::RichText::new(shown).monospace().size(28.0).color(tokens.text));
                ui.label(egui::RichText::new(&v.display.ty).small().color(tokens.text_faint));
            }
            None => dim(ui, "no value", tokens),
        }
        Vec::new()
    }
}

// ---------- text ----------

/// Text with line numbers, wrapping and find.
#[derive(Default)]
pub struct Text {
    wrap: bool,
    find: String,
}

impl Viewer for Text {
    fn sync(&mut self, _: &egui::Context, _: &ViewInput<'_>) {}

    fn preview(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, max: egui::Vec2, tokens: &Tokens) {
        let t = text_of(v).unwrap_or_default();
        let lines: Vec<&str> = t.lines().take(8).collect();
        ui.set_max_width(max.x);
        ui.label(egui::RichText::new(lines.join("\n")).monospace().small().color(tokens.text));
    }

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        let Some(t) = text_of(v) else {
            dim(ui, "no text", tokens);
            return Vec::new();
        };
        let lines: Vec<&str> = t.lines().collect();
        let hits = if self.find.is_empty() { 0 } else { t.matches(self.find.as_str()).count() };
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.wrap, "Wrap");
            ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("Find").desired_width(140.0));
            if !self.find.is_empty() {
                ui.label(egui::RichText::new(format!("{hits} found")).small().color(tokens.text_dim));
            }
            ui.label(egui::RichText::new(format!("{} lines", lines.len())).small().color(tokens.text_faint));
        });
        let colour = if v.missing { tokens.text_faint } else { tokens.text };
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
        let width = lines.len().to_string().len();
        let scroll = if self.wrap { egui::ScrollArea::vertical() } else { egui::ScrollArea::both() };
        scroll.id_salt("viewer-text").auto_shrink([false, false]).show_rows(ui, row_h, lines.len(), |ui, range| {
            for i in range {
                let line = lines.get(i).copied().unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{:>width$}", i + 1)).monospace().color(tokens.text_faint));
                    let mut rt = egui::RichText::new(line).monospace().color(colour);
                    if !self.find.is_empty() && line.contains(self.find.as_str()) {
                        rt = rt.background_color(tokens.highlight.gamma_multiply(0.35));
                    }
                    ui.add(egui::Label::new(rt).wrap_mode(if self.wrap { egui::TextWrapMode::Wrap } else { egui::TextWrapMode::Extend }));
                });
            }
        });
        Vec::new()
    }

    fn inspect(&self) -> Value {
        json!({"wrap": self.wrap, "find": self.find})
    }
}

// ---------- table ----------

/// A table (`{"columns": [{name, type, values}]}`, rows, a CSV, a numeric array): the page the
/// core makes of it ([`plumcraft_editor_core::viewers::table_page`]: its rows in the order sorted,
/// the page of 500 shown, each cell's text, tint and whether it is selected), drawn. In a pop-out
/// the sort, order, page, colour and "selected only" are the core's (`viewer.table`, decision 5A):
/// a header click, the page buttons and the toggles send it, and what a script sets shows. Where
/// there is no pop-out (the Watched panel) the same state is kept here.
#[derive(Default)]
pub struct Table {
    /// The table read from the value, and what it was read from.
    table: Option<(String, Result<std::sync::Arc<plumcraft_media::table::Table>, String>)>,
    /// The rows' order for a sort (column, largest first).
    order: Option<(Sort, Rows)>,
    /// The page drawn, and what it was made from.
    page: Option<(String, Value)>,
    /// The state where there is no pop-out to keep it.
    local: plumcraft_session::viewer_state::ViewerState,
    /// The port shown (`node.port`): another port's value starts unsorted.
    port: String,
    /// The state drawn last, and whether it was a pop-out's (for `ui.inspect`).
    shown: Option<(plumcraft_session::viewer_state::ViewerState, bool)>,
}

/// A sort: the column, largest first.
type Sort = (usize, bool);
/// Rows by their index in the value.
type Rows = std::sync::Arc<Vec<u32>>;

/// A cell's text.
fn cell(v: &Value) -> String {
    v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_owned)
}

/// A colour between the panel's and the chart's for `t` in 0..1.
pub fn heat(tokens: &Tokens, t: f64) -> egui::Color32 {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (a, b) = (tokens.panel, tokens.chart);
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    egui::Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// The table pager's buttons (tests find them by these labels).
pub const PREVIOUS_PAGE: &str = "◀ Previous";
pub const NEXT_PAGE: &str = "Next ▶";

impl Table {
    /// The next sort a click on column `j`'s header asks for: ascending, then descending, then
    /// as the rows came.
    fn next_sort(st: &plumcraft_session::viewer_state::ViewerState, j: usize) -> Value {
        match (st.sort, st.desc) {
            (Some(s), false) if s == j => json!({"sort": j, "desc": true}),
            (Some(s), true) if s == j => json!({"sort": null}),
            _ => json!({"sort": j, "desc": false}),
        }
    }

    /// Where there is no pop-out: `viewer.table`'s fields applied to the state kept here, as the
    /// core applies them to a pop-out's (a new sort or filter shows the first page).
    fn apply_local(&mut self, p: &Value) {
        let st = &mut self.local;
        if let Some(s) = p.get("sort") {
            let s = s.as_u64().and_then(|n| usize::try_from(n).ok());
            if s != st.sort {
                st.page = 0;
            }
            st.sort = s;
        }
        if let Some(d) = p.get("desc").and_then(Value::as_bool) {
            st.desc = d;
        }
        if let Some(n) = p.get("page").and_then(Value::as_u64) {
            st.page = n;
        }
        if let Some(c) = p.get("colored").and_then(Value::as_bool) {
            st.table_colored = c;
        }
    }
}

impl Viewer for Table {
    fn sync(&mut self, _: &egui::Context, v: &ViewInput<'_>) {
        let port = format!("{}.{}", v.display.node, v.display.port);
        if port != self.port {
            self.local = Default::default();
            self.port = port;
        }
        // read again when the value changes, or when its bytes arrive after its display
        let key = format!("{}{}", crate::media::key_of(v.display), v.full.is_some());
        if self.table.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        use plumcraft_media::table::Table as Read;
        let t = match (&v.display.value, v.full, v.display.full.as_ref()) {
            (Some(val), _, _) => Read::from_value(val),
            // the core's one rule: a numeric array of any rank, a CSV, or a TABLE's JSON
            (None, Some(b), Some(f)) => Read::of(&f.meta.form, &f.meta.media, &b.bytes),
            (None, Some(b), None) => Read::from_bytes(&b.bytes),
            (None, None, _) => Err("no table".into()),
        };
        self.table = Some((key, t.map(std::sync::Arc::new)));
        self.order = None;
        self.page = None;
    }

    /// egui_extras' `TableBuilder`: the header stays put while the rows scroll, each column starts
    /// as wide as its content needs and can be dragged (an auto-sized one leaves right-aligned
    /// numbers no room), and only the rows on screen are laid out.
    /// Wide tables scroll sideways with the header.
    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        use egui_extras::{Column, TableBuilder};
        let mut asks: Vec<Action> = Vec::new();
        let Some((key, Ok(t))) = self.table.clone() else {
            let why = match &self.table {
                Some((_, Err(e))) if v.full.is_some() || v.display.value.is_some() => format!("no table: {e}"),
                _ => "no table".to_owned(),
            };
            dim(ui, why, tokens);
            return asks;
        };
        let popout = v.state.is_some();
        let st = v.state.cloned().unwrap_or_else(|| self.local.clone());
        // the core's order and page
        let order = match st.sort {
            Some(c) => match &self.order {
                Some((k, o)) if *k == (c, st.desc) => Some(std::sync::Arc::clone(o)),
                _ => {
                    let o = std::sync::Arc::new(t.order(c, st.desc));
                    self.order = Some(((c, st.desc), std::sync::Arc::clone(&o)));
                    Some(o)
                }
            },
            None => None,
        };
        let page_key = format!(
            "{key}{:?}{}{}{}{}{:?}{:?}",
            st.sort,
            st.desc,
            st.page,
            st.table_colored,
            st.table_selected_only,
            v.selection,
            v.chart.map(ToString::to_string)
        );
        if self.page.as_ref().is_none_or(|(k, _)| *k != page_key) {
            let page = plumcraft_editor_core::viewers::table_page(&t, order, &st, v.selection, v.chart);
            self.page = Some((page_key, page));
        }
        let page = self.page.as_ref().map(|(_, p)| p.clone()).unwrap_or_default();
        self.shown = Some((st.clone(), popout));
        let cols = page["columns"].as_array().cloned().unwrap_or_default();
        let cells = page["cells"].as_array().cloned().unwrap_or_default();
        let index: Vec<u64> = page["index"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        let tints = page["tints"].as_array().cloned().unwrap_or_default();
        let selected: Vec<bool> = page["selected"].as_array().map(|a| a.iter().map(|b| b.as_bool() == Some(true)).collect()).unwrap_or_default();
        let numeric: Vec<bool> = cols.iter().map(|c| c["numeric"].as_bool() == Some(true)).collect();
        let (rows, pg, pages, start) =
            (page["rows"].as_u64().unwrap_or(0), page["page"].as_u64().unwrap_or(0), page["pages"].as_u64().unwrap_or(1), page["start"].as_u64().unwrap_or(0));
        let mut ask = |p: Value| asks.push(("viewer.table", p));
        let mut local: Vec<Value> = Vec::new();
        ui.horizontal_wrapped(|ui| {
            let mut colored = st.table_colored;
            if ui.checkbox(&mut colored, "Colour by value").on_hover_text("viewer.table {colored}").changed() {
                let p = json!({"colored": colored});
                if popout { ask(p) } else { local.push(p) }
            }
            ui.label(egui::RichText::new(format!("{rows} rows × {} columns", cols.len())).small().color(tokens.text_faint));
            if let Some(n) = page["selectedRows"].as_u64() {
                ui.label(egui::RichText::new(format!("{n} of {} rows selected", page["allRows"])).small().color(tokens.text_dim));
                if popout {
                    let mut only = st.table_selected_only;
                    if ui.checkbox(&mut only, "Selected only").on_hover_text("viewer.table {selectedOnly}").changed() {
                        ask(json!({"selectedOnly": only}));
                    }
                }
            }
        });
        if popout && page["selectedRows"].is_u64() && ui.small_button("Clear Selection").on_hover_text("viewer.select {clear: true}").clicked() {
            asks.push(("viewer.select", json!({"clear": true})));
        }
        let mut ask = |p: Value| asks.push(("viewer.table", p));
        if pages > 1 {
            ui.horizontal(|ui| {
                if ui.add_enabled(pg > 0, egui::Button::new(PREVIOUS_PAGE)).on_hover_text("viewer.table {page}").clicked() {
                    let p = json!({"page": pg - 1});
                    if popout { ask(p) } else { local.push(p) }
                }
                let end = (start + cells.len() as u64).min(rows);
                ui.label(egui::RichText::new(format!("rows {}–{end} of {rows} · page {} of {pages}", start + 1, pg + 1)).small().color(tokens.text_dim));
                if ui.add_enabled(pg + 1 < pages, egui::Button::new(NEXT_PAGE)).on_hover_text("viewer.table {page}").clicked() {
                    let p = json!({"page": pg + 1});
                    if popout { ask(p) } else { local.push(p) }
                }
            });
        }
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        // Each column starts as wide as its name and the page's first values need (7.5 points a
        // character), then can be dragged.
        let widths: Vec<f32> = cols
            .iter()
            .enumerate()
            .map(|(j, c)| {
                let name = c["name"].as_str().map_or(1, |n| n.chars().count() + 2);
                let longest = cells.iter().take(200).map(|r| r.get(j).map_or(0, |x| cell(x).chars().count())).max().unwrap_or(0).max(name);
                (longest as f32 * 7.5 + 16.0).clamp(48.0, 240.0)
            })
            .collect();
        let mut clicked: Option<usize> = None;
        let mark = tokens.highlight.gamma_multiply(0.25);
        egui::ScrollArea::horizontal().id_salt("viewer-table-h").auto_shrink([false, true]).show(ui, |ui| {
            let mut table = TableBuilder::new(ui)
                .id_salt("viewer-table")
                .striped(true)
                .resizable(true)
                .auto_shrink([false, false])
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::auto().at_least(36.0));
            for w in &widths {
                table = table.column(Column::initial(*w).at_least(40.0).clip(true));
            }
            table
                .header(row_h, |mut header| {
                    header.col(|ui| {
                        ui.label(egui::RichText::new("#").small().color(tokens.text_faint));
                    });
                    for (j, c) in cols.iter().enumerate() {
                        header.col(|ui| {
                            let name = c["name"].as_str().unwrap_or("?");
                            // (the editor's fonts have no arrows)
                            let arrow = match (st.sort, st.desc) {
                                (Some(s), false) if s == j => " ^",
                                (Some(s), true) if s == j => " v",
                                _ => "",
                            };
                            if ui
                                .add(egui::Button::new(egui::RichText::new(format!("{name}{arrow}")).strong()).frame(false))
                                .on_hover_text("Click to sort (viewer.table {sort, desc})")
                                .clicked()
                            {
                                clicked = Some(j);
                            }
                        });
                    }
                })
                .body(|body| {
                    body.rows(row_h, cells.len(), |mut row| {
                        let k = row.index();
                        let on = selected.get(k).copied().unwrap_or(false);
                        row.col(|ui| {
                            if on {
                                ui.painter().rect_filled(ui.max_rect(), 0.0, mark);
                            }
                            let i = index.get(k).copied().unwrap_or(k as u64);
                            ui.label(egui::RichText::new((i + 1).to_string()).small().color(tokens.text_faint));
                        });
                        let texts = cells.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
                        for (j, x) in texts.iter().enumerate() {
                            let tint = tints.get(k).and_then(|r| r.get(j)).and_then(Value::as_f64);
                            let right = numeric.get(j).copied().unwrap_or(false);
                            row.col(|ui| {
                                if on {
                                    ui.painter().rect_filled(ui.max_rect(), 0.0, mark);
                                }
                                if let Some(t) = tint {
                                    ui.painter().rect_filled(ui.max_rect().shrink(1.0), 2.0, heat(tokens, t));
                                }
                                let text = egui::RichText::new(cell(x)).color(tokens.text);
                                if right {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(text));
                                } else {
                                    ui.label(text);
                                }
                            });
                        }
                    });
                });
        });
        if let Some(j) = clicked {
            let p = Self::next_sort(&st, j);
            if popout { asks.push(("viewer.table", p)) } else { local.push(p) }
        }
        for p in local {
            self.apply_local(&p);
        }
        asks
    }

    fn inspect(&self) -> Value {
        let (st, popout) = self.shown.clone().unwrap_or_else(|| (self.local.clone(), false));
        let page = self.page.as_ref().map(|(_, p)| p);
        json!({"sort": st.sort.map(|c| json!({"column": c, "ascending": !st.desc})), "colored": st.table_colored, "page": st.page,
               "pages": page.map(|p| p["pages"].clone()), "rows": page.map(|p| p["rows"].clone()),
               "first": page.and_then(|p| p["cells"].get(0).cloned()), "selectedOnly": st.table_selected_only, "core": popout})
    }
}

// ---------- YAML ----------

/// JSON shown as YAML ([`super::yaml`]), every line in view at a time so a large value scrolls.
#[derive(Default)]
pub struct Yaml {
    key: String,
    value: Option<Value>,
    lines: Vec<String>,
}

impl Viewer for Yaml {
    fn sync(&mut self, _: &egui::Context, v: &ViewInput<'_>) {
        let key = crate::media::key_of(v.display);
        // the full value may arrive after the display
        if key != self.key || v.display.value != self.value || (self.lines.is_empty() && v.full.is_some()) {
            self.key = key;
            self.value = v.display.value.clone();
            self.lines = json_of(v).map(|j| super::yaml::to_yaml(&j).lines().map(str::to_owned).collect()).unwrap_or_default();
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, max: egui::Vec2, tokens: &Tokens) {
        if self.lines.is_empty() {
            return super::preview_default(ui, v, max, tokens);
        }
        ui.set_max_width(max.x);
        let shown = ((max.y / 14.0) as usize).clamp(1, 12);
        for line in self.lines.iter().take(shown) {
            ui.add(egui::Label::new(egui::RichText::new(line).monospace().small().color(tokens.text)).truncate());
        }
        if self.lines.len() > shown {
            dim(ui, format!("… {} more lines", self.lines.len() - shown), tokens);
        }
    }

    fn full(&mut self, ui: &mut egui::Ui, _: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        if self.lines.is_empty() {
            dim(ui, "not JSON", tokens);
            return Vec::new();
        }
        if ui.small_button("Copy").on_hover_text("Copy this YAML").clicked() {
            ui.ctx().copy_text(self.lines.join("\n"));
        }
        let row = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::ScrollArea::both().id_salt("viewer-yaml").auto_shrink([false, false]).show_rows(ui, row, self.lines.len(), |ui, rows| {
            for line in self.lines.get(rows).unwrap_or_default() {
                ui.add(egui::Label::new(egui::RichText::new(line).monospace().color(tokens.text)).extend());
            }
        });
        Vec::new()
    }

    fn inspect(&self) -> Value {
        json!({"lines": self.lines.len(), "first": self.lines.first()})
    }
}

// ---------- tree ----------

/// JSON as an outline, with each object's and list's size: the members open and their children
/// are the core's ([`plumcraft_editor_core::viewers::tree_page`]). In a pop-out which members are
/// open is the core's (`viewer.tree {expand, collapse, collapseAll}` by JSON pointer, decision
/// 5A): a click on a member sends it, and what a script opens shows. Where there is no pop-out
/// (the Watched panel) the same state is kept here.
#[derive(Default)]
pub struct Tree {
    raw: bool,
    /// The state where there is no pop-out to keep it.
    local: plumcraft_session::viewer_state::ViewerState,
    /// The port shown (`node.port`): another port's value starts closed.
    port: String,
    /// The members open last drawn, and whether they were a pop-out's (for `ui.inspect`).
    shown: Option<(Vec<String>, bool)>,
}

/// The outline's Collapse All button (tests find it by this label).
pub const COLLAPSE_ALL: &str = "Collapse All";

/// A member's line in the outline: `+ key  {3 keys}` closed, `- key  …` open (the editor's fonts
/// have no downward triangle).
pub fn tree_label(open: bool, key: &str, text: &str) -> String {
    format!("{} {key}  {text}", if open { "-" } else { "+" })
}

/// The children of `at` (open) drawn, and theirs where open; a click on a member asks to open or
/// close it.
fn outline(ui: &mut egui::Ui, nodes: &serde_json::Map<String, Value>, at: &str, budget: &mut usize, asks: &mut Vec<Value>, tokens: &Tokens) {
    let Some(n) = nodes.get(at) else { return };
    for c in n["children"].as_array().into_iter().flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let (key, pointer, text) = (c["key"].as_str().unwrap_or_default(), c["pointer"].as_str().unwrap_or_default(), c["text"].as_str().unwrap_or_default());
        let container = matches!(c["kind"].as_str(), Some("object" | "array")) && c["count"].as_u64().unwrap_or(0) > 0;
        if container {
            let open = nodes.contains_key(pointer);
            let r = ui.add(egui::Button::new(tree_label(open, key, text)).frame(false));
            if r.on_hover_text(format!("viewer.tree {{{}: {pointer:?}}}", if open { "collapse" } else { "expand" })).clicked() {
                asks.push(if open { json!({"collapse": pointer}) } else { json!({"expand": pointer}) });
            }
            if open {
                ui.indent(pointer, |ui| outline(ui, nodes, pointer, budget, asks, tokens));
            }
        } else {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(key).color(tokens.text_dim));
                ui.label(egui::RichText::new(text).monospace().color(tokens.text));
            });
        }
    }
    if let Some(more) = n["more"].as_u64().filter(|m| *m > 0) {
        dim(ui, format!("… {more} more"), tokens);
    }
}

impl Tree {
    /// Where there is no pop-out: `viewer.tree`'s fields applied to the state kept here, as the
    /// core applies them to a pop-out's (closing a member closes what is open inside it).
    fn apply_local(&mut self, p: &Value) {
        let st = &mut self.local;
        if p.get("collapseAll").and_then(Value::as_bool) == Some(true) {
            st.expanded.clear();
            st.expanded.insert(String::new());
        }
        if let Some(c) = p.get("collapse").and_then(Value::as_str) {
            let inside = format!("{c}/");
            st.expanded.retain(|e| e != c && !e.starts_with(&inside));
        }
        if let Some(e) = p.get("expand").and_then(Value::as_str)
            && st.expanded.len() < plumcraft_session::viewer_state::MAX_EXPANDED
        {
            st.expanded.insert(e.to_owned());
        }
    }
}

impl Viewer for Tree {
    fn sync(&mut self, _: &egui::Context, v: &ViewInput<'_>) {
        let port = format!("{}.{}", v.display.node, v.display.port);
        if port != self.port {
            self.local = Default::default();
            self.port = port;
        }
    }

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        let Some(j) = json_of(v) else {
            dim(ui, "not JSON", tokens);
            return Vec::new();
        };
        let popout = v.state.is_some();
        let st = v.state.cloned().unwrap_or_else(|| self.local.clone());
        let page = plumcraft_editor_core::viewers::tree_page(&j, &st);
        let nodes = page["nodes"].as_object().cloned().unwrap_or_default();
        self.shown = Some((nodes.keys().cloned().collect(), popout));
        let mut asks: Vec<Value> = Vec::new();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.raw, "Raw JSON");
            if ui.add_enabled(st.expanded.len() > 1, egui::Button::new(COLLAPSE_ALL)).on_hover_text("viewer.tree {collapseAll: true}").clicked() {
                asks.push(json!({"collapseAll": true}));
            }
        });
        egui::ScrollArea::both().id_salt("viewer-tree").auto_shrink([false, false]).show(ui, |ui| {
            if self.raw {
                let text = serde_json::to_string_pretty(&j).unwrap_or_default();
                ui.label(egui::RichText::new(text).monospace());
                return;
            }
            let root = page["root"]["text"].as_str().unwrap_or_default();
            let container = matches!(page["root"]["kind"].as_str(), Some("object" | "array"));
            if !container {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("value").color(tokens.text_dim));
                    ui.label(egui::RichText::new(root).monospace().color(tokens.text));
                });
                return;
            }
            let open = nodes.contains_key("");
            let r = ui.add(egui::Button::new(tree_label(open, "value", root)).frame(false));
            if r.on_hover_text(format!("viewer.tree {{{}: \"\"}}", if open { "collapse" } else { "expand" })).clicked() {
                asks.push(if open { json!({"collapse": ""}) } else { json!({"expand": ""}) });
            }
            if open {
                let mut budget = MAX_TREE_NODES;
                ui.indent("tree-root", |ui| outline(ui, &nodes, "", &mut budget, &mut asks, tokens));
                if budget == 0 {
                    dim(ui, format!("(the first {MAX_TREE_NODES} entries)"), tokens);
                }
            }
        });
        if popout {
            return asks.into_iter().map(|p| ("viewer.tree", p)).collect();
        }
        for p in asks {
            self.apply_local(&p);
        }
        Vec::new()
    }

    fn inspect(&self) -> Value {
        let (open, popout) = self.shown.clone().unwrap_or_default();
        json!({"raw": self.raw, "expanded": open, "core": popout})
    }
}

// ---------- a list's items ----------

/// A list's items as a grid of their thumbnails and labels; a click shows that item.
pub struct Items;

/// A cell's content width, and all it takes with its frame and the gap.
const ITEM_INNER: f32 = 132.0;
const ITEM_W: f32 = 154.0;

impl Viewer for Items {
    fn sync(&mut self, _: &egui::Context, _: &ViewInput<'_>) {}

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        let mut asks = Vec::new();
        let d = v.display;
        ui.label(egui::RichText::new(format!("{} items", d.items)).small().color(tokens.text_faint));
        egui::ScrollArea::vertical().id_salt("viewer-items").auto_shrink([false, false]).show(ui, |ui| {
            // Rows of whole cells that fit: a wrapped row would widen the panel, not wrap, in here.
            let columns = ((ui.available_width() / ITEM_W).floor() as usize).max(1);
            for (row, chunk) in d.sheet.chunks(columns).enumerate() {
                ui.horizontal(|ui| {
                    for (k, c) in chunk.iter().enumerate() {
                        let j = row * columns + k;
                        let on = j as i64 == d.index;
                        let frame = egui::Frame::group(ui.style()).fill(if on { tokens.highlight.gamma_multiply(0.25) } else { tokens.panel });
                        let r = frame
                            .show(ui, |ui| {
                                ui.set_width(ITEM_INNER);
                                ui.vertical(|ui| {
                                    match v.sheet.get(j).and_then(Option::as_ref) {
                                        Some(t) => fitted_image(ui, t, egui::vec2(ITEM_INNER - 8.0, 90.0)),
                                        None => {
                                            ui.label(egui::RichText::new(&c.summary).small().color(tokens.text_dim));
                                        }
                                    }
                                    let label = if c.label.is_empty() { format!("{}", j + 1) } else { c.label.clone() };
                                    ui.label(egui::RichText::new(label).small().color(tokens.text));
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        if r.on_hover_text(&c.summary).clicked() {
                            // from the sheet, a click shows that item alone
                            if v.sheet.iter().any(Option::is_some) {
                                asks.push(("viewer.sheet", json!({"on": false, "index": j})));
                            } else if !on {
                                asks.push(("run.item", json!({"index": j})));
                            }
                        }
                    }
                });
            }
            if (d.sheet.len() as u64) < d.items {
                dim(ui, format!("… and {} more", d.items - d.sheet.len() as u64), tokens);
            }
        });
        asks
    }
}

// ---------- bytes ----------

/// Raw bytes: offset, 16 bytes in hex, and their ASCII.
pub struct Hex;

/// One hex line: offset, bytes, ASCII.
pub fn hex_line(offset: usize, bytes: &[u8]) -> String {
    let hex: Vec<String> = (0..16).map(|i| bytes.get(i).map_or_else(|| "  ".to_owned(), |b| format!("{b:02x}"))).collect();
    let ascii: String = bytes.iter().map(|b| if b.is_ascii_graphic() || *b == b' ' { *b as char } else { '.' }).collect();
    format!("{offset:08x}  {}  {}  {ascii}", hex[..8].join(" "), hex[8..].join(" "))
}

impl Viewer for Hex {
    fn sync(&mut self, _: &egui::Context, _: &ViewInput<'_>) {}

    fn full(&mut self, ui: &mut egui::Ui, v: &ViewInput<'_>, tokens: &Tokens) -> Vec<Action> {
        let Some(b) = v.full else {
            dim(ui, if v.missing { "the bytes are gone (reaped); rerun to publish them" } else { "the bytes aren't here" }, tokens);
            return Vec::new();
        };
        let bytes = b.bytes.get(..b.bytes.len().min(MAX_HEX_BYTES)).unwrap_or_default();
        ui.label(egui::RichText::new(format!("{} bytes · {} {:?}", b.bytes.len(), b.dtype, b.shape)).small().color(tokens.text_faint));
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
        let lines = bytes.len().div_ceil(16);
        egui::ScrollArea::both().id_salt("viewer-hex").auto_shrink([false, false]).show_rows(ui, row_h, lines, |ui, range| {
            for i in range {
                let chunk = bytes.get(i * 16..((i + 1) * 16).min(bytes.len())).unwrap_or_default();
                ui.label(egui::RichText::new(hex_line(i * 16, chunk)).monospace().color(tokens.text));
            }
        });
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows show as a table: an all-text first row names the columns; otherwise c1, c2, ….
    #[test]
    fn json_shows_as_yaml_first_with_the_tree_beside_it() {
        use plumcraft_proto::catalogue::Media;
        let d = {
            let mut x = plumcraft_proto::display::Display::default();
            x.media = Media::Tree;
            x.value = Some(json!({"name": "corgi", "toys": ["ball"]}));
            x
        };
        let kinds: Vec<&str> = super::super::kinds_for(&d).iter().map(|k| k.id).collect();
        assert_eq!(kinds[..2], ["yaml", "tree"], "{kinds:?}");
        let rows = {
            let mut x = plumcraft_proto::display::Display::default();
            x.media = Media::Tree;
            x.value = Some(json!([["a", "b"], [1, 2]]));
            x
        };
        assert_eq!(super::super::kinds_for(&rows)[0].id, "table.grid", "rows are a table");
        fn input(display: &plumcraft_proto::display::Display) -> ViewInput<'_> {
            ViewInput {
                display,
                full: None,
                missing: false,
                rendition: None,
                pictures: &[],
                sheet: &[],
                offered_views: &[],
                tools: Default::default(),
                channel: None,
                grid_col: None,
                chart: None,
                chart_range: Default::default(),
                selection: None,
                histogram: None,
                state: None,
            }
        }
        let mut view = Yaml::default();
        view.sync(&egui::Context::default(), &input(&d));
        assert_eq!(view.lines, ["name: corgi", "toys:", "  - ball"]);
        let changed = {
            let mut x = d.clone();
            x.value = Some(json!({"name": "heron"}));
            x
        };
        view.sync(&egui::Context::default(), &input(&changed));
        assert_eq!(view.lines, ["name: heron"], "a new value with the same summary still redraws");
    }

    #[test]
    fn rows_read_as_tables() {
        let t = as_table(json!([["letter", "count"], ["a", 3], ["b", 1]])).unwrap();
        assert_eq!(t, json!({"columns": [{"name": "letter", "values": ["a", "b"]}, {"name": "count", "values": [3, 1]}]}));
        let t = as_table(json!([[0.5, 2], [1.5]])).unwrap();
        assert_eq!(t["columns"][1], json!({"name": "c2", "values": [2, null]}));
        assert_eq!(as_table(json!([["just", "names"]])).unwrap()["columns"][0]["name"], "c1", "one row: data, not a header");
        assert!(as_table(json!([1, 2])).is_none() && as_table(json!([])).is_none() && as_table(json!({"a": 1})).is_none());
        let table = json!({"columns": []});
        assert_eq!(as_table(table.clone()), Some(table));
    }

    #[test]
    fn hex_lines_pad_and_hide_control_bytes() {
        let short = hex_line(16, b"AB\n");
        assert!(short.starts_with("00000010  41 42 0a   ") && short.ends_with("  AB."), "{short:?}");
        // a short line pads its hex to the full width; only the ASCII column is shorter
        let full = hex_line(0, &[b'x'; 16]);
        assert_eq!(full.len() - short.len(), 16 - 3);
        assert_eq!(hex_line(0, &[0u8; 16]).len(), hex_line(0, &[]).len() + 16);
    }

    #[test]
    fn heat_runs_from_the_panel_to_the_chart_colour() {
        let t = crate::theme::DEFAULT;
        assert_eq!(heat(&t, 0.0), egui::Color32::from_rgb(t.panel.r(), t.panel.g(), t.panel.b()));
        assert_eq!(heat(&t, 1.0), egui::Color32::from_rgb(t.chart.r(), t.chart.g(), t.chart.b()));
        assert_eq!(heat(&t, f64::NAN), heat(&t, 0.0));
    }
}
