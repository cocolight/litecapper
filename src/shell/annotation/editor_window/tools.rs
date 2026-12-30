// 工具与样式选择：只更新当前会话样式与界面选中态。
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::annotate;
use litecapper::app::annotation_controls;

use super::super::preview::request_preview;
use super::super::slint_color;
use super::{EditorHost, clear_editor_selection};

impl EditorHost {
    pub(super) fn wire_tools(&self) {
        let editor = &self.view;
        let annotation_session = Arc::clone(&self.session);
        let annotation_preview_queue = Arc::clone(&self.preview_queue);
        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_tool_changed(move |index| {
                let (tool, had_preview) = {
                    let mut guard = match session_ui.lock() {
                        Ok(guard) => guard,
                        Err(_) => return,
                    };
                    let Some(session) = guard.as_mut() else {
                        return;
                    };
                    let Some(tool) = annotation_controls::select_tool(session, index) else {
                        return;
                    };
                    let had_preview = session.drag_preview().is_some();
                    (tool, had_preview)
                };
                if let Some(editor) = weak_editor.upgrade() {
                    editor.set_active_tool(index);
                    editor.set_preview_pending(false);
                    clear_editor_selection(&editor);
                    if tool != annotate::ToolKind::Text {
                        editor.set_has_text_anchor(false);
                    }
                    editor.set_status(format!("当前工具：{}", tool.name()).into());
                }
                if had_preview {
                    // 拖动中途切换工具：丢掉未提交的压暗预览，立即重绘已提交内容。
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                }
            });
        }

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            editor.on_color_changed(move |index| {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let Some((applied, color)) = annotation_controls::select_color(session, index)
                else {
                    return;
                };
                if let Some(editor) = weak_editor.upgrade() {
                    editor.set_color_index(applied);
                    editor.set_annotation_color(slint_color(color));
                }
            });
        }

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            editor.on_size_changed(move |index| {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let Some(size) = annotation_controls::select_size(session, index) else {
                    return;
                };
                if let Some(editor) = weak_editor.upgrade() {
                    editor.set_size_index(index);
                    editor.set_annotation_stroke_width(size.stroke_width());
                    editor.set_stroke_width_value(size.stroke_width() as i32);
                }
            });
        }

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            editor.on_stroke_width_changed(move |width| {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let applied = annotation_controls::select_stroke_width(session, width as f32);
                if let Some(editor) = weak_editor.upgrade() {
                    editor.set_stroke_width_value(applied as i32);
                    editor.set_annotation_stroke_width(applied);
                }
            });
        }

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            editor.on_arrow_style_changed(move |index| {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                if annotation_controls::select_arrow_style(session, index).is_none() {
                    return;
                }
                if let Some(editor) = weak_editor.upgrade() {
                    editor.set_arrow_style_index(index);
                }
            });
        }
    }
}
