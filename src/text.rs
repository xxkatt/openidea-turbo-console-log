//! Low-level text, UTF-16, indentation, and JS string helpers.

pub fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Returns `(line_start, line_content_end_without_eol, line_end_with_eol)` byte offsets.
pub fn compute_line_byte_spans(text: &str) -> Vec<(usize, usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0;
    for part in text.split('\n') {
        let raw_end = start + part.len();
        let content_end = if part.ends_with('\r') {
            raw_end - 1
        } else {
            raw_end
        };
        let full_end = if raw_end < text.len() {
            raw_end + 1
        } else {
            raw_end
        };
        spans.push((start, content_end, full_end));
        start = full_end;
    }
    spans
}

pub fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

pub fn utf16_col_to_byte(line: &str, col: u32) -> usize {
    let mut units = 0u32;
    for (i, ch) in line.char_indices() {
        if units >= col {
            return i;
        }
        units += ch.len_utf16() as u32;
    }
    line.len()
}

pub fn leading_whitespace(line: &str) -> &str {
    let len = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..len]
}

pub fn detect_indent_unit_with_default(lines: &[&str], default_unit: &str) -> String {
    for line in lines {
        let ws = leading_whitespace(line);
        if ws.starts_with('\t') {
            return "\t".to_owned();
        }
        if !ws.is_empty() && ws.len() <= 4 {
            return ws.to_owned();
        }
    }
    default_unit.to_owned()
}

pub fn child_indent(
    lines: &[&str],
    brace_line: usize,
    base_indent: &str,
    indent_unit: &str,
) -> String {
    // Prefer matching the first non-empty line inside the block if it is indented deeper.
    for line in lines.iter().skip(brace_line + 1).take(6) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('}') {
            break;
        }
        let ws = leading_whitespace(line);
        if ws.len() > base_indent.len() {
            return ws.to_owned();
        }
        break;
    }
    format!("{base_indent}{indent_unit}")
}

pub fn escape_double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' => {}
            '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

pub fn is_js_keyword(s: &str) -> bool {
    matches!(
        s,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "interface"
            | "let"
            | "new"
            | "null"
            | "of"
            | "return"
            | "super"
            | "switch"
            | "throw"
            | "true"
            | "try"
            | "type"
            | "typeof"
            | "undefined"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
            | "await"
            | "async"
    )
}

pub fn is_control_or_non_method_keyword(s: &str) -> bool {
    s != "constructor" && is_js_keyword(s)
}
