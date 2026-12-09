# Turbo Console Log for OpenIDEA

A lightweight Rust/WASM plugin for OpenIDEA targeting JS / TS / Vue (`console.log`).

## Commands & Default Shortcuts

| Command | Default Shortcut | Description |
| --- | --- | --- |
| `Turbo Console Log: Insert Log` | `Alt+1` | Insert `console.log("🚀 ~ <fn> ~ <var>: ", <var>);` at the right scope/line |
| `Turbo Console Log: Delete All Logs` | `Alt+2` | Delete all `🚀 ~` console.log statements in the current file |
| `Turbo Console Log: Comment All Logs` | `Alt+Shift+1` | Comment out all `🚀 ~` console.log statements in the current file |
| `Turbo Console Log: Uncomment All Logs` | `Alt+Shift+2` | Uncomment all `🚀 ~` console.log statements in the current file |

All commands are also available in the editor right-click menu under **Turbo Console Log** and in **Search Everywhere / Find Action**.

## Build & Test

```bash
# Run integration tests against the OpenIDEA SDK mock host
cargo test

# Build and validate the WebAssembly plugin
openidea-plugin build
openidea-plugin check .
```

## Install in OpenIDEA

1. Open **Settings › Plugins**.
2. Click the gear icon (⚙) › **Install Plugin from Disk…**.
3. Select the packaged `.oiplugin` file (or this project directory containing `plugin.toml` and `dist/plugin.wasm`).
4. If any shortcut conflicts with an existing keymap action, customize it under **Settings › Keymap** by searching `Turbo Console Log`.
