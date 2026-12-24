// 主窗口与公共窗口辅助：动作入口只转发到各自模块。
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;

use litecapper::app::capture_flow;
use litecapper::capture::Frame;
use litecapper::export::{ExportReport, LatestFrame};
#[cfg(windows)]
use litecapper::platform;
use litecapper::settings::Settings;

use crate::{AboutWindow, MainWindow};

use super::annotation::editor_window::EditorHost;
use super::output::OutputTask;
use super::overlay::{OverlayMode, start_region_capture};
use super::pin_window::open_pin_window;

/// 把启动期警告（配置损坏、平台初始化提示等）合并显示到主窗口状态栏。
pub(super) fn apply_startup_warnings(app: &MainWindow, warnings: &[String]) {
    if !warnings.is_empty() {
        app.set_status(warnings.join("；").into());
    }
}

/// 显示并置前关于窗口；主窗口菜单与托盘菜单共用。
pub(super) fn show_about_window(about: &AboutWindow) {
    let window = about.window();
    if window.is_minimized() {
        window.set_minimized(false);
    }
    if !window.is_visible() {
        about.show().expect("显示关于窗口失败");
    }
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        platform::bring_window_to_front(hwnd);
    }
}

/// 恢复并置前显示主窗口；仅在需要时改变最小化/可见状态，避免多余的窗口状态切换引发布局闪动。
pub(super) fn show_main_window_front(app: &MainWindow) {
    let window = app.window();
    if window.is_minimized() {
        window.set_minimized(false);
    }
    if !window.is_visible() {
        app.show().expect("显示主窗口失败");
    }
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        platform::bring_window_to_front(hwnd);
    }
}

/// 取 Slint 窗口的 Win32 HWND；非 Windows 或取不到时返回 None。
pub(super) fn window_hwnd(window: &slint::Window) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let slint_handle = window.window_handle();
        let handle = slint_handle.window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// 把导出汇总拼成一行 status；部分失败保留两个目标各自的文案。
pub(super) fn format_status(report: ExportReport) -> String {
    let png = match report.png {
        Ok(outcome) => format!("已保存 PNG：{}", outcome.detail),
        Err(err) => format!("PNG 失败：{err}"),
    };
    let clipboard = match report.clipboard {
        Some(Ok(outcome)) => format!("已复制到剪贴板：{}", outcome.detail),
        Some(Err(err)) => format!("剪贴板失败：{err}"),
        None => "未复制到剪贴板（已在设置中关闭）".to_string(),
    };
    format!("导出完成 — {png}；{clipboard}")
}

/// 主窗口全部动作与子窗口入口接线；闭包只捕获 Weak 视图和显式共享句柄。
#[allow(clippy::too_many_arguments)]
pub(super) fn wire_main_window(
    app: &MainWindow,
    about_window: &AboutWindow,
    editor_host: &EditorHost,
    epoch: Arc<capture_flow::Epoch>,
    latest: LatestFrame,
    frozen: Arc<Mutex<Option<Arc<Frame>>>>,
    overlay_mode: Arc<Mutex<OverlayMode>>,
    current_settings: Arc<Mutex<Settings>>,
) {
    // ---- 全屏截图也进入统一悬浮工作台（ROADMAP #18）----
    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_capture(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Full,
            );
        });
    }

    // ---- 区域截图 / 长截图选区（ROADMAP #3、#7）----
    // 先抓整屏作为冻结底图再显示遮罩（ADR-0004 §6「先捕获后显示」），
    // 遮罩显示冻结画面而非黑屏；确认后直接从冻结帧裁剪，避免隐藏遮罩后再抓屏的竞态。
    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_capture_region(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Region,
            );
        });
    }

    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_capture_window(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Window,
            );
        });
    }

    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_long_capture(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Long,
            );
        });
    }

    // ---- 标注（ROADMAP #5）：独立标注窗口，预览与导出共用 annotate::render ----

    editor_host.wire_open_button(app, &latest);

    // ---- 贴图（ROADMAP #11）：把最近截图置顶显示 ----
    {
        let weak = app.as_weak();
        let latest_ui = latest.clone();
        app.on_pin(move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            if latest_ui.is_empty() {
                app.set_status("尚无截图可贴图：请先截图或区域截图".into());
                return;
            }
            let frame = match latest_ui.get_shared() {
                Ok(frame) => frame,
                Err(err) => {
                    app.set_status(format!("贴图失败：{err}").into());
                    return;
                }
            };
            match open_pin_window(frame) {
                Ok(_) => app.set_status("已生成贴图".into()),
                Err(err) => app.set_status(format!("贴图失败：{err}").into()),
            }
        });
    }

    editor_host.wire(app.as_weak());

    // ---- 导出（ROADMAP #4、#12）：把最近一帧写 PNG，按设置决定是否复制到剪贴板 ----
    {
        let weak = app.as_weak();
        let export_gate = Arc::new(capture_flow::OutputGate::new(Arc::clone(&epoch)));
        let latest_ui = latest.clone();
        let settings_ui = Arc::clone(&current_settings);
        app.on_export_image(move || {
            // 忙碌槽由原子门独占：重复点击不再启动新的导出或递增世代。
            let Some(ticket) = export_gate.try_begin() else {
                return;
            };
            let frame = match latest_ui.get_shared() {
                Ok(frame) => frame,
                Err(err) => {
                    export_gate.finish(ticket);
                    if let Some(app) = weak.upgrade() {
                        app.set_status(format!("{err}").into());
                    }
                    return;
                }
            };
            let export_options = settings_ui
                .lock()
                .map(|settings| settings.export_options())
                .unwrap_or_default();
            if let Some(app) = weak.upgrade() {
                app.set_status("导出中…".into());
            }

            let weak_thread = weak.clone();
            let task = OutputTask::new(Arc::clone(&export_gate), ticket, (frame, export_options));
            task.spawn(
                "ui.main.export_delivery",
                // 协调器在进入 work 前检查有效性；PNG 编码与剪贴板写入仍是后台第一步昂贵工作。
                move |gate, ticket, (frame, export_options)| {
                    gate.is_current(ticket)
                        .then(|| litecapper::export::export_both(&frame, &export_options))
                },
                move |finish, report| {
                    if !finish.released || !finish.current {
                        return;
                    }
                    let Some(report) = report else {
                        return;
                    };
                    if let Some(app) = weak_thread.upgrade() {
                        app.set_status(format_status(report).into());
                    }
                },
            );
        });
    }

    // ---- 关于界面（ROADMAP #8）----
    {
        let weak_about = about_window.as_weak();
        app.on_show_about(move || {
            if let Some(about_window) = weak_about.upgrade() {
                show_about_window(&about_window);
            }
        });
    }

    {
        let weak_about = about_window.as_weak();
        about_window.on_close_requested(move || {
            if let Some(about_window) = weak_about.upgrade() {
                about_window.hide().expect("隐藏关于窗口失败");
            }
        });
    }
}
