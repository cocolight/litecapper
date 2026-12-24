// 首次选区落定与取消：把拖选/窗口命中的结果接入草稿编辑、长截图或取消清理。
use std::rc::Rc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use slint::ComponentHandle;

use litecapper::app::capture_flow;
use litecapper::app::scroll_flow::{self, LongCaptureError, LongCaptureOptions};
use litecapper::platform::ScrollInput;
use litecapper::region::Selection;

use crate::RegionOverlay;
use crate::shell::annotation::freehand_model;
use crate::shell::main_window::{format_status, show_main_window_front};

use super::runtime::OverlayRuntime;
use super::workspace::{clear_draft_selection, enter_editor_workspace};
use super::{OverlayMode, PlatformScrollDriver, make_backend};

pub(super) fn wire_selection(
    overlay: &Rc<RegionOverlay>,
    rt: &Rc<OverlayRuntime>,
    epoch: &Arc<capture_flow::Epoch>,
    mode: OverlayMode,
) {
    let weak_app = rt.weak_app.clone();
    let epoch = Arc::clone(epoch);
    let latest = rt.latest.clone();
    let frozen = Arc::clone(&rt.frozen_source);
    let settings = Arc::clone(&rt.settings);
    let draft = Arc::clone(&rt.draft);
    let draft_preview_queue = Arc::clone(&rt.preview_queue);
    // 用户拖选完成：逻辑像素 → 物理像素选区（换算集中在 region/）。
    {
        let weak_app_cb = weak_app.clone();
        let weak_overlay = overlay.as_weak();
        let epoch_cb = Arc::clone(&epoch);
        let latest_cb = latest.clone();
        let frozen_cb = Arc::clone(&frozen);
        let settings_cb = Arc::clone(&settings);
        let draft_cb = Arc::clone(&draft);
        let preview_epoch_cb = Arc::clone(&draft_preview_queue);
        overlay.on_region_selected(move |x, y, width, height| {
            let (Some(app), Some(overlay)) = (weak_app_cb.upgrade(), weak_overlay.upgrade()) else {
                return;
            };

            let frozen_frame = match frozen_cb.lock() {
                Ok(mut slot) => slot.take(),
                Err(_) => {
                    overlay.hide().expect("隐藏选区遮罩失败");
                    app.set_status("截图状态异常，请重试".into());
                    return;
                }
            };
            let Some(frozen_frame) = frozen_frame else {
                overlay.hide().expect("隐藏选区遮罩失败");
                app.set_status("区域截图已失效，请重新点击截图".into());
                return;
            };

            // 遮罩是覆盖主屏的窗口；用其 scale 与冻结帧物理尺寸把逻辑选区换算为物理像素。
            let scale_factor = overlay.window().scale_factor();
            let selection = Selection {
                x,
                y,
                width,
                height,
            };
            let region = match selection
                .to_region(scale_factor, (frozen_frame.width, frozen_frame.height))
            {
                Ok(region) => region,
                Err(err) => {
                    // 零面积或越界选区不关闭遮罩，保留冻结帧让用户重新拖选或按 Esc 取消。
                    if let Ok(mut slot) = frozen_cb.lock() {
                        *slot = Some(frozen_frame);
                    }
                    app.set_status(format!("{err}").into());
                    return;
                }
            };

            // 长截图期间隐藏主窗口，避免它遮挡选区、出现在后续抓帧里或挡住滚轮目标；
            // 先隐藏主窗口再隐藏遮罩，避免两者交替时屏幕闪一下。
            if mode == OverlayMode::Long {
                app.hide().expect("隐藏主窗口失败");
                overlay.hide().expect("隐藏选区遮罩失败");
            }

            if mode == OverlayMode::Long {
                let request = epoch_cb.begin();
                let first_frame = match frozen_frame.crop(&region) {
                    Ok(frame) => frame,
                    Err(err) => {
                        if let Some(app) = weak_app_cb.upgrade() {
                            show_main_window_front(&app);
                            app.set_status(format!("{err}").into());
                        }
                        return;
                    }
                };
                let center_x = frozen_frame.origin_x + region.x + (region.width / 2) as i32;
                let center_y = frozen_frame.origin_y + region.y + (region.height / 2) as i32;
                let export_options = settings_cb
                    .lock()
                    .map(|settings| settings.export_options())
                    .unwrap_or_default();

                let weak_app_thread = weak_app_cb.clone();
                let epoch_thread = Arc::clone(&epoch_cb);
                let latest_thread = latest_cb.clone();
                thread::spawn(move || {
                    // 等待遮罩与主窗口彻底隐藏、桌面恢复后再向选区中心窗口投递滚轮。
                    thread::sleep(Duration::from_millis(200));
                    let input = ScrollInput::new();
                    let outcome = match input.wheel_target_at(center_x, center_y) {
                        Ok(target) => {
                            let scroller = PlatformScrollDriver { target };
                            let backend = make_backend();
                            let options = LongCaptureOptions::default();
                            let epoch_check = Arc::clone(&epoch_thread);
                            scroll_flow::run_long_capture(
                                &backend,
                                &scroller,
                                &region,
                                first_frame,
                                &options,
                                thread::sleep,
                                move || epoch_check.is_current(request),
                            )
                        }
                        Err(err) => Err(LongCaptureError::Scroll(err)),
                    };

                    let (message, captured) = match outcome {
                        Ok(result) if epoch_thread.is_current(request) => {
                            let size = (result.frame.width, result.frame.height);
                            let suffix = if result.stopped_by_limit {
                                "（达到长度上限）"
                            } else {
                                ""
                            };
                            let report =
                                litecapper::export::export_both(&result.frame, &export_options);
                            latest_thread.set_shared(Arc::new(result.frame));
                            (
                                Some(format!(
                                    "长截图完成：{}×{} 物理像素（{} 帧）{suffix} — {}",
                                    size.0,
                                    size.1,
                                    result.frame_count,
                                    format_status(report)
                                )),
                                true,
                            )
                        }
                        Ok(_) | Err(LongCaptureError::Cancelled) => (None, false),
                        Err(err) => (Some(format!("{err}")), false),
                    };
                    litecapper::diagnostics::report_delivery(
                        slint::invoke_from_event_loop(move || {
                            if let Some(app) = weak_app_thread.upgrade() {
                                // 无论成功、失败还是被新操作取代，都恢复并置前显示主窗口。
                                show_main_window_front(&app);
                                if let (true, Some(message)) =
                                    (epoch_thread.is_current(request), message)
                                {
                                    app.set_status(message.into());
                                }
                                if epoch_thread.is_current(request) && captured {
                                    app.set_has_capture(true);
                                }
                            }
                        }),
                        "ui.overlay.long_capture_delivery",
                    );
                });
                return;
            }

            // 松开只落定可编辑草稿，不裁最终输出也不更新最近截图；交付时才确认。
            if let Err(err) = enter_editor_workspace(
                &overlay,
                &frozen_cb,
                &draft_cb,
                &preview_epoch_cb,
                frozen_frame,
                selection,
                scale_factor,
                "拖动可移动整个选区；点标注工具或按快捷键开始标注",
            ) {
                overlay.set_draft_status(err.clone().into());
                app.set_status(format!("选区无效：{err}").into());
            }
        });
    }
}

