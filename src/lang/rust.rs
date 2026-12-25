//! Rust lexical analysis, variable extraction, and placement.

use openidea_plugin::Range;

use crate::lang::cstyle::{
    self, ExtractConfig, collect_header_text, detect_same_line_block_body, find_body_open_brace,
    has_n_hashes, has_same_line_body_after_brace, scan_rust_char_literal_end,
    try_start_rust_raw_string,
};
use crate::placement::InsertAnchor;
use crate::text::{child_indent, leading_whitespace, utf16_col_to_byte};

// ---------------------------------------------------------------------------
// Lexical analysis (nested `/* */`, raw strings `r#"..."#`, lifetimes vs chars)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct RustLexState {
    block_comment_depth: usize,
    in_string: bool,
    raw_string_hashes: Option<usize>,
}

impl RustLexState {
    fn is_code_start(&self) -> bool {
        self.block_comment_depth == 0 && !self.in_string && self.raw_string_hashes.is_none()
    }

    fn advance_line(&mut self, line: &str) {
        let bytes = line.as_bytes();
        let mut i = 0;

        while i < bytes.len() {
            if self.block_comment_depth > 0 {
                if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    self.block_comment_depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    self.block_comment_depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if let Some(hashes) = self.raw_string_hashes {
                if bytes[i] == b'"' && has_n_hashes(bytes, i + 1, hashes) {
                    self.raw_string_hashes = None;
                    i += 1 + hashes;
                } else {
                    i += 1;
                }
                continue;
            }
            if self.in_string {
                if bytes[i] == b'\\' {
                    i += if i + 1 < bytes.len() { 2 } else { 1 };
                } else if bytes[i] == b'"' {
                    self.in_string = false;
                    i += 1;
                } else {
                    i += 1;
                }
                continue;
            }

            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                self.block_comment_depth = 1;
                i += 2;
                continue;
            }
            if let Some((hashes, next_i)) = try_start_rust_raw_string(bytes, i) {
                self.raw_string_hashes = Some(hashes);
                i = next_i;
                continue;
            }
            if bytes[i] == b'"' {
                self.in_string = true;
                i += 1;
                continue;
            }
            if bytes[i] == b'\'' {
                if let Some(end) = scan_rust_char_literal_end(line, i) {
                    i = end;
                    continue;
                }
                // Lifetime `'a` or label `'outer:` -> not a char literal.
                i += 1;
                continue;
            }
            i += 1;
        }
    }
}

pub fn analyze_code_starts(lines: &[&str]) -> Vec<bool> {
    let mut state = RustLexState::default();
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        out.push(state.is_code_start());
        state.advance_line(line);
    }
    out
}

pub fn strip_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut block_comment_depth = 0usize;
    let mut in_string = false;
    let mut raw_string_hashes: Option<usize> = None;

    while i < bytes.len() {
        if block_comment_depth > 0 {
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                out.extend_from_slice(b"  ");
                block_comment_depth += 1;
                i += 2;
            } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                out.extend_from_slice(b"  ");
                block_comment_depth -= 1;
                i += 2;
            } else {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if let Some(hashes) = raw_string_hashes {
            if bytes[i] == b'"' && has_n_hashes(bytes, i + 1, hashes) {
                out.resize(out.len() + 1 + hashes, b' ');
                raw_string_hashes = None;
                i += 1 + hashes;
            } else {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if in_string {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.extend_from_slice(b"  ");
                i += 2;
            } else if bytes[i] == b'"' {
                out.push(b' ');
                in_string = false;
                i += 1;
            } else {
                out.push(b' ');
                i += 1;
            }
            continue;
        }

        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            out.resize(bytes.len(), b' ');
            break;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            out.extend_from_slice(b"  ");
            block_comment_depth = 1;
            i += 2;
            continue;
        }
        if let Some((hashes, next_i)) = try_start_rust_raw_string(bytes, i) {
            out.resize(out.len() + (next_i - i), b' ');
            raw_string_hashes = Some(hashes);
            i = next_i;
            continue;
        }
        if bytes[i] == b'"' {
            out.push(b' ');
            in_string = true;
            i += 1;
            continue;
        }
        if bytes[i] == b'\'' {
            if let Some(end) = scan_rust_char_literal_end(line, i) {
                out.resize(out.len() + (end - i), b' ');
                i = end;
                continue;
            }
            out.push(b'\'');
            i += 1;
            continue;
        }

        out.push(bytes[i]);
        i += 1;
    }

    String::from_utf8(out).unwrap_or_else(|_| line.to_owned())
}

