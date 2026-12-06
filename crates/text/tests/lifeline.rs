//! B178: an HTTP engine started with `--lifeline` exits when the UI that started it goes, however
//! the UI ends. The UI holds the engine's stdin and reads its stderr through pipes, so when the
//! UI goes both close at once; the engine's farewell on stderr then fails, and it used to end the
//! lifeline before the exit, leaving the engine running (found as orphaned engines after CI's
//! tests and on the maintainer's Mac).

#![cfg(unix)]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn started(name: &str, stderr: Stdio) -> std::process::Child {
    let dir = plumcraft_scratch::dir(name);
    let port = dir.join("port");
    let _ = std::fs::remove_file(&port);
    let child = Command::new(env!("CARGO_BIN_EXE_plumcraft-text-engine"))
        .args(["--lifeline", "--listen", "127.0.0.1:0", "--port-file"])
        .arg(&port)
        .env("PLUMCRAFT_ENGINE_TOKEN", "b178")
        .env("COMMONKIT_STORE_ROOT", dir.join("store"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(stderr)
        .spawn()
        .unwrap();
    let t = Instant::now();
    while !port.exists() {
        assert!(t.elapsed() < Duration::from_secs(20), "the engine didn't listen");
        std::thread::sleep(Duration::from_millis(20));
    }
    child
}

fn exits_within(child: &mut std::process::Child, limit: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < limit {
        if child.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// The UI gone: its ends of both pipes closed together.
#[test]
fn an_http_engine_exits_when_its_ui_goes_though_its_stderr_is_gone_too() {
    let mut child = started("b178-lifeline-both", Stdio::piped());
    drop(child.stderr.take());
    drop(child.stdin.take());
    assert!(exits_within(&mut child, Duration::from_secs(5)), "the engine kept running after its UI went");
}

/// Only stdin closed: the engine says why it goes, then goes.
#[test]
fn an_http_engine_says_why_it_exits_when_stdin_closes() {
    let mut child = started("b178-lifeline-stdin", Stdio::piped());
    let mut err = child.stderr.take().unwrap();
    drop(child.stdin.take());
    assert!(exits_within(&mut child, Duration::from_secs(5)));
    let mut text = String::new();
    std::io::Read::read_to_string(&mut err, &mut text).unwrap();
    assert!(text.contains("has gone; exiting"), "{text}");
}
