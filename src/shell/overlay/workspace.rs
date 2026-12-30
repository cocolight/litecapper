// 遮罩工作区：草稿/工具栏/尺寸标签的 Slint 属性发布与几何手势辅助。
use std::sync::{Arc, Mutex};

use litecapper::app::capture_flow;
use litecapper::app::capture_workspace::{
    RegionDraft, SIZE_LABEL_HEIGHT, SIZE_LABEL_WIDTH, TOOLBAR_WIDE_SIZE, ToolbarDrag, ToolbarRect,
    drag_toolbar_position, format_physical_size, place_size_label, place_toolbar,
    place_toolbar_status_y, preview_logical_selection, resolve_toolbar, toolbar_size_for_viewport,
};
use litecapper::capture::Frame;
use litecapper::platform;
use litecapper::region::{Region, Selection};

use crate::RegionOverlay;

use super::annotation::REGION_MOVE_TOOL;
use crate::shell::annotation::preview::DraftPreviewJob;
use crate::shell::annotation::{frame_to_image, slint_color};

pub(super) fn clear_draft_selection(overlay: &RegionOverlay) {
    overlay.set_has_draft_selection(false);
    overlay.set_draft_selection_x(0.0);
    overlay.set_draft_selection_y(0.0);
    overlay.set_draft_selection_w(0.0);
    overlay.set_draft_selection_h(0.0);
}

/// 初始拖选阶段直接由逻辑选区换算最终物理矩形，只发布 Rust 算好的尺寸和位置。
pub(super) fn update_live_size_label(overlay: &RegionOverlay, scale: f32, frozen_size: (u32, u32)) {
    if overlay.get_editing() {
        return;
    }
    let selection = Selection {
        x: overlay.get_sel_x(),
        y: overlay.get_sel_y(),
        width: overlay.get_sel_w(),
        height: overlay.get_sel_h(),
    };
    let Some(region) = selection.to_region(scale, frozen_size).ok() else {
        overlay.set_size_label_visible(false);
        return;
    };
    if selection.width <= 0.0 || selection.height <= 0.0 {
        overlay.set_size_label_visible(false);
        return;
    }
    let viewport = (frozen_size.0 as f32 / scale, frozen_size.1 as f32 / scale);
    let Some((x, y)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        None,
        8.0,
        8.0,
    ) else {
        overlay.set_size_label_visible(false);
        return;
    };
    overlay.set_size_label_text(format_physical_size(region).into());
    overlay.set_size_label_x(x);
    overlay.set_size_label_y(y);
    overlay.set_size_label_width(SIZE_LABEL_WIDTH);
    overlay.set_size_label_height(SIZE_LABEL_HEIGHT);
    overlay.set_size_label_visible(true);
}

/// 将草稿的生效快照（含未提交调整预览）发布给遮罩；Slint 不计算边界。
pub(super) fn publish_draft_geometry(overlay: &RegionOverlay, draft: &RegionDraft) {
    let region = draft.effective_region();
    let scale = draft.scale_factor();
    let selection = region.to_selection(scale);
    let viewport = visible_controls_viewport((draft.frozen().width, draft.frozen().height), scale);
    overlay.set_sel_x(selection.x);
    overlay.set_sel_y(selection.y);
    overlay.set_sel_w(selection.width);
    overlay.set_sel_h(selection.height);
    overlay.set_draft_physical_width(region.width as f32);
    overlay.set_draft_physical_height(region.height as f32);
    let toolbar = effective_toolbar_rect(overlay, selection, viewport);
    if let Some((lx, ly)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        Some(toolbar),
        8.0,
        8.0,
    ) {
        overlay.set_size_label_text(format_physical_size(region).into());
        overlay.set_size_label_x(lx);
        overlay.set_size_label_y(ly);
        overlay.set_size_label_visible(true);
    } else {
        overlay.set_size_label_visible(false);
    }
    publish_toolbar_layout(overlay, toolbar, selection, viewport);
    overlay.set_can_undo(draft.can_undo());
    overlay.set_can_redo(draft.can_redo());
}

