# 规格：export

- 模块状态：baseline
- 代码位置：`src/export/`
- 基线版本：9a7c781
- 一句话职责：把最近一帧截图保存为 PNG 并复制到剪贴板，失败时保留各自的可读错误文案。

## 目标

- 维护最近一帧共享槽 `LatestFrame`：初始为空，后写入覆盖先写入。
- 通过 `ExportTarget` 接缝把帧导出到 PNG 与剪贴板，并汇总为 `ExportReport`。
- 提供独立的 `copy_only`（只写剪贴板）与 `save_png_only`（只写 PNG）入口，供标注工作台分别执行「复制」「保存」，不触发另一目标。
- PNG 默认保存到系统「图片」目录下的 `litecapper` 文件夹，文件名带 UTC 时间戳，同秒冲突追加序号；`ExportOptions::save_dir` 为 `Some` 时改写到指定目录。
- 按 `ExportOptions::copy_to_clipboard` 决定是否导出剪贴板：开启时写入与帧等尺寸的 RGBA8 图像，非 Windows 明确返回不支持；关闭时跳过剪贴板目标。
- 导出前校验帧缓冲一致性，错误类型与文案可直接展示给用户。

## 非目标

- 不提供多种文件格式（JPEG/WebP 等）或命名模板设置；保存目录只接受单一覆盖目录。
- 不做导出历史记录、缩略图、打开文件夹或清理旧文件。
- 不实现剪贴板文本/HTML 写入、重试或队列调度。
- 不负责设置读取/持久化、工作线程编排与 UI 状态拼接（分别属于设置模块与入口接线）。
- 不实现 Linux/macOS 剪贴板写入。

## 契约

| 项 | 约定 |
|---|---|
| 输入 | 只读借用 `&Frame`（RGBA8 物理像素）、`ExportOptions { save_dir: Option<PathBuf>, copy_to_clipboard: bool }`（`Default` 为无覆盖目录、开启复制）与 `ExportTarget` 实现；`LatestFrame::set/get` 存取最近帧，`set_shared/get_shared` 存取共享只读帧；单目标入口只使用对应目标 |
| 输出 | `ExportOutcome { target, detail }`：PNG 的 `detail` 为完整保存路径；`ExportReport { png: Result<..>, clipboard: Option<Result<..>> }`，剪贴板关闭时为 `None`；单目标入口返回对应目标的 `Result<ExportOutcome, ExportError>` |
| 依赖 | `image`（仅 png feature）编码 PNG；Windows 剪贴板用 `arboard`；Windows 目录解析用系统 Known Folder，失败回退 `%USERPROFILE%/Pictures/litecapper` |
| 不变式 | 无效帧在编码/写剪贴板前被拒绝；PNG 不覆盖已存在文件（同秒递增 `-2`、`-3`）；某个目标失败不影响另一个目标的结果记录；`copy_to_clipboard=false` 时不调用剪贴板目标；`save_dir` 为空路径在写盘前返回 `PngFailed` |

## 正常流程

1. 最近一帧写入 `LatestFrame`；`get_shared` 为后台导出、标注与贴图返回同一只读帧句柄，不复制像素；兼容入口 `get` 返回独立的 owned 副本。取得句柄后不持锁编码，覆盖槽位不改变此前句柄的内容。
2. `export_both(&frame, options)` 借用帧先导出 PNG：`save_dir` 为 `Some` 时用指定目录，否则取默认 `litecapper` 目录。借用入口不取得帧所有权，不要求调用方为导出复制像素。
3. `copy_to_clipboard` 开启时再调用剪贴板目标；关闭时 `ExportReport::clipboard` 为 `None`。
4. 调用方根据 `ExportReport` 分别展示各目标的结果。
5. 只要剪贴板时调用 `copy_only`，只调用剪贴板目标；只保存 PNG 时调用 `save_png_only`，只调用 PNG 目标并忽略 `copy_to_clipboard`。组合导出与设置开关语义不变。

## 边界与异常

| 场景 | 期望行为 |
|---|---|
| 尚无截图 | `LatestFrame::get` 返回 `ExportError::NoFrame`，文案提示先截图 |
| 帧缓冲不完整 | PNG 与剪贴板导出返回 `ExportError::InvalidFrame` |
| 指定的保存目录为空路径 | 不创建目录、不写盘，返回 `ExportError::PngFailed` |
| 目录创建或编码写盘失败 | 返回 `ExportError::PngFailed` 并带具体错误 |
| 剪贴板不可用或写入失败 | 返回 `ExportError::ClipboardFailed` 并带具体错误 |
| 关闭默认复制到剪贴板 | 只写 PNG，不调用剪贴板目标 |
| 系统「图片」目录解析失败或环境变量缺失 | 回退到 `%USERPROFILE%/Pictures` 或当前目录 `Pictures/litecapper` |
| 非 Windows 平台导出剪贴板 | 返回明确「当前平台未实现剪贴板导出」错误 |

