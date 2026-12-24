// 取色器 Slint 交互：只读冻结帧，取样与放大由 picker 领域模块完成。
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;

use litecapper::app::capture_workspace::RegionDraft;
use litecapper::capture::Frame;
use litecapper::picker::{ColorFormat, LogicalRect, PixelSample};
use litecapper::region::logical_to_pixel_index;

use crate::RegionOverlay;

use super::runtime::OverlayRuntime;
use super::workspace::{update_live_size_label, update_live_size_label_for_edit};

#[derive(Default)]
pub(super) struct PickerUiState {
    pub(super) hex: bool,
    side: Option<litecapper::picker::MagnifierSide>,
    pub(super) drawing: bool,
    pub(super) visible: bool,
    pub(super) sample: Option<PixelSample>,
    pre_draft: Option<Arc<Frame>>,
}

pub(super) fn hide_picker(overlay: &RegionOverlay, state: &Arc<Mutex<PickerUiState>>) {
    if let Ok(mut s) = state.lock() {
        s.visible = false;
        s.sample = None;
        s.side = None;
    }
    overlay.set_picker_visible(false);
}

pub(super) fn bitmap_to_image(bitmap: &litecapper::picker::MagnifierBitmap) -> slint::Image {
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &bitmap.rgba,
        bitmap.width,
        bitmap.height,
    );
    slint::Image::from_rgba8(buffer)
}

/// 只读取原始冻结帧并生成小位图；不调用标注渲染，不触碰历史或交付状态。
pub(super) fn update_picker_at(
    overlay: &RegionOverlay,
    draft_slot: &Arc<Mutex<Option<RegionDraft>>>,
    frozen_source: &Arc<Mutex<Option<Arc<Frame>>>>,
    state: &Arc<Mutex<PickerUiState>>,
    pointer: (f32, f32),
) {
    if overlay.get_window_mode() || overlay.get_delivering() || overlay.get_has_text_anchor() {
        hide_picker(overlay, state);
        return;
    }
    let (drawing, hex, previous_side, frozen) = {
        let Ok(mut st) = state.lock() else {
            overlay.set_picker_visible(false);
            return;
        };
        if st.drawing {
            st.visible = false;
            st.sample = None;
            st.side = None;
            overlay.set_picker_visible(false);
            return;
        }
        let guard =
            litecapper::diagnostics::lock_or_report(draft_slot.lock(), "ui.overlay.picker_draft");
        let frozen = match guard.as_ref().and_then(|g| g.as_ref()) {
            Some(d) => Some(d.frozen_arc()),
            None => {
                if st.pre_draft.is_none() {
                    st.pre_draft = litecapper::diagnostics::lock_or_report(
                        frozen_source.lock(),
                        "ui.overlay.picker_frozen",
                    )
                    .and_then(|g| g.as_ref().map(Arc::clone));
                }
                st.pre_draft.clone()
            }
        };
        (st.drawing, st.hex, st.side, frozen)
    };
    let _ = drawing;
    let Some(frozen) = frozen else {
        hide_picker(overlay, state);
        return;
    };
    let scale = overlay.window().scale_factor();
    let Some(x) = logical_to_pixel_index(pointer.0, scale, frozen.width) else {
        hide_picker(overlay, state);
        return;
    };
    let Some(y) = logical_to_pixel_index(pointer.1, scale, frozen.height) else {
        hide_picker(overlay, state);
        return;
    };
    if overlay.get_editing()
        && let Ok(guard) = draft_slot.lock()
        && let Some(d) = guard.as_ref()
    {
        update_live_size_label_for_edit(overlay, d);
        if !d.is_adjusting_geometry() {
            let selection = d.effective_region().to_selection(scale);
            let inside = pointer.0 >= selection.x
                && pointer.0 <= selection.x + selection.width
                && pointer.1 >= selection.y
                && pointer.1 <= selection.y + selection.height;
            if !inside {
                drop(guard);
                hide_picker(overlay, state);
                return;
            }
        }
    }
    let Some(sample) = litecapper::picker::sample_pixel(&frozen, x, y) else {
        hide_picker(overlay, state);
        return;
    };
    let cell_px = litecapper::picker::magnifier_cell_px(scale);
    let Some(bitmap) = litecapper::picker::magnify(&frozen, (x, y), cell_px) else {
        hide_picker(overlay, state);
        return;
    };
    let grid = litecapper::picker::magnifier_grid_logical(scale);
    let widget = (
        litecapper::picker::MAGNIFIER_LOGICAL_SIDE.max(grid),
        grid + 48.0,
    );
    let viewport = (frozen.width as f32 / scale, frozen.height as f32 / scale);
    let toolbar = if overlay.get_editing() {
        Some(LogicalRect {
            x: overlay.get_toolbar_x(),
            y: overlay.get_toolbar_y(),
            width: overlay.get_toolbar_width(),
            height: overlay.get_toolbar_height(),
        })
    } else {
        None
    };
    let sw = overlay.get_sel_w();
    let sh = overlay.get_sel_h();
    let selection = if sw > 0.0 && sh > 0.0 {
        Some(LogicalRect {
            x: overlay.get_sel_x(),
            y: overlay.get_sel_y(),
            width: sw,
            height: sh,
        })
    } else {
        None
    };
    let Some(placed) = litecapper::picker::place_magnifier(
        pointer,
        viewport,
        widget,
        toolbar,
        selection,
        previous_side,
    ) else {
        hide_picker(overlay, state);
        return;
    };
    let format = if hex {
        ColorFormat::Hex
    } else {
        ColorFormat::Rgb
    };
    let readout = format.format(sample.color);
    let image = bitmap_to_image(&bitmap);
    overlay.set_picker_grid_side(grid);
    overlay.set_picker_width(widget.0);
    overlay.set_picker_height(widget.1);
    overlay.set_picker_x(placed.x);
    overlay.set_picker_y(placed.y);
    overlay.set_picker_image(image);
    overlay.set_picker_coordinate(format!("({}, {})", sample.x, sample.y).into());
    overlay.set_picker_color_text(readout.into());
    overlay.set_picker_swatch(slint::Color::from_rgb_u8(
        sample.color.r,
        sample.color.g,
        sample.color.b,
    ));
    overlay.set_picker_visible(true);
    if let Ok(mut st) = state.lock() {
        st.visible = true;
        st.sample = Some(sample);
        st.side = Some(placed.side);
    }
}

