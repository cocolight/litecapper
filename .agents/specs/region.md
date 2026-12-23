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
- 提供八向选区调整的物理像素纯逻辑：对边固定、最小值钳制、不翻转、不越出主屏。
- 提供指针到真实覆盖像素索引的向下取整换算，供取色与像素命中复用。

## 非目标

- 只覆盖主屏，不处理多显示器、负坐标副屏或跨屏选区。
- 不提供窗口/控件级选区（由后续窗口选择截图的规格变更单独定义）。
- 不负责抓屏、遮罩绘制、剪贴板或 PNG 输出。
- 不负责遮罩绘制、放大镜成像、尺寸提示浮层、历史栈或拖选动画；这些由 app 场景与 UI 组合本模块的纯结果。
- 不处理拖选期间显示器缩放变化。

## 契约

| 项 | 约定 |
|---|---|
| 输入 | `Selection`：逻辑像素矩形 `x`、`y`、`width`、`height`（`f32`）；缩放因子 `scale_factor`；显示器物理尺寸 `(u32, u32)`；逻辑坐标标量 |
| 输出 | `Region`：主屏局部物理像素选区，`x`、`y` 为非负偏移，`width`、`height` 为正尺寸；`Region::to_selection` 返回逻辑矩形；`logical_to_physical` 返回四舍五入的物理坐标；`resize_region` 返回调整后的物理 `Region`；`move_region` 返回整区搬移后的物理 `Region`；`logical_to_pixel_index` 返回被指向的像素索引 |
| 依赖 | 纯 Rust 计算，不依赖 Slint、抓屏库或平台窗口句柄 |
| 不变式 | 输出 `Region` 完全落在显示器物理范围内且面积大于 0；缩放因子不大于 0 时按 1.0 处理；换算使用四舍五入取整 |
| 调整契约 | `ResizeHandle` 四边四角；对边固定，边只改一个轴、角改两个轴；输入原 `Region`、方向、指针逻辑坐标、缩放、视口物理尺寸、最小物理尺寸；逐轴钉住最小尺寸且不翻转；指针非有限时保持原选区 |
| 整区移动契约 | `move_region` 输入原 `Region`、相对按下点的累计逻辑位移、缩放、视口物理尺寸；宽高不变，位移累计一次按 DPI 规则取整，起点加位移夹在主屏内；全屏不可动，非有限位移或空视口保持原区域；`RegionDraft` 的 `begin_move/update_move/commit_move/cancel_move` 只更新临时快照，提交按一次历史入统一撤销栈 |
| 像素命中契约 | 像素 i 覆盖物理区间 `[i,i+1)`，`logical_to_pixel_index` 向下取整后夹到 `0..extent-1`；缩放 ≤0 按 1.0；空尺寸或非有限坐标返回 `None` |

## 正常流程

1. UI 把拖动起点与终点交给 `Selection::from_drag`，得到归一化选区。
2. 确认时调用 `Selection::to_region`，传入显示器缩放因子与主屏物理尺寸，得到 `Region`。
3. 遮罩确认后从冻结帧按 `Region` 裁剪；按 Esc 取消时直接返回取消结果，不裁剪、不产生图像。
4. 区域截图编辑态先以有效选区裁剪出草稿并打开标注会话；最终交付读取带标注合成帧，取消丢弃草稿，两者都不修改冻结帧。
5. 锁定草稿后从手柄方向调用 `resize_region`，UI 只显示结果；松开提交与取消回滚由草稿历史负责。
6. 取色与像素命中把逻辑指针交给 `logical_to_pixel_index`，不自行乘缩放或四舍五入。
7. 移动模式在按下时记录指针原点，拖动调用 `move_region` 平移完整快照，标注相对新区域平移以保持屏幕锚定；松开提交后才成为统一历史的一步。

## 边界与异常

