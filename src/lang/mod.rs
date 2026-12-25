//! Multi-language detection, formatting, and dispatch for Turbo Console Log.

pub mod cstyle;
pub mod go;
pub mod java;
pub mod python;
pub mod rust;

use openidea_plugin::TextEditor;

use crate::LOG_PREFIX;
use crate::text::escape_double_quoted;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Js,
    Python,
    Java,
    Go,
    Rust,
}

/// Detects a supported language from `editor.language()` first, falling back to `editor.path()`
/// extension. Returns `None` for unsupported file types so commands silently no-op.
pub fn detect_language(editor: &TextEditor) -> Option<Language> {
    if let Some(lang) = language_from_id(&editor.language()) {
        return Some(lang);
    }
    language_from_path(&editor.path())
}

fn language_from_id(id: &str) -> Option<Language> {
    match id.trim().to_ascii_lowercase().as_str() {
        "javascript" | "typescript" | "javascriptreact" | "typescriptreact" | "js" | "ts"
        | "jsx" | "tsx" | "vue" | "mjs" | "cjs" | "mts" | "cts" => Some(Language::Js),
        "python" | "py" => Some(Language::Python),
        "java" => Some(Language::Java),
        "go" | "golang" => Some(Language::Go),
        "rust" | "rs" => Some(Language::Rust),
        _ => None,
    }
}

fn language_from_path(path: &str) -> Option<Language> {
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let (_, ext) = file_name.rsplit_once('.')?;
    match ext.to_ascii_lowercase().as_str() {
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" | "vue" => Some(Language::Js),
        "py" | "pyw" | "pyi" => Some(Language::Python),
        "java" => Some(Language::Java),
        "go" => Some(Language::Go),
        "rs" => Some(Language::Rust),
        _ => None,
    }
}

pub fn format_log_line(
    lang: Language,
    indent: &str,
    scope: Option<&str>,
    var_expr: &str,
    go_call_prefix: Option<&str>,
) -> String {
    match lang {
        Language::Js => {
            let escaped_var = escape_double_quoted(var_expr);
            match scope {
                Some(fn_name) if !fn_name.is_empty() => {
                    let escaped_fn = escape_double_quoted(fn_name);
                    format!(
                        "{indent}console.log(\"{LOG_PREFIX} {escaped_fn} ~ {escaped_var}: \", {var_expr});"
                    )
                }
                _ => format!("{indent}console.log(\"{LOG_PREFIX} {escaped_var}: \", {var_expr});"),
            }
        }
        Language::Python => {
            let escaped_var = escape_double_quoted(var_expr);
            match scope {
                Some(fn_name) if !fn_name.is_empty() => {
                    let escaped_fn = escape_double_quoted(fn_name);
                    format!(
                        "{indent}print(\"{LOG_PREFIX} {escaped_fn} ~ {escaped_var}:\", {var_expr})"
                    )
                }
                _ => format!("{indent}print(\"{LOG_PREFIX} {escaped_var}:\", {var_expr})"),
            }
        }
        Language::Java => {
            let escaped_var = escape_double_quoted(var_expr);
            let value_expr = if needs_java_concat_parens(var_expr) {
                format!("({var_expr})")
            } else {
                var_expr.to_owned()
            };
            match scope {
                Some(fn_name) if !fn_name.is_empty() => {
                    let escaped_fn = escape_double_quoted(fn_name);
                    format!(
                        "{indent}System.out.println(\"{LOG_PREFIX} {escaped_fn} ~ {escaped_var}: \" + {value_expr});"
                    )
                }
                _ => format!(
                    "{indent}System.out.println(\"{LOG_PREFIX} {escaped_var}: \" + {value_expr});"
                ),
            }
        }
        Language::Go => {
            let escaped_var = escape_double_quoted(var_expr);
            let call = go_call_prefix.unwrap_or("fmt.Println(");
            match scope {
                Some(fn_name) if !fn_name.is_empty() => {
                    let escaped_fn = escape_double_quoted(fn_name);
                    format!(
                        "{indent}{call}\"{LOG_PREFIX} {escaped_fn} ~ {escaped_var}:\", {var_expr})"
                    )
                }
                _ => format!("{indent}{call}\"{LOG_PREFIX} {escaped_var}:\", {var_expr})"),
            }
        }
        Language::Rust => {
            let escaped_var = escape_rust_format_literal(var_expr);
            match scope {
                Some(fn_name) if !fn_name.is_empty() => {
                    let escaped_fn = escape_rust_format_literal(fn_name);
                    format!(
                        "{indent}println!(\"{LOG_PREFIX} {escaped_fn} ~ {escaped_var}: {{:?}}\", {var_expr});"
                    )
                }
                _ => {
                    format!("{indent}println!(\"{LOG_PREFIX} {escaped_var}: {{:?}}\", {var_expr});")
                }
            }
        }
    }
}

/// Returns `true` if `expr` has top-level binary/ternary operators where Java `"str" + expr`
/// would change precedence or fail to compile (e.g. `a + b`, `cond ? x : y`).
fn needs_java_concat_parens(expr: &str) -> bool {
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    let mut quote: Option<u8> = None;
    let bytes = expr.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'[' => bracket += 1,
            b']' => bracket -= 1,
            b'{' => brace += 1,
            b'}' => brace -= 1,
            b'+' | b'-' | b'?' | b':' | b'=' | b'<' | b'>' | b'&' | b'|' | b'^'
                if paren == 0 && bracket == 0 && brace == 0 =>
            {
                return true;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn escape_rust_format_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '{' => out.push_str("{{"),
            '}' => out.push_str("}}"),
            '\r' => {}
            '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}