/// 未手动摆放时由选区重新自动定位；手动摆放后选区变化不回弹，只做工作区夹取。
pub(super) fn effective_toolbar_rect(
    overlay: &RegionOverlay,
    selection: Selection,
    viewport: (f32, f32),
) -> ToolbarRect {
    let automatic = place_toolbar(
        selection,
        viewport,
        toolbar_size_for_viewport(viewport),
        8.0,
        8.0,
    );
    let manual = overlay
        .get_toolbar_manual()
        .then(|| (overlay.get_toolbar_x(), overlay.get_toolbar_y()));
    resolve_toolbar(automatic, manual, viewport, 8.0)
}

/// 悬浮工具栏及其附件共用一次布局发布：工具栏矩形与状态条纵向位置始终配套。
pub(super) fn publish_toolbar_layout(
    overlay: &RegionOverlay,
    toolbar: ToolbarRect,
    selection: Selection,
    viewport: (f32, f32),
) {
    overlay.set_toolbar_x(toolbar.x);
    overlay.set_toolbar_y(toolbar.y);
    overlay.set_toolbar_width(toolbar.width);
    overlay.set_toolbar_height(toolbar.height);
    overlay.set_toolbar_compact(toolbar.width < TOOLBAR_WIDE_SIZE.0);
    overlay.set_draft_status_y(place_toolbar_status_y(toolbar, selection, viewport, 8.0));
}

/// 位图与其对应的物理 Region 必须原子发布；几何移动时旧位图保持原来的逻辑尺寸和位置。
pub(in crate::shell) fn publish_draft_preview(
    overlay: &RegionOverlay,
    frame: &Frame,
    region: Region,
) {
    // 全屏首帧在遮罩 show 前发布，窗口因子此时可能还是占位 1.0；帧自身保留抓屏 DPI，
    // 用它计算逻辑预览，首帧才不会按实际 DPI 再放大一次，标注后的重渲染也沿用同一规则。
    let shown = preview_logical_selection(frame, region);
    overlay.set_draft_preview_x(shown.x);
    overlay.set_draft_preview_y(shown.y);
    overlay.set_draft_preview_w(shown.width);
    overlay.set_draft_preview_h(shown.height);
    overlay.set_draft_preview(frame_to_image(frame));
}

pub(super) fn update_live_size_label_for_edit(overlay: &RegionOverlay, draft: &RegionDraft) {
    let region = draft.effective_region();
    let selection = region.to_selection(draft.scale_factor());
    let viewport = visible_controls_viewport(
        (draft.frozen().width, draft.frozen().height),
        draft.scale_factor(),
    );
    let toolbar = effective_toolbar_rect(overlay, selection, viewport);
    overlay.set_draft_status_y(place_toolbar_status_y(toolbar, selection, viewport, 8.0));
    let Some((lx, ly)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        Some(toolbar),
        8.0,
        8.0,
    ) else {
        overlay.set_size_label_visible(false);
        return;
    };
    overlay.set_size_label_text(format_physical_size(region).into());
    overlay.set_size_label_x(lx);
    overlay.set_size_label_y(ly);
    overlay.set_size_label_visible(true);
}

/// 握把拖动期间只移动视图中的工具栏，不改草稿、选区、历史或标注；位置按工作区实时夹取。
pub(super) fn drag_region_toolbar(
    overlay: &RegionOverlay,
    draft_slot: &Arc<Mutex<Option<RegionDraft>>>,
    drag: ToolbarDrag,
    pointer: (f32, f32),
) {
    let Ok(guard) = draft_slot.lock() else {
        return;
    };
    let Some(draft) = guard.as_ref() else {
        return;
    };
    let viewport = visible_controls_viewport(
        (draft.frozen().width, draft.frozen().height),
        draft.scale_factor(),
    );
    let size = (overlay.get_toolbar_width(), overlay.get_toolbar_height());
    let next = drag_toolbar_position(drag, pointer, size, viewport, 8.0);
    let previous = (overlay.get_toolbar_x(), overlay.get_toolbar_y());
    if (next.0 - previous.0).abs() > 0.001 || (next.1 - previous.1).abs() > 0.001 {
        overlay.set_toolbar_x(next.0);
        overlay.set_toolbar_y(next.1);
        overlay.set_toolbar_manual(true);
    }
    if overlay.get_toolbar_manual() {
        update_live_size_label_for_edit(overlay, draft);
    }
}

/// 浮层控件可用的逻辑视口：平台只负责查询工作区，DPI/回退/裁剪规则在 `app::capture_workspace` 中单测。
pub(super) fn visible_controls_viewport(frozen_size: (u32, u32), raw_scale: f32) -> (f32, f32) {
    litecapper::app::capture_workspace::visible_controls_viewport(
        frozen_size,
        raw_scale,
        platform::primary_work_area(),
    )
}

