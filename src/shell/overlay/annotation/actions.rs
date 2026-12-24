// 遮罩标注的离散动作与输出：撤销重做、序号/选择/删除，以及复制/保存/贴图交付。
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::annotate;

use super::super::finish_region_delivery;
use super::super::runtime::OverlayRuntime;
use super::super::workspace::{clear_draft_selection, publish_draft_geometry};
use crate::RegionOverlay;
use crate::shell::annotation::preview::request_draft_preview;
use crate::shell::output::{
    AnnotationOutput, OutputDelivery, OutputTask, commit_pin, deliver_annotation,
};

pub(super) fn wire(overlay: &Rc<RegionOverlay>, rt: &Rc<OverlayRuntime>) {
    let weak_app = rt.weak_app.clone();
    let latest = rt.latest.clone();
    let draft = Arc::clone(&rt.draft);
    let preview_queue = Arc::clone(&rt.preview_queue);
    let output_gate = Arc::clone(&rt.output_gate);
    let settings = Arc::clone(&rt.settings);
    for is_undo in [true, false] {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let handler = move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let changed = if is_undo { draft.undo() } else { draft.redo() };
                if changed {
                    publish_draft_geometry(&overlay, draft);
                }
                changed
            };
            if changed {
                clear_draft_selection(&overlay);
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
                overlay.set_draft_status(
                    if is_undo {
                        "已撤销一步"
                    } else {
                        "已重做一步"
                    }
                    .into(),
                );
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        };
        if is_undo {
            overlay.on_annotation_undo(handler);
        } else {
            overlay.on_annotation_redo(handler);
        }
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_number_chosen(move |x, y, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let added = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let image_size = draft.session().base_size();
                let Some(point) =
                    annotate::view_to_image((x, y), (view_w, view_h), scale, image_size)
                else {
                    overlay.set_draft_status("请在截图范围内点击".into());
                    return;
                };
                let added = draft.add_number(point);
                overlay.set_can_undo(draft.can_undo());
                overlay.set_can_redo(draft.can_redo());
                added
            };
            if added {
                clear_draft_selection(&overlay);
                overlay.set_draft_status("已添加序号标注".into());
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
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_select_chosen(move |x, y, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let bounds = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let image_size = draft.session().base_size();
                match annotate::view_to_image((x, y), (view_w, view_h), scale, image_size) {
                    Some(point) => {
                        draft.select_at(point);
                        draft.selected_bounds()
                    }
                    None => {
                        draft.clear_selection();
                        None
                    }
                }
            };
            match bounds {
                Some((bx, by, bw, bh)) => {
                    overlay.set_has_draft_selection(true);
                    overlay.set_draft_selection_x(bx);
                    overlay.set_draft_selection_y(by);
                    overlay.set_draft_selection_w(bw);
                    overlay.set_draft_selection_h(bh);
                    overlay.set_draft_status("已选中标注：按 Delete 删除，按 Esc 放弃截图".into());
                }
                None => {
                    clear_draft_selection(&overlay);
                    overlay.set_draft_status("未选中标注".into());
                }
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_delete_selected(move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let changed = draft.delete_selected();
                if changed {
                    overlay.set_can_undo(draft.can_undo());
                    overlay.set_can_redo(draft.can_redo());
                }
                changed
            };
            if changed {
                clear_draft_selection(&overlay);
                overlay.set_draft_status("已删除选中标注".into());
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }
    for delivery in [
        AnnotationOutput::Copy,
        AnnotationOutput::Save,
        AnnotationOutput::Pin,
    ] {
        let weak_overlay = overlay.as_weak();
        let weak_app_ui = weak_app.clone();
        let latest_ui = latest.clone();
        let draft_ui = Arc::clone(&draft);
        let output_gate_ui = Arc::clone(&output_gate);
        let settings_ui = Arc::clone(&settings);
        let handler = move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let Some(task) = OutputTask::begin(&output_gate_ui, || {
                let guard = draft_ui.lock().ok()?;
                let draft = guard.as_ref()?;
                if draft.is_adjusting_geometry() {
                    return None;
                }
                Some((draft.frozen_arc(), draft.snapshot()))
            }) else {
                return;
            };
            let save_options = (delivery == AnnotationOutput::Save).then(|| {
                settings_ui
                    .lock()
                    .map(|settings| settings.export_options())
                    .unwrap_or_default()
            });
            overlay.set_delivering(true);
            overlay.set_picker_visible(false);
            overlay.set_draft_status(delivery.pending_message().into());
            let weak_overlay_thread = weak_overlay.clone();
            let weak_app_thread = weak_app_ui.clone();
            let latest_thread = latest_ui.clone();
            let draft_thread = Arc::clone(&draft_ui);
            task.spawn(
                "ui.overlay.annotation_delivery",
                move |gate,
                      ticket,
                      (frozen, snapshot): (
                    Arc<litecapper::capture::Frame>,
                    litecapper::app::capture_workspace::DraftSnapshot,
                )| {
                    // 渲染与不涉及窗口的交付都在工作线程完成；过期任务在昂贵 I/O 前停止。
                    if !gate.is_current(ticket) {
                        return None;
                    }
                    let rendered =
                        annotate::render_in_region(&frozen, snapshot.region, &snapshot.annotations);
                    if !gate.is_current(ticket) {
                        return None;
                    }
                    Some(match rendered {
                        Ok(frame) => deliver_annotation(
                            delivery,
                            Arc::new(frame),
                            save_options.as_ref(),
                            "已贴图区域截图",
                        ),
                        Err(err) => Err(format!("{err}")),
                    })
                },
                move |finish, delivered| {
                    let (Some(app), Some(overlay)) =
                        (weak_app_thread.upgrade(), weak_overlay_thread.upgrade())
                    else {
                        return;
                    };
                    if !finish.released {
                        return;
                    }
                    overlay.set_delivering(false);
                    if !finish.current {
                        return;
                    }
                    let Some(delivered) = delivered else {
                        return;
                    };
                    match delivered {
                        Ok(OutputDelivery::Done { frame, message }) => finish_region_delivery(
                            &app,
                            &overlay,
                            &latest_thread,
                            &draft_thread,
                            frame,
                            message,
                        ),
                        Ok(OutputDelivery::Pin {
                            frame,
                            success_message,
                        }) => match commit_pin(frame, success_message) {
                            Ok((frame, message)) => finish_region_delivery(
                                &app,
                                &overlay,
                                &latest_thread,
                                &draft_thread,
                                frame,
                                message,
                            ),
                            Err(message) => {
                                overlay.set_draft_status(message.into());
                            }
                        },
                        Err(message) => {
                            overlay.set_draft_status(message.into());
                        }
                    }
                },
            );
        };
        match delivery {
            AnnotationOutput::Copy => overlay.on_annotation_copy_requested(handler),
            AnnotationOutput::Save => overlay.on_annotation_save_requested(handler),
            AnnotationOutput::Pin => overlay.on_annotation_pin_requested(handler),
        }
    }
}