| 场景 | 期望行为 |
|---|---|
| 反向拖动（右下到左上） | 归一化为同样的左上角与正尺寸 |
| 选区部分超出显示器 | 裁剪到显示器边界内，仍保留有效面积 |
| 零面积选区（点击未拖动） | `to_region` 返回 `RegionError::ZeroArea` |
| 裁剪后面积为零 | `to_region` 返回 `RegionError::OutOfBounds` |
| 缩放因子小于等于 0 | 按 1.0 换算 |
| 用户按 Esc 取消 | 返回取消结果，不产生图像 |
| 拖动手柄越过对边 | 被钉在最小尺寸处，不变成负尺寸或翻转 |
| 指针越出主屏 | 结果仍夹在视口内 |
| 逻辑坐标落在像素边界之间 | 取真实覆盖的像素；窗口右下边界夹到最后一个真实像素 |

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
| AC-10 | 分别拖四边中点手柄 | 边只改对应一个轴，对边和另一轴不变 | `tests/region.rs::each_edge_handle_changes_only_its_axis` |
| AC-11 | 分别拖四角手柄 | 角同时改两个轴，对边和另两个边不变 | `tests/region.rs::each_corner_handle_changes_both_axes` |
| AC-12 | 把被拖边拖过对边，最小尺寸取 (12,9) | 钉在对边内侧最小处，不翻转 | `tests/region.rs::crossing_opposite_edge_pins_to_minimum_without_flipping` |
| AC-13 | 指针拖到视口外四侧 | 结果仍完全位于视口内 | `tests/region.rs::region_stays_inside_viewport_when_pointer_goes_outside` |
| AC-14 | 100%～200% 常用缩放下反向拖到最小 | 两个轴都至少保留 1 个物理像素 | `tests/region.rs::minimum_size_is_one_physical_pixel_at_fractional_display_scales` |
| AC-15 | 调整指针为 NaN/无穷 | 保持有效原选区 | `tests/region.rs::non_finite_pointer_keeps_region_unchanged` |
| AC-16 | 任意缩放下调整结果换回逻辑显示再换回物理 | 往返得到同一 `Region` | `tests/region.rs::resized_region_round_trips_through_logical_selection_at_each_scale` |
| AC-17 | 指针在分数 DPI、负值、右/下边界及空尺寸 | 向下取整命中，边界夹紧，空尺寸/NaN 返回 `None` | `tests/region.rs::pointer_pixel_index_floors_and_clamps_to_real_pixels` |
| AC-18 | 120×90 区域在 125% DPI 按累计指针位移移动、继续拖出四边或给非有限值 | 位移累计取整且宽高不变，四边夹紧，铺满主屏不可动，非法输入保持原位置 | `tests/region.rs::moving_region_preserves_size_rounds_total_delta_once_and_clamps_all_edges` |
| AC-19 | 带矩形、箭头、马赛克、模糊、文字、序号的草稿移动 (+4,+3) 并提交、撤销、重做 | 预览与提交后的同一屏幕像素底图和标注不变；一次提交一步历史，撤销恢复原快照，重做恢复移动后合成 | `tests/capture_workspace.rs::move_preview_keeps_pixels_screen_anchored_and_commits_one_history_step` |
| AC-20 | 移动中取消或只点击，以及移动后继续标注、缩放再交错撤销重做 | 取消/无位移不改快照与历史；真正的新移动清空重做，后续撤销按时间逆序恢复尺寸、标注与位置 | `tests/capture_workspace.rs::moving_cancel_noop_and_later_retyping_share_undo_redo_with_resize_and_annotations` |

## 变更记录

| 日期 | 变更 | 原因 |
|---|---|---|
| 2026-12-16 | 升 baseline，初版 | 区域与长截图的选区链路已稳定 |
| 2026-12-16 | 增加 `Region::to_selection` 与 `logical_to_physical` 换算辅助契约 | 窗口选择截图高亮与指针命中复用同一 DPI 换算规则 |
| 2026-12-22 | 明确松开只生成可编辑草稿、交付动作才确认；新增 AC-8、AC-9 | ROADMAP #16 区域内直接标注需要区分落定与最终交付 |
| 2026-12-23 | 增加八向物理调整、最小尺寸与像素命中原语，新增 AC-10～AC-17 | ROADMAP #17 尺寸调整必须保持最终 PNG 的物理像素口径；取色不能四舍五入到相邻像素 |
| 2026-12-23 | 增加整区移动纯逻辑与草稿统一历史契约，新增 AC-18～AC-20 | ROADMAP #17 改进项要求默认移动模式、锚定图片稳定且移动与缩放标注共用撤销重做 |
