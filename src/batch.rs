//! Unified batch commands (`comment-all`, `uncomment-all`, `delete-all`) across all
//! supported languages (JS / TS / Vue / Python / Java / Go / Rust), with lexical-context
//! tracking and support for standalone lines, mixed-statement lines, and inline blocks.

use openidea_plugin::text::position;
use openidea_plugin::{Error, Position, Range, TextEdit, TextEditor};

use crate::lang::cstyle::{has_n_hashes, scan_rust_char_literal_end, try_start_rust_raw_string};
use crate::lang::python::PyLineAction;
use crate::lang::{self, Language};
use crate::lexer::{LexContext, analyze_document_lines, scan_regex_literal_end};
use crate::text::{compute_line_byte_spans, split_lines, utf16_len};

#[derive(Debug)]
enum InlineHitKind {
    Active {
        stmt_start: usize,
        stmt_end: usize,
        allow_block_comment: bool,
    },
    BlockCommented {
        comment_start: usize,
        comment_end: usize,
        inner_start: usize,
        inner_end: usize,
    },
}

#[derive(Debug)]
struct InlineLogHit {
    kind: InlineHitKind,
    delete_start: usize,
    delete_end: usize,
}

enum LineAction {
    /// Standalone active log statement (optional trailing same-line comments only).
    ActiveStandalone { indent_bytes: usize },
    /// Standalone line-commented log statement (`// ...` or `# ...`).
    LineCommentedStandalone {
        prefix_start_bytes: usize,
        prefix_end_bytes: usize,
    },
    /// Standalone block-commented log statement (`/* ... */`).
    BlockCommentedStandalone {
        comment_start: usize,
        comment_end: usize,
        inner_start: usize,
        inner_end: usize,
    },
    /// One or more inline log statements on a line shared with other code.
    InlineHits(Vec<InlineLogHit>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CStyleLexMode {
    Js,
    Java,
    Go,
    Rust,
}

struct BatchProfile {
    language: Language,
    line_comment_prefix: &'static str,
    call_prefix: String,
    code_starts: Vec<bool>,
}

impl BatchProfile {
    fn build(editor: &TextEditor, lines: &[&str], language: Language) -> Self {
        match language {
            Language::Js => {
                let lex_info = analyze_document_lines(editor, lines);
                let code_starts = lex_info
                    .iter()
                    .map(|info| info.in_script && info.start_state.is_code_start())
                    .collect();
                Self {
                    language,
                    line_comment_prefix: "// ",
                    call_prefix: "console.log(".to_owned(),
                    code_starts,
                }
            }
            Language::Python => Self {
                language,
                line_comment_prefix: "# ",
                call_prefix: "print(".to_owned(),
                code_starts: lang::python::analyze_code_starts(lines),
            },
            Language::Java => Self {
                language,
                line_comment_prefix: "// ",
                call_prefix: "System.out.println(".to_owned(),
                code_starts: lang::java::analyze_code_starts(lines),
            },
            Language::Go => {
                let code_starts = lang::go::analyze_code_starts(lines);
                let call_prefix = lang::go::detect_fmt_call_prefix(lines, &code_starts);
                Self {
                    language,
                    line_comment_prefix: "// ",
                    call_prefix,
                    code_starts,
                }
            }
            Language::Rust => Self {
                language,
                line_comment_prefix: "// ",
                call_prefix: "println!(".to_owned(),
                code_starts: lang::rust::analyze_code_starts(lines),
            },
        }
    }

    fn classify_line(&self, line: &str) -> Option<LineAction> {
        match self.language {
            Language::Js => classify_cstyle_line(line, &self.call_prefix, CStyleLexMode::Js),
            Language::Java => classify_cstyle_line(line, &self.call_prefix, CStyleLexMode::Java),
            Language::Go => classify_cstyle_line(line, &self.call_prefix, CStyleLexMode::Go),
            Language::Rust => classify_cstyle_line(line, &self.call_prefix, CStyleLexMode::Rust),
            Language::Python => lang::python::classify_batch_line(line).map(|act| match act {
                PyLineAction::ActiveStandalone { indent_bytes } => {
                    LineAction::ActiveStandalone { indent_bytes }
                }
                PyLineAction::CommentedStandalone {
                    hash_start,
                    hash_end,
                } => LineAction::LineCommentedStandalone {
                    prefix_start_bytes: hash_start,
                    prefix_end_bytes: hash_end,
                },
                PyLineAction::InlineDeletes(deletes) => LineAction::InlineHits(
                    deletes
                        .into_iter()
                        .map(|(delete_start, delete_end)| InlineLogHit {
                            kind: InlineHitKind::Active {
                                stmt_start: delete_start,
                                stmt_end: delete_end,
                                allow_block_comment: false,
                            },
                            delete_start,
                            delete_end,
                        })
                        .collect(),
                ),
            }),
        }
    }
}

pub fn comment_all_logs(editor: &TextEditor, language: Language) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let profile = BatchProfile::build(editor, &lines, language);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !profile.code_starts[idx] {
                continue;
            }
            match profile.classify_line(line) {
                Some(LineAction::ActiveStandalone { indent_bytes }) => {
                    let col = utf16_len(&line[..indent_bytes]);
                    let pos = Position::new(idx as u32, col);
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text: profile.line_comment_prefix.to_owned(),
                    });
                }
                Some(LineAction::InlineHits(hits)) => {
                    for hit in hits {
                        if let InlineHitKind::Active {
                            stmt_start,
                            stmt_end,
                            allow_block_comment: true,
                        } = hit.kind
                        {
                            let stmt = &line[stmt_start..stmt_end];
                            if !stmt.contains("*/") {
                                let start =
                                    Position::new(idx as u32, utf16_len(&line[..stmt_start]));
                                let end = Position::new(idx as u32, utf16_len(&line[..stmt_end]));
                                edits.push(TextEdit {
                                    range: Range::new(start, end),
                                    text: format!("/* {stmt} */"),
                                });
                            }
                        }
                    }
                }
                _ => {}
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

pub fn uncomment_all_logs(editor: &TextEditor, language: Language) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let profile = BatchProfile::build(editor, &lines, language);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !profile.code_starts[idx] {
                continue;
            }
            match profile.classify_line(line) {
                Some(LineAction::LineCommentedStandalone {
                    prefix_start_bytes,
                    prefix_end_bytes,
                }) => {
                    let start = Position::new(idx as u32, utf16_len(&line[..prefix_start_bytes]));
                    let end = Position::new(idx as u32, utf16_len(&line[..prefix_end_bytes]));
                    edits.push(TextEdit {
                        range: Range::new(start, end),
                        text: String::new(),
                    });
                }
                Some(LineAction::BlockCommentedStandalone {
                    comment_start,
                    comment_end,
                    inner_start,
                    inner_end,
                }) => {
                    let start = Position::new(idx as u32, utf16_len(&line[..comment_start]));
                    let end = Position::new(idx as u32, utf16_len(&line[..comment_end]));
                    edits.push(TextEdit {
                        range: Range::new(start, end),
                        text: line[inner_start..inner_end].to_owned(),
                    });
                }
                Some(LineAction::InlineHits(hits)) => {
                    for hit in hits {
                        if let InlineHitKind::BlockCommented {
                            comment_start,
                            comment_end,
                            inner_start,
                            inner_end,
                        } = hit.kind
                        {
                            let start =
                                Position::new(idx as u32, utf16_len(&line[..comment_start]));
                            let end = Position::new(idx as u32, utf16_len(&line[..comment_end]));
                            edits.push(TextEdit {
                                range: Range::new(start, end),
                                text: line[inner_start..inner_end].to_owned(),
                            });
                        }
                    }
                }
                _ => {}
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

pub fn delete_all_logs(editor: &TextEditor, language: Language) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let line_spans = compute_line_byte_spans(&doc.text);
        let lines: Vec<&str> = line_spans
            .iter()
            .map(|&(start, content_end, _)| &doc.text[start..content_end])
            .collect();
        let profile = BatchProfile::build(editor, &lines, language);
        let mut ranges_to_delete: Vec<(usize, usize)> = Vec::new();

        for (idx, &(start, content_end, full_end)) in line_spans.iter().enumerate() {
            if !profile.code_starts[idx] {
                continue;
            }
            let line = &doc.text[start..content_end];
            match profile.classify_line(line) {
                Some(
                    LineAction::ActiveStandalone { .. }
                    | LineAction::LineCommentedStandalone { .. }
                    | LineAction::BlockCommentedStandalone { .. },
                ) => {
                    if full_end > content_end {
                        ranges_to_delete.push((start, full_end));
                    } else if idx > 0 {
                        let prev_content_end = line_spans[idx - 1].1;
                        ranges_to_delete.push((prev_content_end, content_end));
                    } else {
                        ranges_to_delete.push((start, content_end));
                    }
                }
                Some(LineAction::InlineHits(hits)) => {
                    for hit in hits {
                        ranges_to_delete.push((start + hit.delete_start, start + hit.delete_end));
                    }
                }
                None => {}
            }
        }

        if ranges_to_delete.is_empty() {
            return Ok(());
        }

        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges_to_delete.len());
        for (s, e) in ranges_to_delete {
            if let Some(last) = merged.last_mut()
                && s <= last.1
            {
                last.1 = last.1.max(e);
                continue;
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
// Unified C-style line classifier (JS / TS / Vue / Java / Go / Rust)
// ---------------------------------------------------------------------------

fn classify_cstyle_line(line: &str, call_prefix: &str, mode: CStyleLexMode) -> Option<LineAction> {
    let indent_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let trimmed = &line[indent_bytes..];

    // 1. Standalone active log line.
    if trimmed.starts_with(call_prefix)
        && let Some((stmt_end, _)) = find_turbo_call_end(line, indent_bytes, call_prefix, mode)
        && is_only_same_line_comments_and_ws(&line[stmt_end..], mode)
    {
        return Some(LineAction::ActiveStandalone { indent_bytes });
    }

    // 2. Standalone `// <log>` line (skip mixed `// <log>; other();`).
    if let Some(after_slashes) = trimmed.strip_prefix("//") {
        let after_ws = after_slashes.trim_start_matches([' ', '\t']);
        let ws_len = after_slashes.len() - after_ws.len();
        let call_start = indent_bytes + 2 + ws_len;
        if let Some((stmt_end, _)) = find_turbo_call_end(line, call_start, call_prefix, mode)
            && is_only_same_line_comments_and_ws(&line[stmt_end..], mode)
        {
            let extra_space = if after_slashes.starts_with(' ') {
                1
            } else {
                ws_len.min(1)
            };
            return Some(LineAction::LineCommentedStandalone {
                prefix_start_bytes: indent_bytes,
                prefix_end_bytes: indent_bytes + 2 + extra_space,
            });
        }
        return None;
    }

    // 3. Standalone `/* <log> */` line.
    if trimmed.starts_with("/*")
        && let Some((comment_end, inner_start, inner_end, _)) =
            parse_block_comment_log(line, indent_bytes, call_prefix, mode)
        && is_only_same_line_comments_and_ws(&line[comment_end..], mode)
    {
        return Some(LineAction::BlockCommentedStandalone {
            comment_start: indent_bytes,
            comment_end,
            inner_start,
            inner_end,
        });
    }

    // 4. Inline logs on a line containing other code (at line start or after `{` / `;`).
    let hits = scan_inline_logs(line, call_prefix, mode);
    if hits.is_empty() {
        None
    } else {
        Some(LineAction::InlineHits(hits))
    }
}

/// Scans a single executable C-style line for inline active or `/* ... */` block-commented
/// turbo logs occurring at statement boundaries, ignoring strings, comments, regexes,
/// JS template literals, Go raw backticks, Rust raw strings, lifetimes, and nested block comments.
fn scan_inline_logs(line: &str, call_prefix: &str, mode: CStyleLexMode) -> Vec<InlineLogHit> {
    let bytes = line.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0usize;
    let mut at_stmt_boundary = true;
    let mut can_start_regex = true;
    let mut quote: Option<u8> = None;
    let mut js_stack: Vec<LexContext> = Vec::new();
    let mut in_go_backtick = false;
    let mut rust_raw_hashes: Option<usize> = None;
    let mut block_comment_depth = 0usize;

    while i < bytes.len() {
        if block_comment_depth > 0 {
            if mode == CStyleLexMode::Rust && bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                block_comment_depth += 1;
                i += 2;
            } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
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

        if in_go_backtick {
            if bytes[i] == b'`' {
                in_go_backtick = false;
            }
            i += 1;
            continue;
        }

        if let Some(q) = quote {
            if bytes[i] == b'\\' {
                i += if i + 1 < bytes.len() { 2 } else { 1 };
                continue;
            }
            if bytes[i] == q {
                quote = None;
                can_start_regex = false;
            }
            i += 1;
            continue;
        }

        if mode == CStyleLexMode::Js && matches!(js_stack.last(), Some(LexContext::Template)) {
            if bytes[i] == b'\\' {
                i += if i + 1 < bytes.len() { 2 } else { 1 };
                continue;
            }
            if bytes[i] == b'`' {
                js_stack.pop();
                can_start_regex = false;
                i += 1;
                continue;
            }
            if bytes[i] == b'$' && bytes.get(i + 1) == Some(&b'{') {
                js_stack.push(LexContext::TemplateExpr { brace_depth: 0 });
                at_stmt_boundary = true;
                can_start_regex = true;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }

        if matches!(bytes[i], b' ' | b'\t' | b'\r') {
            i += 1;
            continue;
        }

        // Check for inline active turbo log at a statement boundary.
        if at_stmt_boundary
            && bytes[i..].starts_with(call_prefix.as_bytes())
            && let Some((stmt_end, has_semicolon)) = find_turbo_call_end(line, i, call_prefix, mode)
            && (has_semicolon || is_followed_by_close_brace_or_end(&line[stmt_end..]))
        {
            let (delete_start, delete_end) = compute_inline_delete_range(line, i, stmt_end);
            hits.push(InlineLogHit {
                kind: InlineHitKind::Active {
                    stmt_start: i,
                    stmt_end,
                    allow_block_comment: true,
                },
                delete_start,
                delete_end,
            });
            i = stmt_end;
            at_stmt_boundary = has_semicolon;
            can_start_regex = true;
            continue;
        }

        // Check for inline `/* <log> */` at a statement boundary.
        if at_stmt_boundary
            && bytes[i..].starts_with(b"/*")
            && let Some((comment_end, inner_start, inner_end, has_semicolon)) =
                parse_block_comment_log(line, i, call_prefix, mode)
            && (has_semicolon || is_followed_by_close_brace_or_end(&line[comment_end..]))
        {
            let (delete_start, delete_end) = compute_inline_delete_range(line, i, comment_end);
            hits.push(InlineLogHit {
                kind: InlineHitKind::BlockCommented {
                    comment_start: i,
                    comment_end,
                    inner_start,
                    inner_end,
                },
                delete_start,
                delete_end,
            });
            i = comment_end;
            at_stmt_boundary = true;
            can_start_regex = true;
            continue;
        }

        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            break;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            block_comment_depth = 1;
            i += 2;
            continue;
        }
        if mode == CStyleLexMode::Rust {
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
                at_stmt_boundary = false;
                i += 1;
                continue;
            }
        }
        if mode == CStyleLexMode::Go && bytes[i] == b'`' {
            in_go_backtick = true;
            at_stmt_boundary = false;
            i += 1;
            continue;
        }

        match bytes[i] {
            b'/' if mode == CStyleLexMode::Js => {
                if can_start_regex && let Some(end) = scan_regex_literal_end(bytes, i) {
                    i = end;
                    can_start_regex = false;
                    at_stmt_boundary = false;
                    continue;
                }
                can_start_regex = true;
                at_stmt_boundary = false;
                i += 1;
            }
            b'\'' | b'"' => {
                quote = Some(bytes[i]);
                at_stmt_boundary = false;
                i += 1;
            }
            b'`' if mode == CStyleLexMode::Js => {
                js_stack.push(LexContext::Template);
                at_stmt_boundary = false;
                i += 1;
            }
            b'{' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = js_stack.last_mut() {
                    *brace_depth += 1;
                }
                at_stmt_boundary = true;
                can_start_regex = true;
                i += 1;
            }
            b'}' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = js_stack.last_mut() {
                    if *brace_depth == 0 {
                        js_stack.pop();
                    } else {
                        *brace_depth -= 1;
                    }
                }
                at_stmt_boundary = true;
                can_start_regex = true;
                i += 1;
            }
            b';' => {
                at_stmt_boundary = true;
                can_start_regex = true;
                i += 1;
            }
            b')' | b']' => {
                at_stmt_boundary = false;
                can_start_regex = false;
                i += 1;
            }
            b'(' | b'[' | b',' | b':' | b'=' | b'!' | b'?' | b'&' | b'|' | b'^' | b'~' | b'+'
            | b'-' | b'*' | b'%' | b'<' | b'>' => {
                at_stmt_boundary = false;
                can_start_regex = true;
                i += 1;
            }
            b if mode == CStyleLexMode::Js
                && (b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b >= 0x80) =>
            {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric()
                        || bytes[i] == b'_'
                        || bytes[i] == b'$'
                        || bytes[i] >= 0x80)
                {
                    i += 1;
                }
                let ident = &line[start..i];
                can_start_regex = matches!(
                    ident,
                    "return"
                        | "throw"
                        | "case"
                        | "in"
                        | "of"
                        | "typeof"
                        | "void"
                        | "delete"
                        | "new"
                        | "yield"
                        | "await"
                        | "else"
                        | "do"
                        | "instanceof"
                );
                at_stmt_boundary = false;
            }
            _ => {
                at_stmt_boundary = false;
                can_start_regex = false;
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
    mode: CStyleLexMode,
) -> Option<(usize, bool)> {
    let rest = line.get(call_start..)?.strip_prefix(call_prefix)?;
    let arg_trimmed = rest.trim_start();
    let has_prefix = arg_trimmed.starts_with("\"🚀 ~")
        || (mode == CStyleLexMode::Js
            && (arg_trimmed.starts_with("'🚀 ~") || arg_trimmed.starts_with("`🚀 ~")))
        || (mode == CStyleLexMode::Go && arg_trimmed.starts_with("`🚀 ~"))
        || (mode == CStyleLexMode::Rust && arg_trimmed.starts_with("r\"🚀 ~"));
    if !has_prefix {
        return None;
    }

    let bytes = line.as_bytes();
    let mut i = call_start + call_prefix.len();
    let mut paren_depth = 1usize;
    let mut quote: Option<u8> = None;
    let mut js_stack: Vec<LexContext> = Vec::new();
    let mut in_go_backtick = false;
    let mut rust_raw_hashes: Option<usize> = None;
    let mut block_comment_depth = 0usize;

    while i < bytes.len() {
        if block_comment_depth > 0 {
            if mode == CStyleLexMode::Rust && bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                block_comment_depth += 1;
                i += 2;
            } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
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
        if in_go_backtick {
            if bytes[i] == b'`' {
                in_go_backtick = false;
            }
            i += 1;
            continue;
        }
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
        if mode == CStyleLexMode::Js && matches!(js_stack.last(), Some(LexContext::Template)) {
            if bytes[i] == b'\\' {
                if i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                return None;
            }
            if bytes[i] == b'`' {
                js_stack.pop();
                i += 1;
                continue;
            }
            if bytes[i] == b'$' && bytes.get(i + 1) == Some(&b'{') {
                js_stack.push(LexContext::TemplateExpr { brace_depth: 0 });
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }

        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            return None;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            block_comment_depth = 1;
            i += 2;
            continue;
        }
        if mode == CStyleLexMode::Rust {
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
        if mode == CStyleLexMode::Go && bytes[i] == b'`' {
            in_go_backtick = true;
            i += 1;
            continue;
        }

        match bytes[i] {
            b'\'' | b'"' => {
                quote = Some(bytes[i]);
                i += 1;
            }
            b'`' if mode == CStyleLexMode::Js => {
                js_stack.push(LexContext::Template);
                i += 1;
            }
            b'{' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = js_stack.last_mut() {
                    *brace_depth += 1;
                }
                i += 1;
            }
            b'}' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = js_stack.last_mut() {
                    if *brace_depth == 0 {
                        js_stack.pop();
                    } else {
                        *brace_depth -= 1;
                    }
                }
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
    mode: CStyleLexMode,
) -> Option<(usize, usize, usize, bool)> {
    let slice = line.get(comment_start..)?;
    let end_rel = find_block_comment_end(slice, mode == CStyleLexMode::Rust)?;
    let comment_end = comment_start + end_rel;
    let interior = &slice[2..end_rel - 2];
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

fn is_only_same_line_comments_and_ws(mut s: &str, mode: CStyleLexMode) -> bool {
    loop {
        s = s.trim_start_matches([' ', '\t']);
        if s.is_empty() || s.starts_with("//") {
            return true;
        }
        if s.starts_with("/*") {
            let Some(end) = find_block_comment_end(s, mode == CStyleLexMode::Rust) else {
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
