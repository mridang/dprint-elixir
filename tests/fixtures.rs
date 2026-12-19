use dprint_plugin_elixir::format::{format_string_with, parse_local, Options};
use serde_json::Value;

#[allow(dead_code)]
mod support;

/// The `.formatter.exs` options of one fixture, as `mix format` read them in Elixir 1.20.5.
fn options_of(case: &Value) -> Options {
    let opts = &case["options"];
    let flag = |key: &str| opts[key].as_bool().unwrap_or(false);
    Options {
        line_width: case["width"].as_u64().unwrap() as usize,
        locals_without_parens: opts["locals_without_parens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| parse_local(entry.as_str().unwrap()).unwrap())
            .collect(),
        force_do_end_blocks: flag("force_do_end_blocks"),
        normalize_bitstring_modifiers: flag("migrate_bitstring_modifiers"),
        migrate_call_parens_on_pipe: flag("migrate_call_parens_on_pipe"),
        migrate_charlists_as_sigils: flag("migrate_charlists_as_sigils"),
        migrate_unless: flag("migrate_unless"),
    }
}

/// Fixtures whose options take a function, which a plugin configuration cannot express.
fn supported(case: &&Value) -> bool {
    case.get("unsupported").is_none()
}

fn format_case(case: &Value) -> Result<String, String> {
    format_string_with(case["input"].as_str().unwrap(), &options_of(case))
}

#[test]
fn elixir_formatter_fixtures() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/elixir_formatter.json")).unwrap();
    let skipped: Vec<String> = cases
        .iter()
        .filter(|c| !supported(c))
        .map(|c| {
            format!(
                "{} :: {}",
                c["file"].as_str().unwrap(),
                c["name"].as_str().unwrap()
            )
        })
        .collect();
    let checked: Vec<&Value> = cases.iter().filter(supported).collect();
    let mut failing = Vec::new();
    for c in &checked {
        let file = c["file"].as_str().unwrap();
        let name = c["name"].as_str().unwrap();
        let expected = c["expected"].as_str().unwrap();
        // test_helper.exs `assert_format` compares against `String.trim(good)`.
        if format_case(c).as_deref() != Ok(expected.trim()) {
            failing.push(format!("{file} :: {name}"));
        }
    }
    if let Some(dir) = std::env::var_os("FAILURES_DIR") {
        let mut report = String::new();
        for c in &checked {
            let expected = c["expected"].as_str().unwrap().trim();
            let got = format_case(c);
            if got.as_deref() != Ok(expected) {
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
        std::fs::write(
            std::path::Path::new(&dir).join("fixture_failures.txt"),
            report,
        )
        .unwrap();
    }
    println!(
        "fixtures: {}/{} passed",
        checked.len() - failing.len(),
        checked.len()
    );
    println!(
        "fixtures skipped (function-valued options, not expressible in a plugin config): {}",
        skipped.len()
    );
    for name in &skipped {
        println!("  skipped: {name}");
    }
    assert!(
        failing.is_empty(),
        "{} of {} fixtures do not match:\n{}",
        failing.len(),
        checked.len(),
        failing.join("\n")
    );
}

#[test]
fn fixture_inputs_never_panic_or_hang_when_truncated() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/elixir_formatter.json")).unwrap();
    let inputs: Vec<&str> = cases.iter().map(|c| c["input"].as_str().unwrap()).collect();
    support::assert_no_panic_or_hang(&inputs, 4);
}

#[test]
fn fixture_outputs_are_idempotent() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/elixir_formatter.json")).unwrap();
    let inputs: Vec<&str> = cases.iter().map(|c| c["input"].as_str().unwrap()).collect();
    support::assert_idempotent(&inputs);
}
