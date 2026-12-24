# 架构与代码约定

> 项目：litecapper。本文件说明「代码怎么组织」；
> 「什么时候算完成」见 [definition-of-done.md](definition-of-done.md)。

## 1. 目录结构

| 路径 | 用途 |
|---|---|
| `src/` | 源码（入口与业务逻辑）；按领域模块组织：`app/`（状态机与流程编排）、`capture/`、`region/`、`annotate/`、`export/`、`pin/`、`platform/`、`settings/`、`stitch/`。`src/lib.rs` 暴露模块供测试使用，`src/main.rs` 只声明入口并委托 `src/shell/` |
| `src/shell/` | **仅二进制 crate** 的桌面 UI 壳：Slint 窗口创建、属性发布、回调接线与预览/导出任务编制；按窗口与会话生命周期组织，由 `main.rs` 的 `mod shell;` 引入，不进入 `lib.rs` |
| `src/ui/` | Slint 界面定义（`*.slint`）；`main.slint` 只聚合导出，窗口、公共控件、窗口内子组件与共享数据类型按职责分文件；窗口只保留自身状态、布局与事件路由，跨窗口重复的预览/输入拆为子组件；`build.rs` 仍编译该入口并生成 Rust 绑定（`slint::include_modules!()`） |
| `tests/` | 测试 |
| `examples/` | 非产品示例；`perf_baseline.rs` 是 ROADMAP #27 的 release 性能与分配测量入口，不链接进应用二进制 |
| `benchmarks/` | 自动生成的测量报告快照；`baseline-27.md` 记录环境、原始汇总与统计口径，同机前后对照用 `scripts/perf-baseline.sh` 重跑 |
| `docs/` | **只放使用者文档**（安装、使用、教程），入口 `docs/README.md`；工程文档不进这里 |
| `.agents/` | 工程协作文档：流程 / 规格 / 架构 / 配置 / 完成定义 / 发版 / ADR / 扩展点 / skill，AI 与人共读 |
| `.agents/specs/` | 模块规格（应然契约），状态写在文件头部；没有文件的模块即 `vibe` |
| `.agents/ROADMAP-archive.md` | 已归档的 ROADMAP 历史功能条目，按需创建；移动而非删除 |
| `.agents/skills/` | 可复用的 AI skill，按需自建（契约见 `skills/README.md`） |
| `logs/` | 探索日志（`vibe` 阶段逐轮记录）；`logs/archive/` 放归档，由脚本创建 |
| `scripts/` | 辅助脚本：check-all / check-fast / check-ready / spec-draft / log-archive / context-budget / perf-baseline（release 基线，不是 CI 门禁） |

两个目录的边界只有一条判据：**不读它，AI 会做错事吗？** 会 → `.agents/`；不会 → `docs`。
配置与钩子目录（`.githooks/`、`.github/workflows/`）见 [`configuration.md`](configuration.md) §3。

技术栈：Rust（edition 2024）+ Slint（`Cargo.toml` 声明 `slint` / `slint-build` 版本）。
`src/ui/` 只声明界面、属性与回调；界面不直接做业务运算。`src/shell/` 是二进制私有的 Slint 外壳，只负责把回调翻译成领域/app 调用并发布属性；纯规则继续下沉到 `src/app/` 或领域模块。

### 技术选型

详细决策、理由与被否决方案见对应 ADR；实际引入的版本以 `Cargo.toml` / `Cargo.lock` 为准，引入时同步登记 `THIRD-PARTY.md`。

| 关注点 | 选型 | 状态 | 依据 |
|---|---|---|---|
| 界面 | Slint 1.19（`AboutSlint` 署名，见 ROADMAP #8） | 已引入 | ADR-0003 |
| 截图后端 | `xcap` 0.10.1，经 `CaptureBackend` trait 访问（仅 `cfg(windows)` 编译） | 已引入（ROADMAP #2） | ADR-0004 |
| 平台范围 | Windows 优先；Linux 仅保留编译与纯逻辑测试 | 已定 | ADR-0004 |
| 图像缓冲 | `image` crate（仅 `png` feature），统一 RGBA8 物理像素 | 已引入（ROADMAP #4） | ADR-0004 |
| 标注渲染 | `tiny-skia` 0.12.0，独立数据模型 + CPU 光栅化 | 已引入（ROADMAP #5） | ADR-0005 |
| 文字标注 | `cosmic-text` 0.19，系统字体发现 + 排版 + 字形光栅化 | 已引入（ROADMAP #5） | ADR-0006 |
| 剪贴板 | `arboard`（仅 `cfg(windows)`），非 Windows 用 stub | 已引入（ROADMAP #4） | ADR-0004 |
| 全局快捷键 / 托盘 | `global-hotkey` 0.11 + `windows-sys` 原生 Win32 托盘（仅 `cfg(windows)`），非 Windows 用 stub | 已引入（ROADMAP #6） | ADR-0007、ADR-0011 |
| 长截图拼接 | `src/stitch/` 行哈希匹配重叠 + 只追底行，Windows 用 `windows-sys` 向选区中心窗口投递滚轮消息 | 已引入（ROADMAP #7） | ADR-0008 |
| 用户设置存储 | `serde` + `serde_json`，JSON 文件 `%APPDATA%\litecapper\settings.json` | 已引入（ROADMAP #12） | ADR-0010 |
| 错误处理 | `thiserror`（候选），模块内类型化错误 | 实现错误处理时选定 | 未决策 |

