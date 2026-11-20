//! Touch gestures: on an iPad (or any touch screen) every hot key and every right-click has a
//! gesture. egui turns the first finger into a mouse; this recognises what a finger means
//! before egui sees it ([`TouchGestures::filter`], from eframe's `raw_input_hook`):
//!
//! | Gesture | Means | As |
//! |---|---|---|
//! | Long press (one finger, still, [`LONG_PRESS_S`]) | Right-click there: on empty canvas the node palette (search, Tab), on a node its menu, on a wire its menu | A secondary click |
//! | Double tap on empty canvas | Fit (F) | [`Gesture::DoubleTap`] |
//! | Two-finger tap | Undo (⌘Z) | [`Gesture::Undo`] |
//! | Three-finger tap | Redo (⇧⌘Z) | [`Gesture::Redo`] |
//! | Two-finger double tap | Tidy | [`Gesture::Tidy`] |
//!
//! A finger's press is held back until it is clearly a tap, a drag or a long press: a drag
//! starts once it moves [`TAP_MOVE`] points, a tap when it lifts, and a long press becomes a
//! right-click at the place it began, after which nothing more of that touch reaches egui (so
//! it is never also a tap or a drag). A mouse or trackpad is untouched: only touches are read.
//! Delete, Select All, Copy and Paste are in the long press's node menu and the Edit menu; Esc's
//! jobs are a tap outside (menus, the palette) and the status bar's Cancel (a run).

use std::collections::HashMap;

use egui::{Event, Modifiers, PointerButton, Pos2, TouchPhase};

/// How long a still finger is held before it is a long press (UIKit's default).
pub const LONG_PRESS_S: f64 = 0.5;
/// How far a finger may move and still be a tap or a long press, in points.
pub const TAP_MOVE: f32 = 10.0;
/// The longest a multi-finger tap may last.
pub const TAP_S: f64 = 0.35;
/// The most time between the two taps of a double tap.
pub const DOUBLE_S: f64 = 0.35;
/// How far apart a double tap's taps may be, in points.
pub const DOUBLE_DIST: f32 = 40.0;

/// What a gesture asks the editor for (a long press is a secondary click, not one of these).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    Undo,
    Redo,
    Tidy,
    /// Two quick taps of one finger at this point: Fit when on empty canvas.
    DoubleTap(Pos2),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// Its press is held back: a tap, a drag or a long press, not known yet.
    Deciding,
    /// A tap or a drag: its events go to egui as they come.
    Passing,
    /// A long press (or one finger of several): nothing more of it reaches egui.
    Swallowing,
}

/// The finger egui treats as the mouse.
#[derive(Debug)]
struct PointerTouch {
    id: u64,
    t0: f64,
    pos0: Pos2,
    phase: Phase,
    held: Vec<Event>,
    /// Its finger has lifted; its last emulated events are still to come.
    ended: bool,
}

/// Several fingers down at once.
#[derive(Debug)]
struct Multi {
    t0: f64,
    most: usize,
    moved: bool,
}

/// What [`TouchGestures::filter`] made of a frame's events.
#[derive(Debug, Default)]
pub struct Filtered {
    /// The events egui should see.
    pub events: Vec<Event>,
    /// The gestures recognised.
    pub gestures: Vec<Gesture>,
    /// Ask for a frame after this many seconds (a long press or a double tap is pending).
    pub wake_in: Option<f64>,
}

/// The touch-gesture recogniser. One per window.
#[derive(Debug, Default)]
pub struct TouchGestures {
    fingers: HashMap<u64, (Pos2, bool)>,
    pointer: Option<PointerTouch>,
    multi: Option<Multi>,
    /// The last two-finger tap, waiting to see whether a second makes it a double tap.
    two_tap: Option<f64>,
    /// The last one-finger tap: when and where.
    last_tap: Option<(f64, Pos2)>,
}

fn is_pointer_event(e: &Event) -> bool {
    matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::PointerButton { button: PointerButton::Primary, .. })
}

impl TouchGestures {
    /// Read a frame's raw events at time `now` (seconds, monotonic): what egui should see, and
    /// what was recognised.
    pub fn filter(&mut self, now: f64, events: Vec<Event>) -> Filtered {
        let mut out = Filtered::default();
        for e in events {
            match &e {
                Event::Touch { id, phase, pos, .. } => {
                    let (id, pos, phase) = (id.0, *pos, *phase);
                    out.events.push(e.clone());
                    self.touch(now, id, phase, pos, &mut out);
                }
                _ if is_pointer_event(&e) => match self.pointer.as_mut() {
                    Some(p) if p.phase == Phase::Deciding => p.held.push(e),
                    Some(p) if p.phase == Phase::Swallowing => {
                        if matches!(e, Event::PointerGone) && p.ended {
                            self.pointer = None;
                        }
                    }
                    Some(p) => {
                        let gone = matches!(e, Event::PointerGone) && p.ended;
                        out.events.push(e);
                        if gone {
                            self.pointer = None;
                        }
                    }
                    None => out.events.push(e),
                },
                _ => out.events.push(e),
            }
        }
        self.tick(now, &mut out);
        out
    }

