//! `plumcraft-editor`: PlumCraft's own application of the editor library.

// A release build on Windows is a windowed app, so opening the editor doesn't also open a console.
// Its output then goes nowhere: `plumcraft-editor run FILE` prints nothing there, and the
// `plumcraft` command line is the way to run a workflow headless. Debug builds keep the console.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    // shown as Plummer, the name of PlumCraft's application everywhere (the maintainer's decision
    // 7A, note 24 section 27); the program and its preferences keep `plumcraft-editor`
    plumcraft_editor::run(plumcraft_editor::AppConfig { title: "Plummer", ..plumcraft_editor::AppConfig::default() })
}
