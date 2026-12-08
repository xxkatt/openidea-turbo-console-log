//! Turbo Console Log for OpenIDEA (JS / TS / Vue).
//!
//! Commands:
//! - `insert` (`Alt+1`): insert `console.log("🚀 ~ <fn> ~ <var>: ", <var>);`
//!   at the right place after (or inside/before) the current statement.
//! - `comment-all` (`Alt+Shift+C`): comment out all `🚀 ~` console.log lines.
//! - `uncomment-all` (`Alt+Shift+U`): uncomment all `🚀 ~` console.log lines.
//! - `delete-all` (`Alt+Shift+D`): delete all `🚀 ~` console.log lines.

use std::collections::BTreeMap;

use openidea_plugin::text::{offset, position};
use openidea_plugin::{Error, Invocation, Plugin, Position, Range, TextEdit, TextEditor, register_plugin};

const LOG_PREFIX: &str = "🚀 ~";

#[derive(Default)]
pub struct TurboConsoleLog;

impl Plugin for TurboConsoleLog {
    fn run_command(&mut self, id: &str, ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        let editor = ctx.editor().ok_or("Turbo Console Log works on the focused editor")?;
        match id {
            "insert" => insert_logs(&editor)?,
            "comment-all" => comment_all_logs(&editor)?,
            "uncomment-all" => uncomment_all_logs(&editor)?,
            "delete-all" => delete_all_logs(&editor)?,
            _ => return Err(Error::NotFound(format!("command {id}"))),
        }
        Ok(None)
    }
}

register_plugin!(TurboConsoleLog);

// ---------------------------------------------------------------------------
// Insert command
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum InsertAnchor {
    BeforeLine(usize),
    AfterLine(usize),
}

fn insert_logs(editor: &TextEditor) -> Result<(), Error> {
    let selections = editor.selections()?;
    for _ in 0..2 {
        let doc = editor.document()?;
        let eol = if doc.text.contains("\r\n") { "\r\n" } else { "\n" };
        let lines = split_lines(&doc.text);
        let indent_unit = detect_indent_unit(&lines);

        // Group insertions by anchor so multi-cursor edits at the same position merge cleanly.
        let mut grouped: BTreeMap<InsertAnchor, Vec<String>> = BTreeMap::new();
        let mut seen: Vec<(InsertAnchor, String)> = Vec::new();

        for sel in &selections {
            let Some(var_expr) = extract_variable(&doc.text, &lines, *sel) else {
                continue;
            };
            let sel_line = (sel.start.line as usize).min(lines.len().saturating_sub(1));
            let (anchor, indent, scope) = resolve_placement(&lines, sel_line, sel.start.character, &indent_unit);
            let key = (anchor, var_expr.clone());
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);

            let log_stmt = format_log_line(&indent, scope.as_deref(), &var_expr);
            grouped.entry(anchor).or_default().push(log_stmt);
        }

        if grouped.is_empty() {
            return Ok(());
        }

        let mut edits = Vec::with_capacity(grouped.len());
        let mut last_cursor_pos: Option<Position> = None;

        for (anchor, stmts) in &grouped {
            match *anchor {
                InsertAnchor::BeforeLine(line_idx) => {
                    let pos = Position::new(line_idx as u32, 0);
                    let mut text = stmts.join(eol);
                    text.push_str(eol);
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text,
                    });
                    if let Some(last) = stmts.last() {
                        let target_line = (line_idx + stmts.len() - 1) as u32;
                        last_cursor_pos = Some(Position::new(target_line, utf16_len(last)));
                    }
                }
                InsertAnchor::AfterLine(line_idx) => {
                    let line_len = utf16_len(lines[line_idx]);
                    let pos = Position::new(line_idx as u32, line_len);
                    let mut text = String::new();
                    for stmt in stmts {
                        text.push_str(eol);
                        text.push_str(stmt);
                    }
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text,
                    });
                    if let Some(last) = stmts.last() {
                        let target_line = (line_idx + stmts.len()) as u32;
                        last_cursor_pos = Some(Position::new(target_line, utf16_len(last)));
                    }
                }
            }
        }

        match editor.apply_edits(doc.version, &edits) {
            Ok(_) => {
                if edits.len() == 1 {
                    if let Some(pos) = last_cursor_pos {
                        let _ = editor.set_selections(&[Range::new(pos, pos)]);
                    }
                }
                return Ok(());
            }
            Err(Error::Stale) => continue,
            Err(err) => return Err(err),
        }
    }
    Err(Error::Stale)
}

