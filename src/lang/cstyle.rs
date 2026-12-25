//! Shared helpers for brace-based C-style languages (Java, Go, Rust):
//! variable extraction, statement/brace scanning, single-line block handling,
//! and batch log classification (`//` and `/* */`).

use openidea_plugin::text::offset;
use openidea_plugin::Range;

use crate::placement::InsertAnchor;
use crate::text::utf16_col_to_byte;

// ---------------------------------------------------------------------------
// Variable extraction
// ---------------------------------------------------------------------------

pub struct ExtractConfig {
    pub allow_dollar: bool,
    pub allow_double_colon: bool,
    pub is_keyword: fn(&str) -> bool,
    pub extract_declared: fn(&str) -> Option<String>,
}

fn is_ident(c: char, allow_dollar: bool) -> bool {
    c.is_alphanumeric() || c == '_' || (allow_dollar && c == '$')
}

pub fn extract_variable(
    text: &str,
    lines: &[&str],
    sel: Range,
    cfg: &ExtractConfig,
) -> Option<String> {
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

    if let Some(expr) = extract_indexed_at_bracket(line, col_byte, cfg) {
        return Some(expr);
    }

    let anchor = if col_byte < line.len()
        && line[col_byte..]
            .chars()
            .next()
            .is_some_and(|c| is_ident(c, cfg.allow_dollar))
    {
        Some(col_byte)
    } else if col_byte > 0 {
        line[..col_byte]
            .char_indices()
            .next_back()
            .and_then(|(i, c)| is_ident(c, cfg.allow_dollar).then_some(i))
    } else {
        None
    };

    if let Some(pos) = anchor {
        let end = line[pos..]
            .char_indices()
            .find(|(_, c)| !is_ident(*c, cfg.allow_dollar))
            .map_or(line.len(), |(i, _)| pos + i);
        let mut start = line[..pos]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_ident(*c, cfg.allow_dollar))
            .last()
            .map_or(pos, |(i, _)| i);

        start = extend_member_chain_left(line, start, cfg);

        let expr = &line[start..end];
        if !expr.is_empty() && !(cfg.is_keyword)(expr) {
            return Some(expr.to_owned());
        }
    }

    (cfg.extract_declared)(line)
}

fn extract_indexed_at_bracket(line: &str, col_byte: usize, cfg: &ExtractConfig) -> Option<String> {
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
        .take_while(|(_, c)| is_ident(*c, cfg.allow_dollar))
        .last()
        .map(|(i, _)| i)?;
    if ident_start >= open_bracket {
        return None;
    }
    let start = extend_member_chain_left(line, ident_start, cfg);
    let expr = &line[start..=close_bracket];
    if !expr.is_empty() && !(cfg.is_keyword)(expr) {
        Some(expr.to_owned())
    } else {
        None
    }
}

