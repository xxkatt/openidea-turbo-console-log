//! Python lexical analysis, variable extraction, placement, and batch log detection.

use openidea_plugin::Range;
use openidea_plugin::text::offset;

use crate::placement::InsertAnchor;
use crate::text::{child_indent, leading_whitespace, utf16_col_to_byte};

// ---------------------------------------------------------------------------
// Lexical analysis
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PyQuote {
    Single,
    Double,
    TripleSingle,
    TripleDouble,
}

#[derive(Clone, Debug, Default)]
struct PyLexState {
    in_quote: Option<PyQuote>,
}

impl PyLexState {
    fn is_code_start(&self) -> bool {
        self.in_quote.is_none()
    }

    fn advance_line(&mut self, line: &str) {
        let bytes = line.as_bytes();
        let mut i = 0;

        while i < bytes.len() {
            if let Some(q) = self.in_quote {
                match q {
                    PyQuote::TripleSingle => {
                        if bytes[i] == b'\\' {
                            i += if i + 1 < bytes.len() { 2 } else { 1 };
                        } else if bytes[i..].starts_with(b"'''") {
                            self.in_quote = None;
                            i += 3;
                        } else {
                            i += 1;
                        }
                    }
                    PyQuote::TripleDouble => {
                        if bytes[i] == b'\\' {
                            i += if i + 1 < bytes.len() { 2 } else { 1 };
                        } else if bytes[i..].starts_with(b"\"\"\"") {
                            self.in_quote = None;
                            i += 3;
                        } else {
                            i += 1;
                        }
                    }
                    PyQuote::Single | PyQuote::Double => {
                        let delim = if q == PyQuote::Single { b'\'' } else { b'"' };
                        if bytes[i] == b'\\' {
                            if i + 1 < bytes.len() {
                                i += 2;
                            } else {
                                // Line continuation inside single-line string; stays open.
                                return;
                            }
                        } else if bytes[i] == delim {
                            self.in_quote = None;
                            i += 1;
                        } else {
                            i += 1;
                        }
                    }
                }
                continue;
            }

            if bytes[i] == b'#' {
                break;
            }
            if bytes[i..].starts_with(b"'''") {
                self.in_quote = Some(PyQuote::TripleSingle);
                i += 3;
                continue;
            }
            if bytes[i..].starts_with(b"\"\"\"") {
                self.in_quote = Some(PyQuote::TripleDouble);
                i += 3;
                continue;
            }
            if bytes[i] == b'\'' {
                self.in_quote = Some(PyQuote::Single);
                i += 1;
                continue;
            }
            if bytes[i] == b'"' {
                self.in_quote = Some(PyQuote::Double);
                i += 1;
                continue;
            }
            i += 1;
        }

        // Single-quoted / double-quoted strings cannot span lines without trailing `\`.
        if matches!(self.in_quote, Some(PyQuote::Single | PyQuote::Double)) {
            self.in_quote = None;
        }
    }
}

/// Returns a `Vec<bool>` indicating whether each line starts in executable Python code
/// (outside multiline triple-quoted strings and line-continued strings).
pub fn analyze_code_starts(lines: &[&str]) -> Vec<bool> {
    let mut state = PyLexState::default();
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        out.push(state.is_code_start());
        state.advance_line(line);
    }
    out
}