// ---------------------------------------------------------------------------
// Variable extraction
// ---------------------------------------------------------------------------

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn is_keyword(s: &str) -> bool {
    matches!(
        s,
        "Self"
            | "as"
            | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
    )
}

pub fn extract_variable(text: &str, lines: &[&str], sel: Range) -> Option<String> {
    let cfg = ExtractConfig {
        allow_dollar: false,
        allow_double_colon: true,
        is_keyword,
        extract_declared: extract_declared_var,
    };
    cstyle::extract_variable(text, lines, sel, &cfg)
}

fn extract_declared_var(line: &str) -> Option<String> {
    let stripped = strip_line(line);
    let trimmed = stripped.trim();

    if let Some(after) = trimmed.strip_prefix("return ") {
        let expr: String = after
            .trim_start()
            .chars()
            .take_while(|c| is_ident_char(*c) || *c == '.' || *c == ':')
            .collect();
        let expr = expr.trim_end_matches(['.', ':']);
        if !expr.is_empty() && !is_keyword(expr) {
            return Some(expr.to_owned());
        }
    }

    if let Some(after_let) = trimmed.strip_prefix("let ") {
        let after_mut = after_let
            .trim_start()
            .strip_prefix("mut ")
            .unwrap_or(after_let.trim_start())
            .trim_start();
        let ident: String = after_mut
            .chars()
            .take_while(|c| is_ident_char(*c))
            .collect();
        if !ident.is_empty() && ident != "_" && !is_keyword(&ident) {
            return Some(ident);
        }
    }

    for kw in ["const ", "static "] {
        if let Some(after) = trimmed.strip_prefix(kw) {
            let after_mut = after
                .trim_start()
                .strip_prefix("mut ")
                .unwrap_or(after.trim_start())
                .trim_start();
            let ident: String = after_mut
                .chars()
                .take_while(|c| is_ident_char(*c))
                .collect();
            if !ident.is_empty() && !is_keyword(&ident) {
                return Some(ident);
            }
        }
    }

    None
}

// ---------------------------------------------------------------------------
// Placement & enclosing function
// ---------------------------------------------------------------------------