## 2. 分层与依赖方向

- 依赖方向单向：入口 → 业务逻辑 → 基础设施；底层不得反向依赖上层。
- 纯逻辑与 I/O 分离，便于单元测试（参考示例中把纯函数抽出的做法）。
- 搭建时把分层 / 依赖方向做成可检查的门禁（按技术栈选型实现，接入 CI），让违规在 PR 阶段暴露。
- `tests/architecture.rs` 自动断言：库和领域源码不出现 Slint 或 `shell` 引用；`src/shell/**` 不使用 `use super::*` / `use crate::*` 通配导入。
- 本项目已定：单进程、单 crate（[ADR-0003](adr/0003-single-process-layered-architecture.md)）。依赖方向 `ui / shell（仅二进制）→ app → 领域模块（capture / region / annotate / export / pin / settings）→ platform`；`lib` 与领域模块不依赖 Slint 类型或窗口句柄，`shell` 不反向被 `app` 引用。
- 线程模型：主线程只跑 Slint 事件循环；抓屏、PNG 编码、拼接在工作线程执行，结果经通道送回后用 `slint::invoke_from_event_loop` 更新属性。异步回调携带 `epoch` 或请求编号，过期结果丢弃。
- 后台输出由 `capture_flow::OutputGate` 独占忙碌槽，并由 `shell::output::OutputTask` 统一认领快照、后台执行和事件循环回传：主窗口导出、遮罩与编辑器共用同一骨架，复制/保存的昂贵 I/O 留在工作线程，贴图仅在 UI 线程建窗；渲染后与写剪贴板/PNG 前检查令牌，取消后旧任务不提交也不能清掉新任务的忙碌状态。
- 帧所有权：截图生成后视为只读；最近帧、标注会话、遮罩冻结槽、预览/输出任务与贴图共享 `Arc<Frame>`，不沿流程深拷贝像素。只有生成新像素（裁剪、渲染、拼接）或上传到 Slint 图像时才分配缓冲。
- 抓屏后端只经 `CaptureBackend` trait 访问（[ADR-0004](adr/0004-capture-backend.md)），坐标对外一律物理像素，逻辑/物理换算集中在 `region/`；平台差异用 `#[cfg(...)]` 收在 `platform/` 与 `capture/`。
- 标注模型与渲染独立于界面（[ADR-0005](adr/0005-annotation-render.md)），预览与导出共用同一标注绘制规则，撤销/重做作用在模型层。

## 3. 错误处理

- 不吞异常 / 错误；错误信息须包含足够定位上下文。
- Rust 约定：可恢复的失败用 `Result` 逐层返回；不做与错误无关的业务逻辑里 `unwrap()`，只在启动期（创建窗口、运行事件循环）允许 `expect("中文说明")`。
- 面向用户的失败（截图失败、保存失败等）写到主窗口的 `status` 属性，不静默失败；需要排查细节时同时输出 `eprintln!` 一行上下文。
- 不引入统一错误码表；要分类时先在三处以上重复出现再抽公共错误类型。

## 4. 日志

- 使用统一日志入口与级别（debug / info / warn / error）；禁止用裸打印做长期日志。
- 统一入口是 `litecapper::diagnostics` 的 `debug`/`info`/`warn`/`error`，直接写 stderr；默认只输出 warn、error，排查时用 `LITECAPPER_LOG=debug|info|warn|error|off` 调整，非法值回退默认。
- 诊断接口只接收静态操作码与结果码，不接收格式化消息、错误载荷或路径；后台结果向界面事件循环投递失败记 `event_loop_unavailable`，共享状态锁中毒记 `state_poisoned` 并保持拒绝使用损坏状态的降级。正常取消、可选查找未命中不记日志。
- 日志中不得输出密钥或个人信息。

