use dprint_plugin_elixir::format::format;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[allow(dead_code)]
mod support;

/// The line width the corpus is formatted at: `ORACLE_WIDTH`, 98 when unset.
fn line_length() -> usize {
    std::env::var("ORACLE_WIDTH")
        .ok()
        .and_then(|w| w.parse().ok())
        .unwrap_or(98)
}

/// The key that names an oracle input in `tests/known_gaps.txt`: its path after `scratchpad/`
/// when the manifest gives one, else its file name.
fn key_of(label: &str) -> String {
    label
        .rsplit_once("scratchpad/")
        .map(|(_, rest)| rest)
        .unwrap_or(label)
        .to_string()
}

/// One oracle input: its number, its `known_gaps` key and its source.
struct Case {
    number: usize,
    key: String,
    src: String,
}

/// Every oracle input in `ORACLE_DIR/input`, in numeric order. Empty when `ORACLE_DIR` is unset.
/// The number of an input names its expected output and its `manifest.json` entry.
fn oracle_cases() -> Vec<Case> {
    let Some(dir) = std::env::var_os("ORACLE_DIR") else {
        return Vec::new();
    };
    let dir = Path::new(&dir);
    let input_dir = dir.join("input");
    let manifest: serde_json::Map<String, serde_json::Value> =
        fs::read_to_string(dir.join("manifest.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
    let mut names: Vec<(usize, String)> = fs::read_dir(&input_dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            entry
                .ok()
                .map(|e| e.file_name().to_string_lossy().into_owned())
        })
        .filter_map(|name| Some((name.strip_suffix(".ex")?.parse::<usize>().ok()?, name)))
        .collect();
    names.sort_by_key(|(n, _)| *n);
    names
        .into_iter()
        .map(|(n, name)| {
            let label = manifest
                .get(&n.to_string())
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or(name.clone());
            let src =
                fs::read_to_string(input_dir.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            Case {
                number: n,
                key: key_of(&label),
                src,
            }
        })
        .collect()
}

#[test]
fn elixir_formatter_matches_mix_format_corpus() {
    let Some(dir) = std::env::var_os("ORACLE_DIR") else {
        println!("ORACLE_DIR is not set; skipping the mix format corpus comparison");
        return;
    };
    // The expected outputs for the width, in `ORACLE_EXPECTED`, `expected` when unset.
    let expected_dir = Path::new(&dir)
        .join(std::env::var("ORACLE_EXPECTED").unwrap_or_else(|_| "expected".into()));
    let width = line_length();
    let cases = oracle_cases();
    let mut failures = BTreeSet::new();

    for case in &cases {
        let expected = fs::read_to_string(expected_dir.join(format!("{}.ex", case.number))).ok();
        let got = format(&case.src, width);
        if expected.is_some() && got.as_deref() == Ok(expected.as_deref().unwrap()) {
            continue;
        }
        if let Some(report_dir) = std::env::var_os("FAILURES_DIR") {
            let report = format!(
                "=== {}\n--- expected\n{}\n--- got\n{}\n",
                case.key,
                expected.unwrap_or_default(),
                got.clone().unwrap_or_else(|e| format!("ERR {e}"))
            );
            let _ = fs::write(
                Path::new(&report_dir).join(format!("corpus_{}.txt", case.number)),
                report,
            );
        }
        failures.insert(case.key.clone());
    }

    println!(
        "mix format corpus at width {width}: {}/{} passed",
        cases.len() - failures.len(),
        cases.len()
    );
    for key in failures.iter().take(5) {
        println!("  failing: {key}");
    }
    support::enforce_known_gaps("format", width, &failures);
}

#[test]
fn oracle_inputs_never_panic_or_hang_when_truncated() {
    let cases = oracle_cases();
    let refs: Vec<&str> = cases.iter().map(|case| case.src.as_str()).collect();
    support::assert_no_panic_or_hang(&refs, 2);
}

#[test]
fn oracle_outputs_are_idempotent() {
    if std::env::var_os("ORACLE_DIR").is_none() {
        println!("ORACLE_DIR is not set; skipping the oracle idempotence check");
        return;
    }
    let cases = oracle_cases();
    let refs: Vec<&str> = cases.iter().map(|case| case.src.as_str()).collect();
    let failures: BTreeSet<String> = support::non_idempotent_indices(&refs)
        .into_iter()
        .map(|index| cases[index].key.clone())
        .collect();
    support::enforce_known_gaps("idempotent", 98, &failures);
}
