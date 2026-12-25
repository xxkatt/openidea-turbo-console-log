//! Variable / expression extraction at the cursor or selection.

use openidea_plugin::Range;
use openidea_plugin::text::offset;

use crate::text::{is_ident_char, is_js_keyword, utf16_col_to_byte};

pub fn extract_variable(text: &str, lines: &[&str], sel: Range) -> Option<String> {
    if !sel.is_empty() {
        let start = offset(text, sel.start)?;
        let end = offset(text, sel.end)?;
        let raw = text.get(start.min(end)..end.max(start))?.trim();
        if raw.contains(['\n', '\r']) {
            return None;
        }
        if !raw.is_empty() {
            return Some(raw.to_owned());
        }
    }

    let line_idx = sel.start.line as usize;
    let line = *lines.get(line_idx)?;
    let col_byte = utf16_col_to_byte(line, sel.start.character);

    // If cursor is on or immediately after `]` of an indexed expression like `items[0]|` or `res.list[i]`,
    // extract the full indexed chain.
    if let Some(expr) = extract_indexed_at_bracket(line, col_byte) {
        return Some(expr);
    }

    // Find an identifier char at or immediately before the cursor.
    let anchor =
        if col_byte < line.len() && line[col_byte..].chars().next().is_some_and(is_ident_char) {
            Some(col_byte)
        } else if col_byte > 0 {
            line[..col_byte]
                .char_indices()
                .next_back()
                .and_then(|(i, c)| is_ident_char(c).then_some(i))
        } else {
            None
        };

    if let Some(pos) = anchor {
        let end = line[pos..]
            .char_indices()
            .find(|(_, c)| !is_ident_char(*c))
            .map_or(line.len(), |(i, _)| pos + i);
        let mut start = line[..pos]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_ident_char(*c))
            .last()
            .map_or(pos, |(i, _)| i);

        // Extend left across member access chains (`this.form.name`, `res?.data`, `items[0].name`, `res?.list?.[i].id`).
        start = extend_member_chain_left(line, start);

        let expr = &line[start..end];
        if !expr.is_empty() && !is_js_keyword(expr) {
            return Some(expr.to_owned());
        }
    }

    // Fallback: cursor is on whitespace/punctuation (e.g. end of `const genParams = foo();|`).
    extract_declared_var(line)
}

fn extract_indexed_at_bracket(line: &str, col_byte: usize) -> Option<String> {
    let close_bracket = if col_byte < line.len() && line.as_bytes()[col_byte] == b']' {
        Some(col_byte)
    } else if col_byte > 0 && line.as_bytes()[col_byte - 1] == b']' {
        Some(col_byte - 1)
    } else {
        None
    }?;

    let open_bracket = find_matching_open_bracket(line.as_bytes(), close_bracket)?;
    let before = line[..open_bracket]
        .strip_suffix("?.")
        .map_or(open_bracket, |s| s.len());
    let ident_start = line[..before]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)?;
    if ident_start >= before {
        return None;
    }
    let start = extend_member_chain_left(line, ident_start);
    let expr = &line[start..=close_bracket];
    if !expr.is_empty() && !is_js_keyword(expr) {
        Some(expr.to_owned())
    } else {
        None
    }
}

fn extend_member_chain_left(line: &str, mut start: usize) -> usize {
    let bytes = line.as_bytes();
    loop {
        let before = &line[..start];
        let sep_len = if before.ends_with("?.") {
            2
        } else if before.ends_with('.') && !before.ends_with("..") {
            1
        } else {
            0
        };
        if sep_len == 0 {
            break;
        }
        let mut prev_end = start - sep_len;

        // Skip optional indexed access segments like `items[0]` or `arr?.[i]` before `.`.
        while prev_end > 0 && bytes[prev_end - 1] == b']' {
            let Some(open) = find_matching_open_bracket(bytes, prev_end - 1) else {
                return start;
            };
            prev_end = line[..open].strip_suffix("?.").map_or(open, |s| s.len());
        }

        let prev_start = line[..prev_end]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_ident_char(*c))
            .last()
            .map(|(i, _)| i);
        match prev_start {
            Some(ps) if ps < prev_end => start = ps,
            _ => break,
        }
    }
    start
}

fn find_matching_open_bracket(bytes: &[u8], close_idx: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut i = close_idx + 1;
    let mut quote: Option<u8> = None;
    while i > 0 {
        i -= 1;
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q && (i == 0 || bytes[i - 1] != b'\\') {
                quote = None;
            }
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => quote = Some(b),
            b']' => depth += 1,
            b'[' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_declared_var(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("export ").unwrap_or(trimmed);
    for kw in ["const ", "let ", "var "] {
        if let Some(after) = rest.strip_prefix(kw) {
            let ident: String = after
                .trim_start()
                .chars()
                .take_while(|c| is_ident_char(*c))
                .collect();
            if !ident.is_empty() && !is_js_keyword(&ident) {
                return Some(ident);
            }
        }
    }
    if let Some(after) = trimmed.strip_prefix("return ") {
        let expr: String = after
            .trim_start()
            .chars()
            .take_while(|c| is_ident_char(*c) || *c == '.' || *c == '?')
            .collect();
        let expr = expr.trim_end_matches(['.', '?']);
        if !expr.is_empty() && !is_js_keyword(expr) {
            return Some(expr.to_owned());
        }
    }
    None
}
