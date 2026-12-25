# Turbo Console Log

面向 OpenIDEA 的轻量级多语言日志调试插件（Rust / WASM 实现），支持 **JavaScript / TypeScript / Vue / Python / Java / Go / Rust**。根据当前光标或选中变量，自动在合适的作用域与位置插入带上下文信息的日志语句，并支持一键注释、取消注释或删除当前文件中的所有插件日志。

## 支持语言与默认日志格式

| 语言 | 文件后缀 | 插入日志格式 | 注释与特殊处理 |
| --- | --- | --- | --- |
| **JS / TS / Vue** | `.js` `.jsx` `.ts` `.tsx` `.mjs` `.cjs` `.mts` `.cts` `.vue` | `console.log("🚀 ~ <fn> ~ <var>: ", <var>);` | `//` 与 `/* */`；仅处理 Vue `<script>` 区域 |
| **Python** | `.py` `.pyw` `.pyi` | `print("🚀 ~ <fn> ~ <var>:", <var>)` | `#` 注释；参数插桩自动跳过函数 docstring |
| **Java** | `.java` | `System.out.println("🚀 ~ <fn> ~ <var>: " + <var>);` | `//` 与 `/* */`；复合表达式自动补括号防 `+` 优先级问题 |
| **Go** | `.go` | `fmt.Println("🚀 ~ <fn> ~ <var>:", <var>)` | `//` 与 `/* */`；自动复用已有别名/点导入，缺失时补全 `import "fmt"` |
| **Rust** | `.rs` | `println!("🚀 ~ <fn> ~ <var>: {:?}", <var>);` | `//` 与嵌套 `/* */`；`println!` 隐式借用不移动所有权，隐式尾返回自动前插 |

未支持的文件类型（如 `.md`、`.json`、`.toml` 等）会静默跳过，不做任何修改。

## 功能与默认快捷键

| 命令（按键映射名称） | 默认快捷键（Win / macOS） | 功能说明 |
| --- | --- | --- |
| `Turbo Console Log: Insert Log` | `Alt+1` / `Option+1` | 在合适位置插入带 `🚀 ~` 上下文前缀的语言原生日志语句 |
| `Turbo Console Log: Delete All Logs` | `Alt+2` / `Option+2` | 删除当前文件中所有由本插件插入的 `🚀 ~` 日志语句 |
| `Turbo Console Log: Comment All Logs` | `Alt+Shift+1` / `Option+Shift+1` | 注释当前文件中所有由本插件插入的 `🚀 ~` 日志语句 |
| `Turbo Console Log: Uncomment All Logs` | `Alt+Shift+2` / `Option+Shift+2` | 取消注释当前文件中所有由本插件插入的 `🚀 ~` 日志语句 |

以上命令同样支持在编辑器右键菜单的 **Turbo Console Log** 子菜单，以及 **随处搜索 / 查找操作** 中调用。

### Windows 快捷键冲突说明

在 Windows 的默认按键映射中，`Alt+1`、`Alt+2` 通常已被 IDE 绑定为「项目」等工具窗口的快捷键（macOS 下工具窗口默认为 `⌘+1` / `⌘+2`，一般不会冲突）。

如果遇到快捷键冲突，请手动修改插件快捷键：

1. 打开 **设置 › 按键映射**。
2. 在搜索框中输入 `Turbo Console Log`。
3. 右键对应的命令（例如 `Turbo Console Log: Insert Log`），修改为不冲突的快捷键组合（如 `Ctrl+Alt+L`、`Ctrl+Alt+1` 等）。

## 在 OpenIDEA 中安装

1. 打开 **设置 › 插件**。
2. 点击右上角齿轮图标（⚙）› **从磁盘安装插件…**。
3. 选择打包好的 `.oiplugin` 文件（或包含 `plugin.toml` 和 `dist/plugin.wasm` 的项目目录）。

## 本地构建与测试

```bash
# 运行集成测试
cargo test

# 构建并校验 WebAssembly 插件
openidea-plugin build
openidea-plugin check .
```