pub fn resolve_placement(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    sel_col: u32,
    indent_unit: &str,
) -> Option<(InsertAnchor, String, Option<String>)> {
    if !*code_starts.get(sel_line)? {
        return None;
    }
    let stripped_sel = strip_line(lines[sel_line]);
    if stripped_sel.trim().is_empty() {
        return None;
    }
    let col_byte = utf16_col_to_byte(lines[sel_line], sel_col);

    // 1. Block closure parameter: `items.iter().for_each(|item| { ... })`
    if let Some((brace_line, brace_col, header_indent, scope)) =
        detect_closure_param_header(lines, code_starts, sel_line, col_byte)
    {
        let brace_stripped = strip_line(lines[brace_line]);
        if has_same_line_body_after_brace(&brace_stripped, brace_col) {
            return Some((
                InsertAnchor::InlineAfterBrace {
                    line: brace_line,
                    col_byte: brace_col,
                },
                String::new(),
                scope,
            ));
        }
        let body_indent = child_indent(lines, brace_line, &header_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(brace_line), body_indent, scope));
    }

    // 2. Named `fn` parameter header (including multi-line signatures and `where` clauses).
    if let Some((brace_line, brace_col, header_indent, fn_name)) =
        detect_fn_param_header(lines, sel_line, col_byte)
    {
        let brace_stripped = strip_line(lines[brace_line]);
        if has_same_line_body_after_brace(&brace_stripped, brace_col) {
            return Some((
                InsertAnchor::InlineAfterBrace {
                    line: brace_line,
                    col_byte: brace_col,
                },
                String::new(),
                fn_name,
            ));
        }
        let body_indent = child_indent(lines, brace_line, &header_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(brace_line), body_indent, fn_name));
    }

    // 3. Expression-body closure (`|x| x + 1`) or match expression arm (`Some(v) => v + 1,`): skip.
    if is_cursor_in_expression_closure(&stripped_sel, col_byte) {
        return None;
    }
    if let Some(placed) = handle_match_arm(lines, code_starts, sel_line, col_byte, indent_unit) {
        return placed;
    }

    // 4. Cursor inside a single-line `{ ... }` code block (handles `return` AND implicit tail return).
    if let Some(placed) = detect_same_line_block_body(
        lines,
        code_starts,
        sel_line,
        col_byte,
        strip_line,
        is_code_block_brace,
        fn_name_for_brace,
        enclosing_fn,
        |stmt_trimmed, is_last_without_semi| {
            is_return_stmt(stmt_trimmed)
                || (is_last_without_semi && is_tail_expression_candidate(stmt_trimmed))
        },
    ) {
        return Some(placed);
    }

    // 5. Enclosing function & statement start.
    let scope = enclosing_fn(lines, code_starts, sel_line);
    let stmt_start =
        cstyle::find_statement_start(lines, code_starts, sel_line, strip_line, is_stmt_brace_line);
    let stmt_indent = leading_whitespace(lines[stmt_start]).to_owned();
    let start_stripped = strip_line(lines[stmt_start]);
    let trimmed_start = start_stripped.trim();

    // 6. `return ...` -> insert BEFORE.
    if is_return_stmt(trimmed_start) {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 7. `match ... {` -> insert BEFORE (cannot place statements directly inside `match {`).
    if starts_with_kw(trimmed_start, "match") {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 8. Control block headers (`if`, `else if`, `for`, `while`, `loop`).
    if let Some((brace_line, brace_col)) = detect_control_block_header(lines, stmt_start) {
        let brace_stripped = strip_line(lines[brace_line]);
        if has_same_line_body_after_brace(&brace_stripped, brace_col) {
            return Some((
                InsertAnchor::InlineAfterBrace {
                    line: brace_line,
                    col_byte: brace_col,
                },
                String::new(),
                scope,
            ));
        }
        let body_indent = child_indent(lines, brace_line, &stmt_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(brace_line), body_indent, scope));
    }

    // 9. Normal or multi-line statement (check for implicit tail return expression!).
    let end_line = cstyle::find_statement_end(
        lines,
        code_starts,
        stmt_start,
        strip_line,
        continues_next_line,
    );
    if is_implicit_tail_expression(lines, code_starts, stmt_start, end_line) {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    Some((InsertAnchor::AfterLine(end_line), stmt_indent, scope))
}

fn is_return_stmt(trimmed: &str) -> bool {
    starts_with_kw(trimmed, "return")
}

fn starts_with_kw(trimmed: &str, kw: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix(kw) else {
        return false;
    };
    rest.is_empty() || !rest.chars().next().is_some_and(is_ident_char)
}

fn is_tail_expression_candidate(trimmed_start: &str) -> bool {
    ![
        "let", "const", "static", "use", "mod", "type", "struct", "enum", "trait", "impl", "fn",
        "pub",
    ]
    .iter()
    .any(|kw| starts_with_kw(trimmed_start, kw))
}

/// Detects an implicit Rust tail return expression: a semicolon-free expression whose
/// immediately following non-empty code line begins with `}`.
fn is_implicit_tail_expression(
    lines: &[&str],
    code_starts: &[bool],
    stmt_start: usize,
    end_line: usize,
) -> bool {
    let start_stripped = strip_line(lines[stmt_start]);
    let trimmed_start = start_stripped.trim();
    if !is_tail_expression_candidate(trimmed_start) {
        return false;
    }

    let end_stripped = strip_line(lines[end_line]);
    let trimmed_end = end_stripped.trim_end();
    if trimmed_end.ends_with(';') {
        return false;
    }

    for idx in (end_line + 1)..lines.len() {
        if !code_starts[idx] {
            continue;
        }
        let s = strip_line(lines[idx]);
        let t = s.trim();
        if t.is_empty() {
            continue;
        }
        return t.starts_with('}');
    }
    false
}

fn is_stmt_brace_line(trimmed: &str) -> bool {
    // Struct literal or block expression assigned to a `let` / `return` (not `fn` / `if` / `for` / `while` / `match` / `impl`).
    if starts_with_kw(trimmed, "fn")
        || starts_with_kw(trimmed, "pub")
        || starts_with_kw(trimmed, "async")
        || starts_with_kw(trimmed, "unsafe")
        || starts_with_kw(trimmed, "if")
        || starts_with_kw(trimmed, "else")
        || starts_with_kw(trimmed, "for")
        || starts_with_kw(trimmed, "while")
        || starts_with_kw(trimmed, "loop")
        || starts_with_kw(trimmed, "match")
        || starts_with_kw(trimmed, "impl")
        || starts_with_kw(trimmed, "struct")
        || starts_with_kw(trimmed, "enum")
        || starts_with_kw(trimmed, "trait")
        || trimmed.starts_with('}')
    {
        return false;
    }
    trimmed.ends_with('{')
        && (starts_with_kw(trimmed, "let")
            || starts_with_kw(trimmed, "return")
            || trimmed.contains('='))
}

fn continues_next_line(trimmed_end: &str) -> bool {
    trimmed_end.ends_with('=')
        || trimmed_end.ends_with(',')
        || trimmed_end.ends_with('+')
        || trimmed_end.ends_with("&&")
        || trimmed_end.ends_with("||")
        || (trimmed_end.ends_with('.') && !trimmed_end.ends_with(".."))
}

fn enclosing_fn(lines: &[&str], code_starts: &[bool], from_line: usize) -> Option<String> {
    cstyle::find_enclosing_function(
        lines,
        code_starts,
        from_line,
        strip_line,
        find_header_start,
        parse_fn_name,
    )
}

fn fn_name_for_brace(lines: &[&str], brace_line: usize, brace_col: usize) -> Option<String> {
    let header_start = find_header_start(lines, brace_line);
    let header = collect_header_text(lines, header_start, brace_line, brace_col, strip_line);
    parse_fn_name(&header)
}

fn find_header_start(lines: &[&str], brace_line: usize) -> usize {
    let mut header_start = brace_line;
    let min_back = brace_line.saturating_sub(14);
    while header_start > min_back {
        let cur = strip_line(lines[header_start]);
        let ct = cur.trim();
        if parse_fn_name(ct).is_some() {
            break;
        }
        let prev = strip_line(lines[header_start - 1]);
        let pt = prev.trim();
        if pt.is_empty()
            || pt.ends_with(';')
            || pt.ends_with('{')
            || pt.ends_with('}')
            || pt.starts_with("#[")
        {
            break;
        }
        header_start -= 1;
    }
    header_start
}

/// Parses a Rust `fn` name from the header text before `{`.
fn parse_fn_name(header: &str) -> Option<String> {
    let h = header.trim();
    // Find standalone `fn` keyword not preceded by `:` or `->` (avoiding `fn(i32) -> i32` function pointer types).
    let mut search_from = 0;
    while let Some(rel) = h[search_from..].find("fn") {
        let pos = search_from + rel;
        let before_ok = pos == 0 || !h[..pos].chars().next_back().is_some_and(is_ident_char);
        let after = &h[pos + 2..];
        let after_ok = after.starts_with(|c: char| c.is_whitespace());
        if before_ok && after_ok {
            let prefix = h[..pos].trim();
            let prefix_ok = is_valid_fn_prefix(prefix);
            if prefix_ok {
                let name: String = after
                    .trim_start()
                    .chars()
                    .take_while(|c| is_ident_char(*c))
                    .collect();
                if !name.is_empty() && !is_keyword(&name) {
                    return Some(name);
                }
            }
        }
        search_from = pos + 2;
    }
    None
}

fn is_valid_fn_prefix(prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    // Allow visibility (`pub`, `pub(crate)`, `pub(super)`, `pub(in ...)`) and qualifiers (`const`, `async`, `unsafe`, `default`, `extern`).
    let mut rest = prefix;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(after_pub) = rest.strip_prefix("pub") {
            if after_pub.starts_with('(') {
                let Some(close) = after_pub.find(')') else {
                    return false;
                };
                rest = &after_pub[close + 1..];
                continue;
            }
            if after_pub.is_empty() || after_pub.starts_with(char::is_whitespace) {
                rest = after_pub;
                continue;
            }
            return false;
        }
        let mut matched = false;
        for kw in ["default", "const", "async", "unsafe", "extern"] {
            if let Some(after) = rest.strip_prefix(kw)
                && (after.is_empty() || after.starts_with(char::is_whitespace))
            {
                rest = after;
                matched = true;
                break;
            }
        }
        if !matched {
            return false;
        }
    }
    true
}

