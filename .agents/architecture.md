# 架构与代码约定

> 项目：litecapper。本文件说明「代码怎么组织」；
> 「什么时候算完成」见 [definition-of-done.md](definition-of-done.md)。

## 1. 目录结构

| 路径 | 用途 |
|---|---|
| `src/` | 源码（入口与业务逻辑）；按领域模块组织：`app/`（状态机与流程编排）、`capture/`、`region/`、`annotate/`、`export/`、`pin/`、`platform/`、`settings/`、`stitch/`。`src/lib.rs` 暴露模块供测试使用，`src/main.rs` 只做入口与回调接线 |
| `src/ui/` | Slint 界面定义（`*.slint`），`build.rs` 在构建期调用 `slint-build` 生成 Rust 绑定（`slint::include_modules!()`） |
| `tests/` | 测试 |
| `docs/` | **只放使用者文档**（安装、使用、教程），入口 `docs/README.md`；工程文档不进这里 |
| `.agents/` | 工程协作文档：流程 / 规格 / 架构 / 配置 / 完成定义 / 发版 / ADR / 扩展点 / skill，AI 与人共读 |
| `.agents/specs/` | 模块规格（应然契约），状态写在文件头部；没有文件的模块即 `vibe` |
| `.agents/ROADMAP-archive.md` | 已归档的 ROADMAP 历史功能条目，按需创建；移动而非删除 |
| `.agents/skills/` | 可复用的 AI skill，按需自建（契约见 `skills/README.md`） |
| `logs/` | 探索日志（`vibe` 阶段逐轮记录）；`logs/archive/` 放归档，由脚本创建 |
| `scripts/` | 辅助脚本：check-all / check-fast / check-ready / spec-draft / log-archive / context-budget |

两个目录的边界只有一条判据：**不读它，AI 会做错事吗？** 会 → `.agents/`；不会 → `docs`。
配置与钩子目录（`.githooks/`、`.github/workflows/`）见 [`configuration.md`](configuration.md) §3。

技术栈：Rust（edition 2024）+ Slint（`Cargo.toml` 声明 `slint` / `slint-build` 版本）。
`src/ui/` 只声明界面、属性与回调；界面不直接做业务运算，逻辑经回调落到 `src/` 的 Rust 代码。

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
- 本项目已定：单进程、单 crate（[ADR-0003](adr/0003-single-process-layered-architecture.md)）。依赖方向 `ui → app → 领域模块（capture / region / annotate / export / pin / settings）→ platform`，领域模块不依赖 Slint 类型或窗口句柄。
- 线程模型：主线程只跑 Slint 事件循环；抓屏、PNG 编码、拼接在工作线程执行，结果经通道送回后用 `slint::invoke_from_event_loop` 更新属性。异步回调携带 `epoch` 或请求编号，过期结果丢弃。
- 抓屏后端只经 `CaptureBackend` trait 访问（[ADR-0004](adr/0004-capture-backend.md)），坐标对外一律物理像素，逻辑/物理换算集中在 `region/`；平台差异用 `#[cfg(...)]` 收在 `platform/` 与 `capture/`。
- 标注模型与渲染独立于界面（[ADR-0005](adr/0005-annotation-render.md)），预览与导出共用同一渲染器，撤销/重做作用在模型层。

## 3. 错误处理

- 不吞异常 / 错误；错误信息须包含足够定位上下文。
- Rust 约定：可恢复的失败用 `Result` 逐层返回；不做与错误无关的业务逻辑里 `unwrap()`，只在启动期（创建窗口、运行事件循环）允许 `expect("中文说明")`。
- 面向用户的失败（截图失败、保存失败等）写到主窗口的 `status` 属性，不静默失败；需要排查细节时同时输出 `eprintln!` 一行上下文。
- 不引入统一错误码表；要分类时先在三处以上重复出现再抽公共错误类型。

## 4. 日志

