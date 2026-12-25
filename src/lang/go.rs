//! Go lexical analysis, variable extraction, placement, and automatic `import "fmt"` support.

use openidea_plugin::{Position, Range, TextEdit};

use crate::lang::cstyle::{
    self, ExtractConfig, collect_header_text, detect_same_line_block_body, find_body_open_brace,
    find_matching_open_paren, has_same_line_body_after_brace,
};
use crate::placement::InsertAnchor;
use crate::text::{child_indent, leading_whitespace, utf16_col_to_byte, utf16_len};

// ---------------------------------------------------------------------------
// Lexical analysis
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct GoLexState {
    in_block_comment: bool,
    in_raw_string: bool,
}

impl GoLexState {
    fn is_code_start(&self) -> bool {
        !self.in_block_comment && !self.in_raw_string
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
            if self.in_raw_string {
                // Go raw backtick strings do NOT interpret backslash escapes.
                if bytes[i] == b'`' {
                    self.in_raw_string = false;
                }
                i += 1;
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
            if bytes[i] == b'`' {
                self.in_raw_string = true;
                i += 1;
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
    let mut state = GoLexState::default();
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
    let mut in_raw_string = false;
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
        if in_raw_string {
            out.push(b' ');
            if bytes[i] == b'`' {
                in_raw_string = false;
            }
            i += 1;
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
        if bytes[i] == b'`' {
            out.push(b' ');
            in_raw_string = true;
            i += 1;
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
    c.is_alphanumeric() || c == '_'
}

pub fn is_keyword(s: &str) -> bool {
    matches!(
        s,
        "break"
            | "case"
            | "chan"
            | "const"
            | "continue"
            | "default"
            | "defer"
            | "else"
            | "fallthrough"
            | "false"
            | "for"
            | "func"
            | "go"
            | "goto"
            | "if"
            | "import"
            | "interface"
            | "iota"
            | "map"
            | "nil"
            | "package"
            | "range"
            | "return"
            | "select"
            | "struct"
            | "switch"
            | "true"
            | "type"
            | "var"
    )
}

pub fn extract_variable(text: &str, lines: &[&str], sel: Range) -> Option<String> {
    let cfg = ExtractConfig {
        allow_dollar: false,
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

    for kw in ["var ", "const "] {
        if let Some(after) = trimmed.strip_prefix(kw) {
            let ident: String = after
                .trim_start()
                .chars()
                .take_while(|c| is_ident_char(*c))
                .collect();
            if !ident.is_empty() && !is_keyword(&ident) {
                return Some(ident);
            }
        }
    }

    // Short variable declaration `x := ...` or `val, err := ...` or assignment `x = ...`
    if let Some(idx) = trimmed.find(":=") {
        let lhs = trimmed[..idx].trim();
        let first = lhs.split(',').next().unwrap_or("").trim();
        if !first.is_empty()
            && first != "_"
            && first.chars().all(is_ident_char)
            && !is_keyword(first)
        {
            return Some(first.to_owned());
        }
    }

    let ident: String = trimmed
        .chars()
        .take_while(|c| is_ident_char(*c) || *c == '.')
        .collect();
    let ident = ident.trim_end_matches('.');
    if !ident.is_empty() && ident != "_" && !is_keyword(ident) {
        let after = trimmed[ident.len()..].trim_start();
        if after.starts_with('=') && !after.starts_with("==") {
            return Some(ident.to_owned());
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

    // 1. Anonymous inline `func(...) { ... }` parameter header on same line.
    if let Some((brace_line, brace_col, header_indent, scope)) =
        detect_anon_func_param_header(lines, code_starts, sel_line, col_byte)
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

    // 2. Named `func` / method / assigned `fn := func(...)` parameter header.
    if let Some((brace_line, brace_col, header_indent, fn_name)) =
        detect_func_param_header(lines, sel_line, col_byte)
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

    // 3. Cursor inside a single-line `{ ... }` code block.
    if let Some(placed) = detect_same_line_block_body(
        lines,
        code_starts,
        sel_line,
        col_byte,
        strip_line,
        is_code_block_brace,
        fn_name_for_brace,
        enclosing_fn,
        |stmt_trimmed, _| is_return_stmt(stmt_trimmed),
    ) {
        return Some(placed);
    }

    // 4. Enclosing function & statement start.
    let scope = enclosing_fn(lines, code_starts, sel_line);
    let stmt_start =
        cstyle::find_statement_start(lines, code_starts, sel_line, strip_line, is_stmt_brace_line);
    let stmt_indent = leading_whitespace(lines[stmt_start]).to_owned();
    let start_stripped = strip_line(lines[stmt_start]);
    let trimmed_start = start_stripped.trim();

    // 5. `return ...` -> insert BEFORE.
    if is_return_stmt(trimmed_start) {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 6. `switch ... {` / `select {` -> insert BEFORE.
    if starts_with_kw(trimmed_start, "switch") || starts_with_kw(trimmed_start, "select") {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 7. `case ...:` / `default:` -> insert inside case branch.
    if is_case_label(trimmed_start) {
        let body_indent = child_indent(lines, stmt_start, &stmt_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(stmt_start), body_indent, scope));
    }

    // 8. Control block headers (`if ... {`, `else if ... {`, `for ... {`).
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

    // 9. Normal or multi-line statement.
    let end_line = cstyle::find_statement_end(
        lines,
        code_starts,
        stmt_start,
        strip_line,
        continues_next_line,
    );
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

fn is_case_label(trimmed: &str) -> bool {
    (starts_with_kw(trimmed, "case") || trimmed == "default:") && trimmed.ends_with(':')
}

fn is_stmt_brace_line(trimmed: &str) -> bool {
    // Struct / slice / map composite literal: `cfg := Config{`, `items := []string{`, `return User{`.
    if starts_with_kw(trimmed, "func")
        || starts_with_kw(trimmed, "if")
        || starts_with_kw(trimmed, "for")
        || starts_with_kw(trimmed, "switch")
        || starts_with_kw(trimmed, "select")
        || starts_with_kw(trimmed, "else")
        || trimmed.starts_with('}')
    {
        return false;
    }
    trimmed.ends_with('{')
        && (trimmed.contains(":=")
            || trimmed.contains('=')
            || starts_with_kw(trimmed, "return")
            || trimmed.contains('('))
}

fn continues_next_line(trimmed_end: &str) -> bool {
    trimmed_end.ends_with('=')
        || trimmed_end.ends_with(',')
        || trimmed_end.ends_with('+')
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
        parse_func_name,
    )
}

fn fn_name_for_brace(lines: &[&str], brace_line: usize, brace_col: usize) -> Option<String> {
    let header_start = find_header_start(lines, brace_line);
    let header = collect_header_text(lines, header_start, brace_line, brace_col, strip_line);
    parse_func_name(&header)
}

fn find_header_start(lines: &[&str], brace_line: usize) -> usize {
    let mut header_start = brace_line;
    let min_back = brace_line.saturating_sub(8);
    while header_start > min_back {
        let cur = strip_line(lines[header_start]);
        if starts_with_kw(cur.trim(), "func") {
            break;
        }
        let prev = strip_line(lines[header_start - 1]);
        let pt = prev.trim();
        if pt.is_empty() || pt.ends_with('{') || pt.ends_with('}') || pt.ends_with(';') {
            break;
        }
        if !line_continues_header(pt) {
            break;
        }
        header_start -= 1;
    }
    header_start
}

fn line_continues_header(trimmed: &str) -> bool {
    if trimmed.ends_with('(') || trimmed.ends_with(',') || trimmed.ends_with('[') {
        return true;
    }
    let mut parens = 0i32;
    let mut brackets = 0i32;
    for ch in trimmed.chars() {
        match ch {
            '(' => parens += 1,
            ')' => parens -= 1,
            '[' => brackets += 1,
            ']' => brackets -= 1,
            _ => {}
        }
    }
    parens > 0 || brackets > 0
}

/// Parses a Go function or method name from the header text before `{`.
/// Handles:
/// - `func foo(a int) error` -> `foo`
/// - `func (s *Server) Handle(ctx Context)` -> `Handle`
/// - `func Map[T any](xs []T)` -> `Map`
/// - `handler := func(x int)` -> `handler`
fn parse_func_name(header: &str) -> Option<String> {
    let h = header.trim();
    if let Some(after_func) = h.strip_prefix("func").and_then(|rest| {
        if rest.is_empty() || !rest.chars().next().is_some_and(is_ident_char) {
            Some(rest.trim_start())
        } else {
            None
        }
    }) {
        // Skip optional method receiver `(r *Recv)` before the method name.
        let name_part = if after_func.starts_with('(') {
            let close = find_matching_close_paren(after_func.as_bytes(), 0)?;
            after_func[close + 1..].trim_start()
        } else {
            after_func
        };

        let name: String = name_part
            .chars()
            .take_while(|c| is_ident_char(*c))
            .collect();
        if !name.is_empty() && !is_keyword(&name) {
            return Some(name);
        }
        return None;
    }

    // Assigned function literal: `handler := func(...)` or `var handler = func(...)`
    let stripped = h.strip_prefix("var ").map(str::trim_start).unwrap_or(h);
    let ident: String = stripped.chars().take_while(|c| is_ident_char(*c)).collect();
    if !ident.is_empty() && !is_keyword(&ident) {
        let rest = stripped[ident.len()..].trim_start();
        let rhs = rest
            .strip_prefix(":=")
            .or_else(|| {
                if rest.starts_with('=') && !rest.starts_with("==") {
                    Some(&rest[1..])
                } else {
                    None
                }
            })
            .map(str::trim_start);
        if let Some(rhs) = rhs
            && (rhs.starts_with("func(") || rhs.starts_with("func ("))
        {
            return Some(ident);
        }
    }

    None
}

fn find_matching_close_paren(bytes: &[u8], open_idx: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, &b) in bytes.iter().enumerate().skip(open_idx) {
        match b {
            b'(' => depth += 1,
            b')' => {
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

fn detect_anon_func_param_header(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize, String, Option<String>)> {
    let stripped = strip_line(lines[sel_line]);
    let bytes = stripped.as_bytes();
    let col = col_byte.min(bytes.len());
    let before = &stripped[..col];
    let fn_pos = before.rfind("func")?;
    let before_ok = fn_pos == 0
        || !before[..fn_pos]
            .chars()
            .next_back()
            .is_some_and(is_ident_char);
    let after_fn = &stripped[fn_pos + 4..];
    let after_ok = after_fn.is_empty() || !after_fn.chars().next().is_some_and(is_ident_char);
    if !before_ok || !after_ok || !after_fn.trim_start().starts_with('(') {
        return None;
    }
    // Reject top-level `func (r *Recv) Name(...)` which is a named method, handled next.
    if fn_pos == stripped.len() - stripped.trim_start().len()
        && parse_func_name(&stripped).is_some()
    {
        return None;
    }

    let rel_open = after_fn.find('(')?;
    let open_paren = fn_pos + 4 + rel_open;
    if col <= open_paren {
        return None;
    }
    let close_paren = find_matching_close_paren(bytes, open_paren)?;
    if col > close_paren {
        return None;
    }

    let rest = &stripped[close_paren + 1..];
    let rel_brace = find_body_open_brace(rest)?;
    let brace_col = close_paren + 1 + rel_brace;
    let header_indent = leading_whitespace(lines[sel_line]).to_owned();
    let scope = fn_name_for_brace(lines, sel_line, brace_col)
        .or_else(|| enclosing_fn(lines, code_starts, sel_line));
    Some((sel_line, brace_col, header_indent, scope))
}

fn detect_func_param_header(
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
    }

    let b_line = brace_line?;
    let header_start = find_header_start(lines, b_line);
    if sel_line < header_start || sel_line > b_line {
        return None;
    }
    let header = collect_header_text(lines, header_start, b_line, brace_col, strip_line);
    let fn_name = parse_func_name(&header)?;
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
    let is_control = starts_with_kw(t, "if") || starts_with_kw(t, "for");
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
                _ => {}
            }
        }
    }
    None
}

fn is_code_block_brace(lines: &[&str], line_idx: usize, brace_col: usize, stripped: &str) -> bool {
    let before = stripped[..brace_col].trim_end();
    if before.is_empty() || before.ends_with(';') || before.ends_with('{') {
        return true;
    }
    let trimmed = before.trim_start();
    let t = trimmed
        .strip_prefix('}')
        .map(str::trim_start)
        .unwrap_or(trimmed);
    if starts_with_kw(t, "if")
        || starts_with_kw(t, "for")
        || starts_with_kw(t, "else")
        || starts_with_kw(t, "func")
    {
        return true;
    }
    // Inline anonymous `func(...) {` inside a call or assignment.
    if before.ends_with(')')
        && let Some(open) = find_matching_open_paren(before.as_bytes(), before.len() - 1)
    {
        let bp = before[..open].trim_end();
        if bp.ends_with("func") {
            return true;
        }
    }
    fn_name_for_brace(lines, line_idx, brace_col).is_some()
}

// ---------------------------------------------------------------------------
// Automatic `import "fmt"` inspection & insertion (including alias/dot/blank)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum FmtImportKind {
    Standard,
    Aliased(String),
    Dot,
    Blank {
        line: usize,
        underscore_byte: usize,
        quote_byte: usize,
    },
}

#[derive(Clone, Debug)]
struct GoImportScan {
    fmt_import: Option<FmtImportKind>,
    package_line: Option<usize>,
    last_single_import_line: Option<usize>,
    first_group: Option<(usize, usize, String)>,
}

fn scan_go_imports(lines: &[&str], code_starts: &[bool]) -> GoImportScan {
    let mut fmt_import: Option<FmtImportKind> = None;
    let mut package_line: Option<usize> = None;
    let mut last_single_import_line: Option<usize> = None;
    let mut first_group: Option<(usize, usize, String)> = None;
    let mut in_group: Option<(usize, Option<String>)> = None;

    for (idx, line) in lines.iter().enumerate() {
        if !code_starts[idx] {
            continue;
        }
        let code = strip_line_comments_only(line);
        let t = code.trim();
        if t.is_empty() {
            continue;
        }

        if let Some((open_line, ref mut spec_indent)) = in_group {
            if t == ")" || t.starts_with(')') {
                let indent = spec_indent.clone().unwrap_or_else(|| "\t".to_owned());
                if first_group.is_none() {
                    first_group = Some((open_line, idx, indent));
                }
                in_group = None;
                continue;
            }
            if spec_indent.is_none() {
                let ws = leading_whitespace(line);
                if !ws.is_empty() {
                    *spec_indent = Some(ws.to_owned());
                }
            }
            if let Some(kind) = parse_fmt_import_spec(line, &code, idx, 0) {
                fmt_import = pick_stronger_fmt_import(fmt_import, kind);
            }
            continue;
        }

        if package_line.is_none() && starts_with_kw(t, "package") {
            package_line = Some(idx);
            continue;
        }

        if let Some(after_import) = t.strip_prefix("import").and_then(|r| {
            if r.is_empty() || !r.chars().next().is_some_and(is_ident_char) {
                Some(r.trim_start())
            } else {
                None
            }
        }) {
            if let Some(after_paren) = after_import.strip_prefix('(') {
                if let Some(close_rel) = after_paren.find(')') {
                    let spec_start = code.find('(').map_or(0, |p| p + 1);
                    let spec_slice = &code[..spec_start + close_rel];
                    if let Some(kind) = parse_fmt_import_spec(line, spec_slice, idx, spec_start) {
                        fmt_import = pick_stronger_fmt_import(fmt_import, kind);
                    }
                    last_single_import_line = Some(idx);
                } else {
                    in_group = Some((idx, None));
                }
                continue;
            }

            let spec_start = code.find("import").map_or(0, |p| p + "import".len());
            if let Some(kind) = parse_fmt_import_spec(line, &code, idx, spec_start) {
                fmt_import = pick_stronger_fmt_import(fmt_import, kind);
            }
            last_single_import_line = Some(idx);
            continue;
        }

        if package_line.is_some()
            && (starts_with_kw(t, "func")
                || starts_with_kw(t, "type")
                || starts_with_kw(t, "var")
                || starts_with_kw(t, "const"))
        {
            break;
        }
    }

    GoImportScan {
        fmt_import,
        package_line,
        last_single_import_line,
        first_group,
    }
}

fn pick_stronger_fmt_import(
    existing: Option<FmtImportKind>,
    candidate: FmtImportKind,
) -> Option<FmtImportKind> {
    let rank = |k: &FmtImportKind| match k {
        FmtImportKind::Standard => 4,
        FmtImportKind::Aliased(_) => 3,
        FmtImportKind::Dot => 2,
        FmtImportKind::Blank { .. } => 1,
    };
    match existing {
        Some(prev) if rank(&prev) >= rank(&candidate) => Some(prev),
        _ => Some(candidate),
    }
}

/// Parses an import spec slice (`code[spec_offset..]`) to check if it imports `"fmt"` (or `` `fmt` ``),
/// distinguishing standard `"fmt"`, alias `f "fmt"`, dot `. "fmt"`, and blank `_ "fmt"`.
fn parse_fmt_import_spec(
    raw_line: &str,
    code: &str,
    line_idx: usize,
    spec_offset: usize,
) -> Option<FmtImportKind> {
    let slice = code.get(spec_offset..)?;
    let trimmed = slice.trim().trim_end_matches(';').trim();
    if trimmed == "\"fmt\"" || trimmed == "`fmt`" {
        return Some(FmtImportKind::Standard);
    }

    let (alias, rest) = trimmed.split_once(char::is_whitespace)?;
    let path = rest.trim();
    if path != "\"fmt\"" && path != "`fmt`" {
        return None;
    }

    match alias {
        "fmt" => Some(FmtImportKind::Standard),
        "." => Some(FmtImportKind::Dot),
        "_" => {
            // Locate exact byte positions of `_` and the opening quote on `raw_line`
            // so we can upgrade `_ "fmt"` -> `"fmt"` cleanly without duplicating imports.
            let raw_tail = raw_line.get(spec_offset..)?;
            let rel_us = raw_tail.find('_')?;
            let underscore_byte = spec_offset + rel_us;
            let after_us = &raw_line[underscore_byte + 1..];
            let rel_quote = after_us.find(['"', '`'])?;
            let quote_byte = underscore_byte + 1 + rel_quote;
            Some(FmtImportKind::Blank {
                line: line_idx,
                underscore_byte,
                quote_byte,
            })
        }
        other if !other.is_empty() && other.chars().all(is_ident_char) => {
            Some(FmtImportKind::Aliased(other.to_owned()))
        }
        _ => None,
    }
}

/// Returns the active `Println(` call prefix to use/match in this Go file based on its `"fmt"` import:
/// - `import f "fmt"` -> `"f.Println("`
/// - `import . "fmt"` -> `"Println("`
/// - otherwise -> `"fmt.Println("`
pub fn detect_fmt_call_prefix(lines: &[&str], code_starts: &[bool]) -> String {
    match scan_go_imports(lines, code_starts).fmt_import {
        Some(FmtImportKind::Aliased(alias)) => format!("{alias}.Println("),
        Some(FmtImportKind::Dot) => "Println(".to_owned(),
        _ => "fmt.Println(".to_owned(),
    }
}

/// Determines the Go `Println(` call prefix and plans a `TextEdit` for `import "fmt"` when needed:
/// - Standard `import "fmt"` -> uses `fmt.Println(`, no edit.
/// - Aliased `import f "fmt"` -> reuses `f.Println(`, no duplicate import.
/// - Dot `import . "fmt"` -> uses `Println(`, no duplicate import.
/// - Blank `import _ "fmt"` -> upgrades `_ "fmt"` to `"fmt"` in-place (preserving side effects, no duplicate import).
/// - Missing `"fmt"` -> inserts `import "fmt"` in group / after single import / after `package`.
pub fn plan_fmt_import_and_prefix(
    lines: &[&str],
    code_starts: &[bool],
    eol: &str,
) -> (String, Option<(TextEdit, u32)>) {
    let scan = scan_go_imports(lines, code_starts);

    match scan.fmt_import {
        Some(FmtImportKind::Standard) => return ("fmt.Println(".to_owned(), None),
        Some(FmtImportKind::Aliased(alias)) => return (format!("{alias}.Println("), None),
        Some(FmtImportKind::Dot) => return ("Println(".to_owned(), None),
        Some(FmtImportKind::Blank {
            line,
            underscore_byte,
            quote_byte,
        }) => {
            let start = Position::new(line as u32, utf16_len(&lines[line][..underscore_byte]));
            let end = Position::new(line as u32, utf16_len(&lines[line][..quote_byte]));
            return (
                "fmt.Println(".to_owned(),
                Some((
                    TextEdit {
                        range: Range::new(start, end),
                        text: String::new(),
                    },
                    0,
                )),
            );
        }
        None => {}
    }

    let prefix = "fmt.Println(".to_owned();

    // 1. Existing grouped `import ( ... )` block -> insert `"fmt"` right before closing `)`.
    if let Some((_, close_line, spec_indent)) = scan.first_group {
        let pos = Position::new(close_line as u32, 0);
        let text = format!("{spec_indent}\"fmt\"{eol}");
        return (
            prefix,
            Some((
                TextEdit {
                    range: Range::new(pos, pos),
                    text,
                },
                1,
            )),
        );
    }

    // 2. Existing single-line `import "..."` -> insert `import "fmt"` on the next line.
    if let Some(imp_line) = scan.last_single_import_line {
        let pos = Position::new(imp_line as u32, utf16_len(lines[imp_line]));
        let text = format!("{eol}import \"fmt\"");
        return (
            prefix,
            Some((
                TextEdit {
                    range: Range::new(pos, pos),
                    text,
                },
                1,
            )),
        );
    }

    // 3. Only `package <name>` -> insert blank line + `import "fmt"` right after `package` line.
    if let Some(pkg_line) = scan.package_line {
        let pos = Position::new(pkg_line as u32, utf16_len(lines[pkg_line]));
        let next_is_blank = lines.get(pkg_line + 1).is_some_and(|l| l.trim().is_empty());
        let (text, added) = if next_is_blank {
            (format!("{eol}{eol}import \"fmt\""), 2)
        } else {
            (format!("{eol}{eol}import \"fmt\"{eol}"), 3)
        };
        return (
            prefix,
            Some((
                TextEdit {
                    range: Range::new(pos, pos),
                    text,
                },
                added,
            )),
        );
    }

    (prefix, None)
}

/// Strips `//` and same-line `/* ... */` comments while keeping string literals intact.
fn strip_line_comments_only(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    let mut in_block = false;

    while i < bytes.len() {
        if in_block {
            if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            out.push(bytes[i]);
            if q != b'`' && bytes[i] == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if bytes[i] == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            in_block = true;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'`' {
            quote = Some(bytes[i]);
        }
        out.push(bytes[i]);
        i += 1;
    }

    String::from_utf8(out).unwrap_or_else(|_| line.to_owned())
}
