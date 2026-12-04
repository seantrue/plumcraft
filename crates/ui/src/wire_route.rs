//! Wires with bend points (`Wire.via`): drawn as a smooth curve through them, and edited on
//! the canvas. Lifted from the research software (`crates/ui-egui/src/wire_route.rs`).
//!
//! egui-snarl draws a wire from pin to pin and can't route one, so a wire with bend points
//! isn't given to it. The canvas draws it instead, under the nodes (through snarl's
//! background painter), and hit-tests it for clicks, hovers and the wire menu.
//!
//! **The curve:** a Catmull-Rom spline through the output pin, the bend points and the input
//! pin, drawn as cubic Béziers. It leaves the output and enters the input horizontally, as
//! snarl's wires do. Its geometry is the core's ([`plumcraft_editor_core::wire_path`], stage N1).
//!
//! **Editing:**
//! - right-click a wire › Add Bend Point (at the click);
//! - drag a bend point to move it;
//! - double-click one to remove it;
//! - right-click › Route Automatically removes them all; Make Right-Angled squares them (B155);
//! - drag a right-angled route's inner corner, or a leg between two of them, as the core's
//!   gesture does (B155): an automatic route's corners become the wire's own bend points. Where
//!   the corners are is the core's (its geometry snapshot, from what this canvas measured), and so
//!   is the drag's arithmetic ([`wire_path::route_drag`]); only the hold is this canvas's.
//!
//! Bend points show as small dots only while the wire or a point is under the pointer, while the
//! wire has an end on a selected node, or while it is being bent (B158); they can be taken where
//! they don't show.
//!
//! Each edit is one `wire.route`: one undo step, and nothing goes stale.

use egui::{Color32, Pos2, Vec2};
use egui_snarl::{InPinId, OutPinId};
use plumcraft_graph::{Graph, PortRef};
use plumcraft_proto::catalogue::SchemaReply;
use serde_json::json;

use plumcraft_editor_core::wire_path;

use crate::canvas::{Action, Canvas};
use crate::plain::{ToCore, ToEgui};
use crate::run_view::PinKey;
/// A bend point's reach (where a press takes it), in screen points.
pub const HANDLE: f32 = 5.0;

/// A bend point's dot, where it shows (B158: small, as on the Mac).
pub const DOT: f32 = 3.0;

/// A wire the canvas draws itself: its pins in the snarl, its ports, its bend points, its colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Routed {
    pub out: OutPinId,
    pub inp: InPinId,
    pub from: PortRef,
    pub to: PortRef,
    pub via: Vec<[i32; 2]>,
    pub color: Color32,
}

/// A bend point being dragged: the wire, the point, and the bend points as they are now.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteDrag {
    pub to: PortRef,
    pub index: usize,
    pub via: Vec<[i32; 2]>,
    /// A right-angled route's corner (`Some(false)`) or leg (`Some(true)`) being dragged (B155),
    /// with the route's corners between its pins as they were (`base`) and the drag so far
    /// (graph units); `None` for a bend point.
    pub leg: Option<bool>,
    pub base: Vec<[i32; 2]>,
    pub moved: Vec2,
}

/// Where a right-angled route can be taken hold of (B155): an inner corner, or a leg between two.
#[derive(Debug, Clone, PartialEq)]
struct Hold {
    to: PortRef,
    /// The route's corners between its pins, as bend points.
    base: Vec<[i32; 2]>,
    index: usize,
    leg: bool,
    /// On screen: the corner's point, or the leg's two ends.
    a: Pos2,
    b: Pos2,
}

/// The colour of a wire from `from`: its output's wire type, as snarl colours pins.
pub fn wire_color(graph: &Graph, catalog: &SchemaReply, from: &PortRef, fallback: Color32) -> Color32 {
    graph
        .node(&from.node)
        .and_then(|n| catalog.node(&n.kind))
        .and_then(|d| d.output(&from.port))
        .and_then(|p| catalog.wire_type(&p.ty))
        .and_then(|w| w.color.as_deref())
        .and_then(crate::theme::parse_hex)
        .unwrap_or(fallback)
}

