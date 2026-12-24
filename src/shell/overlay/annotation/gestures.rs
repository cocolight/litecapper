// 遮罩手势宿主适配：会话/草稿差异由 GestureTarget 承接，流程与结果统一来自 app::gesture_flow。
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::app::gesture_flow::{
    self, DragOutcome, FreehandOutcome, TextAnchorOutcome, TextOutcome,
};
use litecapper::diagnostics::lock_or_report;

use super::super::runtime::OverlayRuntime;
use super::super::workspace::clear_draft_selection;
use crate::RegionOverlay;
use crate::shell::annotation::preview::{request_draft_preview, request_live_draft_preview};
use crate::shell::annotation::{arrow_preview_model, freehand_model};

pub(super) fn wire(overlay: &Rc<RegionOverlay>, rt: &Rc<OverlayRuntime>) {
    let draft = Arc::clone(&rt.draft);
    let preview_queue = Arc::clone(&rt.preview_queue);
    let overlay_freehand_points = Rc::clone(&rt.freehand_points);

    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_drag_updated(move |x1, y1, x2, y2, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let update = {
                let mut guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
                let Some(draft) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                    return;
                };
                gesture_flow::update_drag(draft, (x1, y1), (x2, y2), (view_w, view_h), scale)
            };
            overlay.set_arrow_geometry(arrow_preview_model(update.geometry));
            if update.changed {
                request_live_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_drag_finished(move |x1, y1, x2, y2, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let finished = {
                let mut guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
                let Some(draft) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                    overlay.set_preview_pending(false);
                    return;
                };
                let finished =
                    gesture_flow::finish_drag(draft, (x1, y1), (x2, y2), (view_w, view_h), scale);
                if matches!(finished.outcome, DragOutcome::Added | DragOutcome::TooSmall) {
                    overlay.set_can_undo(draft.can_undo());
                    overlay.set_can_redo(draft.can_redo());
                }
                finished
            };
            overlay.set_arrow_geometry(arrow_preview_model(finished.geometry));
            match finished.outcome {
                DragOutcome::Added => {
                    clear_draft_selection(&overlay);
                    overlay.set_draft_status("已添加标注".into());
                }
                DragOutcome::TooSmall => {
                    overlay.set_draft_status("拖动范围太小，未添加标注".into());
                }
                DragOutcome::InvalidStart => {
                    overlay.set_draft_status("请在截图范围内开始拖动".into());
                }
                DragOutcome::NotAllowed => {
                    overlay.set_preview_pending(false);
                    return;
                }
            }
            if finished.outcome.should_refresh() {
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }

    {
        let weak_overlay = overlay.as_weak();
        let stroke = Rc::clone(&overlay_freehand_points);
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_freehand_started(move |x, y, view_w, view_h| {
            let mut buffer = stroke.borrow_mut();
            let Some(overlay) = weak_overlay.upgrade() else {
                buffer.clear();
                return;
            };
            let scale = overlay.window().scale_factor();
            let guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
            let Some(draft) = guard.as_ref().and_then(|guard| guard.as_ref()) else {
                buffer.clear();
                overlay.set_freehand_points(freehand_model(buffer.preview()));
                return;
            };
            gesture_flow::begin_freehand(draft, &mut buffer, (x, y), (view_w, view_h), scale);
            overlay.set_freehand_points(freehand_model(buffer.preview()));
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let stroke = Rc::clone(&overlay_freehand_points);
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_freehand_moved(move |x, y, view_w, view_h| {
            let mut buffer = stroke.borrow_mut();
            if !buffer.is_active() {
                return;
            }
            let Some(overlay) = weak_overlay.upgrade() else {
                buffer.clear();
                return;
            };
            let scale = overlay.window().scale_factor();
            let guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
            let Some(draft) = guard.as_ref().and_then(|guard| guard.as_ref()) else {
                buffer.clear();
                overlay.set_freehand_points(freehand_model(buffer.preview()));
                return;
            };
            let _ =
                gesture_flow::move_freehand(draft, &mut buffer, (x, y), (view_w, view_h), scale);
            overlay.set_freehand_points(freehand_model(buffer.preview()));
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let stroke = Rc::clone(&overlay_freehand_points);
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_freehand_finished(move |x, y, view_w, view_h| {
            let mut buffer = stroke.borrow_mut();
            let Some(overlay) = weak_overlay.upgrade() else {
                buffer.clear();
                return;
            };
            let scale = overlay.window().scale_factor();
            let mut guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
            let Some(draft) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                buffer.clear();
                overlay.set_freehand_points(freehand_model(&[]));
                overlay.set_preview_pending(false);
                return;
            };
            let outcome =
                gesture_flow::finish_freehand(draft, &mut buffer, (x, y), (view_w, view_h), scale);
            overlay.set_freehand_points(freehand_model(buffer.preview()));
            match outcome {
                FreehandOutcome::Added => {
                    overlay.set_can_undo(draft.can_undo());
                    overlay.set_can_redo(draft.can_redo());
                    clear_draft_selection(&overlay);
                    overlay.set_draft_status("已添加标注".into());
                    drop(buffer);
                    drop(guard);
                    request_draft_preview(
                        weak_overlay.clone(),
                        Arc::clone(&draft_ui),
                        Arc::clone(&epoch),
                    );
                }
                FreehandOutcome::TooSmall => {
                    overlay.set_preview_pending(false);
                    overlay.set_draft_status("笔画太短，未添加标注".into());
                }
                FreehandOutcome::NoPoints => {
                    overlay.set_preview_pending(false);
                    overlay.set_draft_status("请在截图范围内开始拖动".into());
                }
                FreehandOutcome::NotAllowed => overlay.set_preview_pending(false),
            }
        });
    }

    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_text_anchor_chosen(move |x, y, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let mut guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
            let Some(draft) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                return;
            };
            match gesture_flow::choose_text_anchor(draft, (x, y), (view_w, view_h), scale) {
                TextAnchorOutcome::Placed => {
                    overlay.set_draft_status("文字输入：Enter 提交，Esc 取消".into());
                }
                TextAnchorOutcome::Invalid => {
                    overlay.set_has_text_anchor(false);
                    overlay.set_draft_status("请在截图范围内点击定位文字".into());
                }
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_text_submitted(move |text| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let content = text.to_string();
            if content.trim().is_empty() {
                overlay.set_draft_status("请输入文字内容".into());
                return;
            }
            let outcome = {
                let mut guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
                let Some(draft) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                    return;
                };
                let outcome = gesture_flow::submit_text(draft, &content);
                overlay.set_can_undo(draft.can_undo());
                overlay.set_can_redo(draft.can_redo());
                outcome
            };
            match outcome {
                TextOutcome::Added => {
                    overlay.set_has_text_anchor(false);
                    overlay.set_text_input("".into());
                    clear_draft_selection(&overlay);
                    overlay.set_draft_status("已添加文字标注".into());
                    request_draft_preview(
                        weak_overlay.clone(),
                        Arc::clone(&draft_ui),
                        Arc::clone(&epoch),
                    );
                }
                TextOutcome::Empty => overlay.set_draft_status("请输入文字内容".into()),
                TextOutcome::MissingAnchor => {
                    overlay.set_draft_status("请先在截图范围内点击文字位置".into());
                }
                TextOutcome::Rejected => overlay.set_draft_status("文字标注未添加".into()),
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_text_cancelled(move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let mut guard = lock_or_report(draft_ui.lock(), "ui.overlay.annotation_draft");
            let Some(draft) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                return;
            };
            gesture_flow::cancel_text(draft);
            overlay.set_has_text_anchor(false);
            overlay.set_text_input("".into());
            overlay.set_draft_status("已取消文字输入".into());
        });
    }
}
