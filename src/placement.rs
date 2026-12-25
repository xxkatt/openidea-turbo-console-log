//! Scope detection and insertion anchor resolution for JS / TS / Vue.

use crate::lexer::{LineLexInfo, strip_line_for_balance, strip_line_strings_and_comments};
use crate::text::{
    child_indent, is_control_or_non_method_keyword, is_ident_char, is_js_keyword,
    leading_whitespace, utf16_col_to_byte,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum InsertAnchor {
    BeforeLine(usize),
    InlineBefore {
        line: usize,
        col_byte: usize,
    },
    InlineAfterBrace {
        line: usize,
        col_byte: usize,
    },
    InlineAfterStmt {
        line: usize,
        col_byte: usize,
        needs_semicolon: bool,
    },
    AfterLine(usize),
}

pub fn resolve_placement(
    lines: &[&str],
    lex_info: &[LineLexInfo],
    sel_line: usize,
    sel_col: u32,
    indent_unit: &str,
) -> Option<(InsertAnchor, String, Option<String>)> {
    let info = lex_info.get(sel_line)?;
    if !info.in_script || !info.start_state.is_code_start() {
        return None;
    }

    let col_byte = utf16_col_to_byte(lines[sel_line], sel_col);

    // 1. Anonymous or inline callback arrow/function parameters before their `{`:
    //    e.g. `promise.then((res) => { ... })`, `list.map(row => { ... })`, `on("x", (a, b) => { ... })`.
    if let Some((brace_line, brace_col_byte, header_indent, scope)) =
        detect_callback_param_header(lines, sel_line, col_byte)
    {
        if has_same_line_body_after_brace(lines[brace_line], brace_col_byte) {
            return Some((
                InsertAnchor::InlineAfterBrace {
                    line: brace_line,
                    col_byte: brace_col_byte,
                },
                String::new(),
                scope,
            ));
        }
        let body_indent = child_indent(lines, brace_line, &header_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(brace_line), body_indent, scope));
    }

    // 2. Named function / method / assigned-arrow parameter header before its opening `{`.
    if let Some((brace_line, brace_col_byte, header_indent, fn_name)) =
        detect_function_param_header(lines, sel_line, col_byte)
    {
        if has_same_line_body_after_brace(lines[brace_line], brace_col_byte) {
            return Some((
                InsertAnchor::InlineAfterBrace {
                    line: brace_line,
                    col_byte: brace_col_byte,
                },
                String::new(),
                fn_name,
            ));
        }
        let body_indent = child_indent(lines, brace_line, &header_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(brace_line), body_indent, fn_name));
    }

    // 3. Expression-body arrow functions (no `{}` block body, e.g. `const f = x => x + 1`,
    //    `arr.map(row => row.id)`, `const f = x => ({ x })`):
    //    conservatively decline editing when cursor is in the arrow's params or body.
    if is_cursor_in_expression_arrow(lines, sel_line, col_byte) {
        return None;
    }

    // 4. Cursor inside a single-line code block `{ ... }` (e.g. `function f(value) { return value; }`
    //    with cursor on `value` in `return value;`, or `const x = value + 1; return x;`).
    if let Some(placed) = detect_same_line_block_body(lines, sel_line, col_byte) {
        return Some(placed);
    }

    // 5. Enclosing function name for standard multi-line statements.
    let scope = find_enclosing_function(lines, sel_line);

    // 6. Statement start (handles multi-line destructuring, object args, etc.).
    let stmt_start = find_statement_start(lines, sel_line);
    let stmt_indent = leading_whitespace(lines[stmt_start]).to_owned();
    let trimmed_start = lines[stmt_start].trim();

    // 7. `return ...` / `throw ...` -> insert BEFORE so the log executes.
    if is_return_or_throw(trimmed_start) {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 8. `switch (...) {` -> insert BEFORE switch (statements cannot appear directly inside `switch {` before `case`).
    if trimmed_start.starts_with("switch ") || trimmed_start.starts_with("switch(") {
        return Some((InsertAnchor::BeforeLine(stmt_start), stmt_indent, scope));
    }

    // 9. `case ...:` / `default:` -> insert on the next line inside the case branch.
    if is_switch_case_label(trimmed_start) {
        let body_indent = child_indent(lines, stmt_start, &stmt_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(stmt_start), body_indent, scope));
    }

    // 10. Control-flow block headers like `if (...) {`, `for (...) {`, `catch (e) {`, `else if (...) {`.
    if let Some((brace_line, brace_col_byte)) = detect_control_block_header(lines, stmt_start) {
        if has_same_line_body_after_brace(lines[brace_line], brace_col_byte) {
            return Some((
                InsertAnchor::InlineAfterBrace {
                    line: brace_line,
                    col_byte: brace_col_byte,
                },
                String::new(),
                scope,
            ));
        }
        let body_indent = child_indent(lines, brace_line, &stmt_indent, indent_unit);
        return Some((InsertAnchor::AfterLine(brace_line), body_indent, scope));
    }

    // 11. Normal or multi-line statement: scan forward until (), {}, [] balance.
    let end_line = find_statement_end(lines, stmt_start);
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
    let stripped = strip_line_strings_and_comments(trimmed);
    let t = stripped.trim();
    (t.starts_with("case ") || t == "default:") && t.ends_with(':')
}