fn format_log_line(indent: &str, scope: Option<&str>, var_expr: &str) -> String {
    let escaped_var = escape_js_double_quoted(var_expr);
    match scope {
        Some(fn_name) if !fn_name.is_empty() => {
            let escaped_fn = escape_js_double_quoted(fn_name);
            format!("{indent}console.log(\"{LOG_PREFIX} {escaped_fn} ~ {escaped_var}: \", {var_expr});")
        }
        _ => {
            format!("{indent}console.log(\"{LOG_PREFIX} {escaped_var}: \", {var_expr});")
        }
    }
}

fn escape_js_double_quoted(s: &str) -> String {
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

// ---------------------------------------------------------------------------
// Variable extraction
// ---------------------------------------------------------------------------

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn extract_variable(text: &str, lines: &[&str], sel: Range) -> Option<String> {
    if !sel.is_empty() {
        let start = offset(text, sel.start)?;
        let end = offset(text, sel.end)?;
        let raw = text.get(start.min(end)..end.max(start))?.trim();
        if !raw.is_empty() {
            return Some(raw.to_owned());
        }
    }

    let line_idx = sel.start.line as usize;
    let line = *lines.get(line_idx)?;
    let col_byte = utf16_col_to_byte(line, sel.start.character);

    // Find an identifier char at or immediately before the cursor.
    let anchor = if col_byte < line.len() && line[col_byte..].chars().next().is_some_and(is_ident_char) {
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

        // Extend left across member access chains like `this.form.name` or `res?.data`.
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
            let prev_end = start - sep_len;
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

        let expr = &line[start..end];
        if !expr.is_empty() && !is_js_keyword(expr) {
            return Some(expr.to_owned());
        }
    }

    // Fallback: cursor is on whitespace/punctuation (e.g. end of `const genParams = foo();|`).
    extract_declared_var(line)
}

fn extract_declared_var(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let rest = trimmed
        .strip_prefix("export ")
        .unwrap_or(trimmed);
    for kw in ["const ", "let ", "var "] {
        if let Some(after) = rest.strip_prefix(kw) {
            let ident: String = after.trim_start().chars().take_while(|c| is_ident_char(*c)).collect();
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

// ---------------------------------------------------------------------------
// Scope & insertion placement
// ---------------------------------------------------------------------------

fn resolve_placement(
    lines: &[&str],
    sel_line: usize,
    sel_col: u32,
    indent_unit: &str,
) -> (InsertAnchor, String, Option<String>) {
    // 1. Check if cursor is on a function/method parameter header line (before its opening `{`).
    if let Some((brace_line, header_indent, fn_name)) = detect_function_param_header(lines, sel_line, sel_col) {
        let body_indent = child_indent(lines, brace_line, &header_indent, indent_unit);
        return (InsertAnchor::AfterLine(brace_line), body_indent, fn_name);
    }

    // 2. Find enclosing function name.
    let scope = find_enclosing_function(lines, sel_line);

    // 3. Find statement start (handles multi-line destructuring like `const {\n  a,\n} = props;`).
    let stmt_start = find_statement_start(lines, sel_line);
    let stmt_indent = leading_whitespace(lines[stmt_start]).to_owned();
    let trimmed_start = lines[stmt_start].trim();

    // 4. `return ...` -> insert BEFORE return so the log actually executes.
    if trimmed_start.starts_with("return ")
        || trimmed_start.starts_with("return(")
        || trimmed_start == "return"
    {
        return (InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope);
    }

    // 5. Control-flow block headers like `if (...) {`, `for (...) {`, `catch (e) {`, `else if (...) {`.
    if let Some(brace_line) = detect_control_block_header(lines, stmt_start) {
        let body_indent = child_indent(lines, brace_line, &stmt_indent, indent_unit);
        return (InsertAnchor::AfterLine(brace_line), body_indent, scope);
    }

    // 6. Normal or multi-line statement: scan forward until (), {}, [] balance.
    let end_line = find_statement_end(lines, stmt_start);
    (InsertAnchor::AfterLine(end_line), stmt_indent, scope)
}

/// If `sel_line` is part of a function/method signature whose `{` is on `sel_line`
/// or a few lines below (and cursor is before that `{`), return `(brace_line, header_indent, fn_name)`.
fn detect_function_param_header(
    lines: &[&str],
    sel_line: usize,
    sel_col: u32,
) -> Option<(usize, String, Option<String>)> {
    // Scan forward from `sel_line` up to 8 lines to find an opening `{` for a function body.
    let max_fwd = (sel_line + 8).min(lines.len().saturating_sub(1));
    let mut brace_line = None;
    let mut brace_col_byte = 0usize;

    for idx in sel_line..=max_fwd {
        let stripped = strip_line_strings_and_comments(lines[idx]);
        if let Some(pos) = find_body_open_brace(&stripped) {
            if idx == sel_line {
                let col_byte = utf16_col_to_byte(lines[idx], sel_col);
                // Cursor must be before the `{` (e.g. inside params), not inside a one-line body.
                if col_byte > pos {
                    return None;
                }
            }
            brace_line = Some(idx);
            brace_col_byte = pos;
            break;
        }
        let t = stripped.trim();
        if t.ends_with(';') {
            return None;
        }
    }

    let b_line = brace_line?;
    // Collect header lines upwards (up to 8 lines) until previous statement boundary.
    let mut header_start = b_line;
    let min_back = b_line.saturating_sub(8);
    while header_start > min_back {
        let prev = strip_line_strings_and_comments(lines[header_start - 1]);
        let pt = prev.trim();
        if pt.is_empty() || pt.ends_with(';') || pt.ends_with('{') || pt.ends_with('}') || pt.starts_with("<script") {
            break;
        }
        header_start -= 1;
    }

    // Verify `sel_line` is within `[header_start, b_line]`.
    if sel_line < header_start || sel_line > b_line {
        return None;
    }

    let header = collect_header_text(lines, header_start, b_line, brace_col_byte);
    let fn_name = parse_function_name(&header)?;
    let header_indent = leading_whitespace(lines[header_start]).to_owned();
    Some((b_line, header_indent, Some(fn_name)))
}

fn detect_control_block_header(lines: &[&str], stmt_start: usize) -> Option<usize> {
    let trimmed = lines[stmt_start].trim();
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
        || trimmed.starts_with("} catch(");
    if !is_control {
        return None;
    }

    let max_fwd = (stmt_start + 6).min(lines.len().saturating_sub(1));
    let mut parens = 0i32;
    for idx in stmt_start..=max_fwd {
        let stripped = strip_line_strings_and_comments(lines[idx]);
        for ch in stripped.chars() {
            match ch {
                '(' => parens += 1,
                ')' => parens -= 1,
                '{' if parens <= 0 => return Some(idx),
                ';' if parens <= 0 => return None,
                _ => {}
            }
        }
    }
    None
}

fn find_statement_start(lines: &[&str], sel_line: usize) -> usize {
    // If `sel_line` is inside a multi-line destructuring/declaration/call opened on an earlier line,
    // walk upward to find its starting line (without crossing into an enclosing block).
    let mut depth_brace = 0i32;
    let mut depth_paren = 0i32;
    let mut depth_bracket = 0i32;

    let mut cur = sel_line;
    while cur > 0 {
        let prev_line = lines[cur - 1];
        let stripped = strip_line_strings_and_comments(prev_line);
        let t = stripped.trim();
        if t.is_empty() || t.ends_with(';') || t.starts_with("<script") {
            break;
        }

        let mut line_brace = 0i32;
        let mut line_paren = 0i32;
        let mut line_bracket = 0i32;
        for ch in stripped.chars() {
            match ch {
                '{' => line_brace += 1,
                '}' => line_brace -= 1,
                '(' => line_paren += 1,
                ')' => line_paren -= 1,
                '[' => line_bracket += 1,
                ']' => line_bracket -= 1,
                _ => {}
            }
        }

        // Check if previous line leaves an unclosed delimiter that belongs to a statement (not a block).
        if line_paren > 0 || line_bracket > 0 {
            depth_paren += line_paren;
            depth_bracket += line_bracket;
            depth_brace += line_brace;
            cur -= 1;
            continue;
        }

        if line_brace > 0 {
            let is_arrow_or_fn = t.contains("=>") || parse_function_name(t.trim_end_matches('{')).is_some();
            let is_destructure = ["const ", "let ", "var ", "export const ", "export let ", "export var "]
                .iter()
                .any(|kw| t.strip_prefix(kw).is_some_and(|r| r.trim_start().starts_with('{')));
            let is_stmt_brace = !is_arrow_or_fn
                && (is_destructure || t.ends_with("= {") || t.starts_with("return {"));
            if is_stmt_brace {
                cur -= 1;
                continue;
            }
            break;
        }

        if depth_paren > 0 || depth_bracket > 0 || depth_brace > 0 {
            depth_paren += line_paren;
            depth_bracket += line_bracket;
            depth_brace += line_brace;
            cur -= 1;
            continue;
        }

        break;
    }

    cur
}

fn find_statement_end(lines: &[&str], stmt_start: usize) -> usize {
    let mut parens = 0i32;
    let mut braces = 0i32;
    let mut brackets = 0i32;
    let mut in_template = false;

    for idx in stmt_start..lines.len() {
        let stripped = strip_line_for_balance(lines[idx], &mut in_template);
        for ch in stripped.chars() {
            match ch {
                '(' => parens += 1,
                ')' => parens -= 1,
                '{' => braces += 1,
                '}' => braces -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                _ => {}
            }
        }

        let balanced = parens <= 0 && braces <= 0 && brackets <= 0 && !in_template;
        if balanced {
            let t = stripped.trim_end();
            let continues = t.ends_with('=')
                || t.ends_with(',')
                || t.ends_with('?')
                || t.ends_with(':')
                || t.ends_with("&&")
                || t.ends_with("||")
                || t.ends_with("??")
                || (t.ends_with('.') && !t.ends_with(".."));
            if !continues || idx + 1 >= lines.len() {
                return idx;
            }
        }
    }

    stmt_start
}

fn find_enclosing_function(lines: &[&str], from_line: usize) -> Option<String> {
    let mut depth = 0i32;

    for idx in (0..from_line).rev() {
        let raw = lines[idx];
        if raw.trim_start().starts_with("<script") {
            break;
        }
        let stripped = strip_line_strings_and_comments(raw);
        let bytes = stripped.as_bytes();
        let mut i = bytes.len();
        while i > 0 {
            i -= 1;
            match bytes[i] {
                b'}' => depth += 1,
                b'{' => {
                    depth -= 1;
                    if depth < 0 {
                        depth = 0;
                        // Found an enclosing `{` at `(idx, i)`. Collect header lines above it.
                        let mut header_start = idx;
                        let min_back = idx.saturating_sub(6);
                        while header_start > min_back {
                            let prev = strip_line_strings_and_comments(lines[header_start - 1]);
                            let pt = prev.trim();
                            if pt.is_empty()
                                || pt.ends_with(';')
                                || pt.ends_with('{')
                                || pt.ends_with('}')
                                || pt.starts_with("<script")
                            {
                                break;
                            }
                            header_start -= 1;
                        }
                        let header = collect_header_text(lines, header_start, idx, i);
                        if let Some(name) = parse_function_name(&header) {
                            return Some(name);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    None
}

fn collect_header_text(lines: &[&str], start_line: usize, brace_line: usize, brace_col: usize) -> String {
    let mut out = String::new();
    for idx in start_line..=brace_line {
        let stripped = strip_line_strings_and_comments(lines[idx]);
        let part = if idx == brace_line {
            &stripped[..brace_col.min(stripped.len())]
        } else {
            stripped.as_str()
        };
        let t = part.trim();
        if !t.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(t);
        }
    }
    out
}

/// Parses a function/method/arrow-function name from the header text immediately preceding `{`.
fn parse_function_name(header: &str) -> Option<String> {
    let h = header.trim();
    if h.is_empty() {
        return None;
    }

    // 1. Named function declaration or expression: `... function[*] name(...)`
    if let Some(name) = parse_function_keyword_name(h) {
        return Some(name);
    }

    // 2. Variable / property assignment to arrow function or function expression:
    //    `const foo = (...) =>` / `let foo = async x =>` / `foo: (...) =>` / `foo = function(...)`
    if h.contains("=>") || h.contains("function") {
        if let Some(name) = parse_assigned_fn_name(h) {
            return Some(name);
        }
    }

    // 3. Class / object method shorthand:
    //    `async fetchData(id: string): Promise<void>` or `get value()` or `constructor(x)`
    if let Some(name) = parse_method_name(h) {
        return Some(name);
    }

    None
}

fn parse_function_keyword_name(h: &str) -> Option<String> {
    let mut search = h;
    while let Some(pos) = search.find("function") {
        let before_ok = pos == 0 || !search[..pos].chars().next_back().is_some_and(is_ident_char);
        let after = &search[pos + "function".len()..];
        let after_ok = after.is_empty()
            || !after.chars().next().is_some_and(is_ident_char);
        if before_ok && after_ok {
            let rest = after.trim_start().strip_prefix('*').unwrap_or(after).trim_start();
            let name: String = rest.chars().take_while(|c| is_ident_char(*c)).collect();
            if !name.is_empty() && !is_js_keyword(&name) {
                return Some(name);
            }
        }
        search = &search[pos + "function".len()..];
    }
    None
}

fn parse_assigned_fn_name(h: &str) -> Option<String> {
    // Reject `if (...)` / `return (...) =>` etc.
    let trimmed = h
        .strip_prefix("export ")
        .unwrap_or(h)
        .strip_prefix("default ")
        .unwrap_or(h)
        .trim();

    // Case 2a: `const|let|var <name>[: Type] = ...`
    for kw in ["const ", "let ", "var "] {
        if let Some(after) = trimmed.strip_prefix(kw) {
            let name: String = after.trim_start().chars().take_while(|c| is_ident_char(*c)).collect();
            if !name.is_empty() && !is_js_keyword(&name) {
                return Some(name);
            }
        }
    }

    // Case 2b: `<name> = (...) =>` or `<name>: (...) =>` (object property or reassignment)
    // Only check the prefix before `=` or `:`.
    let first_ident: String = trimmed.chars().take_while(|c| is_ident_char(*c)).collect();
    if !first_ident.is_empty() && !is_js_keyword(&first_ident) {
        let after = trimmed[first_ident.len()..].trim_start();
        if (after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>"))
            || after.starts_with(':')
        {
            return Some(first_ident);
        }
    }

    // Case 2c: callback passed to Vue/JS helpers like `watch(x, () =>` or `computed(() =>`
    // Intentionally return None for anonymous callbacks so we keep walking up to a named function
    // unless none exists.
    None
}

fn parse_method_name(h: &str) -> Option<String> {
    // Must end with `)` or a TypeScript return type `: ...` after `)` (and NOT contain `=>` or `=`).
    if h.contains("=>") {
        return None;
    }
    let open_paren = find_matching_method_open_paren(h)?;
    let before_paren = h[..open_paren].trim_end();

    // Strip optional TS generic parameters `<T, U>` before `(`.
    let before_generics = strip_trailing_angle_brackets(before_paren).trim_end();

    // Extract the last identifier right before `(` (or `<...>`).
    let name_start = before_generics
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)?;
    let name = &before_generics[name_start..];
    if name.is_empty() || is_control_or_non_method_keyword(name) {
        return None;
    }

    // Everything before `name` must only be valid method modifiers (`async`, `public`, `static`, `get`, `set`, etc.).
    let prefix = before_generics[..name_start].trim();
    if !prefix.is_empty() {
        for token in prefix.split_whitespace() {
            if !matches!(
                token,
                "public"
                    | "private"
                    | "protected"
                    | "static"
                    | "readonly"
                    | "async"
                    | "override"
                    | "abstract"
                    | "get"
                    | "set"
                    | "*"
            ) {
                return None;
            }
        }
    }

    Some(name.to_owned())
}

fn find_matching_method_open_paren(h: &str) -> Option<usize> {
    // Scan backward from end to find the closing `)` of the parameter list
    // (skipping an optional TS return type `: ReturnType` after `)`).
    let bytes = h.as_bytes();
    let mut depth_angle = 0i32;
    let mut depth_brace = 0i32;
    let mut depth_bracket = 0i32;
    let mut close_paren = None;

    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b'>' => depth_angle += 1,
            b'<' => depth_angle -= 1,
            b'}' => depth_brace += 1,
            b'{' => depth_brace -= 1,
            b']' => depth_bracket += 1,
            b'[' => depth_bracket -= 1,
            b')' if depth_angle <= 0 && depth_brace <= 0 && depth_bracket <= 0 => {
                close_paren = Some(i);
                break;
            }
            _ => {}
        }
    }

    let cp = close_paren?;
    let mut depth = 0i32;
    for i in (0..=cp).rev() {
        match bytes[i] {
            b')' => depth += 1,
            b'(' => {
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

fn strip_trailing_angle_brackets(s: &str) -> &str {
    if !s.ends_with('>') {
        return s;
    }
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    for i in (0..bytes.len()).rev() {
        match bytes[i] {
            b'>' => depth += 1,
            b'<' => {
                depth -= 1;
                if depth == 0 {
                    return &s[..i];
                }
            }
            _ => {}
        }
    }
    s
}

fn find_body_open_brace(stripped: &str) -> Option<usize> {
    // Find the `{` that opens a function body (not `{` inside destructured params `({ a }) => {`).
    let mut parens = 0i32;
    for (i, ch) in stripped.char_indices() {
        match ch {
            '(' => parens += 1,
            ')' => parens = (parens - 1).max(0),
            '{' if parens == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Batch commands: comment-all, uncomment-all, delete-all
// ---------------------------------------------------------------------------

enum LogLineState {
    Active { indent_bytes: usize },
    Commented { slash_start_bytes: usize, slash_end_bytes: usize },
}

fn classify_turbo_log_line(line: &str) -> Option<LogLineState> {
    let indent_bytes = line.len() - line.trim_start().len();
    let trimmed = &line[indent_bytes..];

    if is_turbo_log_call(trimmed) {
        return Some(LogLineState::Active { indent_bytes });
    }

    if let Some(after_slashes) = trimmed.strip_prefix("//") {
        let after_ws = after_slashes.trim_start_matches([' ', '\t']);
        if is_turbo_log_call(after_ws) {
            let ws_len = after_slashes.len() - after_ws.len();
            // Remove `//` plus at most one space after it so original alignment is restored.
            let extra_space = if after_slashes.starts_with(' ') { 1 } else { ws_len.min(1) };
            return Some(LogLineState::Commented {
                slash_start_bytes: indent_bytes,
                slash_end_bytes: indent_bytes + 2 + extra_space,
            });
        }
    }

    None
}

fn is_turbo_log_call(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("console.log(") else {
        return false;
    };
    let rest = rest.trim_start();
    rest.starts_with("\"🚀 ~") || rest.starts_with("'🚀 ~") || rest.starts_with("`🚀 ~")
}

fn comment_all_logs(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if let Some(LogLineState::Active { indent_bytes }) = classify_turbo_log_line(line) {
                let col = utf16_len(&line[..indent_bytes]);
                let pos = Position::new(idx as u32, col);
                edits.push(TextEdit {
                    range: Range::new(pos, pos),
                    text: "// ".to_owned(),
                });
            }
        }

        if edits.is_empty() {
            return Ok(());
        }

        match editor.apply_edits(doc.version, &edits) {
            Ok(_) => return Ok(()),
            Err(Error::Stale) => continue,
            Err(err) => return Err(err),
        }
    }
    Err(Error::Stale)
}

fn uncomment_all_logs(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if let Some(LogLineState::Commented {
                slash_start_bytes,
                slash_end_bytes,
            }) = classify_turbo_log_line(line)
            {
                let start = Position::new(idx as u32, utf16_len(&line[..slash_start_bytes]));
                let end = Position::new(idx as u32, utf16_len(&line[..slash_end_bytes]));
                edits.push(TextEdit {
                    range: Range::new(start, end),
                    text: String::new(),
                });
            }
        }

        if edits.is_empty() {
            return Ok(());
        }

        match editor.apply_edits(doc.version, &edits) {
            Ok(_) => return Ok(()),
            Err(Error::Stale) => continue,
            Err(err) => return Err(err),
        }
    }
    Err(Error::Stale)
}

fn delete_all_logs(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let line_spans = compute_line_byte_spans(&doc.text);
        let mut ranges_to_delete: Vec<(usize, usize)> = Vec::new();

        for (idx, &(start, content_end, full_end)) in line_spans.iter().enumerate() {
            let line = &doc.text[start..content_end];
            if classify_turbo_log_line(line).is_some() {
                if full_end > content_end {
                    // Has a trailing newline: delete whole line including its newline.
                    ranges_to_delete.push((start, full_end));
                } else if idx > 0 {
                    // Last line without trailing newline: also delete previous line's newline.
                    let prev_content_end = line_spans[idx - 1].1;
                    ranges_to_delete.push((prev_content_end, content_end));
                } else {
                    // Only line in file.
                    ranges_to_delete.push((start, content_end));
                }
            }
        }

        if ranges_to_delete.is_empty() {
            return Ok(());
        }

        // Merge adjacent or overlapping byte ranges (e.g. consecutive deleted lines at EOF).
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges_to_delete.len());
        for (s, e) in ranges_to_delete {
            if let Some(last) = merged.last_mut() {
                if s <= last.1 {
                    last.1 = last.1.max(e);
                    continue;
                }
            }
            merged.push((s, e));
        }

        let edits: Vec<TextEdit> = merged
            .into_iter()
            .map(|(s, e)| TextEdit {
                range: Range::new(position(&doc.text, s), position(&doc.text, e)),
                text: String::new(),
            })
            .collect();

        match editor.apply_edits(doc.version, &edits) {
            Ok(_) => return Ok(()),
            Err(Error::Stale) => continue,
            Err(err) => return Err(err),
        }
    }
    Err(Error::Stale)
}

// ---------------------------------------------------------------------------
// Text & syntax helpers
// ---------------------------------------------------------------------------

fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Returns `(line_start, line_content_end_without_eol, line_end_with_eol)` byte offsets.
fn compute_line_byte_spans(text: &str) -> Vec<(usize, usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0;
    for part in text.split('\n') {
        let raw_end = start + part.len();
        let content_end = if part.ends_with('\r') { raw_end - 1 } else { raw_end };
        let full_end = if raw_end < text.len() { raw_end + 1 } else { raw_end };
        spans.push((start, content_end, full_end));
        start = full_end;
    }
    spans
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

fn utf16_col_to_byte(line: &str, col: u32) -> usize {
    let mut units = 0u32;
    for (i, ch) in line.char_indices() {
        if units >= col {
            return i;
        }
        units += ch.len_utf16() as u32;
    }
    line.len()
}

fn leading_whitespace(line: &str) -> &str {
    let len = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..len]
}

fn detect_indent_unit(lines: &[&str]) -> String {
    for line in lines {
        let ws = leading_whitespace(line);
        if ws.starts_with('\t') {
            return "\t".to_owned();
        }
        if !ws.is_empty() && ws.len() <= 4 {
            return ws.to_owned();
        }
    }
    "  ".to_owned()
}

fn child_indent(lines: &[&str], brace_line: usize, base_indent: &str, indent_unit: &str) -> String {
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

/// Replaces string literals and comments on a single line with spaces of the same byte length,
/// preserving byte offsets for brace/paren scanning.
fn strip_line_strings_and_comments(line: &str) -> String {
    let mut in_template = false;
    strip_line_for_balance(line, &mut in_template)
}

fn strip_line_for_balance(line: &str, in_template: &mut bool) -> String {
    let bytes = line.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut quote: Option<u8> = if *in_template { Some(b'`') } else { None };
    let mut in_block_comment = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                out.push(b' ');
                out.push(b' ');
                i += 2;
                in_block_comment = false;
            } else {
                out.push(b' ');
                i += 1;
            }
            continue;
        }

        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(b' ');
                out.push(b' ');
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
                if q == b'`' {
                    *in_template = false;
                }
            }
            out.push(b' ');
            i += 1;
            continue;
        }

        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            // Line comment: blank out remainder of line.
            out.resize(bytes.len(), b' ');
            break;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            out.push(b' ');
            out.push(b' ');
            i += 2;
            in_block_comment = true;
            continue;
        }
        if b == b'\'' || b == b'"' || b == b'`' {
            quote = Some(b);
            if b == b'`' {
                *in_template = true;
            }
            out.push(b' ');
            i += 1;
            continue;
        }

        out.push(b);
        i += 1;
    }

    String::from_utf8(out).unwrap_or_else(|_| line.to_owned())
}

fn is_js_keyword(s: &str) -> bool {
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

fn is_control_or_non_method_keyword(s: &str) -> bool {
    s != "constructor" && is_js_keyword(s)
}

// ---------------------------------------------------------------------------
// Unit tests (using OpenIDEA SDK's MockHost)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    fn run(cmd: &str, text: &str, sels: &[(u32, u32, u32, u32)]) -> String {
        let host = MockHost::install();
        host.open_editor("/project/demo.ts", "typescript", text, sels);
        TurboConsoleLog.run_command(cmd, &host.invocation(), None).unwrap();
        host.editor_text()
    }

    #[test]
    fn inserts_inside_named_function_with_cursor_on_var() {
        let src = "\
function genParams(input: any) {
  const genParams = build(input);
  return genParams;
}
";
        // Cursor inside `genParams` on line 1 (col 10)
        let out = run("insert", src, &[(1, 10, 1, 10)]);
        assert_eq!(
            out,
            "\
function genParams(input: any) {
  const genParams = build(input);
  console.log(\"🚀 ~ genParams ~ genParams: \", genParams);
  return genParams;
}
"
        );
    }

    #[test]
    fn inserts_inside_arrow_function() {
        let src = "\
const fetchList = async (query: string) => {
  const res = await api.get(query);
};
";
        let out = run("insert", src, &[(1, 8, 1, 11)]);
        assert_eq!(
            out,
            "\
const fetchList = async (query: string) => {
  const res = await api.get(query);
  console.log(\"🚀 ~ fetchList ~ res: \", res);
};
"
        );
    }

    #[test]
    fn inserts_for_function_parameter_inside_body() {
        let src = "\
function handleSubmit(genParams: Record<string, any>) {
  doWork(genParams);
}
";
        // Cursor on parameter `genParams` on line 0
        let out = run("insert", src, &[(0, 24, 0, 24)]);
        assert_eq!(
            out,
            "\
function handleSubmit(genParams: Record<string, any>) {
  console.log(\"🚀 ~ handleSubmit ~ genParams: \", genParams);
  doWork(genParams);
}
"
        );
    }

    #[test]
    fn inserts_after_multiline_object_statement() {
        let src = "\
function build() {
  const genParams = {
    page: 1,
    size: 20,
  };
  return genParams;
}
";
        let out = run("insert", src, &[(1, 10, 1, 10)]);
        assert_eq!(
            out,
            "\
function build() {
  const genParams = {
    page: 1,
    size: 20,
  };
  console.log(\"🚀 ~ build ~ genParams: \", genParams);
  return genParams;
}
"
        );
    }

    #[test]
    fn inserts_after_multiline_destructuring() {
        let src = "\
function render(props: any) {
  const {
    genParams,
    other,
  } = props;
}
";
        let out = run("insert", src, &[(2, 6, 2, 6)]);
        assert_eq!(
            out,
            "\
function render(props: any) {
  const {
    genParams,
    other,
  } = props;
  console.log(\"🚀 ~ render ~ genParams: \", genParams);
}
"
        );
    }

    #[test]
    fn inserts_before_return_statement() {
        let src = "\
function calc(a: number) {
  return a;
}
";
        let out = run("insert", src, &[(1, 9, 1, 10)]);
        assert_eq!(
            out,
            "\
function calc(a: number) {
  console.log(\"🚀 ~ calc ~ a: \", a);
  return a;
}
"
        );
    }

    #[test]
    fn skips_if_block_and_finds_outer_method() {
        let src = "\
class UserService {
  async loadUser(id: string): Promise<void> {
    if (id) {
      const profile = await getProfile(id);
    }
  }
}
";
        let out = run("insert", src, &[(3, 14, 3, 14)]);
        assert_eq!(
            out,
            "\
class UserService {
  async loadUser(id: string): Promise<void> {
    if (id) {
      const profile = await getProfile(id);
      console.log(\"🚀 ~ loadUser ~ profile: \", profile);
    }
  }
}
"
        );
    }

    #[test]
    fn works_in_vue_script_setup_top_level() {
        let src = "\
<script setup lang=\"ts\">
const genParams = ref({ page: 1 });
</script>
";
        let out = run("insert", src, &[(1, 8, 1, 8)]);
        assert_eq!(
            out,
            "\
<script setup lang=\"ts\">
const genParams = ref({ page: 1 });
console.log(\"🚀 ~ genParams: \", genParams);
</script>
"
        );
    }

    #[test]
    fn extracts_member_expression_under_cursor() {
        let src = "\
function check(res: any) {
  const ok = res?.data.total > 0;
}
";
        // Cursor on `total`
        let out = run("insert", src, &[(1, 24, 1, 24)]);
        assert_eq!(
            out,
            "\
function check(res: any) {
  const ok = res?.data.total > 0;
  console.log(\"🚀 ~ check ~ res?.data.total: \", res?.data.total);
}
"
        );
    }

    #[test]
    fn comment_uncomment_and_delete_all_logs() {
        let src = "\
function test() {
  const a = 1;
  console.log(\"🚀 ~ test ~ a: \", a);
  const b = 2;
  // console.log(\"🚀 ~ test ~ b: \", b);
  console.log(\"normal log\", a);
}
";
        let commented = run("comment-all", src, &[(0, 0, 0, 0)]);
        assert_eq!(
            commented,
            "\
function test() {
  const a = 1;
  // console.log(\"🚀 ~ test ~ a: \", a);
  const b = 2;
  // console.log(\"🚀 ~ test ~ b: \", b);
  console.log(\"normal log\", a);
}
"
        );

        let uncommented = run("uncomment-all", &commented, &[(0, 0, 0, 0)]);
        assert_eq!(
            uncommented,
            "\
function test() {
  const a = 1;
  console.log(\"🚀 ~ test ~ a: \", a);
  const b = 2;
  console.log(\"🚀 ~ test ~ b: \", b);
  console.log(\"normal log\", a);
}
"
        );

        let deleted = run("delete-all", src, &[(0, 0, 0, 0)]);
        assert_eq!(
            deleted,
            "\
function test() {
  const a = 1;
  const b = 2;
  console.log(\"normal log\", a);
}
"
        );
    }

    #[test]
    fn degrades_without_write_capability() {
        let host = MockHost::install().with_capabilities(&["editor.read"]);
        host.open_editor("/project/a.ts", "typescript", "const a = 1;\n", &[(0, 6, 0, 7)]);
        let err = TurboConsoleLog
            .run_command("insert", &host.invocation(), None)
            .unwrap_err();
        assert_eq!(err, Error::Denied("editor.write".into()));
    }

    #[test]
    fn handles_vue_options_method_and_eol_cursor() {
        let src = "\
export default {
  methods: {
    genParams() {
      const payload = buildPayload();
    }
  }
}
";
        // Cursor at very end of line 3 (after `;`)
        let out = run("insert", src, &[(3, 37, 3, 37)]);
        assert_eq!(
            out,
            "\
export default {
  methods: {
    genParams() {
      const payload = buildPayload();
      console.log(\"🚀 ~ genParams ~ payload: \", payload);
    }
  }
}
"
        );
    }

    #[test]
    fn supports_multi_cursor_and_quoted_expression() {
        let src = "\
function run(obj: any) {
  const a = obj[\"key\"];
  const b = 2;
}
";
        let out = run("insert", src, &[(1, 12, 1, 22), (2, 8, 2, 9)]);
        assert_eq!(
            out,
            "\
function run(obj: any) {
  const a = obj[\"key\"];
  console.log(\"🚀 ~ run ~ obj[\\\"key\\\"]: \", obj[\"key\"]);
  const b = 2;
  console.log(\"🚀 ~ run ~ b: \", b);
}
"
        );
    }
}
