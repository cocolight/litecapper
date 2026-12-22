# 全局快捷键与托盘常驻选型（global-hotkey + tray-icon）

- 状态：托盘部分被 ADR-0011 取代；其余已接受
- 日期：2026-12-16
- 决策者：litecapper 维护者

## 背景

ROADMAP #6 要求主窗口关闭后进程驻留托盘，且按全局快捷键无需切换窗口即可进入区域截图。架构文档此前把 `global-hotkey` / `tray-icon` 列为候选，未定选型与平台约束。

候选：

- `global-hotkey` 0.11 + `tray-icon` 0.28（均 MIT OR Apache-2.0，Tauri 生态，维护活跃）：纯 Rust，Windows 上直接使用 Win32 消息循环；Linux 端依赖 GTK/AppIndicator 系统库。
- `windows` crate 直接调 `RegisterHotKey` / `Shell_NotifyIconW`：控制力最强，但托盘消息、菜单与事件循环需全部手写，成本高。
- `winit` 的全局快捷键或第三方旧库：维护停滞或需要额外事件循环集成。

## 决策

1. 选用 **`global-hotkey = "0.11"`** 与 **`tray-icon = "0.28"`**，同步登记 `THIRD-PARTY.md`。
2. 两者只放在 `[target.'cfg(windows)'.dependencies]`；非 Windows 平台在 `src/platform/unsupported.rs` 返回 `PlatformError::Unsupported`，保持 Ubuntu CI 只编译纯逻辑、不引入 GTK 系统库。
3. 平台能力收在 `src/platform/`：对外只暴露 `PlatformEvent`（`ShowWindow` / `CaptureRegion` / `Quit`）与回调，不依赖 Slint 类型；Windows 实现在主线程创建托盘图标与快捷键管理器，后台线程阻塞接收事件通道，再由入口经 `slint::invoke_from_event_loop` 回到 UI 线程。
4. 默认全局快捷键 `Ctrl+Alt+S` 进入区域截图；托盘菜单先保留「显示主窗口」与「退出」，左键单击托盘图标显示主窗口。
5. 托盘创建成功时事件循环改用 `slint::run_event_loop_until_quit()`，主窗口关闭只隐藏窗口、进程驻留托盘，托盘「退出」调用 `slint::quit_event_loop()`；创建失败时在 status 提示原因并回退到原有 `app.run()`。
6. 托盘图标由代码生成 32×32 RGBA 圆点图案，不引入二进制资源文件。

## 后果

- 正面：快捷键与托盘生命周期由成熟库托管；事件回调与 Slint 解耦，平台分支集中在 `platform/`；Ubuntu CI 不受影响。
- 负面：Windows 上托盘与快捷键依赖主线程消息循环，事件需经后台通道转发到 UI 线程；Linux 暂不支持全局快捷键与托盘。
- 负面：快捷键暂不可配置，若被其他软件占用只能提示注册失败。

## 备选方案

| 方案 | 否决理由 |
|---|---|
| 直接调 Win32 `RegisterHotKey` / `Shell_NotifyIconW` | 托盘消息循环、右键菜单与图标资源需手写，维护成本高 |
| 引入 `winit` 直接接事件循环 | 与 Slint 自带 winit 后端重复，无法直接拿到其 EventLoopProxy |
| 非 Windows 也编译 tray-icon | 引入 GTK/AppIndicator 系统库，破坏 Linux 只跑纯逻辑测试的约定（ADR-0004） |
| 快捷键与托盘做成用户可配置项 | 当前无设置界面与配置存储，留到需要时再立项 |