pub(super) fn wire_cancel(overlay: &Rc<RegionOverlay>, rt: &Rc<OverlayRuntime>, mode: OverlayMode) {
    let weak_app = rt.weak_app.clone();
    let frozen = Arc::clone(&rt.frozen_source);
    let draft = Arc::clone(&rt.draft);
    let draft_preview_queue = Arc::clone(&rt.preview_queue);
    let draft_output_gate = Arc::clone(&rt.output_gate);
    // 用户按 Esc 取消：隐藏遮罩、清空冻结帧，不产生图像。
    {
        let weak_app_cb = weak_app.clone();
        let weak_overlay = overlay.as_weak();
        let frozen_cb = Arc::clone(&frozen);
        let draft_cb = Arc::clone(&draft);
        let preview_epoch_cb = Arc::clone(&draft_preview_queue);
        let output_gate_cb = Arc::clone(&draft_output_gate);
        let freehand_cb = Rc::clone(&rt.freehand_points);
        overlay.on_region_cancelled(move || {
            if let (Some(app), Some(overlay)) = (weak_app_cb.upgrade(), weak_overlay.upgrade()) {
                if let Ok(mut scheduler) = preview_epoch_cb.lock() {
                    scheduler.invalidate();
                }
                output_gate_cb.cancel();
                freehand_cb.borrow_mut().clear();
                overlay.hide().expect("隐藏选区遮罩失败");
                overlay.set_editing(false);
                overlay.set_delivering(false);
                overlay.set_dragging(false);
                overlay.set_preview_pending(false);
                overlay.set_draft_preview(slint::Image::default());
                overlay.set_frozen(slint::Image::default());
                overlay.set_freehand_points(freehand_model(&[]));
                overlay.set_toolbar_manual(false);
                overlay.set_has_text_anchor(false);
                overlay.set_size_label_visible(false);
                overlay.set_hovered_handle(-1);
                overlay.set_resizing(false);
                overlay.set_moving_region(false);
                overlay.set_picker_visible(false);
                overlay.set_text_input("".into());
                clear_draft_selection(&overlay);
                if let Ok(mut slot) = frozen_cb.lock() {
                    *slot = None;
                }
                if let Ok(mut slot) = draft_cb.lock() {
                    *slot = None;
                }
                let status = if mode == OverlayMode::Long {
                    "已取消长截图，未产生图像"
                } else if mode == OverlayMode::Full {
                    "已取消全屏截图，未产生图像"
                } else if mode == OverlayMode::Window {
                    "已取消窗口截图，未产生图像"
                } else {
                    "已取消区域截图，未产生图像"
                };
                app.set_status(status.into());
            }
        });
    }
}
