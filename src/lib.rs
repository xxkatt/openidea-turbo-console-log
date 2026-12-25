//! Turbo Console Log for OpenIDEA (JS / TS / Vue / Python / Java / Go / Rust).
//!
//! Commands:
//! - `insert` (`Alt+1`): insert a contextual `🚀 ~` log statement
//!   at the right place after (or inside/before) the current statement.
//! - `delete-all` (`Alt+2`): delete all `🚀 ~` log statements.
//! - `comment-all` (`Alt+Shift+1`): comment out all `🚀 ~` log statements.
//! - `uncomment-all` (`Alt+Shift+2`): uncomment all `🚀 ~` log statements.

mod batch;
mod extract;
mod insert;
mod lang;
mod lexer;
mod placement;
mod text;

use openidea_plugin::{Error, Invocation, Plugin, register_plugin};

pub(crate) const LOG_PREFIX: &str = "🚀 ~";

#[derive(Default)]
pub struct TurboConsoleLog;

impl Plugin for TurboConsoleLog {
    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        let editor = ctx
            .editor()
            .ok_or("Turbo Console Log works on the focused editor")?;
        if !matches!(
            id,
            "insert" | "comment-all" | "uncomment-all" | "delete-all"
        ) {
            return Err(Error::NotFound(format!("command {id}")));
        }
        let Some(language) = lang::detect_language(&editor) else {
            return Ok(None);
        };
        match id {
            "insert" => insert::insert_logs(&editor, language)?,
            "comment-all" => batch::comment_all_logs(&editor, language)?,
            "uncomment-all" => batch::uncomment_all_logs(&editor, language)?,
            "delete-all" => batch::delete_all_logs(&editor, language)?,
            _ => unreachable!(),
        }
        Ok(None)
    }
}

register_plugin!(TurboConsoleLog);