fn has_same_line_body_after_brace(line: &str, brace_col_byte: usize) -> bool {
    let stripped = strip_line_strings_and_comments(line);
    let after_idx = (brace_col_byte + 1).min(stripped.len());
    !stripped[after_idx..].trim().is_empty()
}

// ---------------------------------------------------------------------------
// Single-line code block body placement
// ---------------------------------------------------------------------------

fn detect_same_line_block_body(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
) -> Option<(InsertAnchor, String, Option<String>)> {
    let stripped = strip_line_strings_and_comments(lines[sel_line]);
    let bytes = stripped.as_bytes();

    // Collect all `{ ... }` pairs on `sel_line` that enclose `col_byte` (open < col_byte <= close).
    let mut stack: Vec<usize> = Vec::new();
    let mut enclosing: Vec<(usize, usize)> = Vec::new();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'{' => stack.push(i),
            b'}' => {
                if let Some(open) = stack.pop()
                    && open < col_byte
                    && col_byte <= i
                {
                    enclosing.push((open, i));
                }
            }
            _ => {}
        }
    }

    // `enclosing` is ordered from innermost to outermost because closing `}` of inner pairs comes first.
    let &(open, close) = enclosing
        .iter()
        .find(|&&(open, _)| is_code_block_brace(lines, sel_line, open, &stripped))?;

    // Determine enclosing function name: prefer a named function header on this block or an outer same-line block,
    // falling back to `find_enclosing_function`.
    let mut scope = None;
    for &(blk_open, _) in &enclosing {
        if blk_open <= open
            && is_code_block_brace(lines, sel_line, blk_open, &stripped)
            && let Some(name) = function_name_for_brace(lines, sel_line, blk_open)
        {
            scope = Some(name);
            break;
        }
    }
    if scope.is_none() {
        scope = find_enclosing_function(lines, sel_line);
    }

    // Split `stripped[open + 1 .. close]` into semicolon-delimited statements at top level.
    let stmts = split_inline_statements(&stripped, open + 1, close);
    if stmts.is_empty() {
        return Some((
            InsertAnchor::InlineAfterBrace {
                line: sel_line,
                col_byte: open,
            },
            String::new(),
            scope,
        ));
    }

    // Pick the statement containing `col_byte` (or nearest preceding if on whitespace).
    let stmt = stmts
        .iter()
        .find(|s| col_byte >= s.start && col_byte <= s.end)
        .or_else(|| stmts.iter().rev().find(|s| col_byte >= s.start))
        .unwrap_or(&stmts[0]);

    let stmt_trimmed = lines[sel_line][stmt.start..stmt.end].trim_start();
    if is_return_or_throw(stmt_trimmed) {
        return Some((
            InsertAnchor::InlineBefore {
                line: sel_line,
                col_byte: stmt.start,
            },
            String::new(),
            scope,
        ));
    }

    Some((
        InsertAnchor::InlineAfterStmt {
            line: sel_line,
            col_byte: stmt.end,
            needs_semicolon: !stmt.has_semicolon,
        },
        String::new(),
        scope,
    ))
}