/// Replaces Python string literals and `#` comments on a single line with spaces of the same byte length.
pub fn strip_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_quote: Option<PyQuote> = None;

    while i < bytes.len() {
        if let Some(q) = in_quote {
            match q {
                PyQuote::TripleSingle => {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        out.extend_from_slice(b"  ");
                        i += 2;
                    } else if bytes[i..].starts_with(b"'''") {
                        out.extend_from_slice(b"   ");
                        in_quote = None;
                        i += 3;
                    } else {
                        out.push(b' ');
                        i += 1;
                    }
                }
                PyQuote::TripleDouble => {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        out.extend_from_slice(b"  ");
                        i += 2;
                    } else if bytes[i..].starts_with(b"\"\"\"") {
                        out.extend_from_slice(b"   ");
                        in_quote = None;
                        i += 3;
                    } else {
                        out.push(b' ');
                        i += 1;
                    }
                }
                PyQuote::Single | PyQuote::Double => {
                    let delim = if q == PyQuote::Single { b'\'' } else { b'"' };
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        out.extend_from_slice(b"  ");
                        i += 2;
                    } else if bytes[i] == delim {
                        out.push(b' ');
                        in_quote = None;
                        i += 1;
                    } else {
                        out.push(b' ');
                        i += 1;
                    }
                }
            }
            continue;
        }

        if bytes[i] == b'#' {
            out.resize(bytes.len(), b' ');
            break;
        }
        if bytes[i..].starts_with(b"'''") {
            out.extend_from_slice(b"   ");
            in_quote = Some(PyQuote::TripleSingle);
            i += 3;
            continue;
        }
        if bytes[i..].starts_with(b"\"\"\"") {
            out.extend_from_slice(b"   ");
            in_quote = Some(PyQuote::TripleDouble);
            i += 3;
            continue;
        }
        if bytes[i] == b'\'' {
            out.push(b' ');
            in_quote = Some(PyQuote::Single);
            i += 1;
            continue;
        }
        if bytes[i] == b'"' {
            out.push(b' ');
            in_quote = Some(PyQuote::Double);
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

pub fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn is_keyword(s: &str) -> bool {
    matches!(
        s,
        "False"
            | "None"
            | "True"
            | "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
            | "match"
            | "case"
    )
}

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

    if let Some(expr) = extract_indexed_at_bracket(line, col_byte) {
        return Some(expr);
    }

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

        start = extend_member_chain_left(line, start);

        let expr = &line[start..end];
        if !expr.is_empty() && !is_keyword(expr) {
            return Some(expr.to_owned());
        }
    }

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
    let ident_start = line[..open_bracket]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)?;
    if ident_start >= open_bracket {
        return None;
    }
    let start = extend_member_chain_left(line, ident_start);
    let expr = &line[start..=close_bracket];
    if !expr.is_empty() && !is_keyword(expr) {
        Some(expr.to_owned())
    } else {
        None
    }
}

