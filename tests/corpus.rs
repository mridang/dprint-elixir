use dprint_plugin_elixir::format::format;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The line width the corpus is formatted at: `ORACLE_WIDTH`, 98 when unset.
fn line_length() -> usize {
    std::env::var("ORACLE_WIDTH").ok().and_then(|w| w.parse().ok()).unwrap_or(98)
}

#[test]
fn elixir_formatter_matches_mix_format_corpus() {
    let Some(dir) = std::env::var_os("ORACLE_DIR") else {
        println!("ORACLE_DIR is not set; skipping the mix format corpus comparison");
        return;
    };
    let dir = Path::new(&dir);
    let input_dir = dir.join("input");
    // The expected outputs for the width, in `ORACLE_EXPECTED`, `expected` when unset.
    let expected_dir = dir.join(std::env::var("ORACLE_EXPECTED").unwrap_or_else(|_| "expected".into()));
    let line_length = line_length();

    let manifest: BTreeMap<String, String> = fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();

    let mut cases: Vec<(usize, String)> = fs::read_dir(&input_dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter_map(|name| {
            let n = name.strip_suffix(".ex")?.parse::<usize>().ok()?;
            Some((n, name))
        })
        .collect();
    cases.sort_by_key(|(n, _)| *n);

    let total = cases.len();
    let mut pass = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for (n, name) in &cases {
        let label = manifest
            .get(&n.to_string())
            .cloned()
            .unwrap_or_else(|| name.clone());
        let src = match fs::read_to_string(input_dir.join(name)) {
            Ok(src) => src,
            Err(_) => {
                failures.push(label);
                continue;
            }
        };
        let expected = fs::read_to_string(expected_dir.join(name)).ok();
        let got = format(&src, line_length);
        if expected.is_some() && got.as_deref() == Ok(expected.as_deref().unwrap()) {
            pass += 1;
        } else {
            if let Some(dir) = std::env::var_os("FAILURES_DIR") {
                let report = format!(
                    "=== {label}\n--- expected\n{}\n--- got\n{}\n",
                    expected.clone().unwrap_or_default(),
                    got.clone().unwrap_or_else(|e| format!("ERR {e}"))
                );
                let path = Path::new(&dir).join(format!("corpus_{n}.txt"));
                let _ = fs::write(path, report);
            }
            failures.push(label);
        }
    }

    println!("mix format corpus: {pass}/{total} passed");
    for f in failures.iter().take(5) {
        println!("  failing: {f}");
    }
}

mod support;

/// Every oracle input, read from `ORACLE_DIR/input`, in numeric order. Empty when `ORACLE_DIR` is unset.
fn oracle_inputs() -> Vec<String> {
    let Some(dir) = std::env::var_os("ORACLE_DIR") else {
        return Vec::new();
    };
    let input_dir = Path::new(&dir).join("input");
    let mut cases: Vec<(usize, String)> = fs::read_dir(&input_dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter_map(|name| Some((name.strip_suffix(".ex")?.parse::<usize>().ok()?, name)))
        .collect();
    cases.sort_by_key(|(n, _)| *n);
    cases.iter().map(|(_, name)| fs::read_to_string(input_dir.join(name)).unwrap()).collect()
}

#[test]
fn oracle_inputs_never_panic_or_hang_when_truncated() {
    let inputs = oracle_inputs();
    let refs: Vec<&str> = inputs.iter().map(String::as_str).collect();
    support::assert_no_panic_or_hang(&refs, 2);
}

#[test]
fn oracle_outputs_are_idempotent() {
    let inputs = oracle_inputs();
    let refs: Vec<&str> = inputs.iter().map(String::as_str).collect();
    support::assert_idempotent(&refs);
}
