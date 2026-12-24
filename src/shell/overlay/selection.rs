// 遮罩选区几何手势：工具栏拖动、resize 与移动；只改视图和草稿，不直接处理标注交付。
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::app::capture_workspace::{
    RegionDraft, ToolbarDrag, hit_test_resize_handle, resize_handle_to_index,
};
use litecapper::region::ResizeHandle;

use crate::RegionOverlay;

use super::picker::{hide_picker, update_picker_at};
use super::runtime::OverlayRuntime;
use super::workspace::{drag_region_toolbar, publish_draft_geometry};
use crate::shell::annotation::preview::request_draft_preview;

pub(super) fn wire(overlay: &Rc<RegionOverlay>, rt: &Rc<OverlayRuntime>) {
    let draft = Arc::clone(&rt.draft);
    let preview_queue = Arc::clone(&rt.preview_queue);
    let frozen_source = Arc::clone(&rt.frozen_source);
    let allow_picker = rt.allow_picker;
    let picker_state = Arc::clone(&rt.picker_state);
    let toolbar_drag = Rc::clone(&rt.toolbar_drag);
    {
        let weak = overlay.as_weak();
        let drag_state = Rc::clone(&toolbar_drag);
        overlay.on_toolbar_drag_started(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_has_text_anchor() || overlay.get_delivering() {
                drag_state.set(None);
                return;
            }
            drag_state.set(Some(ToolbarDrag::begin(
                (overlay.get_toolbar_x(), overlay.get_toolbar_y()),
                (x, y),
            )));
        });
    }
    for finish in [false, true] {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let state = Arc::clone(&picker_state);
        let drag_state = Rc::clone(&toolbar_drag);
        let handler = move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                drag_state.set(None);
                return;
            };
            let Some(drag) = drag_state.get() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_has_text_anchor() || overlay.get_delivering() {
                drag_state.set(None);
                return;
            }
            drag_region_toolbar(&overlay, &draft_ui, drag, (x, y));
            hide_picker(&overlay, &state);
            if finish {
                drag_state.set(None);
            }
        };
        if finish {
            overlay.on_toolbar_drag_ended(handler);
        } else {
            overlay.on_toolbar_drag_moved(handler);
        }
    }
    {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_hover(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let handle = draft_ui
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref()
                        .map(|d| for_resize_hover(d, (x, y), overlay.window().scale_factor()))
                })
                .flatten();
            overlay.set_hovered_handle(handle.map(resize_handle_to_index).unwrap_or(-1));
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_resize_pressed(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_delivering() || overlay.get_has_text_anchor() {
                return;
            }
            let started = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let Some(handle) = for_resize_hover(draft, (x, y), overlay.window().scale_factor())
                else {
                    return;
                };
                if draft.begin_resize(handle) {
                    draft.clear_selection();
                    draft.set_text_anchor(None);
                    overlay.set_hovered_handle(resize_handle_to_index(handle));
                    true
                } else {
                    false
                }
            };
            if started {
                overlay.set_resizing(true);
                overlay.set_preview_pending(false);
                overlay.set_draft_status("拖动调整选区；Esc 取消本次调整".into());
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_dragged(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_resizing() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                if draft.update_resize((x, y), viewport, (1, 1)).is_none() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                overlay.set_hovered_handle(
                    draft
                        .resize_handle()
                        .map(resize_handle_to_index)
                        .unwrap_or(-1),
                );
                true
            };
            if changed {
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            }
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_released(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let outcome = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_resizing() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                draft.update_resize((x, y), viewport, (1, 1));
                let changed = draft.commit_resize();
                publish_draft_geometry(&overlay, draft);
                changed
            };
            overlay.set_resizing(false);
            overlay.set_hovered_handle(-1);
            overlay.set_draft_status(if outcome {
                "已调整选区".into()
            } else {
                "选区尺寸未改变".into()
            });
            request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_cancelled(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let cancelled = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.cancel_resize() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                true
            };
            if cancelled {
                overlay.set_resizing(false);
                overlay.set_hovered_handle(-1);
                overlay.set_draft_status("已取消本次选区调整".into());
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
                hide_picker(&overlay, &state);
            }
        });
    }
    {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_pressed(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_delivering() || overlay.get_has_text_anchor() {
                return;
            }
            let started = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if draft.begin_move((x, y)) {
                    draft.clear_selection();
                    draft.set_text_anchor(None);
                    true
                } else {
                    false
                }
            };
            if started {
                overlay.set_moving_region(true);
                overlay.set_preview_pending(false);
                overlay.set_draft_status("拖动移动选区；Esc 取消本次移动".into());
                if let Ok(mut st) = state.lock() {
                    st.drawing = false;
                }
                if allow_picker {
                    update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
                }
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_dragged(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_moving() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                if draft.update_move((x, y), viewport).is_none() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                true
            };
            if changed {
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            }
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_released(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let outcome = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_moving() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                draft.update_move((x, y), viewport);
                let changed = draft.commit_move();
                publish_draft_geometry(&overlay, draft);
                changed
            };
            overlay.set_moving_region(false);
            overlay.set_draft_status(if outcome {
                "已移动选区".into()
            } else {
                "选区位置未改变".into()
            });
            request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_cancelled(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let cancelled = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.cancel_move() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                true
            };
            if cancelled {
                overlay.set_moving_region(false);
                overlay.set_hovered_handle(-1);
                overlay.set_draft_status("已取消本次选区移动".into());
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
                hide_picker(&overlay, &state);
            }
        });
    }
    /// 只沿当前草稿物理边界做手柄命中，UI 不自行判断八个方向。
    fn for_resize_hover(
        draft: &RegionDraft,
        pointer: (f32, f32),
        scale: f32,
    ) -> Option<ResizeHandle> {
        hit_test_resize_handle(draft.region(), pointer, scale, 12.0)
    }
}
