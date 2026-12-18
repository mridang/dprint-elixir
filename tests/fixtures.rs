use dprint_plugin_elixir::format::format_string;
use serde_json::Value;

#[test]
fn elixir_formatter_fixtures() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/elixir_formatter.json")).unwrap();
    let mut pass = std::collections::BTreeMap::<String, (usize, usize)>::new();
    for c in &cases {
        let file = c["file"].as_str().unwrap().to_string();
        let got = format_string(c["input"].as_str().unwrap(), c["width"].as_u64().unwrap() as usize);
        // test_helper.exs `assert_format` compares against `String.trim(good)`.
        let ok = got.as_deref() == Ok(c["expected"].as_str().unwrap().trim());
        let e = pass.entry(file).or_default();
        e.1 += 1;
        if ok { e.0 += 1; }
    }
    if let Some(dir) = std::env::var_os("FAILURES_DIR") {
        let mut report = String::new();
        for c in &cases {
            let expected = c["expected"].as_str().unwrap().trim();
            let got = format_string(c["input"].as_str().unwrap(), c["width"].as_u64().unwrap() as usize);
            if got.as_deref() != Ok(expected) {
                report.push_str(&format!("=== {} :: {}\n--- input\n{}\n--- expected\n{}\n--- got\n{}\n", c["file"].as_str().unwrap(), c["name"].as_str().unwrap(), c["input"].as_str().unwrap(), expected, got.unwrap_or_else(|e| format!("ERR {e}"))));
            }
        }
        std::fs::write(std::path::Path::new(&dir).join("fixture_failures.txt"), report).unwrap();
    }
    let (p, t) = pass.values().fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1));
    for (f, (p, t)) in &pass { println!("{f}: {p}/{t}"); }
    println!("TOTAL {p}/{t}");
}

mod support;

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
