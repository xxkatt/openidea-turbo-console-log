//! `insert` command implementation and multi-cursor edit merging across supported languages.

use std::collections::BTreeMap;

use openidea_plugin::{Error, Position, Range, TextEdit, TextEditor};

use crate::extract;
use crate::lang::{self, Language};
use crate::lexer::{LineLexInfo, analyze_document_lines};
use crate::placement::{InsertAnchor, resolve_placement};
use crate::text::{detect_indent_unit_with_default, split_lines, utf16_len};

enum DocAnalysis {
    Js(Vec<LineLexInfo>),
    CodeStarts(Vec<bool>),
}

pub fn insert_logs(editor: &TextEditor, language: Language) -> Result<(), Error> {
    let selections = editor.selections()?;
    for _ in 0..2 {
        let doc = editor.document()?;
        let eol = if doc.text.contains("\r\n") { "\r\n" } else { "\n" };
        let lines = split_lines(&doc.text);
        let default_indent = match language {
            Language::Js => "  ",
            Language::Go => "\t",
            Language::Python | Language::Java | Language::Rust => "    ",
        };
        let indent_unit = detect_indent_unit_with_default(&lines, default_indent);

        let analysis = match language {
            Language::Js => DocAnalysis::Js(analyze_document_lines(editor, &lines)),
            Language::Python => DocAnalysis::CodeStarts(lang::python::analyze_code_starts(&lines)),
            Language::Java => DocAnalysis::CodeStarts(lang::java::analyze_code_starts(&lines)),
            Language::Go => DocAnalysis::CodeStarts(lang::go::analyze_code_starts(&lines)),
            Language::Rust => DocAnalysis::CodeStarts(lang::rust::analyze_code_starts(&lines)),
        };

        // Group insertions by anchor so multi-cursor edits at the same position merge cleanly.
        let mut grouped: BTreeMap<InsertAnchor, Vec<String>> = BTreeMap::new();
        let mut seen: Vec<(InsertAnchor, String)> = Vec::new();

        for sel in &selections {
            let var_expr = match language {
                Language::Js => extract::extract_variable(&doc.text, &lines, *sel),
                Language::Python => lang::python::extract_variable(&doc.text, &lines, *sel),
                Language::Java => lang::java::extract_variable(&doc.text, &lines, *sel),
                Language::Go => lang::go::extract_variable(&doc.text, &lines, *sel),
                Language::Rust => lang::rust::extract_variable(&doc.text, &lines, *sel),
            };
            let Some(var_expr) = var_expr else {
                continue;
            };

            let sel_line = (sel.start.line as usize).min(lines.len().saturating_sub(1));
            let placed = match (&analysis, language) {
                (DocAnalysis::Js(lex_info), Language::Js) => {
                    resolve_placement(&lines, lex_info, sel_line, sel.start.character, &indent_unit)
                }
                (DocAnalysis::CodeStarts(cs), Language::Python) => {
                    lang::python::resolve_placement(&lines, cs, sel_line, sel.start.character, &indent_unit)
                }
                (DocAnalysis::CodeStarts(cs), Language::Java) => {
                    lang::java::resolve_placement(&lines, cs, sel_line, sel.start.character, &indent_unit)
                }
                (DocAnalysis::CodeStarts(cs), Language::Go) => {
                    lang::go::resolve_placement(&lines, cs, sel_line, sel.start.character, &indent_unit)
                }
                (DocAnalysis::CodeStarts(cs), Language::Rust) => {
                    lang::rust::resolve_placement(&lines, cs, sel_line, sel.start.character, &indent_unit)
                }
                _ => None,
            };
            let Some((anchor, indent, scope)) = placed else {
                continue;
            };

            let key = (anchor, var_expr.clone());
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);

            let log_stmt = lang::format_log_line(language, &indent, scope.as_deref(), &var_expr);
            grouped.entry(anchor).or_default().push(log_stmt);
        }

        if grouped.is_empty() {
            return Ok(());
        }

        let mut log_edits = Vec::with_capacity(grouped.len());
        let mut last_cursor_pos: Option<Position> = None;

        for (anchor, stmts) in &grouped {
            match *anchor {
                InsertAnchor::BeforeLine(line_idx) => {
                    let pos = Position::new(line_idx as u32, 0);
                    let mut text = stmts.join(eol);
                    text.push_str(eol);
                    log_edits.push(TextEdit {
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
                    let joined = join_inline_stmts(stmts, true);
                    let text = format!("{joined} ");
                    log_edits.push(TextEdit {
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
                    let after_trimmed = after.trim_start_matches([' ', '\t']);
                    let has_following_stmt = !after_trimmed.is_empty() && !after_trimmed.starts_with('}');
                    let joined = join_inline_stmts(stmts, has_following_stmt);
                    let text = if after.starts_with([' ', '\t']) {
                        format!(" {joined}")
                    } else {
                        format!(" {joined} ")
                    };
                    log_edits.push(TextEdit {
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
                    let after_trimmed = lines[line_idx][byte..].trim_start_matches([' ', '\t']);
                    let has_following_stmt = !after_trimmed.is_empty() && !after_trimmed.starts_with('}');
                    let joined = join_inline_stmts(stmts, has_following_stmt);
                    let text = if needs_semicolon {
                        format!("; {joined}")
                    } else {
                        format!(" {joined}")
                    };
                    log_edits.push(TextEdit {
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
                    log_edits.push(TextEdit {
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

        let log_edit_count = log_edits.len();
        let mut edits = Vec::with_capacity(log_edits.len() + 1);

        // For Go, automatically add `import "fmt"` when missing in the same atomic edit batch.
        let mut import_line_shift = 0u32;
        if language == Language::Go {
            if let DocAnalysis::CodeStarts(ref cs) = analysis {
                if let Some((import_edit, added_lines)) = lang::go::plan_fmt_import_edit(&lines, cs, eol) {
                    let no_overlap = log_edits
                        .first()
                        .is_none_or(|first| import_edit.range.end < first.range.start);
                    if no_overlap {
                        let imp_line = import_edit.range.start.line;
                        edits.push(import_edit);
                        if last_cursor_pos.is_some_and(|p| imp_line <= p.line) {
                            import_line_shift = added_lines;
                        }
                    }
                }
            }
        }
        edits.extend(log_edits);

        match editor.apply_edits(doc.version, &edits) {
            Ok(_) => {
                if log_edit_count == 1 {
                    if let Some(pos) = last_cursor_pos {
                        let shifted = Position::new(pos.line + import_line_shift, pos.character);
                        let _ = editor.set_selections(&[Range::new(shifted, shifted)]);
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

fn join_inline_stmts(stmts: &[String], needs_trailing_semi: bool) -> String {
    let mut out = String::new();
    for (idx, stmt) in stmts.iter().enumerate() {
        if idx > 0 {
            if out.ends_with(';') {
                out.push(' ');
            } else {
                out.push_str("; ");
            }
        }
        out.push_str(stmt);
    }
    if needs_trailing_semi && !out.ends_with(';') {
        out.push(';');
    }
    out
}
