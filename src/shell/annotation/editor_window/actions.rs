// 离散标注动作：撤销重做、序号、选择与删除。
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::annotate;

use super::super::preview::request_preview;
use super::{EditorHost, clear_editor_selection};

impl EditorHost {
    pub(super) fn wire_actions(&self) {
        let editor = &self.view;
        let annotation_session = Arc::clone(&self.session);
        let annotation_preview_queue = Arc::clone(&self.preview_queue);
        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_undo(move || {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let changed = {
                    let Ok(mut guard) = session_ui.lock() else {
                        return;
                    };
                    let Some(session) = guard.as_mut() else {
                        return;
                    };
                    let changed = session.undo();
                    if changed {
                        editor.set_can_undo(session.can_undo());
                        editor.set_can_redo(session.can_redo());
                    }
                    changed
                };
                if changed {
                    clear_editor_selection(&editor);
                    editor.set_has_text_anchor(false);
                    editor.set_status("已撤销一步".into());
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                }
            });
        }

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_redo(move || {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let changed = {
                    let Ok(mut guard) = session_ui.lock() else {
                        return;
                    };
                    let Some(session) = guard.as_mut() else {
                        return;
                    };
                    let changed = session.redo();
                    if changed {
                        editor.set_can_undo(session.can_undo());
                        editor.set_can_redo(session.can_redo());
                    }
                    changed
                };
                if changed {
                    clear_editor_selection(&editor);
                    editor.set_status("已重做一步".into());
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                }
            });
        }

        // ---- 序号标注（ROADMAP #10）：点击画布放置，编号自动递增 ----
        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_number_chosen(move |x, y, view_w, view_h| {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let scale = editor.window().scale_factor();
                let added = {
                    let Ok(mut guard) = session_ui.lock() else {
                        editor.set_status("标注状态异常，请重试".into());
                        return;
                    };
                    let Some(session) = guard.as_mut() else {
                        return;
                    };
                    let image_size = session.base_size();
                    let Some(point) =
                        annotate::view_to_image((x, y), (view_w, view_h), scale, image_size)
                    else {
                        editor.set_status("请在截图范围内点击".into());
                        return;
                    };
                    let added = session.add_number(point);
                    editor.set_can_undo(session.can_undo());
                    editor.set_can_redo(session.can_redo());
                    added
                };
                if added {
                    clear_editor_selection(&editor);
                    editor.set_status("已添加序号标注".into());
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                }
            });
        }

        // ---- 选择与删除单个标注（ROADMAP #10）----
        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            editor.on_select_chosen(move |x, y, view_w, view_h| {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let scale = editor.window().scale_factor();
                let bounds = {
                    let Ok(mut guard) = session_ui.lock() else {
                        editor.set_status("标注状态异常，请重试".into());
                        return;
                    };
                    let Some(session) = guard.as_mut() else {
                        return;
                    };
                    let image_size = session.base_size();
                    match annotate::view_to_image((x, y), (view_w, view_h), scale, image_size) {
                        Some(point) => session
                            .select_at(point)
                            .and_then(|_| session.selected_bounds()),
                        None => {
                            session.clear_selection();
                            None
                        }
                    }
                };
                match bounds {
                    Some((bx, by, bw, bh)) => {
                        editor.set_has_selection(true);
                        editor.set_selection_x(bx);
                        editor.set_selection_y(by);
                        editor.set_selection_w(bw);
                        editor.set_selection_h(bh);
                        editor.set_status("已选中标注：按 Delete 删除，按 Esc 取消选中".into());
                    }
                    None => {
                        clear_editor_selection(&editor);
                        editor.set_status("未选中标注".into());
                    }
                }
            });
        }

        {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            editor.on_delete_selected(move || {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                let changed = {
                    let Ok(mut guard) = session_ui.lock() else {
                        editor.set_status("标注状态异常，请重试".into());
                        return;
                    };
                    let Some(session) = guard.as_mut() else {
                        return;
                    };
                    let changed = session.delete_selected();
                    if changed {
                        editor.set_can_undo(session.can_undo());
                        editor.set_can_redo(session.can_redo());
                    }
                    changed
                };
                if changed {
                    clear_editor_selection(&editor);
                    editor.set_status("已删除选中标注".into());
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                }
            });
        }
    }
}