fn detect_fn_param_header(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize, String, Option<String>)> {
    let max_fwd = (sel_line + 14).min(lines.len().saturating_sub(1));
    let mut brace_line = None;
    let mut brace_col = 0usize;

    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(sel_line) {
        let stripped = strip_line(line);
        if let Some(pos) = find_body_open_brace(&stripped) {
            if idx == sel_line && col_byte > pos {
                return None;
            }
            brace_line = Some(idx);
            brace_col = pos;
            break;
        }
        if stripped.trim().ends_with(';') {
            return None;
        }
    }

    let b_line = brace_line?;
    let header_start = find_header_start(lines, b_line);
    if sel_line < header_start || sel_line > b_line {
        return None;
    }

    let header = collect_header_text(lines, header_start, b_line, brace_col, strip_line);
    let fn_name = parse_fn_name(&header)?;
    let header_indent = leading_whitespace(lines[header_start]).to_owned();
    Some((b_line, brace_col, header_indent, Some(fn_name)))
}

fn detect_control_block_header(lines: &[&str], stmt_start: usize) -> Option<(usize, usize)> {
    let stripped_first = strip_line(lines[stmt_start]);
    let trimmed = stripped_first.trim();
    let t = trimmed
        .strip_prefix('}')
        .map(str::trim_start)
        .unwrap_or(trimmed);
    let t = t.strip_prefix("else ").map(str::trim_start).unwrap_or(t);
    let is_control = starts_with_kw(t, "if")
        || starts_with_kw(t, "for")
        || starts_with_kw(t, "while")
        || starts_with_kw(t, "loop");
    if !is_control {
        return None;
    }

    let max_fwd = (stmt_start + 6).min(lines.len().saturating_sub(1));
    let mut parens = 0i32;
    let mut brackets = 0i32;
    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(stmt_start) {
        let stripped = strip_line(line);
        for (byte_idx, ch) in stripped.char_indices() {
            match ch {
                '(' => parens += 1,
                ')' => parens -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                '{' if parens <= 0 && brackets <= 0 => return Some((idx, byte_idx)),
                ';' if parens <= 0 && brackets <= 0 => return None,
                _ => {}
            }
        }
    }
    None
}

