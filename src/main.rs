// litecapper 入口：只做窗口创建与 UI 回调接线，业务逻辑在 lib 暴露的模块里。
// 运行: cargo run
slint::include_modules!();

use std::sync::Arc;
use std::thread;

use slint::ComponentHandle;

use litecapper::app::capture_flow::{self, RegionAction};
use litecapper::region::Selection;

#[cfg(not(windows))]
use litecapper::capture::UnsupportedBackend;
#[cfg(windows)]
use litecapper::capture::XcapBackend;

fn main() {
    let app = MainWindow::new().expect("创建窗口失败");
    let overlay = RegionOverlay::new().expect("创建选区遮罩失败");
    let epoch = Arc::new(capture_flow::Epoch::default());

    // ---- 全屏截图（ROADMAP #2）----
    {
        let weak = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        app.on_capture(move || {
            if let Some(app) = weak.upgrade() {
                app.set_status("截图中…".into());
            }

            let request = epoch_ui.begin();
            let weak = weak.clone();
            let epoch_thread = Arc::clone(&epoch_ui);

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
                                format!("截图就绪：{}×{} 物理像素", frame.width, frame.height)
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
    {
        let weak_app = app.as_weak();
        let weak_overlay = overlay.as_weak();
        app.on_capture_region(move || {
            if let (Some(app), Some(overlay)) = (weak_app.upgrade(), weak_overlay.upgrade()) {
                app.hide().expect("隐藏主窗口失败");
                overlay.show().expect("显示选区遮罩失败");
                app.set_status("区域截图：拖动选择范围，Esc 取消".into());
            }
        });
    }

    // 用户拖选完成：逻辑像素 → 物理像素选区（换算集中在 region/），抓屏回传。
    {
        let weak_app = app.as_weak();
        let weak_overlay = overlay.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        overlay.on_region_selected(move |x, y, width, height| {
            let (Some(app), Some(overlay)) = (weak_app.upgrade(), weak_overlay.upgrade()) else {
                return;
            };
            overlay.hide().expect("隐藏选区遮罩失败");
            app.show().expect("恢复主窗口失败");

            // 遮罩是覆盖主屏的全屏窗口；用其 scale 与物理尺寸把逻辑选区换算为物理像素。
            let scale_factor = overlay.window().scale_factor();
            let size = overlay.window().size();
            let selection = Selection {
                x,
                y,
                width,
                height,
            };
            let region = match selection.to_region(scale_factor, (size.width, size.height)) {
                Ok(region) => region,
                Err(err) => {
                    app.set_status(format!("{err}").into());
                    return;
                }
            };

            app.set_status(
                format!("区域截图中：{}×{} 物理像素…", region.width, region.height).into(),
            );

            let request = epoch_ui.begin();
            let weak = weak_app.clone();
            let epoch_thread = Arc::clone(&epoch_ui);
            let region_for_thread = region;

            thread::spawn(move || {
                let backend = make_backend();
                let outcome = capture_flow::capture_region(
                    &backend,
                    request,
                    RegionAction::Confirm,
                    region_for_thread,
                );
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = weak.upgrade() {
                        match outcome {
                            capture_flow::RegionOutcome::Cancelled => {
                                app.set_status("已取消区域截图".into());
                            }
                            capture_flow::RegionOutcome::Captured { region, result } => {
                                // 过期结果直接丢弃（ADR-0003）。
                                if !epoch_thread.is_current(result.request) {
                                    return;
                                }
                                let status = match result.outcome {
                                    Ok(frame) => format!(
                                        "区域截图就绪：{}×{} 物理像素（选区 {}×{}）",
                                        frame.width, frame.height, region.width, region.height
                                    ),
                                    Err(err) => format!("{err}"),
                                };
                                app.set_status(status.into());
                            }
                        }
                    }
                });
            });
        });
    }

    // 用户按 Esc 取消：隐藏遮罩、恢复主窗口，不发起抓屏、不产生图像。
    {
        let weak_app = app.as_weak();
        let weak_overlay = overlay.as_weak();
        overlay.on_region_cancelled(move || {
            if let (Some(app), Some(overlay)) = (weak_app.upgrade(), weak_overlay.upgrade()) {
                overlay.hide().expect("隐藏选区遮罩失败");
                app.show().expect("恢复主窗口失败");
                app.set_status("已取消区域截图，未产生图像".into());
            }
        });
    }

    app.run().expect("运行 GUI 失败");
}

#[cfg(windows)]
fn make_backend() -> XcapBackend {
    XcapBackend
}

#[cfg(not(windows))]
fn make_backend() -> UnsupportedBackend {
    UnsupportedBackend
}
