// 标注结果输出与窗口关闭：复制、保存、贴图共用壳层协调器与世代失效。
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use slint::{ComponentHandle, Image};

use litecapper::annotate;
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::capture::Frame;
use litecapper::settings::Settings;

use crate::shell::annotation::freehand_model;
use crate::shell::output::{
    AnnotationOutput, OutputDelivery, OutputTask, commit_pin, deliver_annotation,
};
use crate::{AnnotationEditor, MainWindow};

use super::{EditorHost, clear_editor_selection};

/// 独立标注窗口的输出：后台渲染及不涉及窗口的导出，UI 只提交状态或贴图窗口。
fn start_editor_output(
    editor: &AnnotationEditor,
    session_ui: Arc<Mutex<Option<AnnotationSession>>>,
    settings_ui: Arc<Mutex<Settings>>,
    output_gate: Arc<litecapper::app::capture_flow::OutputGate>,
    kind: AnnotationOutput,
) {
    let Some(task) = OutputTask::begin(&output_gate, || {
        let guard = session_ui.lock().ok()?;
        let session = guard.as_ref()?;
        Some((session.base_arc(), session.annotations().to_vec()))
    }) else {
        return;
    };
    let save_options = (kind == AnnotationOutput::Save).then(|| {
        settings_ui
            .lock()
            .map(|settings| settings.export_options())
            .unwrap_or_default()
    });
    editor.set_status(kind.pending_message().into());
    editor.set_output_busy(true);
    let weak_editor_thread = editor.as_weak();
    task.spawn(
        "ui.annotation.output_delivery",
        move |gate, ticket, (base, annotations): (Arc<Frame>, Vec<annotate::Annotation>)| {
            if !gate.is_current(ticket) {
                return None;
            }
            let rendered = annotate::render(&base, &annotations);
            if !gate.is_current(ticket) {
                return None;
            }
            Some(match rendered {
                Ok(frame) => deliver_annotation(
                    kind,
                    Arc::new(frame),
                    save_options.as_ref(),
                    "已贴图标注结果",
                ),
                Err(err) => Err(format!("{err}")),
            })
        },
        move |finish, result| {
            if !finish.released {
                return;
            }
            let Some(editor) = weak_editor_thread.upgrade() else {
                return;
            };
            editor.set_output_busy(false);
            if !finish.current {
                return;
            }
            let Some(result) = result else {
                return;
            };
            let message = match result {
                Ok(OutputDelivery::Done { message, .. }) => message,
                Ok(OutputDelivery::Pin {
                    frame,
                    success_message,
                }) => commit_pin(frame, success_message)
                    .map(|(_, message)| message)
                    .unwrap_or_else(|message| message),
                Err(message) => message,
            };
            editor.set_status(message.into());
        },
    );
}

impl EditorHost {
    pub(super) fn wire_output(&self, app: &MainWindow) {
        let current_settings = Arc::clone(&self.settings);
        let editor = &self.view;
        let annotation_session = Arc::clone(&self.session);
        let annotation_preview_queue = Arc::clone(&self.preview_queue);
        let editor_export_gate = Arc::clone(&self.output_gate);
        let freehand_points = Rc::clone(&self.freehand_points);

        // ---- 贴图、复制、保存：统一经 OutputTask 后台执行，按目标发布或提交结果 ----
        for kind in [
            AnnotationOutput::Pin,
            AnnotationOutput::Copy,
            AnnotationOutput::Save,
        ] {
            let weak_editor = editor.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let settings_ui = Arc::clone(&current_settings);
            let output_gate = Arc::clone(&editor_export_gate);
            let handler = move || {
                let Some(editor) = weak_editor.upgrade() else {
                    return;
                };
                start_editor_output(
                    &editor,
                    Arc::clone(&session_ui),
                    Arc::clone(&settings_ui),
                    Arc::clone(&output_gate),
                    kind,
                );
            };
            match kind {
                AnnotationOutput::Pin => editor.on_pin_requested(handler),
                AnnotationOutput::Copy => editor.on_copy_requested(handler),
                AnnotationOutput::Save => editor.on_save_requested(handler),
            }
        }

        {
            let weak_editor = editor.as_weak();
            let weak_app = app.as_weak();
            let session_ui = Arc::clone(&annotation_session);
            let epoch_ui = Arc::clone(&annotation_preview_queue);
            let output_gate = Arc::clone(&editor_export_gate);
            let stroke = Rc::clone(&freehand_points);
            editor.on_close_requested(move || {
                if let Ok(mut scheduler) = epoch_ui.lock() {
                    scheduler.invalidate();
                }
                output_gate.cancel();
                stroke.borrow_mut().clear();
                if let Some(editor) = weak_editor.upgrade() {
                    editor.hide().expect("隐藏标注窗口失败");
                    editor.set_preview(Image::default());
                    editor.set_preview_pending(false);
                    editor.set_output_busy(false);
                    editor.set_freehand_points(freehand_model(&[]));
                    clear_editor_selection(&editor);
                }
                if let Ok(mut guard) = session_ui.lock() {
                    *guard = None;
                }
                if let Some(app) = weak_app.upgrade() {
                    app.set_status("标注窗口已关闭".into());
                }
            });
        }
    }
}
