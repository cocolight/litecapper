# 规格：stitch

- 模块状态：baseline
- 代码位置：`src/stitch/`
- 基线版本：9a7c781
- 一句话职责：把向下滚动产生的相邻帧按行重叠关系拼接为一张更长的截图。

## 目标

- 在相邻帧之间用行哈希筛候选、像素容差校验找出向下滚动偏移像素数。
- 只追加下一帧底部的新增行，保证重叠区不重复、首帧吸顶元素在输出中只出现一次。
- 提供增量式 `Stitcher` 与一次性 `stitch_frames`，拒绝空输入、无滚动与尺寸不一致。
- 输出沿用首帧的宽、原点与缩放因子，保留内容顺序与像素。

## 非目标

- 不做横向、向上或回滚方向的拼接，不自动纠正滚动方向。
- 不负责自动滚动输入、等待与抓帧循环（属于 `app` / `platform`）。
- 不做缩放、重采样、旋转或跨尺寸帧对齐；相邻帧必须同尺寸。
- 不做画面去抖、重绘修复或任意大幅滚动的全局配准。
- 不实现长图导出、OCR 或用户交互。

## 契约

| 项 | 约定 |
|---|---|
| 输入 | 至少一张 `Frame`（RGBA8 物理像素，同尺寸）；`Stitcher::push` 接收下一帧 |
| 输出 | 单帧拼接结果或 `Stitcher::finish()` 的累计 `Frame`；`PushOutcome::Appended(d)` 追加底部 `d` 行 |
| 依赖 | 仅依赖 `capture::Frame`，纯 Rust 计算 |
| 不变式 | 已累计像素不被改写，仅在底部追加；输出高度等于首帧高度加各次追加偏移之和；吸顶区只在输出顶部出现一次 |

## 正常流程

1. 首帧校验后初始化 `Stitcher`（或 `stitch_frames` 取第一条）。
2. 推入下一帧：相同则 `Unchanged`；不同则查找向下滚动偏移。
3. 找到可靠重叠时返回 `Appended(d)`，把下一帧末尾 `d` 行追加到累计图。
4. 停止推入后 `finish()` 返回累计帧；`stitch_frames` 至少需要一次 `Appended`，否则返回 `NoScroll`。

## 边界与异常

| 场景 | 期望行为 |
|---|---|
| 空帧列表 | `stitch_frames` 返回 `StitchError::EmptyInput` |
| 帧尺寸或缓冲不完整 | `Stitcher::new` / `push` 返回 `StitchError::InvalidFrame` |
| 相邻帧宽高不一致 | 返回 `StitchError::SizeMismatch` |
| 与上一帧完全相同（滚到底或不可滚动） | `PushOutcome::Unchanged`，不追加 |
| 变化幅度过大找不到可靠重叠 | `PushOutcome::NoOverlap`，不追加、不报错 |
| 全程未发生有效滚动 | `stitch_frames` 返回 `StitchError::NoScroll` |

## 验收用例

| 编号 | 条件 | 期望 | 对应测试 |
|---|---|---|---|
| AC-1 | 滚动偏移 0/10/20/30 的 4 张 32 行帧 | 输出高度 62、宽与原点和缩放沿用首帧，逐行等于源内容且重叠不重复 | `tests/stitch.rs::stitch_removes_overlap_and_increases_height` |
| AC-2 | 带 8 行吸顶元素的 3 张 64 行帧（偏移 0/20/40） | 输出高 104，吸顶行只出现一次且顶部为吸顶元素，下方内容连续 | `tests/stitch.rs::stitch_keeps_sticky_header_only_once` |
| AC-3 | 带 8 行吸顶元素、偏移 20 的两帧 | `find_scroll_offset` 返回 `Some(20)` | `tests/stitch.rs::find_scroll_offset_detects_delta_with_sticky_header` |
| AC-4 | 空列表、单帧、两张相同帧 | 分别返回 `EmptyInput`、`NoScroll`、`NoScroll` | `tests/stitch.rs::stitch_rejects_empty_and_identical_frames` |
| AC-5 | 相邻帧宽度 16 与 12、高度相同 | 返回 `SizeMismatch` | `tests/stitch.rs::stitch_rejects_mismatched_frame_sizes` |
| AC-6 | 32 行帧推入偏移 30 的下一帧（超出可重叠范围） | 返回 `NoOverlap`，累计高度不变 | `tests/stitch.rs::stitcher_reports_no_overlap_when_scroll_exceeds_viewport` |
| AC-7 | 推入与首帧完全相同的下一帧 | 返回 `Unchanged`，累计高度不变 | `tests/stitch.rs::stitcher_reports_unchanged_for_identical_next_frame` |

## 变更记录

| 日期 | 变更 | 原因 |
|---|---|---|
| 2026-12-16 | 升 baseline，初版 | 长图拼接算法与停止条件已稳定 |
