// 桌面 UI 外壳：仅二进制 crate 使用，负责 Slint 窗口、属性发布与回调接线；不进入 lib。

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

use slint::ComponentHandle;

use litecapper::annotate;
use litecapper::app::{about, capture_flow};
use litecapper::capture::Frame;
use litecapper::export::LatestFrame;
use litecapper::platform::{self, PlatformEvent};
use litecapper::settings::{self, Settings};

use crate::{AboutWindow, MainWindow, SettingsWindow};

mod first_frame;
mod output;

#[cfg(test)]
pub(crate) mod test_support;

mod annotation;
mod main_window;
mod overlay;
mod pin_window;
mod settings_window;

use annotation::editor_window::EditorHost;
use main_window::{apply_startup_warnings, show_about_window, show_main_window_front};
use overlay::{OverlayMode, start_region_capture};
use settings_window::{show_settings_window, wire_settings_window};

pub fn run() {
    let app = MainWindow::new().expect("创建窗口失败");
    let about_window = AboutWindow::new().expect("创建关于窗口失败");
    about_window.set_app_version(about::project_version().into());
    about_window.set_license_text(about::PROJECT_LICENSE_TEXT.into());
    let settings_window = SettingsWindow::new().expect("创建设置窗口失败");

    // ---- 用户设置（ROADMAP #12）----
    let settings_path = settings::default_settings_path();
    let loaded_settings = match &settings_path {
        Some(path) => settings::load_from(path),
        None => settings::SettingsLoad {
            settings: Settings::default(),
            warning: Some("无法定位设置文件目录，本次修改不会保存".to_string()),
        },
    };
    let mut startup_warnings: Vec<String> = Vec::new();
    if let Some(warning) = loaded_settings.warning {
        startup_warnings.push(warning);
    }
    let current_settings: Arc<Mutex<Settings>> =
        Arc::new(Mutex::new(loaded_settings.settings.clone()));
    // 平台句柄在托盘与快捷键初始化后写入，供设置窗口切换快捷键使用（仅主线程访问）。
    let platform_handle: Rc<RefCell<Option<Rc<platform::Platform>>>> = Rc::new(RefCell::new(None));
    // 开机自启按设置值幂等同步一次，可修正程序路径变化；仅 Windows 支持。
    if cfg!(windows)
        && loaded_settings.settings.autostart
        && let Err(err) = platform::set_autostart(true)
    {
        startup_warnings.push(format!("{err}"));
    }

    let epoch = Arc::new(capture_flow::Epoch::default());
    let latest = LatestFrame::default();
    // 区域截图的冻结底图：抓整屏后存入，拖选确认时从这里裁剪，不覆盖 LatestFrame。
    let frozen: Arc<Mutex<Option<Arc<Frame>>>> = Arc::new(Mutex::new(None));
    // 当前选区用途：主窗口「区域截图」「长截图」与全局快捷键共用同一遮罩流程。
    let overlay_mode = Arc::new(Mutex::new(OverlayMode::Region));
    let editor_host = EditorHost::new(Arc::clone(&current_settings));

    main_window::wire_main_window(
        &app,
        &about_window,
        &editor_host,
        Arc::clone(&epoch),
        latest.clone(),
        Arc::clone(&frozen),
        Arc::clone(&overlay_mode),
        Arc::clone(&current_settings),
    );
    wire_settings_window(
        &app,
        &settings_window,
        settings_path,
        Arc::clone(&current_settings),
        Rc::clone(&platform_handle),
    );

    // ---- 托盘与全局快捷键（ROADMAP #6，仅 Windows）----
    let initial_hotkey = current_settings
        .lock()
        .map(|settings| settings.hotkey)
        .unwrap_or_default();
    let weak_app_platform = app.as_weak();
    let epoch_platform = Arc::clone(&epoch);
    let latest_platform = latest.clone();
    let frozen_platform = Arc::clone(&frozen);
    let mode_platform = Arc::clone(&overlay_mode);
    let settings_platform = Arc::clone(&current_settings);
    let weak_settings_window_platform = settings_window.as_weak();
    let weak_about_window_platform = about_window.as_weak();
    let platform_result = platform::Platform::start(
        move |event| {
            let weak_app = weak_app_platform.clone();
            let epoch = Arc::clone(&epoch_platform);
            let latest = latest_platform.clone();
            let frozen = Arc::clone(&frozen_platform);
            let mode = Arc::clone(&mode_platform);
            let settings = Arc::clone(&settings_platform);
            let weak_settings_window = weak_settings_window_platform.clone();
            let weak_about_window = weak_about_window_platform.clone();
            litecapper::diagnostics::report_delivery(
                slint::invoke_from_event_loop(move || match event {
                    PlatformEvent::ShowWindow => {
                        if let Some(app) = weak_app.upgrade() {
                            show_main_window_front(&app);
                        }
                    }
                    PlatformEvent::ShowSettings => {
                        if let Some(sw) = weak_settings_window.upgrade() {
                            show_settings_window(&sw, &settings);
                        }
                    }
                    PlatformEvent::ShowAbout => {
                        if let Some(about) = weak_about_window.upgrade() {
                            show_about_window(&about);
                        }
                    }
                    PlatformEvent::CaptureRegion => {
                        start_region_capture(
                            &weak_app,
                            &epoch,
                            &latest,
                            &frozen,
                            &mode,
                            &settings,
                            OverlayMode::Region,
                        );
                    }
                    PlatformEvent::Quit => {
                        let _ = slint::quit_event_loop();
                    }
                }),
                "ui.main.platform_event_delivery",
            );
        },
        &initial_hotkey,
    );

    // 字体预热放在平台初始化之后，避免额外线程早于托盘与快捷键创建。
    thread::spawn(annotate::warm_up_font_system);

    match platform_result {
        Ok(platform) => {
            if let Some(warning) = platform.warning() {
                startup_warnings.push(warning.to_string());
            }
            *platform_handle.borrow_mut() = Some(Rc::new(platform));
            apply_startup_warnings(&app, &startup_warnings);
            // 托盘常驻：主窗口关闭后事件循环继续运行，直到托盘「退出」。
            // 句柄在事件循环结束后随作用域释放。
            app.show().expect("显示主窗口失败");
            let _ = slint::run_event_loop_until_quit();
        }
        Err(err) => {
            litecapper::diagnostics::error("startup.platform", "initialization_failed");
            startup_warnings.push(format!("{err}"));
            apply_startup_warnings(&app, &startup_warnings);
            app.run().expect("运行 GUI 失败");
        }
    }
}
