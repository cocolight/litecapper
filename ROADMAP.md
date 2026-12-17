# litecapper 功能清单（ROADMAP）

> 状态取值：`planned` / `in-progress` / `done` / `dropped`。
> 「验收标准」须**可判定**（能被命令或明确检查验证），AI 助手据此判断功能是否完成。
> 「模块」写改动的落点（目录或一级域），多任务并行时按它切分工作面，互不重叠。
> 「阶段」写该模块当前所处阶段（`vibe` / `draft` / `baseline`），判定依据见 `.agents/workflow.md`；改状态时同回合改这里。
>
> **归档规则**：`done` / `dropped` 行累计约 20 条时，把最旧的移入 `.agents/` 目录下的 `ROADMAP-archive.md`
> （按需创建该文件；移动而非删除，历史可追溯）；本表保留未完成行与最近完成项。
> 归档不改写任何行的内容与验收标准。

| # | 功能 | 模块 | 阶段 | 分支 | 状态 | 依赖 | 验收标准 |
|---|------|------|------|------|------|------|----------|
| 1 | 应用骨架：主窗口启动与 `capture()` 回调接线 | `src/main.rs`、`src/ui/main.slint` | vibe | feature/app-shell | done | - | `cargo build` 通过；启动后出现标题为 `Litecapper` 的主窗口，点「截图」按钮状态文字变化 |
| 2 | 全屏截图：捕获主屏全部像素 | `src/capture/` | baseline | feature/capture-fullscreen | done | 1 | 触发全屏截图后在内存得到一张宽高等于主屏物理分辨率的 RGBA8 图像；纯逻辑部分 `cargo test` 通过，真实抓屏在 Windows runner 上验收（CI 需先增加 Windows runner，见 ADR-0004） |
| 3 | 区域截图：拖选矩形范围并只保留选区 | `src/region/`、`src/ui/` | baseline | feature/capture-region | done | 2 | 拖选输出的内存图像宽高等于选区像素尺寸；按 Esc 取消时不产生图像（落盘与剪贴板属 #4 导出，不在本项验收） |
| 4 | 导出：复制到剪贴板 / 保存为 PNG | `src/export/` | baseline | feature/export | done | 2 | 复制后剪贴板可粘贴出同尺寸图像；保存后磁盘上的文件可被系统图片查看器打开且尺寸一致 |
| 5 | 标注：矩形、箭头、文字叠加到截图上 | `src/annotate/`、`src/ui/` | vibe | feature/annotate | done | 3 | 添加标注并导出后，导出图在对应坐标的像素与未标注图不同；撤销一步后恢复原图像 |
| 6 | 全局快捷键与托盘常驻 | `src/platform/` | vibe | feature/hotkey-tray | done | 1 | 主窗口关闭后进程驻留托盘；按全局快捷键无需切换窗口即可进入区域截图 |
| 7 | 长截图：滚动抓帧并拼接为一张长图 | `src/capture/`（抓帧扩展）、`src/stitch/`（新建） | baseline | feature/long-screenshot | done | 3 | 自动滚动抓帧后输出一张高度大于单屏的 PNG；相邻帧重叠区不重复，吸顶元素只出现一次 |
| 8 | 关于界面：显示 Slint 署名与项目许可证 | `src/ui/`、`src/app/` | vibe | feature/about | done | 1 | 顶层菜单可进入关于界面，可见 `AboutSlint` 署名与项目许可证全文入口 |
| 9 | 窗口选择截图：悬停高亮最上层窗口并点击截取 | `src/capture/`、`src/region/`、`src/ui/`、`src/main.rs` | baseline | - | done | 3 | 主窗口提供「窗口截图」；进入后悬停高亮最上层候选窗口，点击输出窗口与主屏交集的物理尺寸图像且像素与冻结帧一致；Esc 取消不产生图像，未命中窗口的点击不关闭遮罩；非 Windows 返回明确不支持 |
| 10 | 标注增强：马赛克/模糊、序号标注、选中并删除单个标注 | `src/annotate/`、`src/app/annotate_flow.rs`、`src/ui/main.slint` | vibe | - | done | 5 | 导出图中马赛克或模糊区域像素与底图不同且框外像素不变；添加两条序号标注后导出图可见 1、2；选中并删除一条标注只移除该条，撤销后逐像素恢复底图 |
