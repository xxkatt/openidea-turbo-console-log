# Turbo Console Log for OpenIDEA

A lightweight Rust/WASM plugin for OpenIDEA targeting JS / TS / Vue (`console.log`).

## Commands & Default Shortcuts

| Command | Default Shortcut | Description |
| --- | --- | --- |
| `Turbo Console Log: Insert Log` | `Alt+1` | Insert `console.log("🚀 ~ <fn> ~ <var>: ", <var>);` on the next line |
| `Turbo Console Log: Comment All Logs` | `Alt+Shift+C` | Comment out all `🚀 ~` console.log lines in the current file |
| `Turbo Console Log: Uncomment All Logs` | `Alt+Shift+U` | Uncomment all `🚀 ~` console.log lines in the current file |
| `Turbo Console Log: Delete All Logs` | `Alt+Shift+D` | Delete all `🚀 ~` console.log lines in the current file |

All commands are also available in the editor right-click menu under **Turbo Console Log** and in **Search Everywhere / Find Action**.

## Build & Test

```bash
# Run unit tests against the OpenIDEA SDK mock host
cargo test

# Build the WebAssembly component
cargo build --release --target wasm32-wasip2
mkdir -p dist
cp target/wasm32-wasip2/release/openidea_plugin_turbo_console_log.wasm dist/plugin.wasm
```

## Install in OpenIDEA

1. Open **Settings › Plugins**.
2. Click the gear icon (⚙) › **Install Plugin from Disk…**.
3. Select this project directory (containing `plugin.toml` and `dist/plugin.wasm`).
4. If `Alt+1` conflicts with an existing keymap action, customize it under **Settings › Keymap** by searching `Turbo Console Log`.