## 5. 依赖引入规则

- 新增依赖前先确认标准库无法满足；优先轻量、维护活跃的库。
- 新增依赖须在提交 / PR 说明理由，避免为小功能引入重依赖。
- 每个直接依赖须在 `../THIRD-PARTY.md` 登记许可证（SPDX 标识）、用途与是否随分发，作为合规审计的单一事实源。
- 依赖漏洞告警与版本升级的开关、响应约定见 `configuration.md` §5；评估漏洞影响时查 `../THIRD-PARTY.md` 的「是否随分发」列。

## 6. 密钥管理

- 密钥 / token / 私钥一律用环境变量或仓库外文件；`.env` 不入库。
- 提供 `.env.example` 作为占位示例。

## 7. 参考实现索引

同一类能力必须长得像。**加新模块前先在本表找同类**，照参考实现的骨架写；找不到同类才新增一行。
`scripts/check-fast.sh` 会提示 `src/` 下未登记的模块 —— 它只判「有没有登记」，像不像要人看。

| 能力域 | 模块 | 参考实现 | 照它写的部分 | 不要重复实现 |
|---|---|---|---|---|
| 入口与界面接线 | main | `src/main/`（当前为单文件 `src/main.rs`）、`src/shell/mod.rs` 与 `src/shell/` 的窗口/会话宿主（[ADR-0013](adr/0013-ui-shell-decomposition.md)） | `main.rs` 只声明入口；`shell::run` 做装配和平台事件；每个窗口/会话由 host/runtime 持有状态，回调只捕获 `Weak` 视图与显式句柄 | 把功能判断与线程调度堆进入口；在 lib 引入 Slint；用强 `Rc` 视图写进被视图回调捕获的状态导致引用环 |
| 库入口 | lib | `src/lib.rs` | 暴露领域模块供二进制与集成测试使用，`main.rs` 只声明入口，回调接线在 `shell` | 把业务逻辑写进 `main.rs` 导致测试无法引用 |
| 应用编排 | app | `src/app/`（`capture_flow.rs` / `annotate_flow.rs` / `annotation_controls.rs` / `gesture_flow.rs` / `capture_workspace.rs` / `scroll_flow.rs` / `pin_flow.rs`） | 抓屏、标注、贴图与长截图会话编排：epoch 编号 + 结果绑定，纯逻辑可单测；`RegionDraft` 以共享冻结帧和可逆操作历史统一选区与标注；`annotation_controls` 是两个标注窗口共用的工具/样式命令与唯一笔画缓冲，Rust 发布视图坐标供 Slint 只读绘制（ADR-0012）；`gesture_flow` 统一拖动/箭头预览几何、聚光候选提交、自由画笔与文字生命周期及失效清理，通过 `GestureTarget` 让独立会话直接提交、草稿记录可逆历史 | 在 UI 回调里直接抓屏或改标注模型；跳过 epoch 让过期结果覆盖最新状态；在 Slint 保存第二份自由画笔轨迹或各窗口自行实现索引回退 |
| 贴图窗口 | pin | `src/pin/`（`PinView` 缩放与初始定位几何）与 `src/app/pin_flow.rs`（`PinManager` 多贴图状态） | 纯逻辑保存每张贴图的共享来源帧、缩放倍率与屏幕内错位位置、按 id 独立操作；初始位置跟随来源帧屏幕原点，区域贴图贴近原选区，UI 只按 id 维护无边框置顶窗口 | 在 Slint 里维护缩放状态或在 UI 回调里复制多份贴图帧 |
| 标注 | annotate | `src/annotate/`（`Annotation`/`AnnotationModel` + `render`/`render_in_region` + `tools` + `geometry` + `arrow` + `text`） | 独立数据模型、场景层记录可逆命令历史、预览与导出共用标注绘制规则、画布坐标换算纯函数；`arrow::geometry` 是箭头轴、头、倒钩与楔形的唯一几何来源，`preview_geometry` 从同一几何发布视图坐标，Slint `ArrowPreview` 仅按点绘制；`render_in_region` 在不透明底图上按相关标注依赖规划局部子画布，效果、跨界描边、文字与序号在子画布按原顺序合成再裁回选区，结果与整帧裁剪逐像素一致；仅半透明底或无法证明安全的输入回退整帧（ADR-0012） | 在 Slint 里维护标注模型、自行推导箭头头长或翼点，或自行绘制导出图；对模糊、马赛克、聚光灯或跨界描边丢弃邻域/相位信息后局部重算；把逻辑/物理换算写进回调 |
| 冻结帧取色 | picker | `src/picker/mod.rs`（`sample_pixel` / `magnify` / `format_*` / `place_magnifier`） | 只读原始 RGBA、最近邻复制、纯函数格式与避让；设备像素格按缩放取整后 1:1 显示 | 对合成预览取样、让 Slint 插值颜色、在鼠标移动时调用标注渲染 |
| 平台能力 | platform | `src/platform/`（`PlatformEvent` + Windows 实现 + 非 Windows stub + `tray.rs` 原生托盘 + `ScrollInput` + `hotkey.rs` 规格归一化 + `autostart.rs` / `folder.rs`） | 平台分支收在 `#[cfg]` 子模块、事件回调不依赖 Slint、纯映射与快捷键规格放跨平台函数、托盘窗口与菜单封装在 `tray.rs`、注册表与对话框经 `windows-sys` | 在 `main.rs` 直接调平台 crate；把平台分支散落到领域模块；在业务代码里拼快捷键字符串或直接写注册表；再引入吞掉注册失败的托盘封装 |
| 用户设置 | settings | `src/settings/mod.rs`（`Settings` + JSON 读写与回退 + 路径解析） | 字段带默认值的 JSON 配置、缺字段补默认、损坏回退默认并带提示文案、先写临时文件再替换、路径解析纯函数注入环境变量 | 在 UI 回调里直接读写配置文件或把默认值散落多处 |
| 长截图拼接 | stitch | `src/stitch/`（`Stitcher` + `find_scroll_offset` + `stitch_frames`） | 行哈希找相邻帧重叠、只追底行去重、错误类型化、纯函数可测；累计缓冲尾部即上一帧并缓存其行哈希，借用推入不克隆新帧 | 在 UI 线程做全帧比较或拼接；为比较另存完整上一帧或每轮重算两帧哈希；把重叠判定写进回调 |
| 抓屏后端接入 | capture | `src/capture/`（`CaptureBackend` trait + `Frame` + `XcapBackend` + `window.rs` 窗口命中/裁剪） | trait 定义后端接缝、平台实现收在 `#[cfg]` 子模块、`Frame` 统一 RGBA8 物理像素、窗口边界与命中用纯函数 | 在业务代码里直接调 `xcap`；把平台分支散落到领域模块 |
| 选区与坐标换算 | region | `src/region/geometry.rs`（`Selection` / `Region` / `ResizeHandle` / `resize_region` / `logical_to_pixel_index`） | 纯函数做反向拖动归一化、八向物理调整与最小尺寸、越界裁剪、零面积拒绝、像素命中；UI 只传逻辑指针 | 在 Slint 或回调里临时算逻辑/物理换算；用浮点逻辑宽高限制最小物理像素；把拖选归一化散落到 main.rs |
| 导出 | export | `src/export/`（`ExportTarget` trait + `PngTarget`/`ClipboardTarget` + `naming`） | 目标实现 trait、编码与剪贴板写入在工作线程、命名路径放纯函数 | 在 UI 线程编码 PNG；把保存路径写死在 main.rs |

