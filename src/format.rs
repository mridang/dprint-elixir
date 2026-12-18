use tree_sitter::{Node, Parser};

/// Mini formatter: top-level expressions, binary operators, calls, lists, comments.
pub fn format(src: &str, _width: usize) -> Result<String, String> {
    let mut p = Parser::new();
    p.set_language(&tree_sitter_elixir::LANGUAGE.into()).map_err(|e| e.to_string())?;
    let tree = p.parse(src, None).ok_or("parse failed")?;
    let root = tree.root_node();
    if root.has_error() { return Err("syntax error".into()); }
    let mut out = String::new();
    let mut c = root.walk();
    let mut prev_end_row: Option<usize> = None;
    for child in root.children(&mut c) {
        if let Some(r) = prev_end_row {
            if child.start_position().row > r + 1 { out.push('\n'); }
        }
        out.push_str(&expr(child, src));
        out.push('\n');
        prev_end_row = Some(child.end_position().row);
    }
    Ok(out)
}

fn text<'a>(n: Node, src: &'a str) -> &'a str { &src[n.byte_range()] }

fn expr(n: Node, src: &str) -> String {
    match n.kind() {
        "binary_operator" => {
            let l = n.child_by_field_name("left").unwrap();
            let r = n.child_by_field_name("right").unwrap();
            let op = n.child_by_field_name("operator").map(|o| text(o, src)).unwrap_or("?");
            let sep = if matches!(op, "..") { "" } else { " " };
            format!("{}{sep}{op}{sep}{}", expr(l, src), expr(r, src))
        }
        "call" => {
            let target = n.child_by_field_name("target").map(|t| expr(t, src)).unwrap_or_default();
            let mut c = n.walk();
            let args = n.children(&mut c).find(|x| x.kind() == "arguments");
            match args {
                Some(a) => format!("{target}({})", list(a, src)),
                None => target,
            }
        }
        "list" => format!("[{}]", list(n, src)),
        _ => text(n, src).to_string(),
    }
}

fn list(n: Node, src: &str) -> String {
    let mut c = n.walk();
    n.named_children(&mut c).map(|x| expr(x, src)).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::format;
    #[test]
    fn basics() {
        assert_eq!(format("x   = foo( 1,2 )\ny = [1,   2, 3]\n\n\n# hi\nz = a+b*c\n", 98).unwrap(),
                   "x = foo(1, 2)\ny = [1, 2, 3]\n\n# hi\nz = a + b * c\n");
    }
}
