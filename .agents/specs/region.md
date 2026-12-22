# 规格：region

- 模块状态：baseline
- 代码位置：`src/region/`
- 基线版本：9a7c781
- 一句话职责：把界面拖选出的逻辑像素矩形换算为主屏物理像素选区，并约束区域截图的确认与取消语义。

## 目标

- 把任意方向的拖动归一化为左上角加正尺寸的选区。
- 按显示器缩放因子把逻辑像素选区换算为物理像素，并裁剪到主屏范围内。
- 拒绝零面积或裁剪后无面积的选区。
- 为区域截图确认与取消提供可判定语义：取消不产生图像，确认按物理选区裁剪冻结帧。
- 区分拖选落定与最终交付：松开鼠标只生成可编辑草稿，复制、保存或贴图时才以带标注合成结果确认本次截图；取消草稿不交付图像。
- 提供逻辑像素到物理像素的统一换算辅助，以及物理选区到逻辑矩形的反向换算供遮罩高亮复用。

## 非目标

- 只覆盖主屏，不处理多显示器、负坐标副屏或跨屏选区。
- 不提供窗口/控件级选区（由后续窗口选择截图的规格变更单独定义）。
- 不负责抓屏、遮罩绘制、剪贴板或 PNG 输出。
- 不实现选区编辑、放大镜、尺寸提示浮层或拖选动画。
- 不处理拖选期间显示器缩放变化。

## 契约

| 项 | 约定 |
|---|---|
| 输入 | `Selection`：逻辑像素矩形 `x`、`y`、`width`、`height`（`f32`）；缩放因子 `scale_factor`；显示器物理尺寸 `(u32, u32)`；逻辑坐标标量 |
| 输出 | `Region`：主屏局部物理像素选区，`x`、`y` 为非负偏移，`width`、`height` 为正尺寸；`Region::to_selection` 返回逻辑矩形；`logical_to_physical` 返回物理像素坐标 |
| 依赖 | 纯 Rust 计算，不依赖 Slint、抓屏库或平台窗口句柄 |
| 不变式 | 输出 `Region` 完全落在显示器物理范围内且面积大于 0；缩放因子不大于 0 时按 1.0 处理；换算使用四舍五入取整 |

## 正常流程

1. UI 把拖动起点与终点交给 `Selection::from_drag`，得到归一化选区。
2. 确认时调用 `Selection::to_region`，传入显示器缩放因子与主屏物理尺寸，得到 `Region`。
3. 遮罩确认后从冻结帧按 `Region` 裁剪；按 Esc 取消时直接返回取消结果，不裁剪、不产生图像。
4. 区域截图编辑态先以有效选区裁剪出草稿并打开标注会话；最终交付读取带标注合成帧，取消丢弃草稿，两者都不修改冻结帧。

## 边界与异常

| 场景 | 期望行为 |
|---|---|
| 反向拖动（右下到左上） | 归一化为同样的左上角与正尺寸 |
| 选区部分超出显示器 | 裁剪到显示器边界内，仍保留有效面积 |
| 零面积选区（点击未拖动） | `to_region` 返回 `RegionError::ZeroArea` |
| 裁剪后面积为零 | `to_region` 返回 `RegionError::OutOfBounds` |
| 缩放因子小于等于 0 | 按 1.0 换算 |
| 用户按 Esc 取消 | 返回取消结果，不产生图像 |

## 验收用例

| 编号 | 条件 | 期望 | 对应测试 |
|---|---|---|---|
| AC-1 | 从 (300,200) 拖到 (100,50) | 归一化为左上角 (100,50)、尺寸 200×150 | `tests/region.rs::selection_normalizes_reversed_drag` |
| AC-2 | 逻辑选区 100×80，在 175% 缩放、1920×1080 主屏上 | 物理选区位置 (175,140)、尺寸 175×140 | `tests/region.rs::selection_at_175_percent_dpi_converts_to_physical_pixels` |
| AC-3 | 选区 900,900–1200,1100，主屏物理尺寸 1000×1000 | 裁剪为 (900,900)、尺寸 100×100 | `tests/region.rs::selection_is_clamped_to_monitor_bounds` |
| AC-4 | 起点终点相同的零面积选区 | 换算出错 `ZeroArea` | `tests/region.rs::zero_area_selection_is_rejected` |
| AC-5 | 冻结帧上执行取消动作 | 返回 `Cancelled`，不产生图像 | `tests/region.rs::cancel_action_produces_no_image` |
| AC-6 | 在 8×6 冻结帧上确认选区 (2,1,4,3) | 输出 4×3，像素来自冻结帧对应坐标，原点偏移为 102,201 | `tests/region.rs::confirm_action_crops_frame_matching_selection_size_and_pixels` |
| AC-7 | 物理选区 (175,140,175,140) 在 175% 缩放下反向换算 | 逻辑矩形回到 (100,80,100,80)；逻辑点 (100.4,80.4) 换算为物理 (176,141) | `tests/region.rs::region_round_trips_to_logical_rectangle_and_point_scales_physically` |
| AC-8 | 8×8 冻结帧以 2 倍缩放拖选逻辑矩形 | 只生成对应物理裁剪的草稿，合成前不改写底图；加入标注后合成帧含标注 | `tests/capture_workspace.rs::selection_release_prepares_crop_but_delivery_waits_for_compose` |
| AC-9 | 空选区或完全越界的选区尝试落定草稿 | 不生成草稿并返回 `ZeroArea` 或 `OutOfBounds` | `tests/capture_workspace.rs::empty_or_out_of_bounds_selection_creates_no_editable_draft` |

## 变更记录

| 日期 | 变更 | 原因 |
|---|---|---|
| 2026-12-16 | 升 baseline，初版 | 区域与长截图的选区链路已稳定 |
| 2026-12-16 | 增加 `Region::to_selection` 与 `logical_to_physical` 换算辅助契约 | 窗口选择截图高亮与指针命中复用同一 DPI 换算规则 |
| 2026-12-22 | 明确松开只生成可编辑草稿、交付动作才确认；新增 AC-8、AC-9 | ROADMAP #16 区域内直接标注需要区分落定与最终交付 |
