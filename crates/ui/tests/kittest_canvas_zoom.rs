//! Zoom In, Zoom Out and Actual Size, driven through egui_kittest: the keys are the core's
//! `canvas.zoom` (kept as the scene's `view.zoom`), and the canvas zooms about its centre.

mod common;

use egui_kittest::Harness;
use plumcraft_ui::EditorApp;

use common::{add, harness, session};

fn zoom(h: &Harness<'_, EditorApp>) -> f32 {
    h.state().canvas.to_global.scaling
}

/// The graph point under the canvas's centre.
fn centre(h: &Harness<'_, EditorApp>) -> egui::Pos2 {
    let c = &h.state().canvas;
    c.to_global.inverse() * c.rect.center()
}

fn key(h: &mut Harness<'static, EditorApp>, key: egui::Key) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, key);
    h.run_steps(3);
}

#[test]
fn the_zoom_keys_are_the_cores_command_and_zoom_about_the_centre() {
    let mut s = session();
    add(&mut s, "text.upper", 120.0, 200.0);
    add(&mut s, "text.upper", 700.0, 200.0);
    let mut h = harness(EditorApp::new(s));
    h.run_steps(6);
    let (z0, c0) = (zoom(&h), centre(&h));

    key(&mut h, egui::Key::Equals);
    assert!((zoom(&h) - (z0 * 1.25).min(2.0)).abs() < 1e-3, "Zoom In: {} from {z0}", zoom(&h));
    assert!(centre(&h).distance(c0) < 0.5, "the centre stays put: {:?} from {c0:?}", centre(&h));
    let seq = h.state().doc.zoom.as_ref().map(|z| z.seq);
    assert_eq!(seq, Some(1), "the core kept it as view.zoom");

    key(&mut h, egui::Key::Minus);
    key(&mut h, egui::Key::Minus);
    let want = ((z0 * 1.25).min(2.0) * 0.8 * 0.8).max(0.2);
    assert!((zoom(&h) - want).abs() < 1e-3, "Zoom Out twice: {} want {want}", zoom(&h));

    key(&mut h, egui::Key::Num0);
    assert!((zoom(&h) - 1.0).abs() < 1e-3, "Actual Size: {}", zoom(&h));
    assert!(centre(&h).distance(c0) < 0.5, "still about the centre");
    assert_eq!(h.state().doc.zoom.as_ref().map(|z| z.seq), Some(4));
    // egui's own interface zoom didn't take the keys
    assert!((h.ctx.zoom_factor() - 1.0).abs() < 1e-6);
}
