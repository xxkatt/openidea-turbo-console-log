//! Java lexical analysis, variable extraction, and placement.

use openidea_plugin::Range;

use crate::lang::cstyle::{
    self, ExtractConfig, collect_header_text, detect_same_line_block_body, find_body_open_brace,
    find_matching_open_paren, has_same_line_body_after_brace,
};
use crate::placement::InsertAnchor;
use crate::text::{child_indent, leading_whitespace, utf16_col_to_byte};

// ---------------------------------------------------------------------------
// Lexical analysis
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct JavaLexState {
    in_block_comment: bool,
    in_text_block: bool,
}

impl JavaLexState {
    fn is_code_start(&self) -> bool {
        !self.in_block_comment && !self.in_text_block
    }

    fn advance_line(&mut self, line: &str) {
        let bytes = line.as_bytes();
        let mut i = 0;
        let mut quote: Option<u8> = None;

        while i < bytes.len() {
            if self.in_block_comment {
                if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    self.in_block_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if self.in_text_block {
                if bytes[i] == b'\\' {
                    i += if i + 1 < bytes.len() { 2 } else { 1 };
                } else if bytes[i..].starts_with(b"\"\"\"") {
                    self.in_text_block = false;
                    i += 3;
                } else {
                    i += 1;
                }
                continue;
            }
            if let Some(q) = quote {
                if bytes[i] == b'\\' {
                    i += if i + 1 < bytes.len() { 2 } else { 1 };
                } else if bytes[i] == q {
                    quote = None;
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
                self.in_block_comment = true;
                i += 2;
                continue;
            }
            if bytes[i..].starts_with(b"\"\"\"") {
                self.in_text_block = true;
                i += 3;
                continue;
            }
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                quote = Some(bytes[i]);
                i += 1;
                continue;
            }
            i += 1;
        }
    }
}

pub fn analyze_code_starts(lines: &[&str]) -> Vec<bool> {
    let mut state = JavaLexState::default();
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
    let mut in_block_comment = false;
    let mut in_text_block = false;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        if in_block_comment {
            if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                out.extend_from_slice(b"  ");
                in_block_comment = false;
                i += 2;
            } else {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if in_text_block {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.extend_from_slice(b"  ");
                i += 2;
            } else if bytes[i..].starts_with(b"\"\"\"") {
                out.extend_from_slice(b"   ");
                in_text_block = false;
                i += 3;
            } else {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.extend_from_slice(b"  ");
                i += 2;
            } else if bytes[i] == q {
                out.push(b' ');
                quote = None;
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
            in_block_comment = true;
            i += 2;
            continue;
        }
        if bytes[i..].starts_with(b"\"\"\"") {
            out.extend_from_slice(b"   ");
            in_text_block = true;
            i += 3;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            out.push(b' ');
            quote = Some(bytes[i]);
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
    c.is_alphanumeric() || c == '_' || c == '$'
}

pub fn is_keyword(s: &str) -> bool {
    matches!(
        s,
        "abstract"
            | "assert"
            | "boolean"
            | "break"
            | "byte"
            | "case"
            | "catch"
            | "char"
            | "class"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extends"
            | "false"
            | "final"
            | "finally"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "implements"
            | "import"
            | "instanceof"
            | "int"
            | "interface"
            | "long"
            | "native"
            | "new"
            | "null"
            | "package"
            | "permits"
            | "private"
            | "protected"
            | "public"
            | "record"
            | "return"
            | "sealed"
            | "short"
            | "static"
            | "strictfp"
            | "super"
            | "switch"
            | "synchronized"
            | "throw"
            | "throws"
            | "transient"
            | "true"
            | "try"
            | "var"
            | "void"
            | "volatile"
            | "while"
            | "yield"
    )
}

pub fn extract_variable(text: &str, lines: &[&str], sel: Range) -> Option<String> {
    let cfg = ExtractConfig {
        allow_dollar: true,
        allow_double_colon: false,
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
            .take_while(|c| is_ident_char(*c) || *c == '.')
            .collect();
        let expr = expr.trim_end_matches('.');
        if !expr.is_empty() && !is_keyword(expr) {
            return Some(expr.to_owned());
        }
    }

    // Variable declaration or assignment: `[final] Type name = ...;` or `name = ...;`
    let eq_idx = find_assignment_eq(trimmed)?;
    let lhs = trimmed[..eq_idx].trim_end();
    let name_start = lhs
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)?;
    let name = &lhs[name_start..];
    if !name.is_empty() && !is_keyword(name) {
        Some(name.to_owned())
    } else {
        None
    }
}

fn find_assignment_eq(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut paren = 0i32;
    let mut angle = 0i32;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'<' => angle += 1,
            b'>' => angle -= 1,
            b'=' if paren == 0 && angle == 0 => {
                let prev = i.checked_sub(1).and_then(|p| bytes.get(p).copied());
                let next = bytes.get(i + 1).copied();
                if next != Some(b'=') && !matches!(prev, Some(b'!' | b'<' | b'>' | b'=')) {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Placement & enclosing method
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

    // 1. Inline block lambda parameters: `list.forEach(item -> { ... })`, `(a, b) -> { ... }`
    if let Some((brace_line, brace_col, header_indent, scope)) =
        detect_lambda_param_header(lines, code_starts, sel_line, col_byte)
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

    // 2. Method or constructor parameter header before its opening `{`.
    if let Some((brace_line, brace_col, header_indent, fn_name)) =
        detect_method_param_header(lines, sel_line, col_byte)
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

    // 3. Expression-body lambda (`item -> item.getName()`): conservatively skip.
    if is_cursor_in_expression_lambda(lines, sel_line, col_byte) {
        return None;
    }

    // 4. Cursor inside a single-line `{ ... }` block.
    if let Some(placed) = detect_same_line_block_body(
        lines,
        code_starts,
        sel_line,
        col_byte,
        strip_line,
        is_code_block_brace,
        fn_name_for_brace,
        enclosing_fn,
        |stmt_trimmed, _| is_return_or_throw(stmt_trimmed),
    ) {
        return Some(placed);
    }

    // 5. Enclosing method & statement start.
    let scope = enclosing_fn(lines, code_starts, sel_line);
    let stmt_start =
        cstyle::find_statement_start(lines, code_starts, sel_line, strip_line, is_stmt_brace_line);
    let stmt_indent = leading_whitespace(lines[stmt_start]).to_owned();
    let start_stripped = strip_line(lines[stmt_start]);
    let trimmed_start = start_stripped.trim();

    // 6. `return` / `throw` -> before statement.
    if is_return_or_throw(trimmed_start) {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 7. `switch (...) {` -> before switch.
    if trimmed_start.starts_with("switch ") || trimmed_start.starts_with("switch(") {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 8. `case ...:` / `default:` -> inside case branch.
    if is_switch_case_label(trimmed_start) {
        let body_indent = child_indent(lines, stmt_start, &stmt_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(stmt_start), body_indent, scope));
    }

    // 9. Control-flow block headers (`if`, `else if`, `for`, `while`, `catch`, `try (...)`, `synchronized`).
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

    // 10. Normal or multi-line statement.
    let end_line = cstyle::find_statement_end(
        lines,
        code_starts,
        stmt_start,
        strip_line,
        continues_next_line,
    );
    Some((InsertAnchor::AfterLine(end_line), stmt_indent, scope))
}

fn is_return_or_throw(trimmed: &str) -> bool {
    trimmed.starts_with("return ")
        || trimmed.starts_with("return(")
        || trimmed == "return"
        || trimmed.starts_with("return;")
        || trimmed.starts_with("throw ")
        || trimmed.starts_with("throw(")
}

fn is_switch_case_label(trimmed: &str) -> bool {
    (trimmed.starts_with("case ") || trimmed == "default:") && trimmed.ends_with(':')
}

fn is_stmt_brace_line(trimmed: &str) -> bool {
    // Anonymous class or array initializer inside a statement (not a method/control block).
    trimmed.contains("new ") || trimmed.ends_with("= {") || trimmed.ends_with("({")
}

fn continues_next_line(trimmed_end: &str) -> bool {
    trimmed_end.ends_with('=')
        || trimmed_end.ends_with(',')
        || trimmed_end.ends_with('+')
        || trimmed_end.ends_with('?')
        || trimmed_end.ends_with(':')
        || trimmed_end.ends_with("&&")
        || trimmed_end.ends_with("||")
        || trimmed_end.ends_with('.')
}

fn enclosing_fn(lines: &[&str], code_starts: &[bool], from_line: usize) -> Option<String> {
    cstyle::find_enclosing_function(
        lines,
        code_starts,
        from_line,
        strip_line,
        find_header_start,
        parse_method_name,
    )
}

fn fn_name_for_brace(lines: &[&str], brace_line: usize, brace_col: usize) -> Option<String> {
    let header_start = find_header_start(lines, brace_line);
    let header = collect_header_text(lines, header_start, brace_line, brace_col, strip_line);
    parse_method_name(&header)
}

fn find_header_start(lines: &[&str], brace_line: usize) -> usize {
    let mut header_start = brace_line;
    let min_back = brace_line.saturating_sub(8);
    while header_start > min_back {
        let prev = strip_line(lines[header_start - 1]);
        let pt = prev.trim();
        if pt.is_empty()
            || pt.ends_with(';')
            || pt.ends_with('{')
            || pt.ends_with('}')
            || pt.starts_with('@')
        {
            break;
        }
        header_start -= 1;
    }
    header_start
}

/// Parses a Java method or constructor name from the header text before `{`.
fn parse_method_name(header: &str) -> Option<String> {
    let h = header.trim();
    if h.is_empty() || h.contains("->") {
        return None;
    }

    // Strip optional trailing `throws Ex1, Ex2` clause.
    let without_throws = strip_throws_clause(h).trim_end();
    if !without_throws.ends_with(')') {
        return None;
    }

    let open_paren = find_matching_open_paren(without_throws.as_bytes(), without_throws.len() - 1)?;
    let before_paren = without_throws[..open_paren].trim_end();
    let name_start = before_paren
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)?;
    let name = &before_paren[name_start..];
    if name.is_empty() || is_keyword(name) {
        return None;
    }

    // Reject class/record declarations (`record Point(int x)`) and `new Foo(...) {`.
    let prefix = before_paren[..name_start].trim();
    if prefix.split_whitespace().any(|tok| {
        matches!(
            tok,
            "class"
                | "interface"
                | "enum"
                | "record"
                | "new"
                | "if"
                | "for"
                | "while"
                | "switch"
                | "catch"
                | "return"
        )
    }) {
        return None;
    }

    // Must have either a return type / modifier before the name (method) or be a constructor
    // (capitalized name with optional visibility modifiers). Reject bare function calls like `foo(x)`.
    let has_valid_prefix = if prefix.is_empty() {
        name.chars().next().is_some_and(char::is_uppercase)
    } else {
        !prefix.ends_with('.') && !prefix.ends_with('=') && !prefix.ends_with('(')
    };
    if !has_valid_prefix {
        return None;
    }

    Some(name.to_owned())
}

fn strip_throws_clause(h: &str) -> &str {
    let bytes = h.as_bytes();
    let mut paren = 0i32;
    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b')' => paren += 1,
            b'(' => paren -= 1,
            _ => {}
        }
        if paren == 0 && bytes[i..].starts_with(b"throws") {
            let before_ok = i == 0 || !h[..i].chars().next_back().is_some_and(is_ident_char);
            let after = &h[i + "throws".len()..];
            let after_ok = after.is_empty() || !after.chars().next().is_some_and(is_ident_char);
            if before_ok && after_ok {
                return &h[..i];
            }
        }
    }
    h
}

fn detect_method_param_header(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize, String, Option<String>)> {
    let max_fwd = (sel_line + 8).min(lines.len().saturating_sub(1));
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
    let fn_name = parse_method_name(&header)?;
    let header_indent = leading_whitespace(lines[header_start]).to_owned();
    Some((b_line, brace_col, header_indent, Some(fn_name)))
}

fn detect_control_block_header(lines: &[&str], stmt_start: usize) -> Option<(usize, usize)> {
    let stripped_first = strip_line(lines[stmt_start]);
    let trimmed = stripped_first.trim();
    let is_control = trimmed.starts_with("if ")
        || trimmed.starts_with("if(")
        || trimmed.starts_with("else if ")
        || trimmed.starts_with("else if(")
        || trimmed.starts_with("} else if ")
        || trimmed.starts_with("} else if(")
        || trimmed.starts_with("for ")
        || trimmed.starts_with("for(")
        || trimmed.starts_with("while ")
        || trimmed.starts_with("while(")
        || trimmed.starts_with("catch ")
        || trimmed.starts_with("catch(")
        || trimmed.starts_with("} catch ")
        || trimmed.starts_with("} catch(")
        || trimmed.starts_with("try (")
        || trimmed.starts_with("try(")
        || trimmed.starts_with("synchronized ")
        || trimmed.starts_with("synchronized(");
    if !is_control {
        return None;
    }

    let max_fwd = (stmt_start + 6).min(lines.len().saturating_sub(1));
    let mut parens = 0i32;
    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(stmt_start) {
        let stripped = strip_line(line);
        for (byte_idx, ch) in stripped.char_indices() {
            match ch {
                '(' => parens += 1,
                ')' => parens -= 1,
                '{' if parens <= 0 => return Some((idx, byte_idx)),
                ';' if parens <= 0 => return None,
                _ => {}
            }
        }
    }
    None
}

fn is_code_block_brace(lines: &[&str], line_idx: usize, brace_col: usize, stripped: &str) -> bool {
    let before = stripped[..brace_col].trim_end();
    if before.is_empty() || before.ends_with(';') || before.ends_with('{') || before.ends_with("->")
    {
        return true;
    }
    if before.ends_with(['(', '[', '=', ',']) {
        return false;
    }
    if matches_trailing_kw(before, "else")
        || matches_trailing_kw(before, "do")
        || matches_trailing_kw(before, "try")
        || matches_trailing_kw(before, "finally")
    {
        return true;
    }
    if before.ends_with(')')
        && let Some(open) = find_matching_open_paren(before.as_bytes(), before.len() - 1)
    {
        let bp = before[..open].trim_end();
        if ["if", "for", "while", "catch", "try", "synchronized"]
            .iter()
            .any(|kw| matches_trailing_kw(bp, kw))
        {
            return true;
        }
    }
    fn_name_for_brace(lines, line_idx, brace_col).is_some()
}

fn matches_trailing_kw(s: &str, kw: &str) -> bool {
    let Some(rest) = s.strip_suffix(kw) else {
        return false;
    };
    rest.is_empty() || !rest.chars().next_back().is_some_and(is_ident_char)
}

// ---------------------------------------------------------------------------
// Java Lambda (`->`) detection
// ---------------------------------------------------------------------------

fn detect_lambda_param_header(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize, String, Option<String>)> {
    let (arrow_line, arrow_col) = find_lambda_arrow_forward(lines, sel_line, col_byte)?;
    if !cursor_is_in_lambda_params(lines, sel_line, col_byte, arrow_line, arrow_col) {
        return None;
    }
    let (brace_line, brace_col) = find_brace_after_lambda_arrow(lines, arrow_line, arrow_col)?;
    let header_indent = leading_whitespace(lines[sel_line]).to_owned();
    let scope = enclosing_fn(lines, code_starts, sel_line);
    Some((brace_line, brace_col, header_indent, scope))
}

fn is_cursor_in_expression_lambda(lines: &[&str], sel_line: usize, col_byte: usize) -> bool {
    let stripped = strip_line(lines[sel_line]);
    let bytes = stripped.as_bytes();
    let col = col_byte.min(bytes.len());

    // 1. Cursor in params before expression `->`
    if let Some((arrow_line, arrow_col)) = find_lambda_arrow_forward(lines, sel_line, col)
        && find_brace_after_lambda_arrow(lines, arrow_line, arrow_col).is_none()
        && cursor_is_in_lambda_params(lines, sel_line, col, arrow_line, arrow_col)
    {
        return true;
    }

    // 2. Cursor after expression `->` on same line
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
            b'>' if i > 0 && bytes[i - 1] == b'-' && paren <= 0 && bracket <= 0 => {
                return find_brace_after_lambda_arrow(lines, sel_line, i - 1).is_none();
            }
            _ => {}
        }
    }

