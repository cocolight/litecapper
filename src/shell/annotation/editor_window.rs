// 独立标注窗口的 Slint 适配；状态转移由 AnnotationSession 负责。
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;

use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::annotation_controls::StrokeBuffer;
use litecapper::app::capture_flow;
use litecapper::capture::Frame;
use litecapper::export::LatestFrame;
use litecapper::settings::Settings;

use crate::{AnnotationEditor, MainWindow};

use super::preview::EditorPreviewJob;
use super::{frame_to_image, palette_model, slint_color};

/// 用新截图重置并展示标注工作台。只有成功写入会话才替换旧窗口内容。
fn open_annotation_frame(
    editor: &AnnotationEditor,
    session_ui: &Arc<Mutex<Option<AnnotationSession>>>,
    preview_queue: &Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
    output_gate: &Arc<capture_flow::OutputGate>,
    frame: std::sync::Arc<Frame>,
) -> bool {
    let session = AnnotationSession::open_shared(frame);
    let base_preview = frame_to_image(session.base());
    let (base_width, base_height) = session.base_size();
    let style = session.style();
    let Ok(mut slot) = session_ui.lock() else {
        return false;
    };
    *slot = Some(session);
    drop(slot);

    if let Ok(mut scheduler) = preview_queue.lock() {
        scheduler.invalidate();
    }
    output_gate.cancel();
    editor.set_preview(base_preview);
    editor.set_image_physical_width(base_width as f32);
    editor.set_image_physical_height(base_height as f32);
    editor.set_annotation_color(slint_color(style.color));
    editor.set_annotation_stroke_width(style.stroke_width());
    editor.set_stroke_width_value(style.stroke_width() as i32);
    editor.set_color_index(0);
    editor.set_size_index(1);
    editor.set_arrow_style_index(style.arrow_style.index());
    editor.set_active_tool(0);
    editor.set_can_undo(false);
    editor.set_can_redo(false);
    clear_editor_selection(editor);
    editor.set_has_text_anchor(false);
    editor.set_text_input("".into());
    editor.set_dragging(false);
    editor.set_preview_pending(false);
    editor.set_output_busy(false);
    editor.set_status("标注：选择工具后在画布上拖动或点击".into());
    editor.show().expect("显示标注窗口失败");
    editor.set_display_scale(editor.window().scale_factor());
    true
}

/// 清空标注窗口的选中高亮显示（选中态由 AnnotationSession 维护）。
fn clear_editor_selection(editor: &AnnotationEditor) {
    editor.set_has_selection(false);
    editor.set_selection_x(0.0);
    editor.set_selection_y(0.0);
    editor.set_selection_w(0.0);
    editor.set_selection_h(0.0);
}

/// 独立标注窗口的状态与视图宿主：视图只保存 Weak 回调引用，状态由这里持有。
pub(in crate::shell) struct EditorHost {
    view: AnnotationEditor,
    settings: Arc<Mutex<Settings>>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    preview_queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
    output_gate: Arc<capture_flow::OutputGate>,
    freehand_points: Rc<RefCell<StrokeBuffer>>,
}

impl EditorHost {
    pub(in crate::shell) fn new(settings: Arc<Mutex<Settings>>) -> Self {
        let view = AnnotationEditor::new().expect("创建标注窗口失败");
        view.set_palette(palette_model());
        Self {
            view,
            settings,
            session: Arc::new(Mutex::new(None)),
            preview_queue: Arc::new(Mutex::new(capture_flow::PreviewQueue::new())),
            output_gate: Arc::new(capture_flow::OutputGate::new(Arc::new(
                capture_flow::Epoch::default(),
            ))),
            freehand_points: Rc::new(RefCell::new(StrokeBuffer::default())),
        }
    }

    /// 注册主窗口「标注」入口：从最近一帧打开独立标注窗口。
    pub(in crate::shell) fn wire_open_button(&self, app: &MainWindow, latest: &LatestFrame) {
        let weak_app = app.as_weak();
        let weak_editor = self.view.as_weak();
        let latest_ui = latest.clone();
        let session_ui = Arc::clone(&self.session);
        let preview_epoch = Arc::clone(&self.preview_queue);
        let output_gate = Arc::clone(&self.output_gate);
        app.on_annotate(move || {
            let (Some(app), Some(editor)) = (weak_app.upgrade(), weak_editor.upgrade()) else {
                return;
            };
            let frame = match latest_ui.get_shared() {
                Ok(frame) => frame,
                Err(err) => {
                    app.set_status(format!("{err}").into());
                    return;
                }
            };
            if !open_annotation_frame(&editor, &session_ui, &preview_epoch, &output_gate, frame) {
                app.set_status("截图状态异常，请重试".into());
                return;
            }
            app.set_status("标注窗口已打开".into());
        });
    }

    /// 绑定标注窗口全部交互。回调捕获 Weak 视图与状态句柄，不形成自引用环。
    pub(in crate::shell) fn wire(&self, weak_app: slint::Weak<MainWindow>) {
        let Some(app_handle) = weak_app.upgrade() else {
            return;
        };
        self.wire_tools();
        self.wire_gestures();
        self.wire_actions();
        self.wire_output(&app_handle);
    }
}

mod actions;
mod gestures;
mod output;
mod tools;

#[cfg(test)]
mod tests;