维护约定：

- 某个能力域有第二个实现时，必须在「不要重复实现」列写清**抽到哪里**，否则下次还会各写一套。
- 参考实现换掉时，同一次改动里更新本表，不然索引指向死代码。

## 8. 腐化信号与重构触发

出现下列任一信号，视为腐化开始：先评估重构；确不重构的，记一条 ADR 写明理由。

- 出现跨层调用 / 反向依赖（违反 §2）
- 同一逻辑出现在三处及以上
- 函数或文件长到职责边界模糊（需要滚动才能看清它管什么）
- 测试与实现脱节：测试失败已无法定位问题

重构走正常工作流（ROADMAP 立项或随 bugfix 进行），不单开流程。

## 9. 性能目标（ADR-0003）

- 热键触发 → 遮罩首帧可见（4K、175% DPI）：P95 < 150 ms
- 全屏截图捕获（不含保存编码）：< 100 ms
- 空闲常驻（托盘 + 快捷键）：CPU < 1%，记录 RSS 基线
- 保存 PNG 不阻塞 UI 线程；抓屏到显示之间不做编码与多余拷贝

指标在实现对应功能时写入 ROADMAP 验收或基准核对，不达标先修实现再扩展功能。

- 基线核对（2026-12-16，Windows 11，2520×1680 @175%）：全屏捕获 P95 50.9 ms（32 次）、热键到遮罩 P95 118.1 ms（29 次，自 UI 收到平台事件起算）、空闲 CPU 0.05%、RSS 437.4 MB；4K @175% 环境未覆盖，详见 `logs/2026-12-16-perf-01.md`。