struct InlineStmtSpan {
    start: usize,
    end: usize,
    has_semicolon: bool,
}

fn split_inline_statements(stripped: &str, from: usize, to: usize) -> Vec<InlineStmtSpan> {
    let bytes = stripped.as_bytes();
    let mut result = Vec::new();
    let mut cur_start = from;
    let mut depth_paren = 0i32;
    let mut depth_brace = 0i32;
    let mut depth_bracket = 0i32;

    for i in from..to {
        match bytes[i] {
            b'(' => depth_paren += 1,
            b')' => depth_paren -= 1,
            b'{' => depth_brace += 1,
            b'}' => depth_brace -= 1,
            b'[' => depth_bracket += 1,
            b']' => depth_bracket -= 1,
            b';' if depth_paren <= 0 && depth_brace <= 0 && depth_bracket <= 0 => {
                let seg = &stripped[cur_start..i];
                let lead = seg.len() - seg.trim_start().len();
                if cur_start + lead < i {
                    result.push(InlineStmtSpan {
                        start: cur_start + lead,
                        end: i + 1,
                        has_semicolon: true,
                    });
                }
                cur_start = i + 1;
            }
            _ => {}
        }
    }

    if cur_start < to {
        let seg = &stripped[cur_start..to];
        let lead = seg.len() - seg.trim_start().len();
        let trimmed = seg[lead..].trim_end();
        if !trimmed.is_empty() {
            let start = cur_start + lead;
            result.push(InlineStmtSpan {
                start,
                end: start + trimmed.len(),
                has_semicolon: false,
            });
        }
    }

    result
}

fn is_code_block_brace(lines: &[&str], line_idx: usize, brace_col: usize, stripped: &str) -> bool {
    let before = stripped[..brace_col].trim_end();
    if before.is_empty() || before.ends_with(';') || before.ends_with('{') {
        return true;
    }
    if before.ends_with("=>") {
        return true;
    }
    // Characters/keywords that unambiguously introduce an expression (object literal), never a code block.
    if before.ends_with([
        '(', '[', '=', ',', '?', '&', '|', '!', '+', '-', '*', '/', '%',
    ]) || matches_trailing_keyword(before, "return")
        || matches_trailing_keyword(before, "throw")
        || matches_trailing_keyword(before, "case")
        || matches_trailing_keyword(before, "yield")
        || matches_trailing_keyword(before, "await")
    {
        return false;
    }
    if matches_trailing_keyword(before, "else")
        || matches_trailing_keyword(before, "do")
        || matches_trailing_keyword(before, "try")
        || matches_trailing_keyword(before, "finally")
    {
        return true;
    }
    if before.ends_with(')')
        && let Some(open_paren) = find_matching_open_paren(before.as_bytes(), before.len() - 1)
    {
        let before_paren = before[..open_paren].trim_end();
        if matches_trailing_keyword(before_paren, "if")
            || matches_trailing_keyword(before_paren, "for")
            || matches_trailing_keyword(before_paren, "while")
            || matches_trailing_keyword(before_paren, "catch")
            || matches_trailing_keyword(before_paren, "with")
            || matches_trailing_keyword(before_paren, "function")
        {
            return true;
        }
    }
    // Check named function/method header (including TypeScript return types `: ReturnType` before `{`).
    function_name_for_brace(lines, line_idx, brace_col).is_some()
}

fn matches_trailing_keyword(s: &str, kw: &str) -> bool {
    let Some(rest) = s.strip_suffix(kw) else {
        return false;
    };
    rest.is_empty() || !rest.chars().next_back().is_some_and(is_ident_char)
}

