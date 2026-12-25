use openidea_plugin::mock::MockHost;
use openidea_plugin::{Error, Plugin};
use openidea_plugin_turbo_console_log::TurboConsoleLog;

#[test]
fn degrades_without_write_capability() {
    let host = MockHost::install().with_capabilities(&["editor.read"]);
    host.open_editor(
        "/project/a.ts",
        "typescript",
        "const a = 1;\n",
        &[(0, 6, 0, 7)],
    );
    let err = TurboConsoleLog
        .run_command("insert", &host.invocation(), None)
        .unwrap_err();
    assert_eq!(err, Error::Denied("editor.write".into()));
}

#[test]
fn returns_not_found_for_unknown_command() {
    let host = MockHost::install();
    host.open_editor(
        "/project/a.ts",
        "typescript",
        "const a = 1;\n",
        &[(0, 0, 0, 0)],
    );
    let err = TurboConsoleLog
        .run_command("unknown-cmd", &host.invocation(), None)
        .unwrap_err();
    assert!(matches!(err, Error::NotFound(_)));
}