    fn touch(&mut self, now: f64, id: u64, phase: TouchPhase, pos: Pos2, out: &mut Filtered) {
        match phase {
            TouchPhase::Start => {
                self.fingers.insert(id, (pos, false));
                if self.fingers.len() == 1 && self.pointer.is_none() {
                    self.pointer = Some(PointerTouch { id, t0: now, pos0: pos, phase: Phase::Deciding, held: Vec::new(), ended: false });
                } else {
                    // several fingers: never a long press; the first goes on as it would have
                    if let Some(p) = self.pointer.as_mut()
                        && p.phase == Phase::Deciding
                    {
                        p.phase = Phase::Passing;
                        out.events.append(&mut p.held);
                    }
                    let n = self.fingers.len();
                    match self.multi.as_mut() {
                        Some(m) => m.most = m.most.max(n),
                        None => self.multi = Some(Multi { t0: now, most: n, moved: false }),
                    }
                }
            }
            TouchPhase::Move => {
                if let Some((start, moved)) = self.fingers.get_mut(&id)
                    && start.distance(pos) > TAP_MOVE
                {
                    *moved = true;
                    if let Some(m) = self.multi.as_mut() {
                        m.moved = true;
                    }
                    // a drag: the held press goes out, then the moves
                    if let Some(p) = self.pointer.as_mut()
                        && p.id == id
                        && p.phase == Phase::Deciding
                    {
                        p.phase = Phase::Passing;
                        out.events.append(&mut p.held);
                    }
                }
            }
            TouchPhase::End | TouchPhase::Cancel => {
                let moved = self.fingers.remove(&id).is_some_and(|(_, m)| m);
                if let Some(p) = self.pointer.as_mut()
                    && p.id == id
                {
                    p.ended = true;
                    if p.phase == Phase::Deciding {
                        // a tap (released before a long press): its press, then its release
                        p.phase = Phase::Passing;
                        out.events.append(&mut p.held);
                        if phase == TouchPhase::End && !moved && self.multi.is_none() {
                            let tap = p.pos0;
                            match self.last_tap {
                                Some((t, at)) if now - t <= DOUBLE_S && at.distance(tap) <= DOUBLE_DIST => {
                                    out.gestures.push(Gesture::DoubleTap(tap));
                                    self.last_tap = None;
                                }
                                _ => self.last_tap = Some((now, tap)),
                            }
                        }
                    }
                }
                if self.fingers.is_empty()
                    && let Some(m) = self.multi.take()
                    && !m.moved
                    && phase == TouchPhase::End
                    && now - m.t0 <= TAP_S
                {
                    match m.most {
                        2 => match self.two_tap.take() {
                            Some(t) if now - t <= DOUBLE_S + TAP_S => out.gestures.push(Gesture::Tidy),
                            _ => self.two_tap = Some(now),
                        },
                        3 => out.gestures.push(Gesture::Redo),
                        _ => {}
                    }
                }
                if self.fingers.is_empty() {
                    self.multi = None;
                }
            }
        }
    }

    /// What time alone decides: a long press, and a two-finger tap that no second one followed.
    fn tick(&mut self, now: f64, out: &mut Filtered) {
        if let Some(p) = self.pointer.as_mut()
            && p.phase == Phase::Deciding
            && !p.ended
        {
            let still = self.fingers.get(&p.id).is_some_and(|(_, moved)| !moved);
            if still && self.fingers.len() == 1 && now - p.t0 >= LONG_PRESS_S {
                // a right-click where the finger went down; the rest of this touch is dropped
                let pos = p.pos0;
                p.held.clear();
                p.phase = Phase::Swallowing;
                out.events.push(Event::PointerMoved(pos));
                out.events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
                out.events.push(Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
                self.last_tap = None;
            } else if still {
                out.wake_in = Some((p.t0 + LONG_PRESS_S - now).max(0.0));
            }
        }
        if let Some(t) = self.two_tap
            && now - t > DOUBLE_S + TAP_S
        {
            self.two_tap = None;
            out.gestures.push(Gesture::Undo);
        } else if let Some(t) = self.two_tap {
            let wait = (t + DOUBLE_S + TAP_S - now).max(0.0) + 0.01;
            out.wake_in = Some(out.wake_in.map_or(wait, |w| w.min(wait)));
        }
    }
}

/// The gesture a command has on a touch screen, shown beside it in the menus there.
pub fn gesture_hint(id: &str) -> Option<&'static str> {
    match id {
        "edit.undo" => Some("2-finger tap"),
        "edit.redo" => Some("3-finger tap"),
        "graph.tidy" => Some("2-finger double tap"),
        "search" => Some("Long press"),
        "fit" => Some("Double tap"),
        _ => None,
    }
}

