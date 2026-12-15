# litecapper 功能清单（ROADMAP）

> 状态取值：`planned` / `in-progress` / `done` / `dropped`。
> 「验收标准」须**可判定**（能被命令或明确检查验证），AI 助手据此判断功能是否完成。
> 「模块」写改动的落点（目录或一级域），多任务并行时按它切分工作面，互不重叠。
> 「阶段」写该模块当前所处阶段（`vibe` / `draft` / `baseline`），判定依据见 `.agents/workflow.md`；改状态时同回合改这里。
>
> **归档规则**：`done` / `dropped` 行累计约 20 条时，把最旧的移入 docs/archive/ 目录下的 `roadmap.md`
> （按需创建该目录；移动而非删除，历史可追溯）；本表保留未完成行与最近完成项。
> 归档不改写任何行的内容与验收标准。

| # | 功能 | 模块 | 阶段 | 分支 | 状态 | 依赖 | 验收标准 |
|---|------|------|------|------|------|------|----------|
| 1 | 应用骨架：主窗口启动与 `capture()` 回调接线 | `src/main.rs`、`src/ui/main.slint` | vibe | feature/app-shell | planned | - | `cargo build` 通过；启动后出现标题为 `Litecapper` 的主窗口，点「截图」按钮状态文字变化 |
| 2 | 全屏截图：捕获主屏全部像素 | `src/capture/` | vibe | feature/capture-fullscreen | planned | 1 | 触发全屏截图后得到一张宽高等于主屏分辨率（物理像素）的图像，`cargo test` 通过 |
| 3 | 区域截图：拖选矩形范围并只保留选区 | `src/region/`、`src/ui/` | vibe | feature/capture-region | planned | 2 | 拖选后输出图像尺寸等于选区像素尺寸；按 Esc 取消时不产生输出文件 |
| 4 | 导出：复制到剪贴板 / 保存为 PNG | `src/export/` | vibe | feature/export | planned | 2 | 复制后剪贴板可粘贴出同尺寸图像；保存后磁盘上的文件可被系统图片查看器打开且尺寸一致 |
| 5 | 标注：矩形、箭头、文字叠加到截图上 | `src/annotate/`、`src/ui/` | vibe | feature/annotate | planned | 3 | 添加标注并导出后，导出图在对应坐标的像素与未标注图不同；撤销一步后恢复原图像 |
| 6 | 全局快捷键与托盘常驻 | `src/platform/` | vibe | feature/hotkey-tray | planned | 1 | 主窗口关闭后进程驻留托盘；按全局快捷键无需切换窗口即可进入区域截图 |
