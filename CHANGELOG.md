# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 与
[语义化版本](https://semver.org/lang/zh-CN/)。

> 条目一行说清「改了什么」，一条一事，单条不超过 150 字符（CI 断言）。取舍只在非显而易见时
> 在条目末尾用「（理由：…）」附**一句话**，多数条目不带理由；不写破折号插入语与推导叙事。
> 小决策的留痕在此，重大决策走 `.agents/adr/`。

## [Unreleased]

### Added

- ROADMAP #12 用户设置：顶层菜单「设置 → 首选项…」打开独立设置窗口，可改保存目录、全局快捷键、导出复制开关与开机自启（理由：见 ADR-0010）
- 新增 `src/settings/`：JSON 读写 `%APPDATA%\litecapper\settings.json`，缺字段补默认、损坏回退默认并在状态栏提示
- 全局快捷键支持按键录制与运行中热替换；先注册新键成功再退旧键，失败保留旧键且不落盘，托盘提示同步新键
- 开机自启写入当前用户注册表 Run 项（Windows），启动时按设置幂等同步；保存目录可选原生文件夹对话框或手填
- 导出按设置改写 PNG 保存目录，关闭复制时只写 PNG；`export_both` 接收 `ExportOptions`，export 规格新增验收用例 AC-11～AC-13
- ROADMAP #11 贴图窗口：主窗口与标注工具栏新增「贴图」，生成无边框置顶窗口，支持拖动、滚轮缩放保持宽高比与右上角关闭
- 新增 `src/pin/`（`PinView` 缩放几何）与 `src/app/pin_flow.rs`（`PinManager` 多贴图独立状态），贴图窗口物理尺寸随倍率等比变化（理由：1:1 时像素与来源帧一致）
- ROADMAP #10 标注增强：新增马赛克、模糊、序号标注与「选择 / 删除选中」；选中高亮只显示在预览层，不进导出图
- 马赛克/模糊按标注顺序就地作用于合成位图，框外像素不变；序号按当前最大编号 + 1 分配，删除或撤销不重排已有编号（理由：避免编号跳变）
- ROADMAP #9 窗口选择截图：主窗口新增「窗口截图」，冻结桌面遮罩上悬停高亮最上层窗口，点击从冻结帧裁剪窗口可见区域，Esc 取消不产生图像（理由：见 ADR-0009）
- `capture` 模块新增 `list_windows` 与 `src/capture/window.rs` 窗口交集裁剪、物理点命中测试；`region` 新增物理/逻辑反向换算辅助供遮罩高亮复用
- 新增 `tests/window.rs` 纯逻辑测试与 Windows 窗口枚举验收；非 Windows 枚举窗口明确返回不支持
- 核心模块规格化升 baseline：`region` / `capture` / `export` / `stitch` 四份规格与验收用例映射，探索日志归档到 `logs/archive/`
- 记录性能基线：全屏捕获、热键到遮罩延迟、空闲 CPU 与 RSS（2520×1680 @175%）
- 补充 `docs/README.md` 使用者说明：安装运行、各功能操作、导出位置与托盘快捷键
- ROADMAP #8 关于界面：顶层「帮助」菜单打开关于窗口，显示 `AboutSlint` 署名与项目许可证全文（理由：Slint 署名协议要求）
- `src/app/about.rs` 嵌入仓库 `LICENSE` 全文与 `Cargo.toml` 版本号，新增 `tests/about.rs` 校验许可证内容
- ROADMAP #7 长截图：`src/stitch/` 行哈希找相邻帧重叠并只追底行，吸顶元素只出现一次；`src/app/scroll_flow.rs` 编排滚动抓帧
- 长截图复用 `RegionOverlay` 拖选区域，Windows 用 `windows-sys` 向选区中心窗口投递滚轮消息（不移动光标）；期间隐藏主窗口，完成后置前恢复并自动导出 PNG/剪贴板
- 新增「长截图」按钮与 `tests/stitch.rs`、`tests/scroll.rs` 纯逻辑测试（理由：见 ADR-0008）
- ROADMAP #6 全局快捷键与托盘常驻：`src/platform/` 封装 Windows 托盘图标与 `Ctrl+Alt+S` 全局快捷键，非 Windows 明确返回不支持
- 主窗口关闭后进程驻留托盘，左键托盘或菜单「显示主窗口」恢复窗口，菜单「退出」结束进程（理由：见 ADR-0007）
- 托盘与快捷键事件经后台线程接收并回到 UI 线程；全局快捷键直接进入区域截图
- ROADMAP #5 标注：`Annotation` 模型、`AnnotationModel` 快照式撤销/重做、工具注册表与 `tiny-skia` CPU 渲染（预览与导出共用）
- 标注编辑窗口：矩形/箭头/文字标注、撤销/重做、导出合成帧；`src/annotate/geometry.rs` 处理画布留黑边与高 DPI 换算
- 文字标注用 `cosmic-text` 做系统字体发现与排版（理由：中文回退与跨平台可测，见 ADR-0006）
- ROADMAP #4 导出：`ExportTarget` trait + `PngTarget`/`ClipboardTarget`，最近帧存 `LatestFrame`，点「导出」在工作线程写 PNG 并复制剪贴板（理由：编码不阻塞 UI）
- 导出固定目录与时间戳命名（`src/export/naming.rs`），PNG 与剪贴板往返验收测试
- ROADMAP #3 区域截图：`Selection::to_region` 集中做拖动归一化、DPI 换算与越界裁剪（理由：换算只在 region/，UI 不自行算）
- `CaptureBackend::capture_region` 与 `RegionOverlay` 全屏遮罩；Esc 取消走 `RegionOutcome::Cancelled`，不产生图像
- 区域选区纯逻辑测试与 Windows 真实区域抓帧验收（帧尺寸等于选区物理尺寸）
- ROADMAP #2 全屏截图：`CaptureBackend` trait + `Frame`（RGBA8 物理像素），Windows 用 `xcap` 0.10.1 抓主屏
- 抓屏在工作线程执行，经 epoch 丢弃过期结果，UI 经 `status` 回报尺寸（理由：Linux 不引入 xcap 系统库依赖链，仅保留编译与纯逻辑测试）
- 集成测试：跨平台抓屏流程纯逻辑测试 + Windows 真实验收测试（帧尺寸等于主屏物理分辨率）
- CI 新增 `test-windows` job（windows-2022），在有图形会话的 runner 上跑真实抓屏验收
- Rust + Slint 项目骨架：`MainWindow` 主窗口、`capture()` 回调与 `status` 提示，依赖见 `Cargo.toml`
- Slint 主窗口设置 360×260 默认尺寸；骨架验收通过：启动出现 `Litecapper` 主窗口，点「截图」后状态由「就绪」变为「截图功能尚未实现」
- 项目许可证定为 PolyForm Noncommercial 1.0.0（禁止商业使用与转售）；Slint 选 Royalty-free 2.0 署名协议（理由：禁止二次打包售卖）
- 新增 ADR-0003/0004/0005：单进程分层、截图后端与平台范围（Windows 优先、xcap 先行）、标注渲染（tiny-skia）
- 架构文档补充技术选型索引表：已定项（Slint、xcap、tiny-skia、平台范围）与待定项（文字、剪贴板、错误处理）

### Changed

- 贴图滚轮缩放改为按滚动量连续缩放（每格 5%）并保持窗口左上角固定（理由：连续缩放更平滑且避免移动窗口抖动）
- README 功能列表更新为已实现能力，补上长截图与关于界面
- Slint 界面定义由 `ui/` 移至 `src/ui/`；新增 `docs/` 使用者文档目录

### Fixed

- 修复托盘注册校验误用固定内部 ID 导致图标被释放的问题：改用 `tray-icon` 公开 API 校验并保留系统错误；失败时回退为关窗退出，快捷键冲突只提示
- 修复贴图窗口尺寸固定为 320×240 且滚轮缩放只改变黑边的问题：移除 `PinWindow` 根节点固定宽高，窗口与图像随缩放等比变化
- 修复全屏贴图初始位置越界导致关闭按钮不可见的问题：按主屏工作区限制初始与多贴图错位位置，确保关闭按钮在屏幕内
- 区域截图与标注贴图默认出现在原选区位置附近并钳制在屏幕内（理由：避免区域贴图固定落在屏幕左上角）
- 修复新建选区遮罩在首次鼠标移动前按下时选区起点落到屏幕左上角的问题：等待首个真实移动事件后再开始选区
- 标注矩形描边改画在拖动范围内侧，松开鼠标后外沿与橡皮筋预览一致；首次文字/序号标注不再等待系统字体发现
- 加速标注预览与导出：dev 配置开启优化（`opt-level = 2`）、alpha=255 像素直通拷贝、启动时后台预热字体系统（理由：消除默认 `cargo run` 下的 1–5 秒卡顿）
- 修复窗口截图两处问题：悬停高亮改用 `pointer-event` 的移动事件（`TouchArea.moved` 只在按住时触发）；枚举排除 `WS_EX_TOOLWINDOW` 与桌面/任务栏外壳窗口，点击空白不再误截全屏
- 导出目录改用系统 Known Folder 解析「图片」目录并保留旧路径回退，导出状态明确显示 PNG 完整保存路径（理由：OneDrive 重定向时用户「图片」目录与 `%USERPROFILE%\Pictures` 不一致）
- 修复区域/长截图遮罩闪黑：移除遮罩 `always-on-top`，显示前设物理几何并用 DWM cloak 隐藏首帧
- 区域截图遮罩改为显示冻结桌面底图，确认后从冻结帧裁剪选区（理由：消除全屏黑屏与隐藏遮罩后再抓屏的竞态）
- 标注拖拽预览与最终标注一致：粗细按显示比例换算、箭头预览含箭头头部，松开鼠标后保持预览直到合成图就绪（理由：消除闪烁与粗细/形状突变）

### Removed

-
