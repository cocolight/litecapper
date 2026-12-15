// litecapper 入口：只做窗口创建与 UI 回调接线，业务逻辑在 lib 暴露的模块里。
// 运行: cargo run
slint::include_modules!();

use std::sync::{Arc, Mutex};
use std::thread;

use slint::ComponentHandle;

use litecapper::app::capture_flow::{self, RegionAction};
use litecapper::capture::Frame;
use litecapper::export::{ExportReport, LatestFrame};
use litecapper::region::Selection;

#[cfg(not(windows))]
use litecapper::capture::UnsupportedBackend;
#[cfg(windows)]
use litecapper::capture::XcapBackend;

fn main() {
    let app = MainWindow::new().expect("创建窗口失败");
    let overlay = RegionOverlay::new().expect("创建选区遮罩失败");
    let epoch = Arc::new(capture_flow::Epoch::default());
    let latest = LatestFrame::default();
    // 区域截图的冻结底图：抓整屏后存入，拖选确认时从这里裁剪，不覆盖 LatestFrame。
    let frozen: Arc<Mutex<Option<Frame>>> = Arc::new(Mutex::new(None));

    // ---- 全屏截图（ROADMAP #2）----
    {
        let weak = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        app.on_capture(move || {
            if let Some(app) = weak.upgrade() {
                app.set_status("截图中…".into());
            }

            let request = epoch_ui.begin();
            let weak = weak.clone();
            let epoch_thread = Arc::clone(&epoch_ui);
            let latest_thread = latest_ui.clone();

            thread::spawn(move || {
                let backend = make_backend();
                let result = capture_flow::capture(&backend, request);
                let _ = slint::invoke_from_event_loop(move || {
                    // 过期结果直接丢弃（ADR-0003）：只响应最新一次点击。
                    if !epoch_thread.is_current(result.request) {
                        return;
                    }
                    if let Some(app) = weak.upgrade() {
                        let status = match result.outcome {
                            Ok(frame) => {
                                let size = (frame.width, frame.height);
                                latest_thread.set(frame);
                                format!("截图就绪：{}×{} 物理像素", size.0, size.1)
                            }
                            Err(err) => format!("{err}"),
                        };
                        app.set_status(status.into());
                    }
                });
            });
        });
    }

    // ---- 区域截图（ROADMAP #3）----
    // 先抓整屏作为冻结底图再显示遮罩（ADR-0004 §6「先捕获后显示」），
    // 遮罩显示冻结画面而非黑屏；确认后直接从冻结帧裁剪，避免隐藏遮罩后再抓屏的竞态。
    {
        let weak_app = app.as_weak();
        let weak_overlay = overlay.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let frozen_ui = Arc::clone(&frozen);
        app.on_capture_region(move || {
            if let (Some(app), Some(_overlay)) = (weak_app.upgrade(), weak_overlay.upgrade()) {
                app.set_status("区域截图：准备中…".into());
            }

            let request = epoch_ui.begin();
            let weak_app_thread = weak_app.clone();
            let weak_overlay_thread = weak_overlay.clone();
            let epoch_thread = Arc::clone(&epoch_ui);
            let frozen_thread = Arc::clone(&frozen_ui);

            thread::spawn(move || {
                let backend = make_backend();
                let result = capture_flow::capture(&backend, request);
                let _ = slint::invoke_from_event_loop(move || {
                    // 过期结果直接丢弃（ADR-0003）：只响应最新一次点击。
                    if !epoch_thread.is_current(result.request) {
                        return;
                    }
                    let (Some(app), Some(overlay)) =
                        (weak_app_thread.upgrade(), weak_overlay_thread.upgrade())
                    else {
                        return;
                    };
                    match result.outcome {
                        Ok(frame) => {
                            if !frame.has_consistent_buffer() {
                                app.set_status("截图数据不完整，无法进入区域截图".into());
                                return;
                            }
                            let buffer =
                                slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                                    &frame.rgba,
                                    frame.width,
                                    frame.height,
                                );
                            overlay.set_frozen(slint::Image::from_rgba8(buffer));
                            match frozen_thread.lock() {
                                Ok(mut slot) => *slot = Some(frame),
                                Err(_) => {
                                    app.set_status("截图状态异常，请重试".into());
                                    return;
                                }
                            }
                            // 先设好底图再显示，首帧就是冻结画面而不是黑屏。
                            overlay.show().expect("显示选区遮罩失败");
                            app.set_status("区域截图：拖动选择范围，Esc 取消".into());
                        }
                        Err(err) => {
                            app.set_status(format!("{err}").into());
                        }
                    }
                });
            });
        });
    }

    // 用户拖选完成：逻辑像素 → 物理像素选区（换算集中在 region/），从冻结帧裁剪。
    {
        let weak_app = app.as_weak();
        let weak_overlay = overlay.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        overlay.on_region_selected(move |x, y, width, height| {
            let (Some(app), Some(overlay)) = (weak_app.upgrade(), weak_overlay.upgrade()) else {
                return;
            };
            overlay.hide().expect("隐藏选区遮罩失败");
            overlay.set_frozen(slint::Image::default());

            let frozen_frame = match frozen_ui.lock() {
                Ok(mut slot) => slot.take(),
                Err(_) => {
                    app.set_status("截图状态异常，请重试".into());
                    return;
                }
            };
            let Some(frozen_frame) = frozen_frame else {
                app.set_status("区域截图已失效，请重新点击区域截图".into());
                return;
            };

            // 遮罩是覆盖主屏的全屏窗口；用其 scale 与冻结帧物理尺寸把逻辑选区换算为物理像素。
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
                    app.set_status(format!("{err}").into());
                    return;
                }
            };

            let request = epoch_ui.begin();
            let outcome =
                capture_flow::capture_region(&frozen_frame, request, RegionAction::Confirm, region);
            match outcome {
                capture_flow::RegionOutcome::Cancelled => {
                    app.set_status("已取消区域截图".into());
                }
                capture_flow::RegionOutcome::Captured { region, result } => {
                    let status = match result.outcome {
                        Ok(frame) => {
                            let size = (frame.width, frame.height);
                            latest_ui.set(frame);
                            format!(
                                "区域截图就绪：{}×{} 物理像素（选区 {}×{}）",
                                size.0, size.1, region.width, region.height
                            )
                        }
                        Err(err) => format!("{err}"),
                    };
                    app.set_status(status.into());
                }
            }
        });
    }

    // 用户按 Esc 取消：隐藏遮罩、清空冻结帧，不产生图像。
    {
        let weak_app = app.as_weak();
        let weak_overlay = overlay.as_weak();
        let frozen_ui = Arc::clone(&frozen);
        overlay.on_region_cancelled(move || {
            if let (Some(app), Some(overlay)) = (weak_app.upgrade(), weak_overlay.upgrade()) {
                overlay.hide().expect("隐藏选区遮罩失败");
                overlay.set_frozen(slint::Image::default());
                if let Ok(mut slot) = frozen_ui.lock() {
                    *slot = None;
                }
                app.set_status("已取消区域截图，未产生图像".into());
            }
        });
    }

    // ---- 导出（ROADMAP #4）：把最近一帧写 PNG 并复制到剪贴板 ----
    {
        let weak = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        app.on_export_image(move || {
            let frame = match latest_ui.get() {
                Ok(frame) => frame,
                Err(err) => {
                    if let Some(app) = weak.upgrade() {
                        app.set_status(format!("{err}").into());
                    }
                    return;
                }
            };
            if let Some(app) = weak.upgrade() {
                app.set_status("导出中…".into());
            }

            let request = epoch_ui.begin();
            let weak_thread = weak.clone();
            let epoch_thread = Arc::clone(&epoch_ui);

            thread::spawn(move || {
                // PNG 编码与剪贴板写入在工作线程执行，不阻塞 UI（ADR-0003/0005）。
                let report = litecapper::export::export_both(frame);
                let _ = slint::invoke_from_event_loop(move || {
                    if !epoch_thread.is_current(request) {
                        return;
                    }
                    if let Some(app) = weak_thread.upgrade() {
                        app.set_status(format_status(report).into());
                    }
                });
            });
        });
    }

    app.run().expect("运行 GUI 失败");
}

/// 把导出汇总拼成一行 status；部分失败保留两个目标各自的文案。
fn format_status(report: ExportReport) -> String {
    let png = match report.png {
        Ok(outcome) => format!("{}: {}", outcome.target, outcome.detail),
        Err(err) => format!("PNG 失败: {err}"),
    };
    let clipboard = match report.clipboard {
        Ok(outcome) => format!("{}: {}", outcome.target, outcome.detail),
        Err(err) => format!("剪贴板: {err}"),
    };
    format!("导出完成 — {png}；{clipboard}")
}

#[cfg(windows)]
fn make_backend() -> XcapBackend {
    XcapBackend
}

#[cfg(not(windows))]
fn make_backend() -> UnsupportedBackend {
    UnsupportedBackend
}
