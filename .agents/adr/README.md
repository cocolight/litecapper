# 架构决策记录（ADR）

本目录记录项目的重要架构决策，供人与 AI 助手在改动前查阅。

## 约定

- 一个文件一个决策，命名 `NNNN-kebab-title.md`（四位递增序号）。
- 复制 `template.md` 起草新记录。
- 状态为「已接受」的记录**不得直接修改**；需要变更时新增一条 ADR，并在新旧记录中标注取代关系。
  `scripts/check-fast.sh` 断言：删除既有正文即红；状态行改成「被 ADR-XXXX 取代」或只新增行放行。
- 新增 / 更新 ADR 的提交类型用 `docs:`。

## 索引

| 编号 | 标题 | 状态 |
|------|------|------|
| [0001](0001-record-architecture-decisions.md) | 采用 ADR 记录架构决策 | 已接受 |
| [0002](0002-spec-draft-script.md) | 加入规格草稿生成脚本（只搬运事实） | 已接受 |
| [0003](0003-single-process-layered-architecture.md) | 采用单进程分层架构（Rust 核心 + Slint 薄视图） | 已接受 |
| [0004](0004-capture-backend.md) | 截图后端与平台范围（Windows 优先，xcap 先行） | 已接受 |
| [0005](0005-annotation-render.md) | 标注用独立数据模型与 CPU 光栅化（tiny-skia） | 已接受 |
| [0006](0006-text-rendering.md) | 文字标注渲染选型（cosmic-text） | 已接受 |
| [0007](0007-hotkey-tray.md) | 全局快捷键与托盘常驻选型（global-hotkey + tray-icon） | 托盘部分被 0011 取代 |
| [0008](0008-long-screenshot.md) | 长截图滚动抓帧与拼接方案 | 已接受 |
| [0009](0009-window-selection-capture.md) | 窗口选择截图采用冻结帧裁剪与边界命中 | 已接受 |
| [0010](0010-settings-storage-autostart.md) | 用户设置存储、快捷键热替换与开机自启方案 | 已接受 |
| [0011](0011-native-windows-tray.md) | 原生 Win32 托盘替代 tray-icon，补齐右键菜单与重试 | 已接受 |
| [0012](0012-draft-history-and-anchored-render.md) | 草稿级统一编辑历史与冻结帧坐标渲染 | 已接受 |
| [0013](0013-ui-shell-decomposition.md) | 拆分入口：二进制私有 UI 壳与显式窗口状态宿主 | 已接受 |
