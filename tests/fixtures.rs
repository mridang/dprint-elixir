use dprint_plugin_elixir::format::format_string;
use serde_json::Value;

#[allow(dead_code)]
mod support;

/// A fixture passes when its input formats to its expected output at its width. A fixture marked
/// `"error": true` passes when its input is refused, as the 1.20.5 formatter refuses it.
/// `test_helper.exs` `assert_format` compares against `String.trim(good)`.
fn fixture_matches(c: &Value) -> bool {
    let input = c["input"].as_str().unwrap();
    let width = c["width"].as_u64().unwrap() as usize;
    let got = format_string(input, width);
    if c["error"].as_bool() == Some(true) {
        return got.is_err();
    }
    got.as_deref() == Ok(c["expected"].as_str().unwrap().trim())
}

#[test]
fn elixir_formatter_fixtures() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/elixir_formatter.json")).unwrap();
    let mut failing = Vec::new();
    for c in &cases {
        if !fixture_matches(c) {
            failing.push(format!("{} :: {}", c["file"].as_str().unwrap(), c["name"].as_str().unwrap()));
        }
    }
    if let Some(dir) = std::env::var_os("FAILURES_DIR") {
        let mut report = String::new();
        for c in &cases {
            if !fixture_matches(c) {
                let expected = c["expected"].as_str().unwrap().trim();
                let got = format_string(c["input"].as_str().unwrap(), c["width"].as_u64().unwrap() as usize);
                report.push_str(&format!(
                    "=== {} :: {}\n--- input\n{}\n--- expected\n{}\n--- got\n{}\n",
                    c["file"].as_str().unwrap(),
                    c["name"].as_str().unwrap(),
                    c["input"].as_str().unwrap(),
                    expected,
                    got.unwrap_or_else(|e| format!("ERR {e}"))
                ));
            }
        }
        std::fs::write(std::path::Path::new(&dir).join("fixture_failures.txt"), report).unwrap();
    }
    println!("fixtures: {}/{} passed", cases.len() - failing.len(), cases.len());
    assert!(
        failing.is_empty(),
        "{} of {} fixtures do not match:\n{}",
        failing.len(),
        cases.len(),
        failing.join("\n")
    );
}

#[test]
fn fixture_inputs_never_panic_or_hang_when_truncated() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/elixir_formatter.json")).unwrap();
    let inputs: Vec<&str> = cases.iter().map(|c| c["input"].as_str().unwrap()).collect();
    support::assert_no_panic_or_hang(&inputs, 4);
}

#[test]
fn fixture_outputs_are_idempotent() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/elixir_formatter.json")).unwrap();
    let inputs: Vec<&str> = cases.iter().map(|c| c["input"].as_str().unwrap()).collect();
    support::assert_idempotent(&inputs);
}