fn extend_member_chain_left(line: &str, mut start: usize, cfg: &ExtractConfig) -> usize {
    let bytes = line.as_bytes();
    loop {
        let before = &line[..start];
        let sep_len = if cfg.allow_double_colon && before.ends_with("::") {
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
        while prev_end > 0 && bytes[prev_end - 1] == b']' {
            let Some(open) = find_matching_open_bracket(bytes, prev_end - 1) else {
                return start;
            };
            prev_end = open;
        }
        let prev_start = line[..prev_end]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_ident(*c, cfg.allow_dollar))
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
            b'"' => quote = Some(b),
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

// ---------------------------------------------------------------------------
// Placement & delimiter helpers
// ---------------------------------------------------------------------------

pub fn has_same_line_body_after_brace(stripped: &str, brace_col_byte: usize) -> bool {
    let after_idx = (brace_col_byte + 1).min(stripped.len());
    !stripped[after_idx..].trim().is_empty()
}

pub fn find_body_open_brace(stripped: &str) -> Option<usize> {
    let mut parens = 0i32;
    let mut brackets = 0i32;
    for (i, ch) in stripped.char_indices() {
        match ch {
            '(' => parens += 1,
            ')' => parens = (parens - 1).max(0),
            '[' => brackets += 1,
            ']' => brackets = (brackets - 1).max(0),
            '{' if parens == 0 && brackets == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

pub fn find_matching_open_paren(bytes: &[u8], close_idx: usize) -> Option<usize> {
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

pub fn collect_header_text(
    lines: &[&str],
    start_line: usize,
    brace_line: usize,
    brace_col: usize,
    strip_line: fn(&str) -> String,
) -> String {
    let mut out = String::new();
    for idx in start_line..=brace_line {
        let stripped = strip_line(lines[idx]);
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

pub fn find_enclosing_function(
    lines: &[&str],
    code_starts: &[bool],
    from_line: usize,
    strip_line: fn(&str) -> String,
    find_header_start: fn(&[&str], usize) -> usize,
    parse_fn_name: fn(&str) -> Option<String>,
) -> Option<String> {
    let mut depth = 0i32;

    for idx in (0..from_line).rev() {
        if !code_starts[idx] {
            continue;
        }
        let stripped = strip_line(lines[idx]);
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
                        let header = collect_header_text(lines, header_start, idx, i, strip_line);
                        if let Some(name) = parse_fn_name(&header) {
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

pub struct InlineStmtSpan {
    pub start: usize,
    pub end: usize,
    pub has_semicolon: bool,
}

pub fn split_inline_statements(stripped: &str, from: usize, to: usize) -> Vec<InlineStmtSpan> {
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

/// Detects cursor inside a single-line `{ ... }` code block on `sel_line`.
#[allow(clippy::too_many_arguments)]
pub fn detect_same_line_block_body(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    col_byte: usize,
    strip_line: fn(&str) -> String,
    is_block_brace: fn(&[&str], usize, usize, &str) -> bool,
    fn_name_for_brace: fn(&[&str], usize, usize) -> Option<String>,
    enclosing_fn: fn(&[&str], &[bool], usize) -> Option<String>,
    insert_before_stmt: fn(&str, bool) -> bool,
) -> Option<(InsertAnchor, String, Option<String>)> {
    let stripped = strip_line(lines[sel_line]);
    let bytes = stripped.as_bytes();

    let mut stack: Vec<usize> = Vec::new();
    let mut enclosing: Vec<(usize, usize)> = Vec::new();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'{' => stack.push(i),
            b'}' => {
                if let Some(open) = stack.pop() {
                    if open < col_byte && col_byte <= i {
                        enclosing.push((open, i));
                    }
                }
            }
            _ => {}
        }
    }

    let &(open, close) = enclosing
        .iter()
        .find(|&&(open, _)| is_block_brace(lines, sel_line, open, &stripped))?;

    let mut scope = None;
    for &(blk_open, _) in &enclosing {
        if blk_open <= open && is_block_brace(lines, sel_line, blk_open, &stripped) {
            if let Some(name) = fn_name_for_brace(lines, sel_line, blk_open) {
                scope = Some(name);
                break;
            }
        }
    }
    if scope.is_none() {
        scope = enclosing_fn(lines, code_starts, sel_line);
    }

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

    let stmt_idx = stmts
        .iter()
        .position(|s| col_byte >= s.start && col_byte <= s.end)
        .or_else(|| stmts.iter().rposition(|s| col_byte >= s.start))
        .unwrap_or(0);
    let stmt = &stmts[stmt_idx];
    let is_last_without_semi = stmt_idx + 1 == stmts.len() && !stmt.has_semicolon;

    let stmt_trimmed = lines[sel_line][stmt.start..stmt.end].trim_start();
    if insert_before_stmt(stmt_trimmed, is_last_without_semi) {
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

pub fn find_statement_start(
    lines: &[&str],
    code_starts: &[bool],
    sel_line: usize,
    strip_line: fn(&str) -> String,
    is_stmt_brace_line: fn(&str) -> bool,
) -> usize {
    let mut depth_brace = 0i32;
    let mut depth_paren = 0i32;
    let mut depth_bracket = 0i32;

    let mut cur = sel_line;
    while cur > 0 {
        if !code_starts[cur - 1] {
            break;
        }
        let stripped = strip_line(lines[cur - 1]);
        let t = stripped.trim();
        if t.is_empty() || t.ends_with(';') {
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
            if is_stmt_brace_line(t) {
                depth_brace += line_brace;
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

pub fn find_statement_end(
    lines: &[&str],
    code_starts: &[bool],
    stmt_start: usize,
    strip_line: fn(&str) -> String,
    continues_next_line: fn(&str) -> bool,
) -> usize {
    let mut parens = 0i32;
    let mut braces = 0i32;
    let mut brackets = 0i32;

    for idx in stmt_start..lines.len() {
        let stripped = strip_line(lines[idx]);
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

        let next_in_code = idx + 1 >= lines.len() || code_starts[idx + 1];
        let balanced = parens <= 0 && braces <= 0 && brackets <= 0 && next_in_code;
        if balanced {
            let t = stripped.trim_end();
            if !continues_next_line(t) || idx + 1 >= lines.len() {
                return idx;
            }
        }
    }

    stmt_start
}

// ---------------------------------------------------------------------------
// Batch classification for C-style languages (`//` and `/* */`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CStyleBatchMode {
    Java,
    Go,
    Rust,
}

#[derive(Debug)]
pub enum CStyleInlineHit {
    Active {
        stmt_start: usize,
        stmt_end: usize,
        delete_start: usize,
        delete_end: usize,
    },
    BlockCommented {
        comment_start: usize,
        comment_end: usize,
        inner_start: usize,
        inner_end: usize,
        delete_start: usize,
        delete_end: usize,
    },
}

pub enum CStyleLineAction {
    ActiveStandalone { indent_bytes: usize },
    CommentedLineStandalone {
        slash_start_bytes: usize,
        slash_end_bytes: usize,
    },
    BlockCommentedStandalone {
        comment_start: usize,
        comment_end: usize,
        inner_start: usize,
        inner_end: usize,
    },
    InlineHits(Vec<CStyleInlineHit>),
}

pub fn classify_batch_line(
    line: &str,
    call_prefix: &str,
    mode: CStyleBatchMode,
) -> Option<CStyleLineAction> {
    let indent_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let trimmed = &line[indent_bytes..];

    // 1. Standalone active log line.
    if trimmed.starts_with(call_prefix) {
        if let Some((stmt_end, _)) = find_turbo_call_end(line, indent_bytes, call_prefix, mode) {
            if is_only_same_line_comments_and_ws(&line[stmt_end..], mode) {
                return Some(CStyleLineAction::ActiveStandalone { indent_bytes });
            }
        }
    }

    // 2. Standalone `// <log>` line.
    if let Some(after_slashes) = trimmed.strip_prefix("//") {
        let after_ws = after_slashes.trim_start_matches([' ', '\t']);
        let ws_len = after_slashes.len() - after_ws.len();
        let call_start = indent_bytes + 2 + ws_len;
        if let Some((stmt_end, _)) = find_turbo_call_end(line, call_start, call_prefix, mode) {
            if is_only_same_line_comments_and_ws(&line[stmt_end..], mode) {
                let extra_space = if after_slashes.starts_with(' ') { 1 } else { ws_len.min(1) };
                return Some(CStyleLineAction::CommentedLineStandalone {
                    slash_start_bytes: indent_bytes,
                    slash_end_bytes: indent_bytes + 2 + extra_space,
                });
            }
        }
        return None;
    }

    // 3. Standalone `/* <log> */` line.
    if trimmed.starts_with("/*") {
        if let Some((comment_end, inner_start, inner_end, _)) =
            parse_block_comment_log(line, indent_bytes, call_prefix, mode)
        {
            if is_only_same_line_comments_and_ws(&line[comment_end..], mode) {
                return Some(CStyleLineAction::BlockCommentedStandalone {
                    comment_start: indent_bytes,
                    comment_end,
                    inner_start,
                    inner_end,
                });
            }
        }
    }

    // 4. Inline logs on a line containing other code.
    let hits = scan_inline_logs(line, call_prefix, mode);
    if hits.is_empty() {
        None
    } else {
        Some(CStyleLineAction::InlineHits(hits))
    }
}

fn scan_inline_logs(line: &str, call_prefix: &str, mode: CStyleBatchMode) -> Vec<CStyleInlineHit> {
    let bytes = line.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0;
    let mut at_stmt_boundary = true;
    let mut block_comment_depth = 0usize;
    let mut in_double_quote = false;
    let mut in_single_quote = false;
    let mut in_backtick = false;
    let mut rust_raw_hashes: Option<usize> = None;

    while i < bytes.len() {
        if block_comment_depth > 0 {
            if mode == CStyleBatchMode::Rust && bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                block_comment_depth += 1;
                i += 2;
            } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                block_comment_depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        if let Some(hashes) = rust_raw_hashes {
            if bytes[i] == b'"' && has_n_hashes(bytes, i + 1, hashes) {
                rust_raw_hashes = None;
                i += 1 + hashes;
            } else {
                i += 1;
            }
            continue;
        }

        if in_backtick {
            if bytes[i] == b'`' {
                in_backtick = false;
            }
            i += 1;
            continue;
        }

        if in_double_quote {
            if bytes[i] == b'\\' {
                i += if i + 1 < bytes.len() { 2 } else { 1 };
                continue;
            }
            if bytes[i] == b'"' {
                in_double_quote = false;
            }
            i += 1;
            continue;
        }

        if in_single_quote {
            if bytes[i] == b'\\' {
                i += if i + 1 < bytes.len() { 2 } else { 1 };
                continue;
            }
            if bytes[i] == b'\'' {
                in_single_quote = false;
            }
            i += 1;
            continue;
        }

        if matches!(bytes[i], b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }

        if at_stmt_boundary && line[i..].starts_with(call_prefix) {
            if let Some((stmt_end, has_semicolon)) = find_turbo_call_end(line, i, call_prefix, mode) {
                let tail_ok = is_followed_by_close_brace_or_end(&line[stmt_end..]);
                if has_semicolon || tail_ok {
                    let (delete_start, delete_end) = compute_inline_delete_range(line, i, stmt_end);
                    hits.push(CStyleInlineHit::Active {
                        stmt_start: i,
                        stmt_end,
                        delete_start,
                        delete_end,
                    });
                    i = stmt_end;
                    at_stmt_boundary = has_semicolon;
                    continue;
                }
            }
        }

        if at_stmt_boundary && line[i..].starts_with("/*") {
            if let Some((comment_end, inner_start, inner_end, has_semicolon)) =
                parse_block_comment_log(line, i, call_prefix, mode)
            {
                let tail_ok = is_followed_by_close_brace_or_end(&line[comment_end..]);
                if has_semicolon || tail_ok {
                    let (delete_start, delete_end) =
                        compute_inline_delete_range(line, i, comment_end);
                    hits.push(CStyleInlineHit::BlockCommented {
                        comment_start: i,
                        comment_end,
                        inner_start,
                        inner_end,
                        delete_start,
                        delete_end,
                    });
                    i = comment_end;
                    at_stmt_boundary = true;
                    continue;
                }
            }
        }

        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            block_comment_depth = 1;
            i += 2;
            continue;
        }
        if mode == CStyleBatchMode::Rust {
            if let Some((hashes, next_i)) = try_start_rust_raw_string(bytes, i) {
                rust_raw_hashes = Some(hashes);
                at_stmt_boundary = false;
                i = next_i;
                continue;
            }
            if bytes[i] == b'\'' {
                if let Some(end) = scan_rust_char_literal_end(line, i) {
                    at_stmt_boundary = false;
                    i = end;
                    continue;
                }
                // Lifetime token like `'a`
                at_stmt_boundary = false;
                i += 1;
                continue;
            }
        }
        if mode == CStyleBatchMode::Go && bytes[i] == b'`' {
            in_backtick = true;
            at_stmt_boundary = false;
            i += 1;
            continue;
        }
        match bytes[i] {
            b'"' => {
                in_double_quote = true;
                at_stmt_boundary = false;
                i += 1;
            }
            b'\'' => {
                in_single_quote = true;
                at_stmt_boundary = false;
                i += 1;
            }
            b'{' | b'}' | b';' => {
                at_stmt_boundary = true;
                i += 1;
            }
            _ => {
                at_stmt_boundary = false;
                i += 1;
            }
        }
    }

    hits
}

fn find_turbo_call_end(
    line: &str,
    call_start: usize,
    call_prefix: &str,
    mode: CStyleBatchMode,
) -> Option<(usize, bool)> {
    let rest = line.get(call_start..)?.strip_prefix(call_prefix)?;
    let arg_trimmed = rest.trim_start();
    let matches_prefix = arg_trimmed.starts_with("\"🚀 ~")
        || (mode == CStyleBatchMode::Go && arg_trimmed.starts_with("`🚀 ~"))
        || (mode == CStyleBatchMode::Rust && arg_trimmed.starts_with("r\"🚀 ~"));
    if !matches_prefix {
        return None;
    }

    let bytes = line.as_bytes();
    let mut i = call_start + call_prefix.len();
    let mut paren_depth = 1usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut in_backtick = false;
    let mut rust_raw_hashes: Option<usize> = None;
    let mut block_comment_depth = 0usize;

    while i < bytes.len() {
        if block_comment_depth > 0 {
            if mode == CStyleBatchMode::Rust && bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                block_comment_depth += 1;
                i += 2;
            } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                block_comment_depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(hashes) = rust_raw_hashes {
            if bytes[i] == b'"' && has_n_hashes(bytes, i + 1, hashes) {
                rust_raw_hashes = None;
                i += 1 + hashes;
            } else {
                i += 1;
            }
            continue;
        }
        if in_backtick {
            if bytes[i] == b'`' {
                in_backtick = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if bytes[i] == b'\\' {
                if i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                return None;
            }
            if bytes[i] == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_single {
            if bytes[i] == b'\\' {
                if i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                return None;
            }
            if bytes[i] == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }

        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return None;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            block_comment_depth = 1;
            i += 2;
            continue;
        }
        if mode == CStyleBatchMode::Rust {
            if let Some((hashes, next_i)) = try_start_rust_raw_string(bytes, i) {
                rust_raw_hashes = Some(hashes);
                i = next_i;
                continue;
            }
            if bytes[i] == b'\'' {
                if let Some(end) = scan_rust_char_literal_end(line, i) {
                    i = end;
                    continue;
                }
                i += 1;
                continue;
            }
        }
        if mode == CStyleBatchMode::Go && bytes[i] == b'`' {
            in_backtick = true;
            i += 1;
            continue;
        }
        match bytes[i] {
            b'"' => {
                in_double = true;
                i += 1;
            }
            b'\'' => {
                in_single = true;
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

fn parse_block_comment_log(
    line: &str,
    comment_start: usize,
    call_prefix: &str,
    mode: CStyleBatchMode,
) -> Option<(usize, usize, usize, bool)> {
    let after_open = line.get(comment_start..)?.strip_prefix("/*")?;
    let rel_close = after_open.find("*/")?;
    let comment_end = comment_start + 2 + rel_close + 2;
    let interior = &after_open[..rel_close];
    let inner_lead = interior.len() - interior.trim_start_matches([' ', '\t']).len();
    let inner_trimmed = interior[inner_lead..].trim_end_matches([' ', '\t']);
    let (stmt_end, has_semicolon) = find_turbo_call_end(inner_trimmed, 0, call_prefix, mode)?;
    if stmt_end != inner_trimmed.len() {
        return None;
    }
    let inner_start = comment_start + 2 + inner_lead;
    let inner_end = inner_start + inner_trimmed.len();
    Some((comment_end, inner_start, inner_end, has_semicolon))
}

fn is_only_same_line_comments_and_ws(mut s: &str, mode: CStyleBatchMode) -> bool {
    loop {
        s = s.trim_start_matches([' ', '\t']);
        if s.is_empty() || s.starts_with("//") {
            return true;
        }
        if s.starts_with("/*") {
            let Some(end) = find_block_comment_end(s, mode == CStyleBatchMode::Rust) else {
                return false;
            };
            s = &s[end..];
            continue;
        }
        return false;
    }
}

fn find_block_comment_end(s: &str, nested: bool) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'/' || bytes[1] != b'*' {
        return None;
    }
    let mut depth = 1usize;
    let mut i = 2;
    while i + 1 < bytes.len() {
        if nested && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return Some(i);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn is_followed_by_close_brace_or_end(tail: &str) -> bool {
    let t = tail.trim_start_matches([' ', '\t']);
    t.is_empty() || t.starts_with('}') || t.starts_with("//")
}

fn compute_inline_delete_range(line: &str, item_start: usize, item_end: usize) -> (usize, usize) {
    let ws_after = line[item_end..].len() - line[item_end..].trim_start_matches([' ', '\t']).len();
    let after_trimmed = &line[item_end + ws_after..];

    if !after_trimmed.is_empty() && !after_trimmed.starts_with('}') {
        return (item_start, item_end + ws_after);
    }

    let before = &line[..item_start];
    let before_non_ws = before.trim_end_matches([' ', '\t']);
    if !before_non_ws.is_empty() {
        if before_non_ws.ends_with('{') && after_trimmed.starts_with('}') {
            return (before_non_ws.len(), item_end + ws_after);
        }
        return (before_non_ws.len(), item_end);
    }

    (item_start, item_end + ws_after)
}

// ---------------------------------------------------------------------------
// Shared Rust raw-string & char-literal helpers (used by both lexer & batch)
// ---------------------------------------------------------------------------

pub fn has_n_hashes(bytes: &[u8], start: usize, count: usize) -> bool {
    if start + count > bytes.len() {
        return false;
    }
    bytes[start..start + count].iter().all(|&b| b == b'#')
}

/// Checks whether `bytes[i..]` begins a Rust raw string (`r"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#`)
/// and is NOT immediately preceded by an identifier character.
/// Returns `Some((hash_count, first_content_byte_idx))`.
pub fn try_start_rust_raw_string(bytes: &[u8], i: usize) -> Option<(usize, usize)> {
    if i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_') {
        return None;
    }
    let r_pos = if bytes[i] == b'r' {
        i
    } else if (bytes[i] == b'b' || bytes[i] == b'c') && i + 1 < bytes.len() && bytes[i + 1] == b'r' {
        i + 1
    } else {
        return None;
    };
    let mut j = r_pos + 1;
    let mut hashes = 0usize;
    while j < bytes.len() && bytes[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if j < bytes.len() && bytes[j] == b'"' {
        Some((hashes, j + 1))
    } else {
        None
    }
}

/// If `line[quote_idx..]` is a valid Rust char literal (`'a'`, `'\n'`, `'\x7f'`, `'\u{1F680}'`),
/// returns the byte index right after the closing `'`. Returns `None` for lifetimes like `'a` or `'static`.
pub fn scan_rust_char_literal_end(line: &str, quote_idx: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    if bytes.get(quote_idx) != Some(&b'\'') {
        return None;
    }
    let after = quote_idx + 1;
    if after >= bytes.len() {
        return None;
    }
    if bytes[after] == b'\\' {
        // Escaped char literal: scan until closing `'` on this line (max ~12 bytes for `\u{10FFFF}'`).
        let mut j = after + 1;
        if j >= bytes.len() {
            return None;
        }
        if bytes[j] == b'u' && bytes.get(j + 1) == Some(&b'{') {
            j += 2;
            while j < bytes.len() && bytes[j] != b'}' {
                if !bytes[j].is_ascii_hexdigit() && bytes[j] != b'_' {
                    return None;
                }
                j += 1;
            }
            if bytes.get(j) == Some(&b'}') && bytes.get(j + 1) == Some(&b'\'') {
                return Some(j + 2);
            }
            return None;
        }
        if bytes[j] == b'x' {
            if j + 3 < bytes.len()
                && bytes[j + 1].is_ascii_hexdigit()
                && bytes[j + 2].is_ascii_hexdigit()
                && bytes[j + 3] == b'\''
            {
                return Some(j + 4);
            }
            return None;
        }
        // Single-char escape: `\'`, `\"`, `\\`, `\n`, `\r`, `\t`, `\0`
        if bytes.get(j + 1) == Some(&b'\'') {
            return Some(j + 2);
        }
        return None;
    }

    // Single non-quote, non-newline UTF-8 char followed immediately by `'`.
    let ch = line[after..].chars().next()?;
    if ch == '\'' || ch == '\n' || ch == '\r' {
        return None;
    }
    let close_idx = after + ch.len_utf8();
    if bytes.get(close_idx) == Some(&b'\'') {
        Some(close_idx + 1)
    } else {
        None
    }
}
