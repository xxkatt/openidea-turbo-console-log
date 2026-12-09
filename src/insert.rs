//! `insert` command implementation and multi-cursor edit merging.

use std::collections::BTreeMap;

use openidea_plugin::{Error, Position, Range, TextEdit, TextEditor};

use crate::extract::extract_variable;
use crate::lexer::analyze_document_lines;
use crate::placement::{InsertAnchor, resolve_placement};
use crate::text::{detect_indent_unit, escape_js_double_quoted, split_lines, utf16_len};
use crate::LOG_PREFIX;

pub fn insert_logs(editor: &TextEditor) -> Result<(), Error> {
    let selections = editor.selections()?;
    for _ in 0..2 {
        let doc = editor.document()?;
        let eol = if doc.text.contains("\r\n") { "\r\n" } else { "\n" };
        let lines = split_lines(&doc.text);
        let indent_unit = detect_indent_unit(&lines);
        let lex_info = analyze_document_lines(editor, &lines);

        // Group insertions by anchor so multi-cursor edits at the same position merge cleanly.
        let mut grouped: BTreeMap<InsertAnchor, Vec<String>> = BTreeMap::new();
        let mut seen: Vec<(InsertAnchor, String)> = Vec::new();

        for sel in &selections {
            let Some(var_expr) = extract_variable(&doc.text, &lines, *sel) else {
                continue;
            };
            let sel_line = (sel.start.line as usize).min(lines.len().saturating_sub(1));
            let Some((anchor, indent, scope)) =
                resolve_placement(&lines, &lex_info, sel_line, sel.start.character, &indent_unit)
            else {
                continue;
            };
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
                InsertAnchor::InlineBefore { line: line_idx, col_byte } => {
                    let byte = col_byte.min(lines[line_idx].len());
                    let col = utf16_len(&lines[line_idx][..byte]);
                    let pos = Position::new(line_idx as u32, col);
                    let text = format!("{} ", stmts.join(" "));
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text: text.clone(),
                    });
                    last_cursor_pos = Some(Position::new(line_idx as u32, col + utf16_len(&text)));
                }
                InsertAnchor::InlineAfterBrace { line: line_idx, col_byte } => {
                    let insert_byte = (col_byte + 1).min(lines[line_idx].len());
                    let col = utf16_len(&lines[line_idx][..insert_byte]);
                    let pos = Position::new(line_idx as u32, col);
                    let after = &lines[line_idx][insert_byte..];
                    let joined = stmts.join(" ");
                    let text = if after.starts_with([' ', '\t']) {
                        format!(" {joined}")
                    } else {
                        format!(" {joined} ")
                    };
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text: text.clone(),
                    });
                    last_cursor_pos = Some(Position::new(line_idx as u32, col + utf16_len(&text)));
                }
                InsertAnchor::InlineAfterStmt {
                    line: line_idx,
                    col_byte,
                    needs_semicolon,
                } => {
                    let byte = col_byte.min(lines[line_idx].len());
                    let col = utf16_len(&lines[line_idx][..byte]);
                    let pos = Position::new(line_idx as u32, col);
                    let joined = stmts.join(" ");
                    let text = if needs_semicolon {
                        format!("; {joined}")
                    } else {
                        format!(" {joined}")
                    };
                    edits.push(TextEdit {
                        range: Range::new(pos, pos),
                        text: text.clone(),
                    });
                    last_cursor_pos = Some(Position::new(line_idx as u32, col + utf16_len(&text)));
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
