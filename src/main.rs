// litecapper — 用 Rust + Slint 写的轻量截图工具
// 运行: cargo run
slint::include_modules!();

fn main() {
    let app = MainWindow::new().expect("创建窗口失败");

    // UI 里的「截图」按钮触发 capture()，在这里落到 Rust 侧逻辑。
    let weak = app.as_weak();
    app.on_capture(move || {
        if let Some(app) = weak.upgrade() {
            app.set_status("截图功能尚未实现".into());
        }
    });

    app.run().expect("运行 GUI 失败");
}