fn extend_member_chain_left(line: &str, mut start: usize) -> usize {
    let bytes = line.as_bytes();
    loop {
        let before = &line[..start];
        if !before.ends_with('.') || before.ends_with("..") {
            break;
        }
        let mut prev_end = start - 1;
        while prev_end > 0 && bytes[prev_end - 1] == b']' {
            let Some(open) = find_matching_open_bracket(bytes, prev_end - 1) else {
                return start;
            };
            prev_end = open;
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
            b'\'' | b'"' => quote = Some(b),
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

    // Simple assignment or annotated assignment: `name = ...`, `name: Type = ...`, `self.x = ...`
    let ident: String = trimmed
        .chars()
        .take_while(|c| is_ident_char(*c) || *c == '.')
        .collect();
    let ident = ident.trim_end_matches('.');
    if ident.is_empty() || is_keyword(ident) {
        return None;
    }
    let after = trimmed[ident.len()..].trim_start();
    if (after.starts_with('=') && !after.starts_with("=="))
        || after.starts_with("+=")
        || after.starts_with("-=")
        || after.starts_with("*=")
        || after.starts_with("/=")
    {
        return Some(ident.to_owned());
    }
    if after.starts_with(':') && !after.starts_with(":=") {
        // Annotated variable `x: int = 1` (distinguish from `case x:` or dict key)
        if after.contains('=') && !after.ends_with(':') {
            return Some(ident.to_owned());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Placement & enclosing scope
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

    // 1. Skip cursor inside a `lambda ...: ...` expression (params or body).
    if is_cursor_in_lambda(&stripped_sel, col_byte) {
        return None;
    }

    // 2. Cursor inside a `def` / `async def` header (single-line or multi-line).
    if let Some(placed) = detect_def_header(lines, code_starts, sel_line, col_byte, indent_unit) {
        return Some(placed);
    }

    // 3. Statement start (multi-line calls, dicts, lists, backslash continuations).
    let stmt_start = find_statement_start(lines, code_starts, sel_line);
    let stmt_indent = leading_whitespace(lines[stmt_start]).to_owned();
    let scope = find_enclosing_function(lines, code_starts, stmt_start);
    let trimmed_start = strip_line(lines[stmt_start]);
    let trimmed_start = trimmed_start.trim();

    // 4. `return ...` / `raise ...` -> insert BEFORE so the log executes.
    if is_return_or_raise(trimmed_start) {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 5. `match ...:` -> insert BEFORE match (statements cannot sit directly under `match` before `case`).
    if starts_with_keyword(trimmed_start, "match") {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 6. Compound block header (`if`, `elif`, `else`, `for`, `async for`, `while`, `with`, `async with`,
    //    `try`, `except`, `finally`, `case`): insert inside body (or inline for single-line suite).
    if is_compound_header_start(trimmed_start)
        && let Some((colon_line, colon_col)) = find_header_colon(lines, stmt_start)
    {
        if let Some(placed) = try_single_line_suite(
            lines,
            colon_line,
            colon_col,
            sel_line,
            col_byte,
            scope.clone(),
        ) {
            return Some(placed);
        }
        let body_indent = child_indent(lines, colon_line, &stmt_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(colon_line), body_indent, scope));
    }

    // 7. Normal or multi-line statement.
    let end_line = find_statement_end(lines, stmt_start);
    Some((InsertAnchor::AfterLine(end_line), stmt_indent, scope))
}

fn is_return_or_raise(trimmed: &str) -> bool {
    starts_with_keyword(trimmed, "return") || starts_with_keyword(trimmed, "raise")
}

fn starts_with_keyword(trimmed: &str, kw: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix(kw) else {
        return false;
    };
    rest.is_empty() || !rest.chars().next().is_some_and(is_ident_char)
}

fn is_compound_header_start(trimmed: &str) -> bool {
    let t = trimmed
        .strip_prefix("async ")
        .unwrap_or(trimmed)
        .trim_start();
    [
        "if", "elif", "else", "for", "while", "with", "try", "except", "finally", "case",
    ]
    .iter()
    .any(|kw| starts_with_keyword(t, kw))
}

fn is_cursor_in_lambda(stripped: &str, col_byte: usize) -> bool {
    let col = col_byte.min(stripped.len());
    // Search for `lambda` keyword anywhere on the line at or before `col` (and before `;`).
    let mut search_from = 0;
    while let Some(rel) = stripped[search_from..].find("lambda") {
        let pos = search_from + rel;
        let before_ok = pos == 0
            || !stripped[..pos]
                .chars()
                .next_back()
                .is_some_and(is_ident_char);
        let after_pos = pos + "lambda".len();
        let after_ok = after_pos >= stripped.len()
            || !stripped[after_pos..]
                .chars()
                .next()
                .is_some_and(is_ident_char);
        if before_ok && after_ok && col >= pos {
            // Confirm this `lambda` has a `:` on the line and we haven't exited its enclosing parens.
            if stripped[after_pos..].contains(':') {
                let mut parens = 0i32;
                let mut seen_colon = false;
                let mut exited = false;
                for &b in &stripped.as_bytes()[pos..col] {
                    match b {
                        b'(' | b'[' | b'{' => parens += 1,
                        b')' | b']' | b'}' => {
                            parens -= 1;
                            if parens < 0 {
                                exited = true;
                                break;
                            }
                        }
                        b':' if parens <= 0 => {
                            seen_colon = true;
                        }
                        b',' if parens <= 0 && seen_colon => {
                            exited = true;
                            break;
                        }
                        b';' if parens <= 0 => {
                            exited = true;
                            break;
                        }
                        _ => {}
                    }
                }
                if !exited {
                    return true;
                }
            }
        }
        search_from = after_pos;
    }
    false
}

fn detect_def_header(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    col_byte: usize,
    indent_unit: &str,
) -> Option<(InsertAnchor, String, Option<String>)> {
    // Walk upward up to 10 lines to find a `def` / `async def` whose header covers `sel_line`.
    let min_back = sel_line.saturating_sub(10);
    let mut def_line = None;
    for idx in (min_back..=sel_line).rev() {
        if !code_starts[idx] {
            break;
        }
        let s = strip_line(lines[idx]);
        let t = s.trim();
        if parse_def_name(t).is_some() {
            def_line = Some(idx);
            break;
        }
        if idx < sel_line && (t.is_empty() || t.ends_with(':')) {
            break;
        }
    }

    let start_line = def_line?;
    let fn_name = parse_def_name(strip_line(lines[start_line]).trim())?;
    let (colon_line, colon_col) = find_header_colon(lines, start_line)?;

    if sel_line > colon_line {
        return None;
    }

    let header_indent = leading_whitespace(lines[start_line]).to_owned();

    // Check for single-line suite after `:`, e.g. `def f(x): return x`.
    if let Some(placed) = try_single_line_suite(
        lines,
        colon_line,
        colon_col,
        sel_line,
        col_byte,
        Some(fn_name.clone()),
    ) {
        return Some(placed);
    }

    let body_indent = child_indent(lines, colon_line, &header_indent, indent_unit);
    let insert_after = skip_leading_docstring(lines, colon_line, &body_indent);
    Some((
        InsertAnchor::AfterLine(insert_after),
        body_indent,
        Some(fn_name),
    ))
}

fn try_single_line_suite(
    lines: &[&str],
    colon_line: usize,
    colon_col: usize,
    sel_line: usize,
    col_byte: usize,
    scope: Option<String>,
) -> Option<(InsertAnchor, String, Option<String>)> {
    let stripped = strip_line(lines[colon_line]);
    let after_colon = &stripped[(colon_col + 1).min(stripped.len())..];
    if after_colon.trim().is_empty() {
        return None;
    }

    // Cursor is on the header (before `:`), so insert right after `:`.
    if sel_line < colon_line || col_byte <= colon_col {
        return Some((
            InsertAnchor::InlineAfterBrace {
                line: colon_line,
                col_byte: colon_col,
            },
            String::new(),
            scope,
        ));
    }

    // Cursor is inside the single-line suite after `:`: split by `;`.
    let suite_start = colon_col + 1;
    let stmts = split_inline_py_statements(&stripped, suite_start, stripped.len());
    let stmt = stmts
        .iter()
        .find(|s| col_byte >= s.start && col_byte <= s.end)
        .or_else(|| stmts.iter().rev().find(|s| col_byte >= s.start))
        .unwrap_or(&stmts[0]);

    let stmt_trimmed = lines[colon_line][stmt.start..stmt.end].trim_start();
    if is_return_or_raise(stmt_trimmed) {
        return Some((
            InsertAnchor::InlineBefore {
                line: colon_line,
                col_byte: stmt.start,
            },
            String::new(),
            scope,
        ));
    }

    Some((
        InsertAnchor::InlineAfterStmt {
            line: colon_line,
            col_byte: stmt.end,
            needs_semicolon: !stmt.has_semicolon,
        },
        String::new(),
        scope,
    ))
}

struct InlineStmt {
    start: usize,
    end: usize,
    has_semicolon: bool,
}

fn split_inline_py_statements(stripped: &str, from: usize, to: usize) -> Vec<InlineStmt> {
    let bytes = stripped.as_bytes();
    let mut out = Vec::new();
    let mut cur = from;
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;

    for i in from..to {
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'[' => bracket += 1,
            b']' => bracket -= 1,
            b'{' => brace += 1,
            b'}' => brace -= 1,
            b';' if paren <= 0 && bracket <= 0 && brace <= 0 => {
                let seg = &stripped[cur..i];
                let lead = seg.len() - seg.trim_start().len();
                if cur + lead < i {
                    out.push(InlineStmt {
                        start: cur + lead,
                        end: i + 1,
                        has_semicolon: true,
                    });
                }
                cur = i + 1;
            }
            _ => {}
        }
    }
    if cur < to {
        let seg = &stripped[cur..to];
        let lead = seg.len() - seg.trim_start().len();
        let trimmed = seg[lead..].trim_end();
        if !trimmed.is_empty() {
            let start = cur + lead;
            out.push(InlineStmt {
                start,
                end: start + trimmed.len(),
                has_semicolon: false,
            });
        }
    }
    out
}

/// If the first non-empty line after `colon_line` inside the function body is a docstring
/// (`"""..."""` or `'''...'''`), returns the closing line of that docstring; otherwise returns `colon_line`.
fn skip_leading_docstring(lines: &[&str], colon_line: usize, body_indent: &str) -> usize {
    let mut idx = colon_line + 1;
    while idx < lines.len() && lines[idx].trim().is_empty() {
        idx += 1;
    }
    let Some(line) = lines.get(idx) else {
        return colon_line;
    };
    if indent_width(leading_whitespace(line)) < indent_width(body_indent) {
        return colon_line;
    }
    let trimmed = line.trim_start();
    // Allow optional raw/unicode prefix before triple quotes (e.g. `r"""..."""`).
    let after_prefix = trimmed.trim_start_matches(['r', 'R', 'u', 'U', 'f', 'F']);
    let delim = if after_prefix.starts_with("\"\"\"") {
        "\"\"\""
    } else if after_prefix.starts_with("'''") {
        "'''"
    } else {
        return colon_line;
    };

    // Single-line docstring: `"""Summary."""`
    let rest_same_line = &after_prefix[3..];
    if rest_same_line.contains(delim) {
        return idx;
    }

    // Multi-line docstring: scan forward for closing triple quotes.
    for (offset, l) in lines.iter().enumerate().skip(idx + 1) {
        if l.contains(delim) {
            return offset;
        }
    }

    colon_line
}

fn find_header_colon(lines: &[&str], start_line: usize) -> Option<(usize, usize)> {
    let max_fwd = (start_line + 12).min(lines.len().saturating_sub(1));
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;

    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(start_line) {
        let stripped = strip_line(line);
        for (i, b) in stripped.bytes().enumerate() {
            match b {
                b'(' => paren += 1,
                b')' => paren -= 1,
                b'[' => bracket += 1,
                b']' => bracket -= 1,
                b'{' => brace += 1,
                b'}' => brace -= 1,
                b':' if paren <= 0 && bracket <= 0 && brace <= 0 => return Some((idx, i)),
                _ => {}
            }
        }
    }
    None
}

fn parse_def_name(trimmed: &str) -> Option<String> {
    let rest = trimmed
        .strip_prefix("async ")
        .map(str::trim_start)
        .unwrap_or(trimmed);
    let after_def = rest.strip_prefix("def ")?.trim_start();
    let name: String = after_def
        .chars()
        .take_while(|c| is_ident_char(*c))
        .collect();
    if !name.is_empty() && !is_keyword(&name) {
        Some(name)
    } else {
        None
    }
}

fn indent_width(ws: &str) -> usize {
    ws.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn find_enclosing_function(
    lines: &[&str],
    code_starts: &[bool],
    from_line: usize,
) -> Option<String> {
    let mut min_indent = indent_width(leading_whitespace(lines[from_line]));
    if min_indent == 0 {
        return None;
    }

    for idx in (0..from_line).rev() {
        if !code_starts[idx] {
            continue;
        }
        let stripped = strip_line(lines[idx]);
        let t = stripped.trim();
        if t.is_empty() {
            continue;
        }
        let cur_indent = indent_width(leading_whitespace(lines[idx]));
        if cur_indent < min_indent {
            min_indent = cur_indent;
            if let Some(name) = parse_def_name(t) {
                return Some(name);
            }
            if starts_with_keyword(t, "class") || min_indent == 0 {
                return None;
            }
        }
    }

    None
}

fn find_statement_start(lines: &[&str], code_starts: &[bool], sel_line: usize) -> usize {
    let mut cur = sel_line;
    let mut depth_paren = 0i32;
    let mut depth_bracket = 0i32;
    let mut depth_brace = 0i32;

    while cur > 0 {
        if !code_starts[cur - 1] {
            break;
        }
        let stripped = strip_line(lines[cur - 1]);
        let t = stripped.trim();
        if t.is_empty() {
            break;
        }
        // Explicit line continuation with trailing `\`.
        if t.ends_with('\\') {
            cur -= 1;
            continue;
        }

        let mut lp = 0i32;
        let mut lb = 0i32;
        let mut lc = 0i32;
        for ch in stripped.chars() {
            match ch {
                '(' => lp += 1,
                ')' => lp -= 1,
                '[' => lb += 1,
                ']' => lb -= 1,
                '{' => lc += 1,
                '}' => lc -= 1,
                _ => {}
            }
        }

        if lp > 0 || lb > 0 || lc > 0 || depth_paren > 0 || depth_bracket > 0 || depth_brace > 0 {
            depth_paren += lp;
            depth_bracket += lb;
            depth_brace += lc;
            cur -= 1;
            continue;
        }

        break;
    }
    cur
}

fn find_statement_end(lines: &[&str], stmt_start: usize) -> usize {
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    let mut state = PyLexState::default();

    for (idx, line) in lines.iter().enumerate().skip(stmt_start) {
        let starts_in_code = state.is_code_start();
        if starts_in_code {
            let stripped = strip_line(line);
            for ch in stripped.chars() {
                match ch {
                    '(' => paren += 1,
                    ')' => paren -= 1,
                    '[' => bracket += 1,
                    ']' => bracket -= 1,
                    '{' => brace += 1,
                    '}' => brace -= 1,
                    _ => {}
                }
            }
            state.advance_line(line);
            let balanced = paren <= 0 && bracket <= 0 && brace <= 0 && state.is_code_start();
            if balanced && !stripped.trim_end().ends_with('\\') {
                return idx;
            }
        } else {
            state.advance_line(line);
            if paren <= 0 && bracket <= 0 && brace <= 0 && state.is_code_start() {
                return idx;
            }
        }
    }
    stmt_start
}

// ---------------------------------------------------------------------------
// Batch command classification (`comment-all`, `uncomment-all`, `delete-all`)
// ---------------------------------------------------------------------------

pub enum PyLineAction {
    ActiveStandalone { indent_bytes: usize },
    CommentedStandalone { hash_start: usize, hash_end: usize },
    InlineDeletes(Vec<(usize, usize)>),
}

pub fn classify_batch_line(line: &str) -> Option<PyLineAction> {
    let indent_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let trimmed = &line[indent_bytes..];

    // 1. Standalone `print("🚀 ~ ...", ...)`
    if trimmed.starts_with("print(")
        && let Some((stmt_end, _)) = find_turbo_print_end(line, indent_bytes)
        && is_only_py_comment_and_ws(&line[stmt_end..])
    {
        return Some(PyLineAction::ActiveStandalone { indent_bytes });
    }

    // 2. Standalone `# print("🚀 ~ ...", ...)`
    if let Some(after_hash) = trimmed.strip_prefix('#') {
        let after_ws = after_hash.trim_start_matches([' ', '\t']);
        let ws_len = after_hash.len() - after_ws.len();
        let call_start = indent_bytes + 1 + ws_len;
        if let Some((stmt_end, _)) = find_turbo_print_end(line, call_start)
            && is_only_py_comment_and_ws(&line[stmt_end..])
        {
            let extra_space = if after_hash.starts_with(' ') {
                1
            } else {
                ws_len.min(1)
            };
            return Some(PyLineAction::CommentedStandalone {
                hash_start: indent_bytes,
                hash_end: indent_bytes + 1 + extra_space,
            });
        }
        return None;
    }

    // 3. Inline `print("🚀 ~ ...", ...)` on a line shared with other code (e.g. `def f(x): print(...); return x`).
    let deletes = scan_inline_prints(line);
    if deletes.is_empty() {
        None
    } else {
        Some(PyLineAction::InlineDeletes(deletes))
    }
}

fn scan_inline_prints(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut deletes = Vec::new();
    let mut i = 0;
    let mut at_stmt_boundary = true;
    let mut in_quote: Option<PyQuote> = None;

    while i < bytes.len() {
        if let Some(q) = in_quote {
            match q {
                PyQuote::TripleSingle => {
                    if bytes[i] == b'\\' {
                        i += if i + 1 < bytes.len() { 2 } else { 1 };
                    } else if bytes[i..].starts_with(b"'''") {
                        in_quote = None;
                        i += 3;
                    } else {
                        i += 1;
                    }
                }
                PyQuote::TripleDouble => {
                    if bytes[i] == b'\\' {
                        i += if i + 1 < bytes.len() { 2 } else { 1 };
                    } else if bytes[i..].starts_with(b"\"\"\"") {
                        in_quote = None;
                        i += 3;
                    } else {
                        i += 1;
                    }
                }
                PyQuote::Single | PyQuote::Double => {
                    let delim = if q == PyQuote::Single { b'\'' } else { b'"' };
                    if bytes[i] == b'\\' {
                        i += if i + 1 < bytes.len() { 2 } else { 1 };
                    } else if bytes[i] == delim {
                        in_quote = None;
                        i += 1;
                    } else {
                        i += 1;
                    }
                }
            }
            continue;
        }

        if matches!(bytes[i], b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }

        if at_stmt_boundary
            && bytes[i..].starts_with(b"print(")
            && let Some((stmt_end, has_semi)) = find_turbo_print_end(line, i)
        {
            let tail = line[stmt_end..].trim_start_matches([' ', '\t']);
            if has_semi || tail.is_empty() || tail.starts_with('#') {
                let ws_after = line[stmt_end..].len() - tail.len();
                let range = if !tail.is_empty() && !tail.starts_with('#') {
                    (i, stmt_end + ws_after)
                } else {
                    let before = line[..i].trim_end_matches([' ', '\t']);
                    if !before.is_empty() {
                        (before.len(), stmt_end)
                    } else {
                        (i, stmt_end + ws_after)
                    }
                };
                deletes.push(range);
                i = stmt_end;
                at_stmt_boundary = has_semi;
                continue;
            }
        }

        if bytes[i] == b'#' {
            break;
        }
        if bytes[i..].starts_with(b"'''") {
            in_quote = Some(PyQuote::TripleSingle);
            at_stmt_boundary = false;
            i += 3;
            continue;
        }
        if bytes[i..].starts_with(b"\"\"\"") {
            in_quote = Some(PyQuote::TripleDouble);
            at_stmt_boundary = false;
            i += 3;
            continue;
        }
        if bytes[i] == b'\'' {
            in_quote = Some(PyQuote::Single);
            at_stmt_boundary = false;
            i += 1;
            continue;
        }
        if bytes[i] == b'"' {
            in_quote = Some(PyQuote::Double);
            at_stmt_boundary = false;
            i += 1;
            continue;
        }
        if bytes[i] == b';' || bytes[i] == b':' {
            at_stmt_boundary = true;
            i += 1;
            continue;
        }
        at_stmt_boundary = false;
        i += 1;
    }

    deletes
}

fn find_turbo_print_end(line: &str, call_start: usize) -> Option<(usize, bool)> {
    let rest = line.get(call_start..)?.strip_prefix("print(")?;
    let arg_trimmed = rest.trim_start();
    let has_prefix = arg_trimmed.starts_with("\"🚀 ~")
        || arg_trimmed.starts_with("'🚀 ~")
        || arg_trimmed.starts_with("f\"🚀 ~")
        || arg_trimmed.starts_with("f'🚀 ~");
    if !has_prefix {
        return None;
    }

    let bytes = line.as_bytes();
    let mut i = call_start + "print(".len();
    let mut paren_depth = 1usize;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        if let Some(q) = quote {
            if bytes[i] == b'\\' {
                if i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                return None;
            }
            if bytes[i] == q {
                quote = None;
            }
            i += 1;
            continue;
        }

        match bytes[i] {
            b'#' => return None,
            b'\'' | b'"' => {
                quote = Some(bytes[i]);
                i += 1;
            }
            b'(' => {
                paren_depth += 1;
                i += 1;
            }
            b')' => {
                paren_depth -= 1;
                if paren_depth == 0 {
                    let close_end = i + 1;
                    let after_ws = line[close_end..].trim_start_matches([' ', '\t']);
                    let ws_len = line[close_end..].len() - after_ws.len();
                    if after_ws.starts_with(';') {
                        return Some((close_end + ws_len + 1, true));
                    }
                    return Some((close_end, false));
                }
                i += 1;
            }
            _ => i += 1,
        }
    }

    None
}

fn is_only_py_comment_and_ws(s: &str) -> bool {
    let t = s.trim_start_matches([' ', '\t']);
    t.is_empty() || t.starts_with('#')
}
