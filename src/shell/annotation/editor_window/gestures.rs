// 连续手势宿主适配：本模块持有目标锁并发布属性与预览；坐标映射、候选、提交结果和失效清理由 app::gesture_flow 决定。
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::app::gesture_flow::{
    self, DragOutcome, FreehandOutcome, TextAnchorOutcome, TextOutcome,
};
use litecapper::diagnostics::lock_or_report;

use super::super::preview::{request_live_preview, request_preview};
use super::super::{arrow_preview_model, freehand_model};
use super::{EditorHost, clear_editor_selection};

impl EditorHost {
    pub(super) fn wire_gestures(&self) {
        let editor = &self.view;
        let annotation_session = Arc::clone(&self.session);
        let annotation_preview_queue = Arc::clone(&self.preview_queue);
        let editor_freehand_points = Rc::clone(&self.freehand_points);

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_drag_updated(move |x1, y1, x2, y2, view_w, view_h| {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let scale = editor.window().scale_factor();
                let update = {
                    let mut guard =
                        lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                    let Some(session) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                        return;
                    };
                    gesture_flow::update_drag(session, (x1, y1), (x2, y2), (view_w, view_h), scale)
                };
                editor.set_arrow_geometry(arrow_preview_model(update.geometry));
                if update.changed {
                    // 实时拖动只替换尚未开始的旧手势，不让每个移动作废已完成的中间帧。
                    request_live_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                }
            });
        }
        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_drag_finished(move |x1, y1, x2, y2, view_w, view_h| {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let scale = editor.window().scale_factor();
                let finished = {
                    let mut guard =
                        lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                    let Some(session) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                        editor.set_preview_pending(false);
                        return;
                    };
                    let finished = gesture_flow::finish_drag(
                        session,
                        (x1, y1),
                        (x2, y2),
                        (view_w, view_h),
                        scale,
                    );
                    if finished.outcome != DragOutcome::InvalidStart {
                        editor.set_can_undo(session.can_undo());
                        editor.set_can_redo(session.can_redo());
                    }
                    finished
                };
                editor.set_arrow_geometry(arrow_preview_model(finished.geometry));
                match finished.outcome {
                    DragOutcome::Added => {
                        clear_editor_selection(&editor);
                        editor.set_status("已添加标注".into());
                    }
                    DragOutcome::TooSmall => editor.set_status("拖动范围太小，未添加标注".into()),
                    DragOutcome::InvalidStart => {
                        editor.set_status("请在截图范围内开始拖动".into());
                    }
                    DragOutcome::NotAllowed => {
                        editor.set_preview_pending(false);
                        return;
                    }
                }
                if finished.outcome.should_refresh() {
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                }
            });
        }

        // 自由画笔：宿主只发布共享缓冲的预览，提交与失效清理由 gesture_flow 决定。
        {
            let weak_editor = editor.as_weak();
            let stroke = Rc::clone(&editor_freehand_points);
            let session_ui = Arc::clone(&annotation_session);
            editor.on_freehand_started(move |x, y, view_w, view_h| {
                let mut buffer = stroke.borrow_mut();
                let Some(editor) = weak_editor.upgrade() else {
                    buffer.clear();
                    return;
                };
                let scale = editor.window().scale_factor();
                let guard = lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                let Some(session) = guard.as_ref().and_then(|guard| guard.as_ref()) else {
                    buffer.clear();
                    editor.set_freehand_points(freehand_model(buffer.preview()));
                    return;
                };
                gesture_flow::begin_freehand(session, &mut buffer, (x, y), (view_w, view_h), scale);
                editor.set_freehand_points(freehand_model(buffer.preview()));
            });
        }
        {
            let weak_editor = editor.as_weak();
            let stroke = Rc::clone(&editor_freehand_points);
            let session_ui = Arc::clone(&annotation_session);
            editor.on_freehand_moved(move |x, y, view_w, view_h| {
                let mut buffer = stroke.borrow_mut();
                if !buffer.is_active() {
                    return;
                }
                let Some(editor) = weak_editor.upgrade() else {
                    buffer.clear();
                    return;
                };
                let scale = editor.window().scale_factor();
                let guard = lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                let Some(session) = guard.as_ref().and_then(|guard| guard.as_ref()) else {
                    buffer.clear();
                    editor.set_freehand_points(freehand_model(buffer.preview()));
                    return;
                };
                let _ = gesture_flow::move_freehand(
                    session,
                    &mut buffer,
                    (x, y),
                    (view_w, view_h),
                    scale,
                );
                editor.set_freehand_points(freehand_model(buffer.preview()));
            });
        }
        {
            let weak_editor = editor.as_weak();
            let stroke = Rc::clone(&editor_freehand_points);
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_freehand_finished(move |x, y, view_w, view_h| {
                let mut buffer = stroke.borrow_mut();
                let Some(editor) = weak_editor.upgrade() else {
                    buffer.clear();
                    return;
                };
                let scale = editor.window().scale_factor();
                let mut guard = lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                let Some(session) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                    buffer.clear();
                    editor.set_freehand_points(freehand_model(&[]));
                    editor.set_preview_pending(false);
                    return;
                };
                let outcome = gesture_flow::finish_freehand(
                    session,
                    &mut buffer,
                    (x, y),
                    (view_w, view_h),
                    scale,
                );
                editor.set_freehand_points(freehand_model(buffer.preview()));
                match outcome {
                    FreehandOutcome::Added => {
                        editor.set_can_undo(session.can_undo());
                        editor.set_can_redo(session.can_redo());
                        clear_editor_selection(&editor);
                        editor.set_status("已添加标注".into());
                        drop(buffer);
                        drop(guard);
                        request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                    }
                    FreehandOutcome::TooSmall => {
                        editor.set_preview_pending(false);
                        editor.set_status("笔画太短，未添加标注".into());
                    }
                    FreehandOutcome::NoPoints => {
                        editor.set_preview_pending(false);
                        editor.set_status("请在截图范围内开始拖动".into());
                    }
                    FreehandOutcome::NotAllowed => editor.set_preview_pending(false),
                }
            });
        }

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            editor.on_text_anchor_chosen(move |x, y, view_w, view_h| {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let scale = editor.window().scale_factor();
                let mut guard = lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                let Some(session) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                    return;
                };
                match gesture_flow::choose_text_anchor(session, (x, y), (view_w, view_h), scale) {
                    TextAnchorOutcome::Placed => {
                        editor.set_status("文字输入：Enter 提交，Esc 取消".into());
                    }
                    TextAnchorOutcome::Invalid => {
                        editor.set_has_text_anchor(false);
                        editor.set_status("请在截图范围内点击定位文字".into());
                    }
                }
            });
        }
        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_text_submitted(move |text| {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let content = text.to_string();
                if content.trim().is_empty() {
                    editor.set_status("请输入文字内容".into());
                    return;
                }
                let outcome = {
                    let mut guard =
                        lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                    let Some(session) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                        return;
                    };
                    let outcome = gesture_flow::submit_text(session, &content);
                    editor.set_can_undo(session.can_undo());
                    editor.set_can_redo(session.can_redo());
                    outcome
                };
                match outcome {
                    TextOutcome::Added => {
                        editor.set_has_text_anchor(false);
                        editor.set_text_input("".into());
                        clear_editor_selection(&editor);
                        editor.set_status("已添加文字标注".into());
                        request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                    }
                    TextOutcome::Empty => editor.set_status("请输入文字内容".into()),
                    TextOutcome::MissingAnchor => {
                        editor.set_status("请先在画布上点击文字位置".into());
                    }
                    TextOutcome::Rejected => editor.set_status("文字标注未添加".into()),
                }
            });
        }
        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            editor.on_text_cancelled(move || {
                let mut guard = lock_or_report(session_ui.lock(), "ui.annotation.editor_session");
                let Some(session) = guard.as_mut().and_then(|guard| guard.as_mut()) else {
                    return;
                };
                gesture_flow::cancel_text(session);
                if let Some(editor) = weak_editor.upgrade() {
                    editor.set_has_text_anchor(false);
                    editor.set_text_input("".into());
                    editor.set_status("已取消文字输入".into());
                }
            });
        }
    }
}