fn is_code_block_brace(lines: &[&str], line_idx: usize, brace_col: usize, stripped: &str) -> bool {
    let before = stripped[..brace_col].trim_end();
    if before.is_empty()
        || before.ends_with(';')
        || before.ends_with('{')
        || before.ends_with("=>")
        || before.ends_with('|')
    {
        return true;
    }
    let trimmed = before.trim_start();
    let t = trimmed
        .strip_prefix('}')
        .map(str::trim_start)
        .unwrap_or(trimmed);
    if starts_with_kw(t, "if")
        || starts_with_kw(t, "for")
        || starts_with_kw(t, "while")
        || starts_with_kw(t, "loop")
        || starts_with_kw(t, "else")
    {
        return true;
    }
    fn_name_for_brace(lines, line_idx, brace_col).is_some()
}

// ---------------------------------------------------------------------------
// Rust closures (`|x| { ... }` / `|x| expr`) and `match` arms (`Pat => ...`)
// ---------------------------------------------------------------------------

/// Finds a closure parameter list `|...|` on `sel_line` enclosing `col_byte`, returning
/// `(open_pipe, close_pipe)` if it is a genuine closure (not bitwise OR or `||`).
fn find_enclosing_closure_pipes(stripped: &str, col_byte: usize) -> Option<(usize, usize)> {
    let bytes = stripped.as_bytes();
    let col = col_byte.min(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'|' {
            // Skip `||` logical OR or empty closure `||` (nothing to select inside `||`).
            if bytes.get(i + 1) == Some(&b'|') {
                i += 2;
                continue;
            }
            // A closure opening `|` is preceded by start, whitespace, `(`, `[`, `{`, `,`, `=`, `:`, or `move`.
            let before = stripped[..i].trim_end();
            let valid_start = before.is_empty()
                || before.ends_with(['(', '[', '{', ',', '=', ':', ';'])
                || before.ends_with("move");
            if valid_start && let Some(rel_close) = stripped[i + 1..].find('|') {
                let close = i + 1 + rel_close;
                // Reject `||` as closing pipe and reject `;` inside `|...|`.
                let inside = &stripped[i + 1..close];
                if bytes.get(close + 1) != Some(&b'|') && !inside.contains(';') {
                    if col > i && col <= close {
                        return Some((i, close));
                    }
                    i = close + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    None
}

fn find_brace_after_closure_pipe(
    lines: &[&str],
    pipe_line: usize,
    close_pipe: usize,
) -> Option<(usize, usize)> {
    let stripped = strip_line(lines[pipe_line]);
    let rest = &stripped[(close_pipe + 1).min(stripped.len())..];
    // Allow optional return type `-> RetType` before `{`.
    let mut after_ret = rest.trim_start();
    let mut offset = rest.len() - after_ret.len();
    if let Some(r) = after_ret.strip_prefix("->") {
        // Scan up to `{` on the same line (stop at `;` or `,`).
        if let Some(b_rel) = find_body_open_brace(r)
            && !r[..b_rel].contains(';')
        {
            return Some((pipe_line, close_pipe + 1 + offset + 2 + b_rel));
        }
        return None;
    }
    if after_ret.starts_with('{') {
        return Some((pipe_line, close_pipe + 1 + offset));
    }
    // Check next line if nothing follows `|` on this line.
    if after_ret.is_empty() && pipe_line + 1 < lines.len() {
        let next = strip_line(lines[pipe_line + 1]);
        after_ret = next.trim_start();
        offset = next.len() - after_ret.len();
        if after_ret.starts_with('{') {
            return Some((pipe_line + 1, offset));
        }
    }
    None
}

fn detect_closure_param_header(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize, String, Option<String>)> {
    let stripped = strip_line(lines[sel_line]);
    let (_, close_pipe) = find_enclosing_closure_pipes(&stripped, col_byte)?;
    let (brace_line, brace_col) = find_brace_after_closure_pipe(lines, sel_line, close_pipe)?;
    let header_indent = leading_whitespace(lines[sel_line]).to_owned();
    let scope = enclosing_fn(lines, code_starts, sel_line);
    Some((brace_line, brace_col, header_indent, scope))
}

fn is_cursor_in_expression_closure(stripped: &str, col_byte: usize) -> bool {
    let col = col_byte.min(stripped.len());

    // 1. Cursor inside `|params|` NOT followed by `{`.
    if let Some((_, close_pipe)) = find_enclosing_closure_pipes(stripped, col) {
        let rest = stripped[close_pipe + 1..].trim_start();
        if !rest.starts_with('{') && !(rest.starts_with("->") && rest.contains('{')) {
            return true;
        }
        return false;
    }

    // 2. Cursor in expression body after `|params|` on the same line (not inside a `{ ... }` block).
    let bytes = stripped.as_bytes();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    let mut i = col;
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b')' => paren += 1,
            b'(' => paren -= 1,
            b']' => bracket += 1,
            b'[' => bracket -= 1,
            b'}' => brace += 1,
            b'{' => {
                brace -= 1;
                if brace < 0 {
                    return false;
                }
            }
            b';' if paren <= 0 && bracket <= 0 && brace <= 0 => return false,
            b'|' if paren <= 0 && bracket <= 0 && brace <= 0 => {
                // Check if this `|` closes a closure header (either `||` or `|...|`).
                let rest = stripped[i + 1..].trim_start();
                if rest.starts_with('{') {
                    return false;
                }
                if i > 0 && bytes[i - 1] == b'|' {
                    let before = stripped[..i - 1].trim_end();
                    if before.is_empty()
                        || before.ends_with(['(', '[', '{', ',', '=', ':', ';'])
                        || before.ends_with("move")
                    {
                        return true;
                    }
                    return false;
                }
                // Find matching opening `|`.
                if let Some(open) = stripped[..i].rfind('|') {
                    let before = stripped[..open].trim_end();
                    if before.is_empty()
                        || before.ends_with(['(', '[', '{', ',', '=', ':', ';'])
                        || before.ends_with("move")
                    {
                        return true;
                    }
                }
                return false;
            }
            _ => {}
        }
    }

    false
}

/// Handles Rust `match` arms on `sel_line`:
/// - `Some(v) => { ... }` with cursor on `v` -> returns `Some(Some(placement))` inside `{`.
/// - `Some(v) => v + 1,` -> returns `Some(None)` to skip editing expression arms safely.
/// - Not a match arm -> returns `None`.
fn handle_match_arm(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    col_byte: usize,
    indent_unit: &str,
) -> Option<Option<(InsertAnchor, String, Option<String>)>> {
    let stripped = strip_line(lines[sel_line]);
    let bytes = stripped.as_bytes();
    let mut arrow_col = None;
    let mut paren = 0i32;
    let mut brace = 0i32;

    for i in 0..bytes.len().saturating_sub(1) {
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'{' => brace += 1,
            b'}' => brace -= 1,
            b'=' if bytes[i + 1] == b'>' && paren <= 0 && brace <= 0 => {
                arrow_col = Some(i);
                break;
            }
            _ => {}
        }
    }

    let arrow = arrow_col?;
    let after = &stripped[arrow + 2..];
    let after_trim = after.trim_start();
    let brace_offset = after.len() - after_trim.len();

    if after_trim.starts_with('{') {
        let brace_col = arrow + 2 + brace_offset;
        if col_byte <= brace_col {
            let scope = enclosing_fn(lines, code_starts, sel_line);
            if has_same_line_body_after_brace(&stripped, brace_col) {
                return Some(Some((
                    InsertAnchor::InlineAfterBrace {
                        line: sel_line,
                        col_byte: brace_col,
                    },
                    String::new(),
                    scope,
                )));
            }
            let header_indent = leading_whitespace(lines[sel_line]).to_owned();
            let body_indent = child_indent(lines, sel_line, &header_indent, indent_unit);
            return Some(Some((
                InsertAnchor::AfterLine(sel_line),
                body_indent,
                scope,
            )));
        }
        // Cursor is inside the single-line block `{ ... }` after `=>`; let `detect_same_line_block_body` handle it.
        return None;
    }

    // Expression-body match arm (`Pat => expr,`): conservatively skip.
    Some(None)
}
