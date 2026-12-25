use openidea_plugin::Plugin;
use openidea_plugin::mock::MockHost;
use openidea_plugin_turbo_console_log::TurboConsoleLog;

#[allow(dead_code)]
pub fn run(cmd: &str, text: &str, sels: &[(u32, u32, u32, u32)]) -> String {
    run_with("/project/demo.ts", "typescript", cmd, text, sels)
}

pub fn run_with(
    path: &str,
    lang: &str,
    cmd: &str,
    text: &str,
    sels: &[(u32, u32, u32, u32)],
) -> String {
    let host = MockHost::install();
    host.open_editor(path, lang, text, sels);
    TurboConsoleLog
        .run_command(cmd, &host.invocation(), None)
        .unwrap();
    host.editor_text()
}