- 使用统一日志入口与级别（debug / info / warn / error）；禁止用裸打印做长期日志。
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
| 入口与界面接线 | main | `src/main/`（当前为单文件 `src/main.rs`）与 `src/ui/main.slint` | 创建 `MainWindow`、用 `as_weak` 注册回调、经 `status` 属性回报结果 | 每个功能都另起一个 `Window` 或自己建一套回调接线 |
| 库入口 | lib | `src/lib.rs` | 暴露领域模块供二进制与集成测试使用，`main.rs` 只做入口与接线 | 把业务逻辑写进 `main.rs` 导致测试无法引用 |
| 应用编排 | app | `src/app/`（`capture_flow.rs` / `annotate_flow.rs` / `capture_workspace.rs` / `scroll_flow.rs` / `pin_flow.rs`） | 抓屏、标注、贴图与长截图会话编排：epoch 编号 + 结果绑定，纯逻辑可单测；`RegionDraft` 以一份冻结帧和快照栈统一选区与标注历史（ADR-0012） | 在 UI 回调里直接抓屏或改标注模型；跳过 epoch 让过期结果覆盖最新状态；为草稿另建第二个撤销栈 |
| 贴图窗口 | pin | `src/pin/`（`PinView` 缩放与初始定位几何）与 `src/app/pin_flow.rs`（`PinManager` 多贴图状态） | 纯逻辑保存每张贴图的共享来源帧、缩放倍率与屏幕内错位位置、按 id 独立操作；初始位置跟随来源帧屏幕原点，区域贴图贴近原选区，UI 只按 id 维护无边框置顶窗口 | 在 Slint 里维护缩放状态或在 UI 回调里复制多份贴图帧 |
| 标注 | annotate | `src/annotate/`（`Annotation`/`AnnotationModel` + `render`/`render_in_region` + `tools` + `geometry` + `text`） | 独立数据模型、场景层记录历史、预览与导出共用渲染器、画布坐标换算纯函数；区域合成锚定完整冻结帧再裁剪（ADR-0012） | 在 Slint 里维护标注模型或自行绘制导出图；先裁底图再重算马赛克和模糊；把逻辑/物理换算写进回调 |
| 冻结帧取色 | picker | `src/picker/mod.rs`（`sample_pixel` / `magnify` / `format_*` / `place_magnifier`） | 只读原始 RGBA、最近邻复制、纯函数格式与避让；设备像素格按缩放取整后 1:1 显示 | 对合成预览取样、让 Slint 插值颜色、在鼠标移动时调用标注渲染 |
| 平台能力 | platform | `src/platform/`（`PlatformEvent` + Windows 实现 + 非 Windows stub + `tray.rs` 原生托盘 + `ScrollInput` + `hotkey.rs` 规格归一化 + `autostart.rs` / `folder.rs`） | 平台分支收在 `#[cfg]` 子模块、事件回调不依赖 Slint、纯映射与快捷键规格放跨平台函数、托盘窗口与菜单封装在 `tray.rs`、注册表与对话框经 `windows-sys` | 在 `main.rs` 直接调平台 crate；把平台分支散落到领域模块；在业务代码里拼快捷键字符串或直接写注册表；再引入吞掉注册失败的托盘封装 |
| 用户设置 | settings | `src/settings/mod.rs`（`Settings` + JSON 读写与回退 + 路径解析） | 字段带默认值的 JSON 配置、缺字段补默认、损坏回退默认并带提示文案、先写临时文件再替换、路径解析纯函数注入环境变量 | 在 UI 回调里直接读写配置文件或把默认值散落多处 |
| 长截图拼接 | stitch | `src/stitch/`（`Stitcher` + `find_scroll_offset` + `stitch_frames`） | 行哈希找相邻帧重叠、只追底行去重、错误类型化、纯函数可测 | 在 UI 线程做全帧比较或拼接；把重叠判定写进回调 |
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