pub(super) fn wire(overlay: &Rc<RegionOverlay>, rt: &Rc<OverlayRuntime>) {
    let draft = Arc::clone(&rt.draft);
    let frozen_source = Arc::clone(&rt.frozen_source);
    let allow_picker = rt.allow_picker;
    let picker_state = Arc::clone(&rt.picker_state);
    {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_pointer_hover(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_resizing() {
                overlay.set_hovered_handle(-1);
            }
            if !allow_picker {
                return;
            }
            if !overlay.get_editing() && !overlay.get_window_mode() {
                let dims = litecapper::diagnostics::lock_or_report(
                    frozen_ui.lock(),
                    "ui.overlay.picker_frozen",
                )
                .and_then(|g| g.as_ref().map(|f| (f.width, f.height)));
                if let Some(dims) = dims {
                    update_live_size_label(&overlay, overlay.window().scale_factor(), dims);
                }
            }
            update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
        });
    }
    {
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_shift_toggle(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_picker_visible() {
                return;
            }
            let Ok(mut st) = state.lock() else {
                return;
            };
            if !st.visible {
                return;
            }
            st.hex = !st.hex;
            if let Some(sample) = st.sample {
                let format = if st.hex {
                    ColorFormat::Hex
                } else {
                    ColorFormat::Rgb
                };
                overlay.set_picker_color_text(format.format(sample.color).into());
            }
        });
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_drawing(move |drawing| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if drawing {
                hide_picker(&overlay, &state);
            }
            if let Ok(mut st) = state.lock() {
                st.drawing = drawing;
            }
        });
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_left_canvas(move || {
            if let Some(overlay) = weak.upgrade() {
                hide_picker(&overlay, &state);
            }
        });
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_copy(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_picker_visible() {
                return;
            }
            let payload = {
                let Ok(st) = state.lock() else {
                    return;
                };
                if !st.visible {
                    return;
                }
                let Some(sample) = st.sample else {
                    return;
                };
                Some(
                    if st.hex {
                        ColorFormat::Hex
                    } else {
                        ColorFormat::Rgb
                    }
                    .format(sample.color),
                )
            };
            let Some(value) = payload else {
                return;
            };
            match litecapper::export::clipboard::copy_text(&value) {
                Ok(()) => overlay.set_draft_status(format!("已复制颜色 {value}").into()),
                Err(err) => overlay.set_draft_status(format!("复制颜色失败：{err}").into()),
            }
        });
    }
}
