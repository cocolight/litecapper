# 规格：capture

- 模块状态：baseline
- 代码位置：`src/capture/`
- 基线版本：9a7c781
- 一句话职责：通过统一后端接缝产出 RGBA8 物理像素截图帧，并提供帧完整性校验与选区裁剪。

## 目标

- 定义 `Frame`（宽、高、RGBA8 缓冲、显示器原点、缩放因子）与缓冲一致性校验。
- 按物理像素选区从已有冻结帧裁剪新帧，保留原点偏移与缩放因子。
- 通过 `CaptureBackend` 提供主屏全屏抓帧、主屏区域抓帧与可见顶层窗口枚举。
- 窗口枚举排除本进程窗口、最小化窗口、空尺寸窗口、工具窗口与桌面/任务栏等系统外壳窗口。
- 提供窗口边界与冻结帧求交、按物理点做最上层命中测试的纯逻辑，供窗口选择截图裁剪与高亮复用。
- 抓屏失败时返回带定位上下文的类型化错误，不用无上下文占位串。
- 非 Windows 平台保留编译，但运行时明确返回未实现，不静默失败。

## 非目标

- 不做多显示器选择或副屏抓帧，首版只抓主屏。
- 不做控件/子元素级枚举，窗口截图通过冻结帧裁剪而不是直接抓取单个窗口。
- 不合成鼠标光标，不支持 HDR 或高色深格式，不实现帧缓冲池复用。
- 不在 Linux/macOS 提供真实抓屏实现。
- 不负责遮罩交互、导出编码或剪贴板。

## 契约

| 项 | 约定 |
|---|---|
| 输入 | `CaptureBackend::capture_primary()` 无参数；`capture_region(&Region)` 接收主屏局部物理像素选区；窗口命中接收窗口列表、冻结帧原点与逻辑指针坐标 |
| 输出 | `Frame`：`rgba.len() == width * height * 4`；宽高与原点为物理像素；`scale_factor` 为显示器缩放；`list_windows` 返回按最上层优先的 `WindowInfo`（id、pid、标题、应用名、物理屏幕坐标与宽高）；`window_region` 返回窗口与帧交集的主屏局部物理选区；`hit_test` / `hit_test_logical` 返回最上层命中窗口索引 |
| 依赖 | Windows 实现依赖 `xcap`；非 Windows 使用 `UnsupportedBackend`；`region` 提供 `Region`、`logical_to_physical` |
| 不变式 | 业务代码只经 `CaptureBackend` 访问抓屏库；坐标对外一律物理像素；裁剪后的帧像素与源帧对应区域一致 |

## 正常流程

1. 调用方创建平台对应的 `CaptureBackend`。
2. Windows 下 `XcapBackend` 查主显示器并抓取整屏或指定区域，转为 RGBA8 的 `Frame`。
3. 区域确认或长截图首帧通过 `Frame::crop` 从冻结帧按 `Region` 裁剪，不重新抓屏。
4. 窗口截图时在工作线程枚举可见窗口（排除本进程窗口、最小化窗口、工具窗口与系统外壳窗口），遮罩指针移动经 `hit_test_logical` 找最上层窗口并用 `window_region` 求高亮选区，点击确认后从冻结帧裁剪。

## 边界与异常

| 场景 | 期望行为 |
|---|---|
| 帧缓冲长度与宽高不匹配 | `has_consistent_buffer` 返回 false，导出/拼接拒绝该帧 |
| 裁剪选区越界或宽高为 0 | `Frame::crop` 返回 `RegionError` |
| 找不到主显示器 | 返回 `CaptureError::NoPrimaryMonitor` |
| 抓屏或读取显示器属性失败 | 返回带具体步骤上下文的 `CaptureError::CaptureFailed` |
| 窗口部分移出冻结帧或完全在帧外 | 交集选区裁剪到帧内；无交集返回 `None`，不产生选区 |
| 指针未命中任何窗口 | 命中测试返回 `None`，不选中窗口 |
| 候选为工具窗口或桌面/任务栏等系统外壳窗口 | 枚举阶段排除，不作为候选；点击桌面空白处不命中整屏窗口 |
| 非 Windows 平台调用抓屏或枚举窗口 | 返回明确「当前平台未实现」错误 |

## 验收用例

| 编号 | 条件 | 期望 | 对应测试 |
|---|---|---|---|
| AC-1 | 构造 RGBA8 缓冲长度等于宽×高×4 的帧 | `has_consistent_buffer` 返回 true；长度不符返回 false | `tests/capture.rs::frame_buffer_consistency_matches_rgba_length` |
| AC-2 | 裁剪选区越界、负坐标、零面积或缓冲不完整 | `Frame::crop` 拒绝并返回 `RegionError` | `tests/capture.rs::frame_crop_rejects_out_of_bounds_and_zero_area` |
| AC-3 | 从编码坐标像素的帧裁剪内部区域 | 输出尺寸、像素与原帧对应区域一致，原点偏移正确 | `tests/capture.rs::frame_crop_preserves_pixels_inside_region` |
| AC-4 | 后端返回带上下文的错误 | `CaptureError` 文案包含失败原因 | `tests/capture.rs::capture_error_display_contains_context` |
| AC-5 | Windows 图形会话下抓取主屏 | 帧宽高等于主屏物理分辨率，缓冲长度一致 | `tests/capture_windows.rs::primary_capture_matches_monitor_physical_resolution` |
| AC-6 | Windows 图形会话下抓取 64×48 主屏区域 | 输出帧宽高为 64×48，缓冲长度一致 | `tests/capture_windows.rs::region_capture_matches_requested_physical_size` |
| AC-7 | 窗口部分移出冻结帧、完全在帧外或宽高为 0 | 部分移出时返回裁剪后的相对选区；其余返回 `None` | `tests/window.rs::window_region_clips_to_frame_bounds` |
| AC-8 | 列表含重叠的最上层与下层窗口，指针落在重叠处与空白处 | 重叠处命中索引 0；空白处返回 `None` | `tests/window.rs::hit_test_prefers_topmost_window` |
| AC-9 | 帧原点 (100,200)、175% 缩放，窗口位于 (275,340) | 逻辑点 (100,80) 命中该窗口 | `tests/window.rs::hit_test_logical_uses_dpi_and_frame_origin` |
| AC-10 | 窗口与冻结帧交集裁剪后取像素 | 裁剪结果尺寸与像素来自冻结帧对应窗口区域 | `tests/window.rs::window_capture_crops_pixels_from_frozen_frame` |
| AC-11 | Windows 图形会话下列举窗口 | 成功返回；所有窗口宽高大于 0 且不含当前进程窗口 | `tests/capture_windows.rs::list_windows_excludes_current_process_and_has_valid_bounds` |
| AC-12 | 判断桌面/任务栏等外壳类名与普通应用类名 | `WorkerW`、`Progman`、`Shell_TrayWnd`（含大小写变体）返回排除；普通应用类名不排除 | `tests/window.rs::excluded_shell_classes_are_rejected_as_window_targets` |

## 变更记录

| 日期 | 变更 | 原因 |
|---|---|---|
| 2026-12-16 | 升 baseline，初版 | 抓屏后端与帧裁剪契约已稳定 |
| 2026-12-16 | 新增窗口枚举与窗口选区命中契约 | 窗口选择截图需要可见窗口边界、最上层命中与交集裁剪 |
| 2026-12-16 | 窗口枚举增加工具窗口与系统外壳窗口过滤 | 实机反馈点击桌面空白处命中整屏桌面窗口并误截全屏 |
