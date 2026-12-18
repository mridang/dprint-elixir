//! Helpers shared by the formatter tests: a guarded call that reports panics and hangs, and
//! deterministic truncation of an input at character boundaries.

use dprint_plugin_elixir::format;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// How one call to `format` ended.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The formatter returned output.
    Formatted(String),
    /// The formatter returned an error, such as a syntax error.
    Rejected(String),
    /// The formatter panicked with this message.
    Panicked(String),
    /// The formatter did not return within the deadline.
    Hung,
}

/// Runs `format` on a worker thread so that a panic is caught and a hang is reported, not waited on.
pub fn guarded(src: &str, width: usize) -> Outcome {
    let (tx, rx) = mpsc::channel();
    let src = src.to_string();
    thread::spawn(move || {
        let result = panic::catch_unwind(AssertUnwindSafe(|| format::format(&src, width)));
        let _ = tx.send(result);
    });
    match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(Ok(out))) => Outcome::Formatted(out),
        Ok(Ok(Err(err))) => Outcome::Rejected(err),
        Ok(Err(payload)) => Outcome::Panicked(panic_message(payload)),
        Err(_) => Outcome::Hung,
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-string panic payload".to_string())
}

/// Up to `count` cut points of `src`, chosen by a fixed-seed generator so that a failure reproduces.
/// Each cut is moved back to a character boundary, so every prefix is valid UTF-8.
pub fn truncations(src: &str, count: usize, seed: u64) -> Vec<&str> {
    let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut cuts = Vec::with_capacity(count);
    for _ in 0..count {
        if src.is_empty() {
            break;
        }
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut at = (state >> 33) as usize % (src.len() + 1);
        while !src.is_char_boundary(at) {
            at -= 1;
        }
        cuts.push(&src[..at]);
    }
    cuts
}

/// Asserts that no truncation of any input panics or hangs. `cuts` is the number of cut points per input.
pub fn assert_no_panic_or_hang(inputs: &[&str], cuts: usize) {
    let mut bad = Vec::new();
    for input in inputs {
        for cut in truncations(input, cuts, 1) {
            match guarded(cut, 98) {
                Outcome::Panicked(message) => bad.push(format!("panic ({message}): {cut:?}")),
                Outcome::Hung => bad.push(format!("hang: {cut:?}")),
                Outcome::Formatted(_) | Outcome::Rejected(_) => {}
            }
        }
    }
    assert!(bad.is_empty(), "{} truncated inputs panic or hang:\n{}", bad.len(), bad.join("\n"));
}

/// Asserts `format(format(x)) == format(x)` for every input whose first format succeeds.
pub fn assert_idempotent(inputs: &[&str]) {
    let mut bad = Vec::new();
    for input in inputs {
        if let Outcome::Formatted(once) = guarded(input, 98) {
            match guarded(&once, 98) {
                Outcome::Formatted(twice) if twice == once => {}
                other => bad.push(format!("{input:?}\n  once: {once:?}\n  again: {other:?}")),
            }
        }
    }
    assert!(bad.is_empty(), "{} inputs are not idempotent:\n{}", bad.len(), bad.join("\n"));
}