fn find_matching_open_paren(bytes: &[u8], close_idx: usize) -> Option<usize> {
    let mut depth = 0i32;
    for i in (0..=close_idx).rev() {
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

fn function_name_for_brace(lines: &[&str], brace_line: usize, brace_col: usize) -> Option<String> {
    let header_start = find_header_start(lines, brace_line);
    let header = collect_header_text(lines, header_start, brace_line, brace_col);
    parse_function_name(&header)
}

// ---------------------------------------------------------------------------
// Callback & function parameter header detection
// ---------------------------------------------------------------------------

/// Detects cursor inside an inline/anonymous callback's parameter list whose body `{` follows:
/// e.g. `promise.then((res) => { ... })`, `list.map(row => { ... })`, `arr.forEach(function(x) { ... })`.
fn detect_callback_param_header(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize, String, Option<String>)> {
    let stripped = strip_line_strings_and_comments(lines[sel_line]);
    let bytes = stripped.as_bytes();
    if col_byte > bytes.len() {
        return None;
    }

    // 1. Look forward from `col_byte` on `sel_line` (or next 4 lines) for `=>` belonging to this parameter.
    if let Some((arrow_line, arrow_col)) = find_param_arrow_forward(lines, sel_line, col_byte) {
        // Verify the cursor is actually inside the parameter list immediately preceding `=>`,
        // not before an enclosing call name or assignment LHS (like `ids` in `const ids = list.map(row => { ... })`).
        if !cursor_is_in_arrow_params(lines, sel_line, col_byte, arrow_line, arrow_col) {
            return None;
        }
        // Check if `{` immediately follows `=>` (allowing whitespace/newline).
        if let Some((brace_line, brace_col)) =
            find_brace_immediately_after_arrow(lines, arrow_line, arrow_col)
        {
            let header_indent = leading_whitespace(lines[sel_line]).to_owned();
            let scope = function_name_for_brace(lines, brace_line, brace_col)
                .or_else(|| find_enclosing_function(lines, sel_line));
            return Some((brace_line, brace_col, header_indent, scope));
        }
        return None;
    }

    // 2. Anonymous `function(...) {` callback on the same line: e.g. `arr.forEach(function(item) { ... })`.
    let before = &stripped[..col_byte];
    if let Some(fn_pos) = before.rfind("function") {
        let before_ok = fn_pos == 0
            || !before[..fn_pos]
                .chars()
                .next_back()
                .is_some_and(is_ident_char);
        let after_fn = &stripped[fn_pos + "function".len()..];
        let after_ok = after_fn.is_empty() || !after_fn.chars().next().is_some_and(is_ident_char);
        let after_star = after_fn
            .trim_start()
            .strip_prefix('*')
            .unwrap_or(after_fn)
            .trim_start();
        // Only treat truly anonymous `function(` here; named `function foo(` is handled by `detect_function_param_header`.
        if before_ok
            && after_ok
            && after_star.starts_with('(')
            && let Some(rel_open) = after_fn.find('(')
        {
            let open_paren = fn_pos + "function".len() + rel_open;
            if col_byte > open_paren
                && let Some(close_paren) = find_matching_close_paren(bytes, open_paren)
                && col_byte <= close_paren
            {
                let rest = &stripped[close_paren + 1..];
                if let Some(rel_brace) = find_brace_after_return_type(rest) {
                    let brace_col = close_paren + 1 + rel_brace;
                    let header_indent = leading_whitespace(lines[sel_line]).to_owned();
                    let scope = find_enclosing_function(lines, sel_line);
                    return Some((sel_line, brace_col, header_indent, scope));
                }
            }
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

fn find_brace_after_return_type(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut depth_angle = 0i32;
    let mut depth_paren = 0i32;
    let mut depth_bracket = 0i32;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'<' => depth_angle += 1,
            b'>' => depth_angle -= 1,
            b'(' => depth_paren += 1,
            b')' => depth_paren -= 1,
            b'[' => depth_bracket += 1,
            b']' => depth_bracket -= 1,
            b'{' if depth_angle <= 0 && depth_paren <= 0 && depth_bracket <= 0 => return Some(i),
            b';' if depth_angle <= 0 && depth_paren <= 0 && depth_bracket <= 0 => return None,
            _ => {}
        }
    }
    None
}

fn find_param_arrow_forward(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize)> {
    let max_fwd = (sel_line + 4).min(lines.len().saturating_sub(1));
    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(sel_line) {
        let stripped = strip_line_strings_and_comments(line);
        let start = if idx == sel_line {
            col_byte.min(stripped.len())
        } else {
            0
        };
        let slice = &stripped[start..];
        let bytes = slice.as_bytes();
        let mut i = 0;
        while i + 1 < bytes.len() {
            if bytes[i] == b';' {
                return None;
            }
            if bytes[i] == b'=' && bytes[i + 1] == b'>' {
                return Some((idx, start + i));
            }
            i += 1;
        }
    }
    None
}

fn find_brace_immediately_after_arrow(
    lines: &[&str],
    arrow_line: usize,
    arrow_col: usize,
) -> Option<(usize, usize)> {
    let max_fwd = (arrow_line + 2).min(lines.len().saturating_sub(1));
    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(arrow_line) {
        let stripped = strip_line_strings_and_comments(line);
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

/// Checks whether `(sel_line, col_byte)` lies inside the parameter list of the arrow `=>` at
/// `(arrow_line, arrow_col)`, rejecting identifiers before `=` or outer call names like `list.map`.
fn cursor_is_in_arrow_params(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
    arrow_line: usize,
    arrow_col: usize,
) -> bool {
    // Only handle same-line or adjacent multiline parameter lists.
    if sel_line != arrow_line {
        // Multiline parameter list: verify there is an unclosed `(` opened before or on `sel_line`
        // that closes before `arrow_col`.
        let mut parens = 0i32;
        for idx in (sel_line..=arrow_line).rev() {
            let stripped = strip_line_strings_and_comments(lines[idx]);
            let end = if idx == arrow_line {
                arrow_col.min(stripped.len())
            } else {
                stripped.len()
            };
            let start = if idx == sel_line {
                col_byte.min(end)
            } else {
                0
            };
            for b in stripped[start..end].bytes().rev() {
                match b {
                    b')' => parens += 1,
                    b'(' => parens -= 1,
                    b';' | b'{' | b'}' => return false,
                    _ => {}
                }
            }
        }
        return parens > 0;
    }

    let stripped = strip_line_strings_and_comments(lines[sel_line]);
    let before_arrow = stripped[..arrow_col].trim_end();

    // Case A: parenthesized parameters `(...): ReturnType =>` or `(...) =>`
    if let Some(open_paren) = find_matching_method_open_paren(before_arrow) {
        return col_byte > open_paren && col_byte <= arrow_col;
    }

    // Case B: single unparenthesized parameter `row =>` or `async row =>`
    let param_start = before_arrow
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i);
    if let Some(ps) = param_start {
        return col_byte >= ps && col_byte <= before_arrow.len();
    }

    false
}

/// Returns `true` when the cursor lies inside the parameter list or expression body of an
/// expression-body arrow function (an arrow `=>` NOT followed by `{`).
fn is_cursor_in_expression_arrow(lines: &[&str], sel_line: usize, col_byte: usize) -> bool {
    let stripped = strip_line_strings_and_comments(lines[sel_line]);
    let bytes = stripped.as_bytes();
    let col = col_byte.min(bytes.len());

    // 1. Cursor is BEFORE an expression-body `=>`, inside its parameter list:
    //    e.g. `const f = (value) => value + 1` (cursor on `value` param) or `arr.map(row => row.id)` (cursor on `row`).
    if let Some((arrow_line, arrow_col)) = find_param_arrow_forward(lines, sel_line, col)
        && find_brace_immediately_after_arrow(lines, arrow_line, arrow_col).is_none()
        && cursor_is_in_arrow_params(lines, sel_line, col, arrow_line, arrow_col)
    {
        return true;
    }

    // 2. Cursor is AFTER an expression-body `=>` on the same line:
    //    scan backward from `col` for `=>` without crossing a statement boundary `;` or enclosing `{`.
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut brace_depth = 0i32;
    let mut i = col;
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b')' => paren_depth += 1,
            b'(' => paren_depth -= 1,
            b']' => bracket_depth += 1,
            b'[' => bracket_depth -= 1,
            b'}' => brace_depth += 1,
            b'{' => {
                brace_depth -= 1;
                if brace_depth < 0 {
                    // Cursor is inside `{ ... }`: check if this `{` is an object literal inside `=> ({ ... })`
                    // rather than a code block.
                    if is_code_block_brace(lines, sel_line, i, &stripped) {
                        return false;
                    }
                    brace_depth = 0;
                }
            }
            b';' if paren_depth <= 0 && bracket_depth <= 0 && brace_depth <= 0 => {
                return false;
            }
            b'>' if i > 0 && bytes[i - 1] == b'=' && paren_depth <= 0 && bracket_depth <= 0 => {
                let arrow_col = i - 1;
                if find_brace_immediately_after_arrow(lines, sel_line, arrow_col).is_none() {
                    return true;
                }
                return false;
            }
            _ => {}
        }
    }

    // 3. Multiline expression-body arrow where previous line ends with `=>`:
    //    e.g. `const f = (x) =>\n  x + 1;`
    if sel_line > 0 {
        let prev = strip_line_strings_and_comments(lines[sel_line - 1]);
        if prev.trim_end().ends_with("=>") && !stripped.trim_start().starts_with('{') {
            return true;
        }
    }

    false
}

/// If `sel_line` is part of a function/method signature whose `{` is on `sel_line`
/// or a few lines below (and cursor is before that `{`), return `(brace_line, brace_col_byte, header_indent, fn_name)`.
fn detect_function_param_header(
    lines: &[&str],
    sel_line: usize,
    col_byte: usize,
) -> Option<(usize, usize, String, Option<String>)> {
    let max_fwd = (sel_line + 8).min(lines.len().saturating_sub(1));
    let mut brace_line = None;
    let mut brace_col_byte = 0usize;

    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(sel_line) {
        let stripped = strip_line_strings_and_comments(line);
        if let Some(pos) = find_body_open_brace(&stripped) {
            if idx == sel_line && col_byte > pos {
                return None;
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
    let header_start = find_header_start(lines, b_line);
    if sel_line < header_start || sel_line > b_line {
        return None;
    }

    let header = collect_header_text(lines, header_start, b_line, brace_col_byte);
    let fn_name = parse_function_name(&header)?;
    let header_indent = leading_whitespace(lines[header_start]).to_owned();
    Some((b_line, brace_col_byte, header_indent, Some(fn_name)))
}

/// Walks upward from `brace_line` to find where a (possibly multi-line) function header starts,
/// stopping cleanly even when the previous statement has no trailing semicolon (e.g. Prettier `semi: false`).
fn find_header_start(lines: &[&str], brace_line: usize) -> usize {
    let mut header_start = brace_line;
    let min_back = brace_line.saturating_sub(8);
    while header_start > min_back {
        let cur_stripped = strip_line_strings_and_comments(lines[header_start]);
        let cur_t = cur_stripped.trim();
        // If current line already starts a fresh declaration, don't merge the previous line into it.
        if starts_new_declaration(cur_t) {
            break;
        }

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

        // Only continue upward if previous line clearly continues onto this line (unclosed `(`/`<`,
        // trailing `,`/`=`/`=>`/`:`, or leading modifier like `export`/`async`).
        if !line_continues_into_header(pt) {
            break;
        }
        header_start -= 1;
    }
    header_start
}

fn starts_new_declaration(trimmed: &str) -> bool {
    [
        "function ",
        "function*",
        "async function ",
        "export ",
        "const ",
        "let ",
        "var ",
        "class ",
        "public ",
        "private ",
        "protected ",
        "static ",
        "override ",
        "abstract ",
    ]
    .iter()
    .any(|prefix| trimmed.starts_with(prefix))
}

fn line_continues_into_header(trimmed: &str) -> bool {
    if trimmed.ends_with('(')
        || trimmed.ends_with(',')
        || trimmed.ends_with('=')
        || trimmed.ends_with("=>")
        || trimmed.ends_with(':')
        || trimmed.ends_with('<')
    {
        return true;
    }
    let mut parens = 0i32;
    let mut angles = 0i32;
    for ch in trimmed.chars() {
        match ch {
            '(' => parens += 1,
            ')' => parens -= 1,
            '<' => angles += 1,
            '>' => angles -= 1,
            _ => {}
        }
    }
    parens > 0 || angles > 0
}

fn detect_control_block_header(lines: &[&str], stmt_start: usize) -> Option<(usize, usize)> {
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
    for (idx, line) in lines.iter().enumerate().take(max_fwd + 1).skip(stmt_start) {
        let stripped = strip_line_strings_and_comments(line);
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

// ---------------------------------------------------------------------------
// Multi-line statement bounds & enclosing function lookup
// ---------------------------------------------------------------------------

fn find_statement_start(lines: &[&str], sel_line: usize) -> usize {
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

        if line_paren > 0 || line_bracket > 0 {
            depth_paren += line_paren;
            depth_bracket += line_bracket;
            depth_brace += line_brace;
            cur -= 1;
            continue;
        }

        if line_brace > 0 {
            let is_arrow_or_fn =
                t.contains("=>") || parse_function_name(t.trim_end_matches('{')).is_some();
            let is_destructure = [
                "const ",
                "let ",
                "var ",
                "export const ",
                "export let ",
                "export var ",
            ]
            .iter()
            .any(|kw| {
                t.strip_prefix(kw)
                    .is_some_and(|r| r.trim_start().starts_with('{'))
            });
            let is_stmt_brace = !is_arrow_or_fn
                && (is_destructure
                    || t.ends_with("= {")
                    || t.ends_with("({")
                    || t.starts_with("return {"));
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
                        let header_start = find_header_start(lines, idx);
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

fn collect_header_text(
    lines: &[&str],
    start_line: usize,
    brace_line: usize,
    brace_col: usize,
) -> String {
    let mut out = String::new();
    for (idx, line) in lines
        .iter()
        .enumerate()
        .take(brace_line + 1)
        .skip(start_line)
    {
        let stripped = strip_line_strings_and_comments(line);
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

    if let Some(name) = parse_function_keyword_name(h) {
        return Some(name);
    }

    if (h.ends_with("=>") || h.contains("function"))
        && let Some(name) = parse_assigned_fn_name(h)
    {
        return Some(name);
    }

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
        let after_ok = after.is_empty() || !after.chars().next().is_some_and(is_ident_char);
        if before_ok && after_ok {
            let rest = after
                .trim_start()
                .strip_prefix('*')
                .unwrap_or(after)
                .trim_start();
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
    let trimmed = h
        .strip_prefix("export ")
        .unwrap_or(h)
        .strip_prefix("default ")
        .unwrap_or(h)
        .trim();

    for kw in ["const ", "let ", "var "] {
        if let Some(after) = trimmed.strip_prefix(kw) {
            let name: String = after
                .trim_start()
                .chars()
                .take_while(|c| is_ident_char(*c))
                .collect();
            if !name.is_empty() && !is_js_keyword(&name) {
                // Ensure the `=>` or `function` is directly assigned to this variable, not inside a call like `const x = arr.map(() =>`.
                let after_name = after.trim_start()[name.len()..].trim_start();
                if let Some(eq_idx) = after_name.find('=')
                    && !after_name[eq_idx..].starts_with("==")
                    && !after_name[eq_idx..].starts_with("=>")
                {
                    let rhs = after_name[eq_idx + 1..].trim_start();
                    if rhs_is_direct_function(rhs) {
                        return Some(name);
                    }
                }
            }
        }
    }

    let first_ident: String = trimmed.chars().take_while(|c| is_ident_char(*c)).collect();
    if !first_ident.is_empty() && !is_js_keyword(&first_ident) {
        let after = trimmed[first_ident.len()..].trim_start();
        if (after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>"))
            || after.starts_with(':')
        {
            let rhs = after[1..].trim_start();
            if rhs_is_direct_function(rhs) {
                return Some(first_ident);
            }
        }
    }

    None
}

fn rhs_is_direct_function(rhs: &str) -> bool {
    let r = rhs.strip_prefix("async ").unwrap_or(rhs).trim_start();
    if r.starts_with("function") || r.starts_with('(') || r.starts_with('<') {
        return true;
    }
    // Single-param arrow: `x =>`
    let ident: String = r.chars().take_while(|c| is_ident_char(*c)).collect();
    !ident.is_empty() && r[ident.len()..].trim_start().starts_with("=>")
}

fn parse_method_name(h: &str) -> Option<String> {
    if h.contains("=>") {
        return None;
    }
    let open_paren = find_matching_method_open_paren(h)?;
    let before_paren = h[..open_paren].trim_end();
    let before_generics = strip_trailing_angle_brackets(before_paren).trim_end();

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
    find_matching_open_paren(bytes, cp)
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
