//! Batch commands (`comment-all`, `uncomment-all`, `delete-all`) with lexical-context tracking
//! and support for standalone lines, mixed-statement lines, and inline logs inside single-line blocks.

use openidea_plugin::text::position;
use openidea_plugin::{Error, Position, Range, TextEdit, TextEditor};

use crate::lang::{self, Language};
use crate::lang::cstyle::{CStyleBatchMode, CStyleInlineHit, CStyleLineAction};
use crate::lang::python::PyLineAction;
use crate::lexer::{LexContext, analyze_document_lines, scan_regex_literal_end};
use crate::text::{compute_line_byte_spans, split_lines, utf16_len};

#[derive(Debug)]
enum InlineLogHit {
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

enum LineAction {
    /// Standalone `console.log("🚀 ~ ...");` (only optional same-line comments after it).
    ActiveStandalone { indent_bytes: usize },
    /// Standalone `// console.log("🚀 ~ ...");` (no trailing commented-out code).
    CommentedLineStandalone {
        slash_start_bytes: usize,
        slash_end_bytes: usize,
    },
    /// Standalone `/* console.log("🚀 ~ ..."); */` (only optional same-line comments after it).
    BlockCommentedStandalone {
        comment_start: usize,
        comment_end: usize,
        inner_start: usize,
        inner_end: usize,
    },
    /// One or more inline log statements on a line shared with other code.
    InlineHits(Vec<InlineLogHit>),
}

pub fn comment_all_logs(editor: &TextEditor, language: Language) -> Result<(), Error> {
    match language {
        Language::Js => comment_all_js(editor),
        Language::Python => comment_all_python(editor),
        Language::Java => comment_all_cstyle(editor, "System.out.println(", CStyleBatchMode::Java),
        Language::Go => comment_all_cstyle(editor, "fmt.Println(", CStyleBatchMode::Go),
        Language::Rust => comment_all_cstyle(editor, "println!(", CStyleBatchMode::Rust),
    }
}

pub fn uncomment_all_logs(editor: &TextEditor, language: Language) -> Result<(), Error> {
    match language {
        Language::Js => uncomment_all_js(editor),
        Language::Python => uncomment_all_python(editor),
        Language::Java => uncomment_all_cstyle(editor, "System.out.println(", CStyleBatchMode::Java),
        Language::Go => uncomment_all_cstyle(editor, "fmt.Println(", CStyleBatchMode::Go),
        Language::Rust => uncomment_all_cstyle(editor, "println!(", CStyleBatchMode::Rust),
    }
}

pub fn delete_all_logs(editor: &TextEditor, language: Language) -> Result<(), Error> {
    match language {
        Language::Js => delete_all_js(editor),
        Language::Python => delete_all_python(editor),
        Language::Java => delete_all_cstyle(editor, "System.out.println(", CStyleBatchMode::Java),
        Language::Go => delete_all_cstyle(editor, "fmt.Println(", CStyleBatchMode::Go),
        Language::Rust => delete_all_cstyle(editor, "println!(", CStyleBatchMode::Rust),
    }
}

fn cstyle_code_starts(lines: &[&str], mode: CStyleBatchMode) -> Vec<bool> {
    match mode {
        CStyleBatchMode::Java => lang::java::analyze_code_starts(lines),
        CStyleBatchMode::Go => lang::go::analyze_code_starts(lines),
        CStyleBatchMode::Rust => lang::rust::analyze_code_starts(lines),
    }
}

fn comment_all_python(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let code_starts = lang::python::analyze_code_starts(&lines);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !code_starts[idx] {
                continue;
            }
            if let Some(PyLineAction::ActiveStandalone { indent_bytes }) =
                lang::python::classify_batch_line(line)
            {
                let col = utf16_len(&line[..indent_bytes]);
                let pos = Position::new(idx as u32, col);
                edits.push(TextEdit {
                    range: Range::new(pos, pos),
                    text: "# ".to_owned(),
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

fn uncomment_all_python(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let code_starts = lang::python::analyze_code_starts(&lines);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !code_starts[idx] {
                continue;
            }
            if let Some(PyLineAction::CommentedStandalone { hash_start, hash_end }) =
                lang::python::classify_batch_line(line)
            {
                let start = Position::new(idx as u32, utf16_len(&line[..hash_start]));
                let end = Position::new(idx as u32, utf16_len(&line[..hash_end]));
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

fn delete_all_python(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let line_spans = compute_line_byte_spans(&doc.text);
        let lines: Vec<&str> = line_spans
            .iter()
            .map(|&(start, content_end, _)| &doc.text[start..content_end])
            .collect();
        let code_starts = lang::python::analyze_code_starts(&lines);
        let mut ranges_to_delete: Vec<(usize, usize)> = Vec::new();

        for (idx, &(start, content_end, full_end)) in line_spans.iter().enumerate() {
            if !code_starts[idx] {
                continue;
            }
            let line = &doc.text[start..content_end];
            match lang::python::classify_batch_line(line) {
                Some(PyLineAction::ActiveStandalone { .. } | PyLineAction::CommentedStandalone { .. }) => {
                    push_standalone_line_delete(&line_spans, idx, start, content_end, full_end, &mut ranges_to_delete);
                }
                Some(PyLineAction::InlineDeletes(deletes)) => {
                    for (ds, de) in deletes {
                        ranges_to_delete.push((start + ds, start + de));
                    }
                }
                None => {}
            }
        }

        if ranges_to_delete.is_empty() {
            return Ok(());
        }
        let edits = merge_delete_ranges(&doc.text, ranges_to_delete);
        match editor.apply_edits(doc.version, &edits) {
            Ok(_) => return Ok(()),
            Err(Error::Stale) => continue,
            Err(err) => return Err(err),
        }
    }
    Err(Error::Stale)
}

fn comment_all_cstyle(editor: &TextEditor, call_prefix: &str, mode: CStyleBatchMode) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let code_starts = cstyle_code_starts(&lines, mode);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !code_starts[idx] {
                continue;
            }
            match lang::cstyle::classify_batch_line(line, call_prefix, mode) {
                Some(CStyleLineAction::ActiveStandalone { indent_bytes }) => {
                    let col = utf16_len(&line[..indent_bytes]);
                    let pos = Position::new(idx as u32, col);
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text: "// ".to_owned(),
                    });
                }
                Some(CStyleLineAction::InlineHits(hits)) => {
                    for hit in hits {
                        if let CStyleInlineHit::Active { stmt_start, stmt_end, .. } = hit {
                            let stmt = &line[stmt_start..stmt_end];
                            if !stmt.contains("*/") {
                                let start = Position::new(idx as u32, utf16_len(&line[..stmt_start]));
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

fn uncomment_all_cstyle(editor: &TextEditor, call_prefix: &str, mode: CStyleBatchMode) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let code_starts = cstyle_code_starts(&lines, mode);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !code_starts[idx] {
                continue;
            }
            match lang::cstyle::classify_batch_line(line, call_prefix, mode) {
                Some(CStyleLineAction::CommentedLineStandalone {
                    slash_start_bytes,
                    slash_end_bytes,
                }) => {
                    let start = Position::new(idx as u32, utf16_len(&line[..slash_start_bytes]));
                    let end = Position::new(idx as u32, utf16_len(&line[..slash_end_bytes]));
                    edits.push(TextEdit {
                        range: Range::new(start, end),
                        text: String::new(),
                    });
                }
                Some(CStyleLineAction::BlockCommentedStandalone {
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
                Some(CStyleLineAction::InlineHits(hits)) => {
                    for hit in hits {
                        if let CStyleInlineHit::BlockCommented {
                            comment_start,
                            comment_end,
                            inner_start,
                            inner_end,
                            ..
                        } = hit
                        {
                            let start = Position::new(idx as u32, utf16_len(&line[..comment_start]));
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

fn delete_all_cstyle(editor: &TextEditor, call_prefix: &str, mode: CStyleBatchMode) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let line_spans = compute_line_byte_spans(&doc.text);
        let lines: Vec<&str> = line_spans
            .iter()
            .map(|&(start, content_end, _)| &doc.text[start..content_end])
            .collect();
        let code_starts = cstyle_code_starts(&lines, mode);
        let mut ranges_to_delete: Vec<(usize, usize)> = Vec::new();

        for (idx, &(start, content_end, full_end)) in line_spans.iter().enumerate() {
            if !code_starts[idx] {
                continue;
            }
            let line = &doc.text[start..content_end];
            match lang::cstyle::classify_batch_line(line, call_prefix, mode) {
                Some(
                    CStyleLineAction::ActiveStandalone { .. }
                    | CStyleLineAction::CommentedLineStandalone { .. }
                    | CStyleLineAction::BlockCommentedStandalone { .. },
                ) => {
                    push_standalone_line_delete(&line_spans, idx, start, content_end, full_end, &mut ranges_to_delete);
                }
                Some(CStyleLineAction::InlineHits(hits)) => {
                    for hit in hits {
                        let (ds, de) = match hit {
                            CStyleInlineHit::Active {
                                delete_start,
                                delete_end,
                                ..
                            }
                            | CStyleInlineHit::BlockCommented {
                                delete_start,
                                delete_end,
                                ..
                            } => (delete_start, delete_end),
                        };
                        ranges_to_delete.push((start + ds, start + de));
                    }
                }
                None => {}
            }
        }

        if ranges_to_delete.is_empty() {
            return Ok(());
        }
        let edits = merge_delete_ranges(&doc.text, ranges_to_delete);
        match editor.apply_edits(doc.version, &edits) {
            Ok(_) => return Ok(()),
            Err(Error::Stale) => continue,
            Err(err) => return Err(err),
        }
    }
    Err(Error::Stale)
}

fn push_standalone_line_delete(
    line_spans: &[(usize, usize, usize)],
    idx: usize,
    start: usize,
    content_end: usize,
    full_end: usize,
    out: &mut Vec<(usize, usize)>,
) {
    if full_end > content_end {
        out.push((start, full_end));
    } else if idx > 0 {
        let prev_content_end = line_spans[idx - 1].1;
        out.push((prev_content_end, content_end));
    } else {
        out.push((start, content_end));
    }
}

fn merge_delete_ranges(text: &str, ranges_to_delete: Vec<(usize, usize)>) -> Vec<TextEdit> {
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
    merged
        .into_iter()
        .map(|(s, e)| TextEdit {
            range: Range::new(position(text, s), position(text, e)),
            text: String::new(),
        })
        .collect()
}

fn comment_all_js(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let lex_info = analyze_document_lines(editor, &lines);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !lex_info[idx].in_script || !lex_info[idx].start_state.is_code_start() {
                continue;
            }
            match classify_line(line) {
                Some(LineAction::ActiveStandalone { indent_bytes }) => {
                    let col = utf16_len(&line[..indent_bytes]);
                    let pos = Position::new(idx as u32, col);
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text: "// ".to_owned(),
                    });
                }
                Some(LineAction::InlineHits(hits)) => {
                    for hit in hits {
                        if let InlineLogHit::Active { stmt_start, stmt_end, .. } = hit {
                            let stmt = &line[stmt_start..stmt_end];
                            if !stmt.contains("*/") {
                                let start = Position::new(idx as u32, utf16_len(&line[..stmt_start]));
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

fn uncomment_all_js(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let lines = split_lines(&doc.text);
        let lex_info = analyze_document_lines(editor, &lines);
        let mut edits = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            if !lex_info[idx].in_script || !lex_info[idx].start_state.is_code_start() {
                continue;
            }
            match classify_line(line) {
                Some(LineAction::CommentedLineStandalone {
                    slash_start_bytes,
                    slash_end_bytes,
                }) => {
                    let start = Position::new(idx as u32, utf16_len(&line[..slash_start_bytes]));
                    let end = Position::new(idx as u32, utf16_len(&line[..slash_end_bytes]));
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
                        if let InlineLogHit::BlockCommented {
                            comment_start,
                            comment_end,
                            inner_start,
                            inner_end,
                            ..
                        } = hit
                        {
                            let start = Position::new(idx as u32, utf16_len(&line[..comment_start]));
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

fn delete_all_js(editor: &TextEditor) -> Result<(), Error> {
    for _ in 0..2 {
        let doc = editor.document()?;
        let line_spans = compute_line_byte_spans(&doc.text);
        let lines: Vec<&str> = line_spans
            .iter()
            .map(|&(start, content_end, _)| &doc.text[start..content_end])
            .collect();
        let lex_info = analyze_document_lines(editor, &lines);
        let mut ranges_to_delete: Vec<(usize, usize)> = Vec::new();

        for (idx, &(start, content_end, full_end)) in line_spans.iter().enumerate() {
            if !lex_info[idx].in_script || !lex_info[idx].start_state.is_code_start() {
                continue;
            }
            let line = &doc.text[start..content_end];
            match classify_line(line) {
                Some(
                    LineAction::ActiveStandalone { .. }
                    | LineAction::CommentedLineStandalone { .. }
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
                        let (ds, de) = match hit {
                            InlineLogHit::Active {
                                delete_start,
                                delete_end,
                                ..
                            }
                            | InlineLogHit::BlockCommented {
                                delete_start,
                                delete_end,
                                ..
                            } => (delete_start, delete_end),
                        };
                        ranges_to_delete.push((start + ds, start + de));
                    }
                }
                None => {}
            }
        }

        if ranges_to_delete.is_empty() {
            return Ok(());
        }

        // Merge adjacent or overlapping byte ranges.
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

fn classify_line(line: &str) -> Option<LineAction> {
    let indent_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let trimmed = &line[indent_bytes..];

    // 1. Standalone `console.log("🚀 ~ ...");` line.
    if trimmed.starts_with("console.log(") {
        if let Some((stmt_end, _)) = find_turbo_log_stmt_end(line, indent_bytes) {
            if is_only_same_line_comments_and_ws(&line[stmt_end..]) {
                return Some(LineAction::ActiveStandalone { indent_bytes });
            }
        }
    }

    // 2. Standalone `// console.log("🚀 ~ ...");` line (skip mixed `// console.log(...); other();`).
    if let Some(after_slashes) = trimmed.strip_prefix("//") {
        let after_ws = after_slashes.trim_start_matches([' ', '\t']);
        let ws_len = after_slashes.len() - after_ws.len();
        let call_start = indent_bytes + 2 + ws_len;
        if let Some((stmt_end, _)) = find_turbo_log_stmt_end(line, call_start) {
            if is_only_same_line_comments_and_ws(&line[stmt_end..]) {
                let extra_space = if after_slashes.starts_with(' ') { 1 } else { ws_len.min(1) };
                return Some(LineAction::CommentedLineStandalone {
                    slash_start_bytes: indent_bytes,
                    slash_end_bytes: indent_bytes + 2 + extra_space,
                });
            }
        }
        return None;
    }

    // 3. Standalone `/* console.log("🚀 ~ ..."); */` line.
    if trimmed.starts_with("/*") {
        if let Some((comment_end, inner_start, inner_end, _)) =
            parse_block_comment_log(line, indent_bytes)
        {
            if is_only_same_line_comments_and_ws(&line[comment_end..]) {
                return Some(LineAction::BlockCommentedStandalone {
                    comment_start: indent_bytes,
                    comment_end,
                    inner_start,
                    inner_end,
                });
            }
        }
    }

    // 4. Inline turbo logs on a line containing other code (at line start or after `{` / `;`),
    //    such as `console.log("🚀 ~ v: ", v); kept += v;` or `function f(v) { console.log("🚀 ~ f ~ v: ", v); return v; }`.
    let hits = scan_inline_logs(line);
    if hits.is_empty() {
        None
    } else {
        Some(LineAction::InlineHits(hits))
    }
}

/// Scans a single executable JS line for inline `console.log("🚀 ~ ...");` or
/// `/* console.log("🚀 ~ ..."); */` statements occurring at statement boundaries
/// (line start, right after `{`, or right after `;`), ignoring strings, comments, and regexes.
fn scan_inline_logs(line: &str) -> Vec<InlineLogHit> {
    let bytes = line.as_bytes();
    let mut hits = Vec::new();
    let mut i = 0usize;
    let mut at_stmt_boundary = true;
    let mut can_start_regex = true;
    let mut quote: Option<u8> = None;
    let mut stack: Vec<LexContext> = Vec::new();
    let mut in_block_comment = false;

    while i < bytes.len() {
        if in_block_comment {
            if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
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

        if matches!(stack.last(), Some(LexContext::Template)) {
            if bytes[i] == b'\\' {
                i += if i + 1 < bytes.len() { 2 } else { 1 };
                continue;
            }
            if bytes[i] == b'`' {
                stack.pop();
                can_start_regex = false;
                i += 1;
                continue;
            }
            if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                stack.push(LexContext::TemplateExpr { brace_depth: 0 });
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
        if at_stmt_boundary && line[i..].starts_with("console.log(") {
            if let Some((stmt_end, has_semicolon)) = find_turbo_log_stmt_end(line, i) {
                let tail_only_ws_or_close = is_followed_by_close_brace_or_end(&line[stmt_end..]);
                if has_semicolon || tail_only_ws_or_close {
                    let (delete_start, delete_end) = compute_inline_delete_range(line, i, stmt_end);
                    hits.push(InlineLogHit::Active {
                        stmt_start: i,
                        stmt_end,
                        delete_start,
                        delete_end,
                    });
                    i = stmt_end;
                    at_stmt_boundary = has_semicolon;
                    can_start_regex = true;
                    continue;
                }
            }
        }

        // Check for inline `/* console.log("🚀 ~ ..."); */` at a statement boundary.
        if at_stmt_boundary && line[i..].starts_with("/*") {
            if let Some((comment_end, inner_start, inner_end, has_semicolon)) =
                parse_block_comment_log(line, i)
            {
                let tail_only_ws_or_close = is_followed_by_close_brace_or_end(&line[comment_end..]);
                if has_semicolon || tail_only_ws_or_close {
                    let (delete_start, delete_end) =
                        compute_inline_delete_range(line, i, comment_end);
                    hits.push(InlineLogHit::BlockCommented {
                        comment_start: i,
                        comment_end,
                        inner_start,
                        inner_end,
                        delete_start,
                        delete_end,
                    });
                    i = comment_end;
                    at_stmt_boundary = true;
                    can_start_regex = true;
                    continue;
                }
            }
        }

        match bytes[i] {
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => break,
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                in_block_comment = true;
                i += 2;
            }
            b'/' => {
                if can_start_regex {
                    if let Some(end) = scan_regex_literal_end(bytes, i) {
                        i = end;
                        can_start_regex = false;
                        at_stmt_boundary = false;
                        continue;
                    }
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
            b'`' => {
                stack.push(LexContext::Template);
                at_stmt_boundary = false;
                i += 1;
            }
            b'{' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = stack.last_mut() {
                    *brace_depth += 1;
                }
                at_stmt_boundary = true;
                can_start_regex = true;
                i += 1;
            }
            b'}' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = stack.last_mut() {
                    if *brace_depth == 0 {
                        stack.pop();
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
            b'(' | b'[' | b',' | b':' | b'=' | b'!' | b'?' | b'&' | b'|' | b'^' | b'~'
            | b'+' | b'-' | b'*' | b'%' | b'<' | b'>' => {
                at_stmt_boundary = false;
                can_start_regex = true;
                i += 1;
            }
            b if b.is_ascii_alphabetic() || b == b'_' || b == b'$' || b >= 0x80 => {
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

fn is_followed_by_close_brace_or_end(tail: &str) -> bool {
    let t = tail.trim_start_matches([' ', '\t']);
    t.is_empty() || t.starts_with('}') || t.starts_with("//")
}

fn compute_inline_delete_range(line: &str, item_start: usize, item_end: usize) -> (usize, usize) {
    let ws_after = line[item_end..].len() - line[item_end..].trim_start_matches([' ', '\t']).len();
    let after_trimmed = &line[item_end + ws_after..];

    // If followed by more code on the same line (not `}` or EOL), consume the separator whitespace after the log.
    // E.g. `console.log(...); kept += value;` -> `kept += value;`
    // E.g. `function f(v) { console.log(...); return v; }` -> `function f(v) { return v; }`
    if !after_trimmed.is_empty() && !after_trimmed.starts_with('}') {
        return (item_start, item_end + ws_after);
    }

    // If followed by `}` or EOL, consume preceding space if there's code before the log on this line.
    // E.g. `const x = 1; console.log(...);` -> `const x = 1;`
    // E.g. `function f(v) { console.log(...); }` -> `function f(v) { }` (keep space before `}` cleanly).
    let before = &line[..item_start];
    let before_non_ws = before.trim_end_matches([' ', '\t']);
    if !before_non_ws.is_empty() {
        if before_non_ws.ends_with('{') && after_trimmed.starts_with('}') {
            // `function f(v) { console.log(...); }` -> remove ` console.log(...); ` -> `function f(v) {}`
            return (before_non_ws.len(), item_end + ws_after);
        }
        return (before_non_ws.len(), item_end);
    }

    (item_start, item_end + ws_after)
}

fn parse_block_comment_log(line: &str, comment_start: usize) -> Option<(usize, usize, usize, bool)> {
    let after_open = line.get(comment_start..)?.strip_prefix("/*")?;
    let rel_close = after_open.find("*/")?;
    let comment_end = comment_start + 2 + rel_close + 2;
    let interior = &after_open[..rel_close];
    let inner_lead = interior.len() - interior.trim_start_matches([' ', '\t']).len();
    let inner_trimmed = interior[inner_lead..].trim_end_matches([' ', '\t']);
    let (stmt_end, has_semicolon) = find_turbo_log_stmt_end(inner_trimmed, 0)?;
    if stmt_end != inner_trimmed.len() {
        return None;
    }
    let inner_start = comment_start + 2 + inner_lead;
    let inner_end = inner_start + inner_trimmed.len();
    Some((comment_end, inner_start, inner_end, has_semicolon))
}

/// Parses a single-line `console.log("🚀 ~ ...", ...)` statement starting at `call_start`.
/// Returns `Some((stmt_end_byte, has_semicolon))` only if the call closes on this line.
fn find_turbo_log_stmt_end(line: &str, call_start: usize) -> Option<(usize, bool)> {
    let rest = line.get(call_start..)?.strip_prefix("console.log(")?;
    let arg_trimmed = rest.trim_start();
    if !(arg_trimmed.starts_with("\"🚀 ~")
        || arg_trimmed.starts_with("'🚀 ~")
        || arg_trimmed.starts_with("`🚀 ~"))
    {
        return None;
    }

    let bytes = line.as_bytes();
    let mut i = call_start + "console.log(".len();
    let mut paren_depth = 1usize;
    let mut quote: Option<u8> = None;
    let mut stack: Vec<LexContext> = Vec::new();
    let mut in_block_comment = false;

    while i < bytes.len() {
        if in_block_comment {
            if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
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

        if matches!(stack.last(), Some(LexContext::Template)) {
            if bytes[i] == b'\\' {
                if i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                return None;
            }
            if bytes[i] == b'`' {
                stack.pop();
                i += 1;
                continue;
            }
            if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                stack.push(LexContext::TemplateExpr { brace_depth: 0 });
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }

        match bytes[i] {
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => return None,
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                in_block_comment = true;
                i += 2;
            }
            b'\'' | b'"' => {
                quote = Some(bytes[i]);
                i += 1;
            }
            b'`' => {
                stack.push(LexContext::Template);
                i += 1;
            }
            b'{' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = stack.last_mut() {
                    *brace_depth += 1;
                }
                i += 1;
            }
            b'}' => {
                if let Some(LexContext::TemplateExpr { brace_depth }) = stack.last_mut() {
                    if *brace_depth == 0 {
                        stack.pop();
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

/// Returns `true` only if `s` contains nothing but spaces/tabs, optional complete same-line
/// `/* ... */` comments, and/or a trailing `// ...` comment.
fn is_only_same_line_comments_and_ws(mut s: &str) -> bool {
    loop {
        s = s.trim_start_matches([' ', '\t']);
        if s.is_empty() || s.starts_with("//") {
            return true;
        }
        if let Some(after_open) = s.strip_prefix("/*") {
            let Some(close_idx) = after_open.find("*/") else {
                return false;
            };
            s = &after_open[close_idx + 2..];
            continue;
        }
        return false;
    }
}
