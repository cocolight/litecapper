// 标注与草稿预览任务：PreviewQueue 世代调度与工作线程结果发布。
use std::sync::{Arc, Mutex};
use std::thread;

use litecapper::annotate;
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::capture_flow;
use litecapper::app::capture_workspace::{DraftSnapshot, RegionDraft};
use litecapper::capture::Frame;

use crate::{AnnotationEditor, RegionOverlay};

use super::frame_to_image;
use crate::shell::overlay::workspace::publish_draft_preview;

pub(in crate::shell) struct EditorPreviewJob {
    weak_editor: slint::Weak<AnnotationEditor>,
    base: Arc<Frame>,
    annotations: Vec<annotate::Annotation>,
}

/// 独占刷新屏幕预览（提交、撤销、删除、切工具等）；正式输出仍用 `session.compose()`。
pub(in crate::shell) fn request_preview(
    weak_editor: slint::Weak<AnnotationEditor>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
) {
    enqueue_editor_preview(weak_editor, session, queue, false);
}

/// 聚光灯拖动中的实时预览：不切世代，完成的帧及时发布，在途期间只保留最新手势快照。
pub(in crate::shell) fn request_live_preview(
    weak_editor: slint::Weak<AnnotationEditor>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
) {
    enqueue_editor_preview(weak_editor, session, queue, true);
}

fn enqueue_editor_preview(
    weak_editor: slint::Weak<AnnotationEditor>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
    live: bool,
) {
    let snapshot = {
        let Ok(guard) = session.lock() else {
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_preview_pending(false);
            }
            return;
        };
        let Some(session) = guard.as_ref() else {
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_preview_pending(false);
            }
            return;
        };
        (session.base_arc(), session.preview_annotations())
    };
    let payload = EditorPreviewJob {
        weak_editor,
        base: snapshot.0,
        annotations: snapshot.1,
    };
    let started = match queue.lock() {
        Ok(mut scheduler) => {
            if live {
                scheduler.request_live(payload)
            } else {
                scheduler.request_exclusive(payload)
            }
        }
        Err(_) => {
            litecapper::diagnostics::warn("ui.annotation.preview_queue", "state_poisoned");
            None
        }
    };
    if let Some(job) = started {
        spawn_editor_preview(job, queue);
    }
}

fn spawn_editor_preview(
    job: capture_flow::PreviewJob<EditorPreviewJob>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
) {
    let generation = job.generation;
    let EditorPreviewJob {
        weak_editor,
        base,
        annotations,
    } = job.payload;
    thread::spawn(move || {
        let result = annotate::render(&base, &annotations);
        litecapper::diagnostics::report_delivery(
            slint::invoke_from_event_loop(move || {
                let (publish, next) = queue
                    .lock()
                    .map(|mut scheduler| scheduler.finish(generation))
                    .unwrap_or((false, None));
                if publish && let Some(editor) = weak_editor.upgrade() {
                    match result {
                        Ok(frame) => editor.set_preview(frame_to_image(&frame)),
                        Err(err) => editor.set_status(format!("{err}").into()),
                    }
                    // 新预览与合成帧在同一 UI 回调内更新后再撤掉橡皮筋，避免矩形闪一下。
                    editor.set_preview_pending(false);
                }
                if let Some(next) = next {
                    spawn_editor_preview(next, Arc::clone(&queue));
                }
            }),
            "ui.annotation.preview_delivery",
        );
    });
}

pub(in crate::shell) struct DraftPreviewJob {
    weak_overlay: slint::Weak<RegionOverlay>,
    frozen: Arc<Frame>,
    snapshot: DraftSnapshot,
}

pub(in crate::shell) fn request_draft_preview(
    weak_overlay: slint::Weak<RegionOverlay>,
    draft: Arc<Mutex<Option<RegionDraft>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
) {
    enqueue_draft_preview(weak_overlay, draft, queue, false);
}

/// 拖动中的实时预览：完成的帧立即发布，在途期间只把待处理替换为最新手势快照。
pub(in crate::shell) fn request_live_draft_preview(
    weak_overlay: slint::Weak<RegionOverlay>,
    draft: Arc<Mutex<Option<RegionDraft>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
) {
    enqueue_draft_preview(weak_overlay, draft, queue, true);
}

fn enqueue_draft_preview(
    weak_overlay: slint::Weak<RegionOverlay>,
    draft: Arc<Mutex<Option<RegionDraft>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
    live: bool,
) {
    let snapshot = {
        let Ok(guard) = draft.lock() else {
            if let Some(overlay) = weak_overlay.upgrade() {
                overlay.set_preview_pending(false);
            }
            return;
        };
        let Some(draft) = guard.as_ref() else {
            if let Some(overlay) = weak_overlay.upgrade() {
                overlay.set_preview_pending(false);
            }
            return;
        };
        (draft.frozen_arc(), draft.effective_snapshot())
    };
    let payload = DraftPreviewJob {
        weak_overlay,
        frozen: snapshot.0,
        snapshot: snapshot.1,
    };
    let started = match queue.lock() {
        Ok(mut scheduler) => {
            if live {
                scheduler.request_live(payload)
            } else {
                scheduler.request_exclusive(payload)
            }
        }
        Err(_) => {
            litecapper::diagnostics::warn("ui.overlay.preview_queue", "state_poisoned");
            None
        }
    };
    if let Some(job) = started {
        spawn_draft_preview(job, queue);
    }
}

fn spawn_draft_preview(
    job: capture_flow::PreviewJob<DraftPreviewJob>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
) {
    let generation = job.generation;
    let DraftPreviewJob {
        weak_overlay,
        frozen,
        snapshot,
    } = job.payload;
    thread::spawn(move || {
        let shown_region = snapshot.region;
        let result = annotate::render_in_region(&frozen, shown_region, &snapshot.annotations);
        litecapper::diagnostics::report_delivery(
            slint::invoke_from_event_loop(move || {
                let (publish, next) = queue
                    .lock()
                    .map(|mut scheduler| scheduler.finish(generation))
                    .unwrap_or((false, None));
                if publish && let Some(overlay) = weak_overlay.upgrade() {
                    match result {
                        Ok(frame) => publish_draft_preview(&overlay, &frame, shown_region),
                        Err(err) => overlay.set_draft_status(format!("{err}").into()),
                    }
                    overlay.set_preview_pending(false);
                }
                if let Some(next) = next {
                    spawn_draft_preview(next, Arc::clone(&queue));
                }
            }),
            "ui.overlay.preview_delivery",
        );
    });
}
