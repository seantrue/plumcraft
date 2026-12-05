//! The application's entry as a shell calls it (`plum_app_register`, by name on Windows): it
//! registers once, before the first core opens, and says why not after that, in a buffer freed
//! with `plum_free`. One test: registration is once per process.

use plumcraft_ffi::PlumBuf;
use plumcraft_ffi::app::{ENTRY, entry, registered};

/// The entry's answer as text, the buffer freed as a shell frees it.
fn text(b: PlumBuf) -> String {
    if b.ptr.is_null() {
        return String::new();
    }
    // SAFETY: (ptr, len) is a buffer the library returned and hasn't freed: len readable bytes
    let s = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(b.ptr, b.len) }).into_owned();
    // SAFETY: the buffer exactly as the library returned it, freed once
    unsafe { plumcraft_ffi::plum_free(b) };
    s
}

#[test]
fn the_entry_registers_once_and_says_why_not_after() {
    assert_eq!(ENTRY, "plum_app_register");
    // a refusal and a panic come back as text, and register nothing
    assert_eq!(text(entry(|| Err("no engines today".into()))), "no engines today");
    assert_eq!(text(entry(|| panic!("boom"))), "the application's registration panicked");
    assert!(registered().is_empty());

    assert_eq!(text(plumcraft_app_sample::plum_app_register()), "", "registered");
    assert_eq!(registered(), vec![plumcraft_app_sample::ENGINE.to_owned()]);
    assert_eq!(plumcraft_ffi::app::build().map(|b| b.commit), Some(plumcraft_app_sample::COMMIT.to_owned()));
    assert!(text(plumcraft_app_sample::plum_app_register()).contains("once"));
}