/// Whether menus show gestures rather than keys (an iOS device).
pub const SHOW_GESTURES: bool = cfg!(target_os = "ios");

/// Room to leave at the left of the menu bar for the window's own controls (iPadOS's close,
/// minimise and resize dots, drawn over the app's top-left corner in every window mode). The
/// plain safe area doesn't include them. Only on an iPad-sized iOS screen; nothing elsewhere.
pub fn window_controls_inset(ctx: &egui::Context) -> f32 {
    if !cfg!(target_os = "ios") {
        return 0.0;
    }
    let r = ctx.content_rect();
    if r.width().min(r.height()) >= 600.0 { WINDOW_CONTROLS_W } else { 0.0 }
}

/// The width the iPadOS window controls take, with their margin, in points.
pub const WINDOW_CONTROLS_W: f32 = 84.0;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{TouchDeviceId, TouchId, pos2};

    fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
        Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None }
    }

    /// What egui-winit sends for a touch of the first finger.
    fn finger(phase: TouchPhase, pos: Pos2) -> Vec<Event> {
        let mut v = vec![touch(1, phase, pos)];
        match phase {
            TouchPhase::Start => {
                v.push(Event::PointerMoved(pos));
                v.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            }
            TouchPhase::Move => v.push(Event::PointerMoved(pos)),
            TouchPhase::End => {
                v.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
                v.push(Event::PointerGone);
            }
            TouchPhase::Cancel => v.push(Event::PointerGone),
        }
        v
    }

    fn buttons(f: &Filtered) -> Vec<(PointerButton, bool)> {
        f.events.iter().filter_map(|e| if let Event::PointerButton { button, pressed, .. } = e { Some((*button, *pressed)) } else { None }).collect()
    }

    #[test]
    fn a_tap_is_a_click_once_the_finger_lifts() {
        let mut g = TouchGestures::default();
        let p = pos2(100.0, 100.0);
        let f = g.filter(0.0, finger(TouchPhase::Start, p));
        assert!(buttons(&f).is_empty(), "the press is held back");
        assert!(f.wake_in.is_some_and(|w| (w - LONG_PRESS_S).abs() < 1e-9));
        let f = g.filter(0.1, finger(TouchPhase::End, p));
        assert_eq!(buttons(&f), vec![(PointerButton::Primary, true), (PointerButton::Primary, false)]);
        assert!(f.gestures.is_empty());
    }

    #[test]
    fn a_long_press_is_a_right_click_and_nothing_else() {
        let mut g = TouchGestures::default();
        let p = pos2(50.0, 60.0);
        g.filter(0.0, finger(TouchPhase::Start, p));
        let f = g.filter(0.3, finger(TouchPhase::Move, pos2(53.0, 61.0)));
        assert!(buttons(&f).is_empty(), "a small move is still a press");
        let f = g.filter(0.55, Vec::new());
        assert_eq!(buttons(&f), vec![(PointerButton::Secondary, true), (PointerButton::Secondary, false)]);
        assert!(f.events.iter().any(|e| matches!(e, Event::PointerButton { pos, .. } if *pos == p)), "where the finger went down");
        let f = g.filter(0.9, finger(TouchPhase::End, p));
        assert!(buttons(&f).is_empty(), "the lift is swallowed: no click, no drag");
        assert!(!f.events.iter().any(|e| matches!(e, Event::PointerGone)));
        // and the next touch starts afresh
        g.filter(1.0, finger(TouchPhase::Start, p));
        assert_eq!(buttons(&g.filter(1.1, finger(TouchPhase::End, p))).len(), 2);
    }

    #[test]
    fn a_drag_goes_out_as_soon_as_it_moves() {
        let mut g = TouchGestures::default();
        g.filter(0.0, finger(TouchPhase::Start, pos2(0.0, 0.0)));
        let f = g.filter(0.05, finger(TouchPhase::Move, pos2(30.0, 0.0)));
        assert_eq!(buttons(&f), vec![(PointerButton::Primary, true)], "the press, then the move");
        assert!(matches!(f.events.last(), Some(Event::PointerMoved(p)) if p.x == 30.0));
        let f = g.filter(1.5, Vec::new());
        assert!(buttons(&f).is_empty(), "never a long press once it moved");
        assert_eq!(buttons(&g.filter(1.6, finger(TouchPhase::End, pos2(30.0, 0.0)))), vec![(PointerButton::Primary, false)]);
    }

    #[test]
    fn two_quick_taps_are_a_double_tap() {
        let mut g = TouchGestures::default();
        let p = pos2(200.0, 200.0);
        g.filter(0.0, finger(TouchPhase::Start, p));
        g.filter(0.08, finger(TouchPhase::End, p));
        g.filter(0.2, finger(TouchPhase::Start, pos2(205.0, 198.0)));
        let f = g.filter(0.28, finger(TouchPhase::End, pos2(205.0, 198.0)));
        assert_eq!(f.gestures, vec![Gesture::DoubleTap(pos2(205.0, 198.0))]);
        // slow, or far apart: not one
        let mut g = TouchGestures::default();
        g.filter(0.0, finger(TouchPhase::Start, p));
        g.filter(0.08, finger(TouchPhase::End, p));
        g.filter(1.0, finger(TouchPhase::Start, p));
        assert!(g.filter(1.05, finger(TouchPhase::End, p)).gestures.is_empty());
    }

    fn multi_tap(g: &mut TouchGestures, t: f64, n: u64) -> Vec<Gesture> {
        let mut out = Vec::new();
        let at = |i: u64| pos2(100.0 + 40.0 * i as f32, 100.0);
        let mut start = finger(TouchPhase::Start, at(0));
        start.extend((1..n).map(|i| touch(i + 1, TouchPhase::Start, at(i))));
        out.extend(g.filter(t, start).gestures);
        let mut end: Vec<Event> = (1..n).map(|i| touch(i + 1, TouchPhase::End, at(i))).collect();
        end.extend(finger(TouchPhase::End, at(0)));
        out.extend(g.filter(t + 0.1, end).gestures);
        out
    }

    #[test]
    fn two_fingers_undo_three_redo_and_two_twice_tidy() {
        let mut g = TouchGestures::default();
        assert!(multi_tap(&mut g, 0.0, 2).is_empty(), "undo waits for a possible second tap");
        assert_eq!(g.filter(1.0, Vec::new()).gestures, vec![Gesture::Undo]);
        assert_eq!(multi_tap(&mut g, 2.0, 3), vec![Gesture::Redo]);
        let mut g = TouchGestures::default();
        multi_tap(&mut g, 0.0, 2);
        assert_eq!(multi_tap(&mut g, 0.3, 2), vec![Gesture::Tidy]);
        assert!(g.filter(2.0, Vec::new()).gestures.is_empty(), "a tidy is not also an undo");
        // two fingers that moved (a pan or a pinch) are no tap
        let mut g = TouchGestures::default();
        g.filter(0.0, vec![touch(1, TouchPhase::Start, pos2(0.0, 0.0)), touch(2, TouchPhase::Start, pos2(50.0, 0.0))]);
        g.filter(0.05, vec![touch(2, TouchPhase::Move, pos2(90.0, 0.0))]);
        g.filter(0.1, vec![touch(1, TouchPhase::End, pos2(0.0, 0.0)), touch(2, TouchPhase::End, pos2(90.0, 0.0))]);
        assert!(g.filter(2.0, Vec::new()).gestures.is_empty());
    }

    #[test]
    fn a_second_finger_ends_the_long_press_and_the_mouse_is_untouched() {
        let mut g = TouchGestures::default();
        g.filter(0.0, finger(TouchPhase::Start, pos2(0.0, 0.0)));
        let f = g.filter(0.1, vec![touch(2, TouchPhase::Start, pos2(80.0, 0.0))]);
        assert_eq!(buttons(&f), vec![(PointerButton::Primary, true)], "the first finger goes on as it would have");
        assert!(buttons(&g.filter(1.0, Vec::new())).is_empty(), "no long press with two fingers");
        // a mouse: everything passes, nothing is recognised
        let mut g = TouchGestures::default();
        let click = vec![
            Event::PointerMoved(pos2(5.0, 5.0)),
            Event::PointerButton { pos: pos2(5.0, 5.0), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        ];
        let f = g.filter(0.0, click.clone());
        assert_eq!(f.events.len(), 2);
        assert!(g.filter(5.0, Vec::new()).events.is_empty());
    }

    #[test]
    fn hostile_touch_streams_never_panic() {
        let mut g = TouchGestures::default();
        let p = pos2(f32::NAN, f32::INFINITY);
        for (t, e) in [
            (0.0, touch(9, TouchPhase::End, p)),
            (0.0, touch(9, TouchPhase::Move, p)),
            (-1.0, touch(1, TouchPhase::Start, p)),
            (f64::NAN, touch(1, TouchPhase::Start, p)),
            (1e300, touch(2, TouchPhase::Cancel, p)),
            (0.0, Event::PointerGone),
        ] {
            let _ = g.filter(t, vec![e]);
        }
        let _ = g.filter(f64::INFINITY, Vec::new());
        assert_eq!(gesture_hint("edit.undo"), Some("2-finger tap"));
        assert_eq!(gesture_hint("nope"), None);
    }
}