## 验收用例

| 编号 | 条件 | 期望 | 对应测试 |
|---|---|---|---|
| AC-1 | 新建空 `LatestFrame` | `is_empty` 为 true，`get` 返回 `NoFrame` | `tests/export.rs::latest_frame_is_empty_until_a_capture_arrives` |
| AC-2 | 连续写入两帧不同宽度 | `get` 返回最后一次写入的帧 | `tests/export.rs::latest_frame_returns_the_most_recent_capture` |
| AC-3 | 构造各类导出错误 | 错误文案分别包含「请先截图」「数据不完整」及原始失败原因 | `tests/export.rs::export_error_messages_are_user_facing` |
| AC-4 | 注入图片基础目录 `D:/OneDrive/Pictures` | 导出目录为该目录下 `litecapper` | `tests/export.rs::export_dir_from_pictures_base_appends_app_folder` |
| AC-5 | 图片基础目录缺失 | 导出目录回退为相对路径 `Pictures/litecapper` | `tests/export.rs::export_dir_from_missing_base_falls_back_to_relative_pictures_dir` |
| AC-6 | 时间戳 1609459200 | 格式化为 `20210101-000000` | `src/export/naming.rs::timestamp_formats_known_epoch` |
| AC-7 | 同秒序号 0 与 2 | 文件名分别为 `litecapper-20210101-000000.png` 与 `litecapper-20210101-000000-2.png` | `src/export/naming.rs::png_file_name_includes_sequence_when_colliding` |
| AC-8 | 缓冲长度与宽高不匹配的帧交给 PNG 目标 | 在写盘前返回 `InvalidFrame` | `src/export/png.rs::inconsistent_frame_is_rejected_before_write` |
| AC-9 | Windows 下把 2×2 帧导出 PNG 后回读 | 文件存在且可解码，尺寸与 RGBA 像素与原帧一致 | `tests/export_windows.rs::png_roundtrip_preserves_dimensions_and_pixels` |
| AC-10 | Windows 下把 2×2 帧写入剪贴板后读回 | 剪贴板图像宽高与原帧一致 | `tests/export_windows.rs::clipboard_roundtrip_preserves_image_dimensions` |
| AC-11 | `save_dir` 指向自定义临时目录时执行导出 | PNG 文件落入该目录而非默认目录 | `tests/export.rs::configured_save_dir_receives_png_export` |
| AC-12 | `copy_to_clipboard` 为 false，注入记录调用的假目标 | 剪贴板目标一次也不被调用，`ExportReport::clipboard` 为 `None` | `tests/export.rs::disabled_clipboard_skips_clipboard_target` |
| AC-13 | `save_dir` 为空路径且帧有效 | 不写盘，返回 `ExportError::PngFailed` | `src/export/png.rs::empty_configured_dir_is_rejected_before_write` |
| AC-14 | 注入记录调用的假剪贴板目标执行 `copy_only_with` | 剪贴板目标被调用一次并返回其结果 | `tests/export.rs::copy_only_with_invokes_given_clipboard_target_once` |
| AC-15 | 注入记录调用的假 PNG 目标执行 `save_png_only_with` | PNG 目标被调用一次并返回其结果 | `tests/export.rs::save_png_only_with_invokes_given_png_target_once` |
| AC-16 | 选项中开启复制到剪贴板，执行 `save_png_only` 写入临时目录 | 只返回 PNG 结果且文件实际落盘 | `tests/export.rs::save_png_only_writes_png_even_when_options_enable_copy` |

## 变更记录

| 日期 | 变更 | 原因 |
|---|---|---|
| 2026-12-16 | 升 baseline，初版 | 导出目标与命名/路径契约已稳定 |
| 2026-12-21 | `export_both` 增加 `ExportOptions`（保存目录覆盖、剪贴板开关）；新增 AC-11～AC-13 | ROADMAP #12 用户设置改动导出行为 |
| 2026-12-21 | 新增仅复制、仅保存 PNG 的单目标入口；新增 AC-14、AC-15 | ROADMAP #14 标注工作台需要独立的复制与保存动作 |
| 2026-12-24 | 导出规范入口改为借用 `&Frame`，返回值与目标行为不变 | 调用方保留最近截图或与其他任务共享底图时不再为导出深拷贝整帧 |
| 2026-12-24 | `LatestFrame` 内部改存 `Arc<Frame>`，新增 `set_shared/get_shared`；原 `set/get` 契约保持 | 最近帧到标注、导出与贴图之间共享只读像素，避免整帧复制 |
