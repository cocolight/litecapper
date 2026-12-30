// 遮罩标注的工具与样式选择：只改当前会话样式，不提交文档历史。
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::annotate;
use litecapper::app::annotation_controls;

use super::super::runtime::OverlayRuntime;
use super::super::workspace::clear_draft_selection;
use super::REGION_MOVE_TOOL;
use crate::RegionOverlay;
use crate::shell::annotation::preview::request_draft_preview;
use crate::shell::annotation::slint_color;

pub(super) fn wire(overlay: &Rc<RegionOverlay>, rt: &Rc<OverlayRuntime>) {
    let draft = Arc::clone(&rt.draft);
    let preview_queue = Arc::clone(&rt.preview_queue);
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let preview_epoch_ui = Arc::clone(&preview_queue);
        overlay.on_annotation_tool_changed(move |index| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if overlay.get_moving_region() || overlay.get_has_text_anchor() {
                return;
            }
            if index == REGION_MOVE_TOOL {
                let had_preview = {
                    let Ok(mut guard) = draft_ui.lock() else {
                        return;
                    };
                    let Some(draft) = guard.as_mut() else {
                        return;
                    };
                    let had_preview = draft.session().drag_preview().is_some();
                    draft.clear_selection();
                    draft.set_text_anchor(None);
                    had_preview
                };
                overlay.set_active_tool(index);
                overlay.set_preview_pending(false);
                clear_draft_selection(&overlay);
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
                overlay.set_draft_status("当前工具：移动选区，在选区内按住拖动".into());
                if had_preview {
                    request_draft_preview(
                        weak_overlay.clone(),
                        Arc::clone(&draft_ui),
                        Arc::clone(&preview_epoch_ui),
                    );
                }
                return;
            }
            let (tool, had_preview) = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let Some(tool) = annotation_controls::select_tool(draft.session_mut(), index)
                else {
                    return;
                };
                let had_preview = draft.session().drag_preview().is_some();
                (tool, had_preview)
            };
            overlay.set_active_tool(index);
            overlay.set_preview_pending(false);
            clear_draft_selection(&overlay);
            if tool != annotate::ToolKind::Text {
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
            }
            overlay.set_draft_status(format!("当前工具：{}", tool.name()).into());
            if had_preview {
                // 拖动中途切换工具：丢弃未提交的压暗预览，重绘已提交内容。
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&preview_epoch_ui),
                );
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_color_changed(move |index| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
                && let Some((applied, color)) =
                    annotation_controls::select_color(draft.session_mut(), index)
            {
                overlay.set_color_index(applied);
                overlay.set_annotation_color(slint_color(color));
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_size_changed(move |index| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
                && let Some(size) = annotation_controls::select_size(draft.session_mut(), index)
            {
                overlay.set_size_index(index);
                overlay.set_annotation_stroke_width(size.stroke_width());
                overlay.set_stroke_width_value(size.stroke_width() as i32);
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_stroke_width_changed(move |width| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
            {
                let applied =
                    annotation_controls::select_stroke_width(draft.session_mut(), width as f32);
                overlay.set_stroke_width_value(applied as i32);
                overlay.set_annotation_stroke_width(applied);
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_arrow_style_changed(move |index| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
                && annotation_controls::select_arrow_style(draft.session_mut(), index).is_some()
            {
                overlay.set_arrow_style_index(index);
            }
        });
    }
}
