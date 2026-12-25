//! Cross-line JS/TS/Vue lexical scanner and single-line stripping utilities.

use openidea_plugin::TextEditor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LexContext {
    Template,
    TemplateExpr { brace_depth: usize },
}

#[derive(Clone, Debug)]
pub struct JsLexState {
    pub stack: Vec<LexContext>,
    pub in_block_comment: bool,
    pub continued_quote: Option<u8>,
    pub can_start_regex: bool,
}

impl Default for JsLexState {
    fn default() -> Self {
        Self {
            stack: Vec::new(),
            in_block_comment: false,
            continued_quote: None,
            can_start_regex: true,
        }
    }
}

impl JsLexState {
    pub fn is_code_start(&self) -> bool {
        !self.in_block_comment
            && self.continued_quote.is_none()
            && !matches!(self.stack.last(), Some(LexContext::Template))
    }

    pub fn advance_line(&mut self, line: &str) {
        let bytes = line.as_bytes();
        let mut i = 0usize;
        let mut quote = self.continued_quote.take();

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

            if let Some(q) = quote {
                if bytes[i] == b'\\' {
                    if i + 1 < bytes.len() {
                        i += 2;
                    } else {
                        self.continued_quote = Some(q);
                        break;
                    }
                    continue;
                }
                if bytes[i] == q {
                    quote = None;
                    self.can_start_regex = false;
                }
                i += 1;
                continue;
            }

            if matches!(self.stack.last(), Some(LexContext::Template)) {
                if bytes[i] == b'\\' {
                    i += if i + 1 < bytes.len() { 2 } else { 1 };
                    continue;
                }
                if bytes[i] == b'`' {
                    self.stack.pop();
                    self.can_start_regex = false;
                    i += 1;
                    continue;
                }
                if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    self.stack.push(LexContext::TemplateExpr { brace_depth: 0 });
                    self.can_start_regex = true;
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }

            let b = bytes[i];
            match b {
                b' ' | b'\t' | b'\r' => {
                    i += 1;
                }
                b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                    break;
                }
                b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                    self.in_block_comment = true;
                    i += 2;
                }
                b'/' => {
                    if self.can_start_regex
                        && let Some(end) = scan_regex_literal_end(bytes, i)
                    {
                        i = end;
                        self.can_start_regex = false;
                        continue;
                    }
                    self.can_start_regex = true;
                    i += 1;
                }
                b'\'' | b'"' => {
                    quote = Some(b);
                    i += 1;
                }
                b'`' => {
                    self.stack.push(LexContext::Template);
                    i += 1;
                }
                b'{' => {
                    if let Some(LexContext::TemplateExpr { brace_depth }) = self.stack.last_mut() {
                        *brace_depth += 1;
                    }
                    self.can_start_regex = true;
                    i += 1;
                }
                b'}' => {
                    if let Some(LexContext::TemplateExpr { brace_depth }) = self.stack.last_mut() {
                        if *brace_depth == 0 {
                            self.stack.pop();
                        } else {
                            *brace_depth -= 1;
                            self.can_start_regex = true;
                        }
                    } else {
                        self.can_start_regex = true;
                    }
                    i += 1;
                }
                b')' | b']' => {
                    self.can_start_regex = false;
                    i += 1;
                }
                b'(' | b'[' | b',' | b';' | b':' | b'=' | b'!' | b'?' | b'&' | b'|' | b'^'
                | b'~' | b'+' | b'-' | b'*' | b'%' | b'<' | b'>' => {
                    self.can_start_regex = true;
                    i += 1;
                }
                b if b.is_ascii_digit() => {
                    while i < bytes.len()
                        && (bytes[i].is_ascii_alphanumeric()
                            || bytes[i] == b'.'
                            || bytes[i] == b'_')
                    {
                        i += 1;
                    }
                    self.can_start_regex = false;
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
                    self.can_start_regex = matches!(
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
                }
                _ => {
                    i += 1;
                }
            }
        }
    }
}

pub fn scan_regex_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut in_class = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                if i + 1 < bytes.len() {
                    i += 2;
                } else {
                    return None;
                }
            }
            b'[' => {
                in_class = true;
                i += 1;
            }
            b']' => {
                in_class = false;
                i += 1;
            }
            b'/' if !in_class => {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                return Some(i);
            }
            _ => i += 1,
        }
    }
    None
}

fn is_vue_root_tag(trimmed: &str, tag: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix('<').and_then(|s| s.strip_prefix(tag)) else {
        return false;
    };
    rest.is_empty() || rest.starts_with([' ', '\t', '>', '/'])
}

pub fn is_vue_sfc(editor: &TextEditor, lines: &[&str]) -> bool {
    if editor.language().eq_ignore_ascii_case("vue") || editor.path().ends_with(".vue") {
        return true;
    }
    lines
        .iter()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|first| {
            let t = first.trim_start();
            is_vue_root_tag(t, "template")
                || is_vue_root_tag(t, "script")
                || is_vue_root_tag(t, "style")
        })
}

fn is_closing_script_tag(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix("</script") else {
        return false;
    };
    rest.starts_with(['>', ' ', '\t'])
}

/// Per-line lexical context computed once per command invocation.
pub struct LineLexInfo {
    /// Whether this line is inside an active JS/TS region (always `true` for non-Vue files;
    /// `true` only inside `<script>` blocks for Vue SFCs).
    pub in_script: bool,
    /// Lexical state at the very start of this line.
    pub start_state: JsLexState,
}

pub fn analyze_document_lines(editor: &TextEditor, lines: &[&str]) -> Vec<LineLexInfo> {
    let vue_sfc = is_vue_sfc(editor, lines);
    let mut in_script = !vue_sfc;
    let mut in_script_open_tag = false;
    let mut lex = JsLexState::default();
    let mut info = Vec::with_capacity(lines.len());

    for line in lines {
        if vue_sfc && !in_script {
            info.push(LineLexInfo {
                in_script: false,
                start_state: lex.clone(),
            });
            let t = line.trim();
            if in_script_open_tag {
                if let Some(gt) = t.find('>') {
                    in_script_open_tag = false;
                    let before_gt = t[..gt].trim_end();
                    if !before_gt.ends_with('/') && !t[gt + 1..].contains("</script>") {
                        in_script = true;
                        lex = JsLexState::default();
                    }
                }
            } else if is_vue_root_tag(t, "script") {
                if let Some(gt) = t.find('>') {
                    let before_gt = t[..gt].trim_end();
                    if !before_gt.ends_with('/') && !t[gt + 1..].contains("</script>") {
                        in_script = true;
                        lex = JsLexState::default();
                    }
                } else {
                    in_script_open_tag = true;
                }
            }
            continue;
        }

        if vue_sfc && lex.is_code_start() && is_closing_script_tag(line.trim_start()) {
            in_script = false;
            lex = JsLexState::default();
            info.push(LineLexInfo {
                in_script: false,
                start_state: lex.clone(),
            });
            continue;
        }

        info.push(LineLexInfo {
            in_script: true,
            start_state: lex.clone(),
        });
        lex.advance_line(line);
    }

    info
}

/// Replaces string literals and comments on a single line with spaces of the same byte length,
/// preserving exact byte offsets for delimiter and token scanning.
pub fn strip_line_strings_and_comments(line: &str) -> String {
    let mut in_template = false;
    strip_line_for_balance(line, &mut in_template)
}

pub fn strip_line_for_balance(line: &str, in_template: &mut bool) -> String {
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
