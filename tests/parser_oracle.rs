//! Compares the parser's quoted form with `Code.string_to_quoted_with_comments!/2` for every input
//! of `ORACLE_DIR/input`, using the canonical text in `ORACLE_DIR/ast/<n>.txt`. The canonical
//! form is length-prefixed, so strings need no escaping. Runs only when `ORACLE_DIR` is set.

use dprint_plugin_elixir::convert;
use dprint_plugin_elixir::quoted::{Args, Meta, MetaValue, Q};
use std::fs;
use std::path::Path;

fn s(text: &str) -> String {
    format!("{}:{}", text.len(), text)
}

fn enc_meta(m: &Meta) -> String {
    let items: Vec<String> =
        m.0.iter()
            .map(|(k, v)| format!("{{A{},{}}}", s(k), enc_value(v)))
            .collect();
    format!("[{}]", items.join(","))
}

fn enc_value(v: &MetaValue) -> String {
    match v {
        MetaValue::Nil => format!("A{}", s("nil")),
        MetaValue::Int(i) => format!("N{}", s(&i.to_string())),
        MetaValue::Bool(b) => format!("A{}", s(&b.to_string())),
        MetaValue::Atom(a) => format!("A{}", s(a)),
        MetaValue::Str(t) => format!("B{}", s(t)),
        MetaValue::Kw(m) => enc_meta(m),
        MetaValue::Comments(_) => String::new(),
    }
}

/// The codepoints of a charlist's text. The canonical form is taken with `unescape: false`, so the
/// text keeps its escapes as written, backslashes included.
fn codepoints(raw: &str) -> Vec<u32> {
    raw.chars().map(|c| c as u32).collect()
}

fn enc_arg(q: &Q) -> String {
    match q {
        Q::Atom(a) => format!("A{}", s(a)),
        Q::Integer(t) | Q::Float(t) => format!("N{}", s(t)),
        Q::Binary(t) => format!("B{}", s(t)),
        Q::Charlist(t) => format!(
            "[{}]",
            codepoints(t)
                .iter()
                .map(|c| format!("N{}", s(&c.to_string())))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Q::List(items) => format!(
            "[{}]",
            items.iter().map(enc_arg).collect::<Vec<_>>().join(",")
        ),
        Q::Tuple2(a, b) => format!("{{{},{}}}", enc_arg(a), enc_arg(b)),
        Q::Node { form, meta, args } => {
            let args_text = match args {
                Args::List(items) => {
                    let token = meta.str("token").map(|t| t.to_string());
                    let parts: Vec<String> = items
                        .iter()
                        .map(|item| match (item, &token) {
                            (Q::Integer(_), _) | (Q::Float(_), _) => enc_arg(item),
                            _ => enc_arg(item),
                        })
                        .collect();
                    format!("[{}]", parts.join(","))
                }
                Args::Context(c) => format!("CA{}", s(c)),
            };
            format!("({} {} {})", enc_arg(form), enc_meta(meta), args_text)
        }
    }
}

fn canon(q: &Q) -> String {
    enc_arg(q)
}

fn comments_line(comments: &[dprint_plugin_elixir::ast::Comment]) -> String {
    let items: Vec<String> = comments
        .iter()
        .map(|c| {
            format!(
                "[{{A{},N{}}},{{A{},B{}}},{{A{},N{}}},{{A{},N{}}},{{A{},N{}}}]",
                s("line"),
                s(&c.line.to_string()),
                s("text"),
                s(&c.text),
                s("column"),
                s(&c.column.to_string()),
                s("next_eol_count"),
                s(&c.next_eol_count.to_string()),
                s("previous_eol_count"),
                s(&c.previous_eol_count.to_string()),
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

#[test]
fn parser_matches_elixir_on_every_oracle_input() {
    let Some(dir) = std::env::var_os("ORACLE_DIR") else {
        println!("ORACLE_DIR is not set; skipping the parser oracle comparison");
        return;
    };
    let dir = Path::new(&dir);
    let mut names: Vec<(usize, String)> = fs::read_dir(dir.join("input"))
        .expect("oracle input directory")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .filter_map(|n| {
            n.strip_suffix(".ex")
                .and_then(|stem| stem.parse().ok())
                .map(|k| (k, n))
        })
        .collect();
    names.sort();
    let mut failed = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut diffs: Vec<String> = Vec::new();
    let mut error_files: Vec<String> = Vec::new();
    for (number, name) in &names {
        let src = fs::read_to_string(dir.join("input").join(name)).expect("oracle input");
        let expected =
            fs::read_to_string(dir.join("ast").join(format!("{number}.txt"))).expect("oracle ast");
        let got = match convert::parse_quoted(&src) {
            Ok((q, comments)) => format!("{}\nCOMMENTS {}\n", canon(&q), comments_line(&comments)),
            Err(e) => format!("ERROR {e}\n"),
        };
        if got != expected {
            if std::env::var("ORACLE_ONE")
                .ok()
                .and_then(|n| n.parse::<usize>().ok())
                == Some(*number)
            {
                println!("--- expected\n{expected}\n--- got\n{got}");
            }
            if got.starts_with("ERROR") {
                errors.push(got.lines().next().unwrap_or_default().to_string());
                error_files.push(format!(
                    "{number}\t{}",
                    got.lines().next().unwrap_or_default()
                ));
            } else {
                let at = expected
                    .bytes()
                    .zip(got.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(expected.len().min(got.len()));
                let from = at.saturating_sub(70);
                let window = |t: &str| {
                    t.get(from..(at + 50).min(t.len()))
                        .unwrap_or_default()
                        .to_string()
                };
                diffs.push(format!(
                    "{number}\tEXP {}\n{number}\tGOT {}",
                    window(&expected),
                    window(&got)
                ));
            }
            failed.push(*number);
        }
    }
    let mut counts = std::collections::BTreeMap::new();
    for e in &errors {
        *counts
            .entry(e.chars().take(90).collect::<String>())
            .or_insert(0) += 1;
    }
    let mut top: Vec<_> = counts.into_iter().collect();
    top.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    for (msg, n) in top.iter().take(25) {
        println!("{n:5} {msg}");
    }
    println!(
        "parser oracle: {}/{} match",
        names.len() - failed.len(),
        names.len()
    );
    if let Some(report) = std::env::var_os("FAILURES_DIR") {
        fs::write(
            Path::new(&report).join("parser_failures.txt"),
            format!("{failed:?}\n"),
        )
        .expect("write report");
        fs::write(
            Path::new(&report).join("parser_diffs.txt"),
            diffs.join("\n"),
        )
        .expect("write diffs");
        fs::write(
            Path::new(&report).join("parser_errors.txt"),
            error_files.join("\n"),
        )
        .expect("write errors");
    }
    assert!(
        failed.is_empty(),
        "{} of {} oracle inputs differ",
        failed.len(),
        names.len()
    );
}
