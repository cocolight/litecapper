# 截图后端与平台范围（Windows 优先，xcap 先行）

- 状态：已接受
- 日期：2026-12-15
- 决策者：litecapper 维护者

## 背景

ROADMAP 第 2 条「全屏截图」需要选择抓屏实现。候选有三类：

- `xcap` 0.10.1（Apache-2.0，2026-12 仍在更新）：跨平台截屏库，支持 Windows / Linux / macOS，覆盖显示器、窗口、区域。
- `windows-capture` 2.0.1（MIT）：基于 Windows Graphics Capture，Windows 专用，性能与窗口捕获能力强。
- 直接使用 `windows` crate 调 DXGI Desktop Duplication / GDI：控制力最强，代码量与平台适配成本最高。

同时平台范围未明确：当前开发与使用环境为 Windows，CI 运行在 Ubuntu，snow-shot 只支持 Windows 与 macOS。

## 决策

1. **平台范围：Windows 优先**。首版功能以 Windows 为验收平台；Linux 保留编译与纯逻辑测试（CI 可跑），不承诺截图行为；macOS 暂不支持。平台相关实现集中在 `src/platform/` 和 `src/capture/` 的 `#[cfg(...)]` 分支，不散落在业务模块。
2. **捕获接口后置为 `CaptureBackend` trait**，调用方只依赖 trait。首批方法覆盖单帧抓取：`capture_screen`（全部显示器或主屏，按显示器返回）、`capture_region`、`capture_window`；长截图需要的重复抓帧在实现该里程碑时扩展，不提前定义空接口。帧数据结构包含：宽高、RGBA8 像素、所属显示器原点与缩放因子，坐标一律用物理像素。
3. **第一个实现使用 `xcap` 0.10.1**，只实现上述 trait；引入时在 `THIRD-PARTY.md` 登记，并在 `Cargo.toml` 固定次版本。
4. **更换后端的触发条件**：需要更低延迟、HDR 支持、更稳定的窗口捕获，或 `xcap` 维护停滞 / 出现许可证或安全问题时，评估 `windows-capture` 或直接调用 `windows` crate 的 DXGI/GDI；只新增一个实现，不改调用方。
5. **坐标与 DPI 规则**：`capture/` 对外只给物理像素；逻辑像素与物理像素的换算、多屏负坐标处理统一放在 `src/region/`，不在界面代码里临时换算。区域截图验收包含 175% DPI 与双屏场景。
6. **热路径约束**：抓屏结果直接交给显示与导出路径，不在捕获与显示之间做编码（PNG 只在导出时编码）；抓屏前排除自身窗口（Windows 用 `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`，或采用先捕获后显示的顺序），避免为隐藏窗口等待合成器。
7. **权限**：屏幕捕获权限由操作系统管理，不在应用内做账号或权限体系；macOS 若未来纳入，需单独评估其录屏授权流程。

## 后果

- 正面：先用成熟库验证产品链路，`CaptureBackend` 保证之后能换成更底层的实现而不影响上层；Windows 单平台使首版验收与测试范围可控。
- 负面：`xcap` 每次采集会分配新缓冲，滚动/长截图场景需关注分配与复用；跨平台抽象层在只做 Windows 时有一层间接成本，但可由 trait 边界抵消。
- 负面：CI 的 Ubuntu runner 只能编译与跑纯逻辑测试，Windows 专有行为需在 Windows 环境验收；实现截图功能前应为 CI 增加 Windows runner 的测试任务。

## 备选方案

| 方案 | 否决理由 |
|---|---|
| 业务代码直接调用 `xcap` | 后端被写死在调用点，换实现时全仓改；长截图复用抓帧能力也无处挂接 |
| 首发即用 `windows-capture` 或原生 `windows` crate | 开发与调试成本高，且把首版锁死在 Windows Graphics Capture 的行为细节上；先验证产品需求再优化 |
| 直接用 `screenshots` / `scrap` 等旧库 | 维护活跃度与 API 现代性不如 `xcap`，且不支持窗口捕获等后续需求 |
| 首版同时支持 Windows + Linux + macOS | 三套平台行为与权限模型使验收面扩大数倍，超出当前维护能力 |
