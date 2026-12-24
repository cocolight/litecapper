# 第三方依赖许可证记录（THIRD-PARTY）

本文件记录本项目**直接引入的开源 / 第三方依赖**及其许可证，供合规审查使用。
新增依赖时**必须**在此登记一行（规则见 [`AGENTS.md`](AGENTS.md) §8 坐标表与 [`.agents/architecture.md`](.agents/architecture.md) §5）。

## 为什么需要

引入第三方工具 / 库时，其许可证（如 GPL、MIT、Apache-2.0）可能附带分发、署名、源码提供等义务。
本文件是这些义务的**单一事实源**，避免依赖信息散落在包管理器文件或 PR 描述里、难以审计。

## 登记规则

每引入一个直接依赖，追加一行（已登记的依赖不要删除；若移除请保留该行并标注状态）：

| 依赖 | 版本 | 许可证（SPDX） | 用途 | 是否随分发 | 备注 |
|------|------|----------------|------|-----------|------|
| slint | 1.19（`Cargo.toml` 声明；crates.io 当前最新 1.19.1） | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | 桌面 UI 运行时 | 是（静态链接进二进制） | **本项目选用 LicenseRef-Slint-Royalty-free-2.0**（署名方式）：分发前须在应用「关于」界面显示 `AboutSlint` 组件（从顶层菜单可进入），或在下载页展示 Slint 署名徽章；不得移除 Slint 的许可声明，不得单独再分发 Slint 本体。不使用 GPL-3.0-only 或商业许可；关于界面已落点（ROADMAP #8） |
| slint-build | 1.19（同上，随 `slint` 版本走） | 同上 | 构建期把 `src/ui/*.slint` 编译为 Rust 绑定 | 否（仅构建期） | 构建脚本 `build.rs` 依赖 |
| i-slint-backend-testing | 1.19.1（`Cargo.toml` dev-dependency 精确固定） | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | 自动测试的无窗口 Slint 后端，驱动生成的回调并隔离真实桌面 | 否（仅测试构建） | 不链接进应用二进制；随 `slint` 1.19.1 的测试接口，仅用于测试 |
| xcap | 0.10.1（`Cargo.toml` 固定次版本） | Apache-2.0 | Windows 主屏抓帧后端（`CaptureBackend` 实现） | 是（Windows 构建静态链接进二进制） | 仅在 `cfg(windows)` 依赖；Linux/其他平台不编译，避免引入其系统库与 git 依赖链（ADR-0004） |
| image | 0.25（`Cargo.toml` 声明，仅 `png` feature） | MIT OR Apache-2.0 | PNG 编码与回读（`src/export/png.rs`） | 是（静态链接进二进制） | `default-features = false, features = ["png"]`，避免拉入默认格式集；与 xcap 传递依赖同版本 |
| arboard | 3.7（`Cargo.toml` 声明） | MIT OR Apache-2.0 | Windows 剪贴板图像写入（`src/export/clipboard.rs`） | 是（Windows 构建静态链接进二进制） | 仅在 `cfg(windows)` 依赖；非 Windows 用返回"不支持"的 stub，不引入其系统库依赖链 |
| tiny-skia | 0.12（`Cargo.toml` 声明） | BSD-3-Clause | 标注矢量光栅化：矩形、箭头（`src/annotate/render.rs`） | 是（静态链接进二进制） | ADR-0005 已定选型；CPU 渲染，无窗口依赖 |
| cosmic-text | 0.19（`Cargo.toml` 声明） | MIT OR Apache-2.0 | 文字标注的系统字体发现、排版与字形光栅化（`src/annotate/text.rs`） | 是（静态链接进二进制） | ADR-0006；含 harfrust、fontdb、swash 等传递依赖 |
| serde | 1（`Cargo.toml` 声明，启用 `derive` feature） | MIT OR Apache-2.0 | 用户设置 `settings.json` 的序列化与反序列化（`src/settings/mod.rs`） | 是（静态链接进二进制） | ADR-0010；此前已作为传递依赖存在 |
| serde_json | 1（`Cargo.toml` 声明） | MIT OR Apache-2.0 | 用户设置 JSON 解析与输出（`src/settings/mod.rs`） | 是（静态链接进二进制） | ADR-0010；此前已作为传递依赖存在 |
| global-hotkey | 0.11（`Cargo.toml` 声明） | Apache-2.0 OR MIT | Windows 全局快捷键注册与事件（`src/platform/windows.rs`） | 是（Windows 构建静态链接进二进制） | 仅在 `cfg(windows)` 依赖；非 Windows 用返回"不支持"的 stub（ADR-0007） |
| windows-sys | 0.61（`Cargo.toml` 声明，启用 Foundation、UI_WindowsAndMessaging、Graphics_Dwm、Graphics_Gdi、UI_Shell、UI_Shell_Common、System_Com、System_LibraryLoader、System_Registry、UI_HiDpi feature） | MIT OR Apache-2.0 | 原生托盘与菜单、长截图滚轮投递与窗口置前（`src/platform/tray.rs`、`input.rs`）；文件夹选择框（`src/platform/folder.rs`）与开机自启（`src/platform/autostart.rs`） | 是（Windows 构建静态链接进二进制） | 仅在 `cfg(windows)` 依赖；已作为其他 crate 的传递依赖存在（ADR-0008、ADR-0010、ADR-0011） |
| raw-window-handle | 0.6（`Cargo.toml` 声明） | MIT OR Apache-2.0 | 取 Slint 主窗口 HWND 以在长截图结束后置前显示（`src/main.rs`） | 是（Windows 构建静态链接进二进制） | 仅在 `cfg(windows)` 依赖；已作为 slint/winit 传递依赖存在（ADR-0008） |

说明：

- **直接依赖**才登记；传递依赖由包管理器自动解析，不在此列。
- **许可证**填 SPDX 标识符（如 `MIT`、`Apache-2.0`、`GPL-3.0-only`），多个许可证用 `OR` / `AND` 连接。
- **是否随分发**决定合规义务强度：随二进制分发的（静态链接、固件打包、打包进镜像）义务最重，需重点核对"署名 / 源码提供 / 修改声明"；仅开发期依赖（构建工具、linter）一般不随产物分发，义务较轻，但仍建议登记。
- **版本**填当前生效的版本号；升级依赖时同步改这一行。登记与实际不符，审计时等于没登记。
- **漏洞响应**：收到依赖漏洞告警时先看「是否随分发」列，随分发的优先修复；修复与升级记入 `CHANGELOG.md`。开关与流程见 [`.agents/configuration.md`](.agents/configuration.md) §5。

## 与 LICENSE 的区别

`LICENSE` 是**本项目自身**的许可证（当前为 PolyForm Noncommercial 1.0.0，禁止商业使用与二次打包售卖）。本文件记录**本项目所依赖的第三方**许可证，二者不混。