/// The smooth curve through `points` (pin, bend points, pin), sampled
/// ([`plumcraft_editor_core::wire_path::smooth_path`], in egui's points).
pub fn smooth_path(points: &[Pos2]) -> Vec<Pos2> {
    let core: Vec<_> = points.iter().map(|p| p.to_core()).collect();
    wire_path::smooth_path(&core).into_iter().map(ToEgui::to_egui).collect()
}

/// The distance from `p` to a sampled path.
pub fn path_distance(path: &[Pos2], p: Pos2) -> f32 {
    let core: Vec<_> = path.iter().map(|p| p.to_core()).collect();
    wire_path::path_distance(&core, p.to_core())
}

/// Where a new bend point at `q` goes among `via` (wire from `a` to `b`): before the first
/// control point after the closest stretch of the curve.
pub fn insert_index(a: Pos2, via: &[[i32; 2]], b: Pos2, q: Pos2) -> usize {
    wire_path::insert_index(a.to_core(), via, b.to_core(), q.to_core())
}

fn as_pos(v: &[i32; 2]) -> Pos2 {
    wire_path::as_point(v).to_egui()
}

impl Canvas {
    /// The bend points a routed wire shows: being dragged, or as the graph has them.
    fn shown_via<'a>(&'a self, r: &'a Routed) -> &'a [[i32; 2]] {
        match &self.route_drag {
            Some(d) if d.to == r.to => &d.via,
            _ => &r.via,
        }
    }

