//! Parity with the Mac (note 24 section 27): the toolbar under the menu bar is the core's
//! (`menu::toolbar`), each button enabled and explained as the core says, and clicking one runs
//! its command as the menu item would.

mod common;

use common::{harness, session};
use egui_kittest::kittest::{NodeT, Queryable};
use plumcraft_ui::EditorApp;

#[test]
fn the_toolbar_is_the_cores_and_its_buttons_run_its_commands() {
    let mut h = harness(EditorApp::new(session()));
    h.run_steps(2);
    // each named by what it does (the core's hover), apart from the menus' and dialogs' buttons
    for label in ["Add a node from the palette (Tab)", "Fit the view to all nodes (F)", "Run the graph", "Cancel the run"] {
        assert!(h.query_by_label(label).is_some(), "{label} is on the toolbar");
    }
    // nothing selected: Run Selected is disabled, as the core says
    let run_selected = h.get_by_label("Run the selected nodes and what they need upstream");
    assert!(run_selected.accesskit_node().is_disabled(), "disabled with the core's reason");
    assert!(h.state().canvas.palette.is_none());
    h.get_by_label("Add a node from the palette (Tab)").click();
    h.run_steps(3);
    assert!(h.state().canvas.palette.is_some(), "Add Node opened the palette (canvas.palette)");
}

