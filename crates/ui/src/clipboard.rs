//! The system clipboard's text where egui can't reach it. On iOS egui-winit has no clipboard and
//! nothing on screen pastes, so an application gives a reader ([`set_reader`], from
//! `AppConfig::paste`) and text fields that take pasted text (a form's) get a Paste button.
//! Elsewhere ⌘V/Ctrl+V already pastes, and there is no reader.

use std::sync::OnceLock;

static READER: OnceLock<fn() -> Option<String>> = OnceLock::new();

/// Read the clipboard's text with `read`, for this process.
pub fn set_reader(read: fn() -> Option<String>) {
    let _ = READER.set(read);
}

/// The clipboard's text, when there is a reader and text on the clipboard.
pub fn text() -> Option<String> {
    READER.get().and_then(|read| read())
}

/// Is there a reader (so a Paste button is worth showing)?
pub fn has_reader() -> bool {
    READER.get().is_some()
}
