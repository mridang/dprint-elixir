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
    let (p, t) = pass.values().fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1));
    for (f, (p, t)) in &pass { println!("{f}: {p}/{t}"); }
    println!("TOTAL {p}/{t}");
}