/// 把全屏、窗口命中或区域拖选的选区落定为同一个悬浮草稿并进入编辑态。
///
/// 所有入口最终都通过 `publish_draft_geometry` 写入遮罩选区几何；新增入口不能只设工具栏。
/// 成功接管冻结帧；失败把冻结帧放回槽位，调用方保留遮罩让用户重试或取消。
#[allow(clippy::too_many_arguments)]
pub(super) fn enter_editor_workspace(
    overlay: &RegionOverlay,
    frozen_slot: &Arc<Mutex<Option<Arc<Frame>>>>,
    draft_slot: &Arc<Mutex<Option<RegionDraft>>>,
    preview_queue: &Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
    frozen_frame: Arc<Frame>,
    selection: Selection,
    scale_factor: f32,
    initial_status: &str,
) -> Result<(), String> {
    let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let new_draft =
        match RegionDraft::from_shared_frozen(Arc::clone(&frozen_frame), selection, scale_factor) {
            Ok(new_draft) => new_draft,
            Err(err) => {
                if let Ok(mut slot) = frozen_slot.lock() {
                    *slot = Some(frozen_frame);
                }
                return Err(err.to_string());
            }
        };
    let style = new_draft.session().style();
    let physical = new_draft.region();
    let viewport =
        visible_controls_viewport((frozen_frame.width, frozen_frame.height), scale_factor);
    let toolbar = place_toolbar(
        selection,
        viewport,
        toolbar_size_for_viewport(viewport),
        8.0,
        8.0,
    );
    match draft_slot.lock() {
        Ok(mut slot) => {
            // 初始预览直接借用草稿内裁剪出的底图，不复制整块选区像素。
            publish_draft_preview(overlay, new_draft.session().base(), physical);
            *slot = Some(new_draft);
        }
        Err(_) => {
            if let Ok(mut slot) = frozen_slot.lock() {
                *slot = Some(frozen_frame);
            }
            return Err("截图状态异常，请重试".into());
        }
    }
    if let Ok(mut scheduler) = preview_queue.lock() {
        scheduler.invalidate();
    }
    overlay.set_draft_physical_width(physical.width as f32);
    overlay.set_draft_physical_height(physical.height as f32);
    overlay.set_annotation_color(slint_color(style.color));
    overlay.set_annotation_stroke_width(style.stroke_width());
    overlay.set_stroke_width_value(style.stroke_width() as i32);
    overlay.set_color_index(0);
    overlay.set_size_index(1);
    overlay.set_arrow_style_index(style.arrow_style.index());
    overlay.set_active_tool(REGION_MOVE_TOOL);
    overlay.set_can_undo(false);
    overlay.set_can_redo(false);
    clear_draft_selection(overlay);
    overlay.set_has_text_anchor(false);
    overlay.set_text_input("".into());
    overlay.set_dragging(false);
    overlay.set_preview_pending(false);
    overlay.set_delivering(false);
    overlay.set_toolbar_manual(false);
    publish_toolbar_layout(overlay, toolbar, selection, viewport);
    if let Some((label_x, label_y)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        Some(toolbar),
        8.0,
        8.0,
    ) {
        overlay.set_size_label_text(format_physical_size(physical).into());
        overlay.set_size_label_x(label_x);
        overlay.set_size_label_y(label_y);
    }
    overlay.set_size_label_width(SIZE_LABEL_WIDTH);
    overlay.set_size_label_height(SIZE_LABEL_HEIGHT);
    overlay.set_size_label_visible(true);
    overlay.set_resizing(false);
    overlay.set_moving_region(false);
    overlay.set_hovered_handle(-1);
    overlay.set_picker_visible(false);
    // 全屏与窗口入口没有 Slint 拖选过程替我们写 sel-*；必须从草稿发布真实逻辑选区，
    // 否则标注手势层保持零宽高、选区边框与取手也不可见。区域入口重复发布结果相同。
    if let Ok(slot) = draft_slot.lock()
        && let Some(draft) = slot.as_ref()
    {
        publish_draft_geometry(overlay, draft);
    }
    overlay.set_editing(true);
    overlay.set_draft_status(initial_status.into());
    Ok(())
}