    /// Each routed wire's curve (graph coordinates) and colour, from where its pins were drawn.
    pub(crate) fn routed_paths(&self) -> Vec<(usize, Vec<Pos2>, Color32)> {
        let pins = self.pins.borrow();
        self.routed
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let (a, b) = (*pins.get(&PinKey::Out(r.out))?, *pins.get(&PinKey::In(r.inp))?);
                let via = self.shown_via(r);
                // bend points that line up are a right-angled route (B155): its straight legs, as
                // the core draws it for the native shells (here with square corners)
                if let Some(c) = wire_path::orthogonal_corners(a.to_core(), b.to_core(), via) {
                    return Some((i, c.into_iter().map(ToEgui::to_egui).collect(), r.color));
                }
                let mut points = vec![a];
                points.extend(via.iter().map(as_pos));
                points.push(b);
                Some((i, smooth_path(&points), r.color))
            })
            .collect()
    }

    /// Every wire the canvas draws itself rather than snarl, with its ports, its curve (graph
    /// coordinates) and its colour: those with bend points, and those the core routes backward
    /// round the faces ([`crate::shown`], N4 slice 4).
    pub(crate) fn drawn_paths(&self) -> Vec<(PortRef, PortRef, Vec<Pos2>, Color32)> {
        let mut out: Vec<_> =
            self.routed_paths().into_iter().filter_map(|(i, path, color)| self.routed.get(i).map(|r| (r.from.clone(), r.to.clone(), path, color))).collect();
        out.extend(self.backward.iter().map(|b| (b.from.clone(), b.to.clone(), b.path.clone(), b.color)));
        // an automatic route being dragged (B155) is drawn as the bend points it would have
        if let Some(d) = self.route_drag.as_ref().filter(|d| d.leg.is_some())
            && let Some(entry) = out.iter_mut().find(|(_, to, ..)| to == &d.to)
            && let Some((a, b)) = self.wire_ends(&d.to)
            && let Some(c) = wire_path::orthogonal_corners(a.to_core(), b.to_core(), &d.via)
        {
            entry.2 = c.into_iter().map(ToEgui::to_egui).collect();
        }
        out
    }

    /// The pins (graph coordinates) of a wire the canvas draws, by its input.
    fn wire_ends(&self, to: &PortRef) -> Option<(Pos2, Pos2)> {
        let pins = self.pins.borrow();
        if let Some(r) = self.routed.iter().find(|r| &r.to == to) {
            return Some((*pins.get(&PinKey::Out(r.out))?, *pins.get(&PinKey::In(r.inp))?));
        }
        let w = self.geometry.wire_by_id(&format!("{}.{}", to.node.0, to.port))?;
        let (a, b) = w.ends?;
        Some((a.to_egui(), b.to_egui()))
    }

    /// The places a right-angled route can be taken hold of, on screen (B155): each wire the canvas
    /// draws whose route the core has corners for, its inner corners (not where a bend point is:
    /// that is the bend point's) and the legs between them (not the legs at the pins).
    /// Where a right-angled route can be taken hold of, on screen, by the wire's input: the
    /// index (a corner, or the leg from that corner), whether it is a leg, and its middle (tests
    /// and the control channel press it).
    pub fn route_holds(&self) -> Vec<(PortRef, usize, bool, Pos2)> {
        self.holds().into_iter().map(|h| (h.to, h.index, h.leg, h.a.lerp(h.b, 0.5))).collect()
    }

    fn holds(&self) -> Vec<Hold> {
        let t = self.to_global;
        let mut out = Vec::new();
        for (_, to, ..) in self.drawn_paths() {
            let Some(w) = self.geometry.wire_by_id(&format!("{}.{}", to.node.0, to.port)) else { continue };
            let n = w.corners.len();
            if n < 4 {
                continue;
            }
            let base: Vec<[i32; 2]> = w.corners[1..n - 1].iter().map(|c| [c.x.round() as i32, c.y.round() as i32]).collect();
            let at = |k: usize| t * w.corners[k].to_egui();
            for k in 1..n - 2 {
                out.push(Hold { to: to.clone(), base: base.clone(), index: k - 1, leg: true, a: at(k), b: at(k + 1) });
            }
            for k in 1..n - 1 {
                let c = w.corners[k];
                if w.via.iter().any(|v| wire_path::as_point(v).distance(c) < 1.0) {
                    continue;
                }
                out.push(Hold { to: to.clone(), base: base.clone(), index: k - 1, leg: false, a: at(k), b: at(k) });
            }
        }
        out
    }

    /// The wire the canvas draws itself under a screen position (within a few screen points),
    /// if any: one with bend points, or one routed backward.
    pub fn routed_at(&self, screen: Pos2) -> Option<(PortRef, PortRef)> {
        let scale = self.to_global.scaling.max(0.05);
        let p = self.to_global.inverse() * screen;
        self.drawn_paths()
            .into_iter()
            .map(|(from, to, path, _)| (from, to, path_distance(&path, p) * scale))
            .filter(|(.., d)| *d <= crate::canvas::WIRE_HIT)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(from, to, _)| (from, to))
    }

    /// The midpoints on screen of the wires the canvas draws itself, with their ports.
    pub(crate) fn routed_midpoints(&self) -> Vec<(Pos2, PortRef, PortRef)> {
        self.drawn_paths().into_iter().filter_map(|(from, to, path, _)| Some((self.to_global * *path.get(path.len() / 2)?, from, to))).collect()
    }

    /// The point `t` (0 to 1) of the way along the wire into `to` the canvas draws itself (bent,
    /// or routed backward), on screen (tests and the control channel click it).
    pub fn routed_point(&self, to: &PortRef, t: f32) -> Option<Pos2> {
        let (.., path, _) = self.drawn_paths().into_iter().find(|(_, x, ..)| x == to)?;
        let k = ((path.len().saturating_sub(1)) as f32 * t.clamp(0.0, 1.0)).round() as usize;
        Some(self.to_global * *path.get(k)?)
    }

    /// Whether a screen position is on a bend point's handle (a click there is the handle's,
    /// not the wire's).
    pub fn on_bend_handle(&self, screen: Pos2) -> bool {
        self.bend_points().iter().any(|(_, _, p)| p.distance(screen) <= HANDLE + 3.0)
    }

    /// Each bend point's place on screen, by the wire's input (tests and the control channel).
    pub fn bend_points(&self) -> Vec<(PortRef, usize, Pos2)> {
        self.routed
            .iter()
            .flat_map(|r| self.shown_via(r).iter().enumerate().map(|(k, v)| (r.to.clone(), k, self.to_global * as_pos(v))).collect::<Vec<_>>())
            .collect()
    }

    /// The bend points the wire into `to` would have with one added at `screen`.
    pub(crate) fn via_with_point(&self, graph: &Graph, to: &PortRef, screen: Pos2) -> Option<Vec<[i32; 2]>> {
        let q = self.to_global.inverse() * screen;
        let new = [q.x.round() as i32, q.y.round() as i32];
        let via = graph.wire_into(to)?.via.clone();
        let mut out = via.clone();
        match self.routed.iter().find(|r| &r.to == to) {
            Some(r) => {
                let pins = self.pins.borrow();
                let (a, b) = (*pins.get(&PinKey::Out(r.out))?, *pins.get(&PinKey::In(r.inp))?);
                out.insert(insert_index(a, &via, b, q), new);
            }
            None => out.push(new),
        }
        Some(out)
    }

    /// The right-angled routes' corners and legs, held and dragged (B155): nothing is drawn on
    /// them (as on the Mac); the pointer shows they can be moved. The drag's end is one
    /// `wire.route`, the bend points [`wire_path::route_drag`] makes of the route's corners.
    fn hold_overlay(&mut self, ctx: &egui::Context) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.route_drag.as_ref().is_some_and(|d| d.leg.is_none()) {
            return actions;
        }
        let scale = self.to_global.scaling.max(0.05);
        for h in self.holds() {
            // a corner's square, or a leg's band less its ends (the corners' own)
            let reach = HANDLE + 3.0;
            let rect = if h.leg {
                let r = egui::Rect::from_two_pos(h.a, h.b);
                let along_x = (h.a.y - h.b.y).abs() < 0.5;
                let r = if along_x { r.expand2(Vec2::new(-reach, 4.0)) } else { r.expand2(Vec2::new(4.0, -reach)) };
                if r.width() <= 0.0 || r.height() <= 0.0 {
                    continue;
                }
                r
            } else {
                egui::Rect::from_center_size(h.a, Vec2::splat(2.0 * reach))
            };
            if !self.rect.intersects(rect) {
                continue;
            }
            let id = egui::Id::new(("plumcraft-route-hold", h.to.node.0.as_str(), h.to.port.as_str(), h.index, h.leg));
            let resp = egui::Area::new(id)
                .order(egui::Order::Middle)
                .constrain(false)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    let (resp, _) = ui.allocate_painter(rect.size(), egui::Sense::drag());
                    let cursor = match (h.leg, (h.a.y - h.b.y).abs() < 0.5) {
                        (false, _) => egui::CursorIcon::Move,
                        (true, true) => egui::CursorIcon::ResizeVertical,
                        (true, false) => egui::CursorIcon::ResizeHorizontal,
                    };
                    resp.on_hover_cursor(cursor).on_hover_text(if h.leg {
                        "Drag to move this part of the wire"
                    } else {
                        "Drag to move this corner of the wire"
                    })
                })
                .inner;
            if resp.dragged() {
                let d = resp.drag_delta() / scale;
                let drag = self.route_drag.get_or_insert_with(|| RouteDrag {
                    to: h.to.clone(),
                    index: h.index,
                    via: h.base.clone(),
                    leg: Some(h.leg),
                    base: h.base.clone(),
                    moved: Vec2::ZERO,
                });
                if drag.to == h.to && drag.leg == Some(h.leg) && drag.index == h.index {
                    drag.moved += d;
                    drag.via = wire_path::route_drag(&drag.base, drag.index, h.leg, drag.moved.x, drag.moved.y);
                    ctx.request_repaint();
                }
            }
            if resp.drag_stopped()
                && let Some(drag) = self.route_drag.take_if(|d| d.to == h.to && d.leg == Some(h.leg) && d.index == h.index)
                && drag.moved != Vec2::ZERO
            {
                actions.push(("wire.route", json!({"to": drag.to, "via": drag.via})));
            }
        }
        actions
    }

    /// Bend point handles: drag to move, double-click to remove. Also a right-click on a
    /// routed wire opens the wire menu. Returns the commands.
    pub(crate) fn route_overlay(&mut self, ctx: &egui::Context) -> Vec<Action> {
        let mut actions = Vec::new();
        let t = self.to_global;
        let routed = self.routed.clone();
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let selected = self.selection();
        self.dots_shown.clear();
        for r in &routed {
            let via = self.shown_via(r).to_vec();
            // B158: a wire's dots show while it or one of its points is under the pointer, while
            // an end is on a selected node, or while it is being bent
            let shown = self.route_drag.as_ref().is_some_and(|d| d.to == r.to)
                || self.hover_wire.as_ref().is_some_and(|(_, to, _)| to.as_ref() == Some(&r.to))
                || pointer.is_some_and(|p| via.iter().any(|v| (t * as_pos(v)).distance(p) <= HANDLE + 3.0))
                || selected.iter().any(|n| *n == r.from.node || *n == r.to.node);
            if shown {
                self.dots_shown.push(r.to.clone());
            }
            for (k, v) in via.iter().enumerate() {
                let screen = t * as_pos(v);
                if !self.rect.contains(screen) {
                    continue;
                }
                let id = egui::Id::new(("plumcraft-bend", r.to.node.0.as_str(), r.to.port.as_str(), k));
                let area = egui::Area::new(id).order(egui::Order::Middle).constrain(false).fixed_pos(screen - Vec2::splat(HANDLE + 2.0));
                let resp = area
                    .show(ctx, |ui| {
                        let (resp, painter) = ui.allocate_painter(Vec2::splat(2.0 * HANDLE + 4.0), egui::Sense::click_and_drag());
                        let hot = resp.hovered() || resp.dragged();
                        if shown || hot {
                            painter.circle(
                                resp.rect.center(),
                                if hot { DOT + 1.5 } else { DOT },
                                r.color,
                                egui::Stroke::new(1.0, Color32::from_black_alpha(160)),
                            );
                        }
                        resp.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to bend the wire; double-click to remove the point")
                    })
                    .inner;
                if resp.dragged() {
                    let d = resp.drag_delta() / t.scaling;
                    let drag = self.route_drag.get_or_insert_with(|| RouteDrag {
                        to: r.to.clone(),
                        index: k,
                        via: via.clone(),
                        leg: None,
                        base: Vec::new(),
                        moved: Vec2::ZERO,
                    });
                    if let Some(p) = drag.via.get_mut(drag.index) {
                        let moved = as_pos(p) + d;
                        *p = [moved.x.round() as i32, moved.y.round() as i32];
                    }
                }
                if resp.drag_stopped()
                    && let Some(drag) = self.route_drag.take()
                {
                    actions.push(("wire.route", json!({"to": drag.to, "via": drag.via})));
                }
                // (a double click removes the point: the core's double tap on a bend, sent with the
                // canvas's clicks, crate::edit_view)
            }
        }
        actions.extend(self.hold_overlay(ctx));
        // a right-click on a routed wire: the wire menu (snarl doesn't know these wires)
        if self.palette.is_none()
            && self.wire_menu.is_none()
            && let Some(p) = ctx.input(|i| if i.pointer.secondary_clicked() { i.pointer.interact_pos() } else { None })
            && self.rect.contains(p)
            && !self.over_node(p)
            && !self.over_net_tag(p)
            && let Some((from, to)) = self.routed_at(p)
        {
            self.wire_menu = Some(crate::canvas::WireMenu { screen_pos: p, from, to, fresh: true });
        }
        actions
    }
}
