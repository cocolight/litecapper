// litecapper 入口：只做窗口创建与 UI 回调接线，业务逻辑在 lib 暴露的模块里。
// 运行: cargo run
slint::include_modules!();

use std::sync::Arc;
use std::thread;

use litecapper::app::capture_flow;

#[cfg(not(windows))]
use litecapper::capture::UnsupportedBackend;
#[cfg(windows)]
use litecapper::capture::XcapBackend;

fn main() {
    let app = MainWindow::new().expect("创建窗口失败");
    let epoch = Arc::new(capture_flow::Epoch::default());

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
            #[cfg(windows)]
            let backend = XcapBackend;
            #[cfg(not(windows))]
            let backend = UnsupportedBackend;

            let result = capture_flow::capture(&backend, request);
            let _ = slint::invoke_from_event_loop(move || {
                // 过期结果直接丢弃（ADR-0003）：只响应最新一次点击。
                if !epoch_thread.is_current(result.request) {
                    return;
                }
                if let Some(app) = weak.upgrade() {
                    let status = match result.outcome {
                        Ok(frame) => format!("截图就绪：{}×{} 物理像素", frame.width, frame.height),
                        Err(err) => format!("{err}"),
                    };
                    app.set_status(status.into());
                }
            });
        });
    });

    app.run().expect("运行 GUI 失败");
}
