# 用户设置存储、快捷键热替换与开机自启方案

- 状态：已接受
- 日期：2026-12-21
- 决策者：litecapper 维护者

## 背景

ROADMAP #12 要把保存目录、全局快捷键、默认导出行为与开机自启变成持久化用户设置。ADR-0007 当时以「当前无设置界面与配置存储」为由否决快捷键可配置，并记录快捷键暂不可配置；现在设置界面与配置存储纳入本次改动，需要重新选型。候选：

- JSON + `serde`/`serde_json`（MIT OR Apache-2.0，维护活跃，项目已有传递依赖）：字段增删与转义由库保证。
- 自写 `key=value` 文本解析：零新依赖，但转义、类型与扩展要自己维护。
- 开机自启用 `winreg` / `auto-launch` 或已有 `windows-sys` 注册表 API。
- 文件夹选择框用 `rfd` / `windows` crate 的 IFileDialog，或已有 `windows-sys` 的 `SHBrowseForFolderW`。

## 决策

1. 配置用 JSON 存于 `%APPDATA%\litecapper\settings.json`（非 Windows 为 `$XDG_CONFIG_HOME/litecapper/settings.json`，缺省 `$HOME/.config/...`），由 `src/settings/` 负责读写。新增 `serde`、`serde_json` 直接依赖并登记 `THIRD-PARTY.md`。
2. 损坏回退：JSON 无法解析或字段类型非法时整份回退默认值并在状态栏提示；仅快捷键文本非法时回退默认快捷键并保留其他字段；缺字段用默认值补齐。保存先写临时文件再替换，避免半截配置。
3. 快捷键规格用跨平台 `HotkeySpec`（`src/platform/hotkey.rs`，修饰键 + A-Z / 0-9 / F1-F12，至少含 Ctrl/Alt/Win 之一）；设置窗口经 Slint `FocusScope` 收键事件后在 Rust 侧归一化。Windows `Platform::change_hotkey` 先注册新键，成功后再反注册旧键并切换监听线程过滤的 id：新键失败保留旧键且不落盘，旧键事件立即失效。
4. 开机自启写当前用户注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `Litecapper` 值，数据为带引号的当前程序路径；只用 `windows-sys` 的注册表 API（新增 `Win32_System_Registry` feature），不引新 crate。启动时按设置值幂等同步一次，以修正程序路径变化。
5. 保存目录由文本框与「浏览…」按钮输入；Windows 用 `SHBrowseForFolderW`（已有 `windows-sys` 的 Shell/COM）弹原生文件夹选择框，非 Windows 仅保留文本框。
6. 导出按 `ExportOptions { save_dir, copy_to_clipboard }` 执行：`export_both` 的剪贴板结果改为 `Option`，关闭复制时不调用剪贴板目标；`export` 规格与验收用例同回合更新。
7. 设置界面为独立 `SettingsWindow`，从主窗口顶层菜单「设置 → 首选项…」进入；更改在点「保存」时生效并持久化。

## 后果

- 正面：设置项集中在一个模块与一个 JSON 文件；快捷键、自启失败都有明确文案且不会出现「配置写了新值、实际仍用旧值」；不新增平台 crate。
- 负面：按键录制依赖 Slint `KeyEvent.text` 对功能键/修饰键的约定编码，Slint 升级需回归映射测试；Shift+数字等产生符号文本的组合不纳入录制范围。
- 负面：`SHBrowseForFolderW` 是经典样式对话框；Win 键组合可能被系统保留而无法注册，注册失败时保留旧快捷键并提示。
- 负面：ADR-0007 中「快捷键与托盘做成用户可配置项」被否决的结论自本 ADR 起不再适用（托盘菜单项仍未配置化）。

## 备选方案

- 自写 `key=value` 文本配置：转义、类型与损坏定位都要自己维护，省下的只是一个轻依赖。
- `rfd` 或 `windows` crate 的 IFileDialog：为单一目录选择框新增依赖或引入重型绑定；经典 `SHBrowseForFolderW` 已满足需求。
- `winreg` / `auto-launch`：已有 `windows-sys` 加一个 feature 即可完成读写与删除。
- 快捷键文本输入框：交互需用户记格式并手敲，按键录制更直接，纯逻辑归一化仍可单测。
- 设置项内嵌主窗口：现有 360×440 主窗口已排满操作按钮，独立窗口不挤占主流程。