    false
}

fn find_lambda_arrow_forward(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize)> {
    let max_fwd = (sel_line + 3).min(lines.len().saturating_sub(1));
    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(sel_line) {
        let stripped = strip_line(line);
        let start = if idx == sel_line {
            col_byte.min(stripped.len())
        } else {
            0
        };
        let bytes = stripped.as_bytes();
        let mut i = start;
        while i + 1 < bytes.len() {
            if bytes[i] == b';' {
                return None;
            }
            if bytes[i] == b'-' && bytes[i + 1] == b'>' {
                return Some((idx, i));
            }
            i += 1;
        }
    }
    None
}

fn find_brace_after_lambda_arrow(
    lines: &[&str],
    arrow_line: usize,
    arrow_col: usize,
) -> Option<(usize, usize)> {
    let max_fwd = (arrow_line + 2).min(lines.len().saturating_sub(1));
    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(arrow_line) {
        let stripped = strip_line(line);
        let start = if idx == arrow_line {
            (arrow_col + 2).min(stripped.len())
        } else {
            0
        };
        for (rel, b) in stripped[start..].bytes().enumerate() {
            if matches!(b, b' ' | b'\t' | b'\r') {
                continue;
            }
            if b == b'{' {
                return Some((idx, start + rel));
            }
            return None;
        }
    }
    None
}

fn cursor_is_in_lambda_params(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
    arrow_line: usize,
    arrow_col: usize,
) -> bool {
    if sel_line != arrow_line {
        return false;
    }
    let stripped = strip_line(lines[sel_line]);
    let before_arrow = stripped[..arrow_col].trim_end();
    if before_arrow.ends_with(')')
        && let Some(open) =
            find_matching_open_paren(before_arrow.as_bytes(), before_arrow.len() - 1)
    {
        return col_byte > open && col_byte <= arrow_col;
    }
    let param_start = before_arrow
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i);
    if let Some(ps) = param_start {
        // Ensure it's not a switch `case X ->`
        let before_param = before_arrow[..ps].trim_end();
        if matches_trailing_kw(before_param, "case") || matches_trailing_kw(before_arrow, "default")
        {
            return false;
        }
        return col_byte >= ps && col_byte <= before_arrow.len();
    }
    false
}
