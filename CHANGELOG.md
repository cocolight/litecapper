# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 与
[语义化版本](https://semver.org/lang/zh-CN/)。

> 条目一行说清「改了什么」，一条一事，单条不超过 150 字符（CI 断言）。取舍只在非显而易见时
> 在条目末尾用「（理由：…）」附**一句话**，多数条目不带理由；不写破折号插入语与推导叙事。
> 小决策的留痕在此，重大决策走 `.agents/adr/`。

## [Unreleased]

### Added

- Rust + Slint 项目骨架：`MainWindow` 主窗口、`capture()` 回调与 `status` 提示，依赖见 `Cargo.toml`
- Slint 主窗口设置 360×260 默认尺寸；骨架验收通过：启动出现 `Litecapper` 主窗口，点「截图」后状态由「就绪」变为「截图功能尚未实现」
- 项目许可证定为 PolyForm Noncommercial 1.0.0（禁止商业使用与转售）；Slint 选 Royalty-free 2.0 署名协议（理由：禁止二次打包售卖）

### Changed

- Slint 界面定义由 `ui/` 移至 `src/ui/`；新增 `docs/` 使用者文档目录

### Fixed

-

### Removed

-
