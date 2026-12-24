// 设置窗口：展示/保存设置与快捷键录制，具体持久化与校验由库模块负责。
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;

use litecapper::platform::{self, HotkeySpec, KeyRecord};
use litecapper::settings::{self, Settings};

use crate::shell::main_window::window_hwnd;
use crate::{MainWindow, SettingsWindow};

/// 刷新设置值后显示并置前设置窗口；主窗口菜单与托盘菜单共用。
pub(super) fn show_settings_window(sw: &SettingsWindow, settings_state: &Arc<Mutex<Settings>>) {
    let Ok(settings) = settings_state.lock() else {
        sw.set_status("设置状态异常，请重试".into());
        return;
    };
    let save_dir_text = settings
        .save_dir
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let hotkey_text = settings.hotkey.to_string();
    let copy_to_clipboard = settings.copy_to_clipboard;
    let autostart = settings.autostart;
    let supported = cfg!(windows);
    drop(settings);
    sw.set_save_dir(save_dir_text.into());
    sw.set_hotkey_display(hotkey_text.into());
    sw.set_copy_to_clipboard(copy_to_clipboard);
    sw.set_autostart_supported(supported);
    sw.set_autostart(supported && autostart);
    sw.set_hotkey_supported(supported);
    sw.set_recording(false);
    sw.set_status(
        if supported {
            "".to_string()
        } else {
            "当前平台不支持全局快捷键、开机自启与文件夹选择框，其余设置可正常保存".to_string()
        }
        .into(),
    );
    let window = sw.window();
    if window.is_minimized() {
        window.set_minimized(false);
    }
    if !window.is_visible() {
        sw.show().expect("显示设置窗口失败");
    }
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        platform::bring_window_to_front(hwnd);
    }
}

/// 设置窗口全部回调：保存走 settings 模块，快捷键/自启变更经平台句柄生效并回滚。
pub(super) fn wire_settings_window(
    app: &MainWindow,
    settings_window: &SettingsWindow,
    settings_path: Option<PathBuf>,
    current_settings: Arc<Mutex<Settings>>,
    platform_handle: Rc<RefCell<Option<Rc<platform::Platform>>>>,
) {
    // ---- 设置窗口（ROADMAP #12）----
    {
        let weak_settings = settings_window.as_weak();
        let settings_state = Arc::clone(&current_settings);
        app.on_show_settings(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            show_settings_window(&sw, &settings_state);
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_browse_dir(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            let owner = window_hwnd(sw.window());
            match platform::pick_folder(owner) {
                Ok(Some(path)) => {
                    sw.set_save_dir(path.display().to_string().into());
                    sw.set_status("已选择保存目录，点「保存」生效".into());
                }
                Ok(None) => {}
                Err(err) => sw.set_status(format!("{err}").into()),
            }
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_start_record(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            if !cfg!(windows) {
                sw.set_status("当前平台不支持全局快捷键".into());
                return;
            }
            sw.set_recording(true);
            sw.set_status("请按下新的快捷键组合（至少含 Ctrl/Alt/Win 之一），按 Esc 取消".into());
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_key_recorded(move |text, ctrl, alt, shift, win| {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            match HotkeySpec::from_key_event(text.as_str(), ctrl, alt, shift, win) {
                KeyRecord::Hotkey(spec) => {
                    sw.set_hotkey_display(spec.to_string().into());
                    sw.set_recording(false);
                    sw.set_status(format!("已录制 {spec}，点「保存」生效").into());
                }
                KeyRecord::Waiting => {
                    sw.set_status("请继续按下主键（A-Z、0-9、F1-F12）".into());
                }
                KeyRecord::Cancel => {
                    sw.set_recording(false);
                    sw.set_status("已取消录制".into());
                }
                KeyRecord::Rejected(message) => {
                    sw.set_status(message.into());
                }
            }
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        let weak_app = app.as_weak();
        let settings_state = Arc::clone(&current_settings);
        let platform_slot = Rc::clone(&platform_handle);
        let settings_path_ui = settings_path.clone();
        settings_window.on_save(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            let save_dir_text = sw.get_save_dir().trim().to_string();
            let save_dir = if save_dir_text.is_empty() {
                None
            } else {
                Some(PathBuf::from(save_dir_text))
            };
            let hotkey = match HotkeySpec::parse(sw.get_hotkey_display().as_str()) {
                Ok(spec) => spec,
                Err(err) => {
                    sw.set_status(format!("{err}").into());
                    return;
                }
            };
            sw.set_recording(false);
            let autostart_requested = cfg!(windows) && sw.get_autostart();
            let Ok(mut current) = settings_state.lock() else {
                sw.set_status("设置状态异常，请重试".into());
                return;
            };
            if hotkey != current.hotkey {
                let handle = platform_slot.borrow().clone();
                let Some(platform) = handle else {
                    let message = if cfg!(windows) {
                        "全局快捷键不可用，无法保存新快捷键"
                    } else {
                        "当前平台不支持全局快捷键"
                    };
                    sw.set_status(message.into());
                    return;
                };
                if let Err(err) = platform.change_hotkey(&hotkey) {
                    sw.set_status(format!("{err}").into());
                    return;
                }
                current.hotkey = hotkey;
            }
            if autostart_requested != current.autostart {
                if let Err(err) = platform::set_autostart(autostart_requested) {
                    sw.set_status(format!("{err}").into());
                    return;
                }
                current.autostart = autostart_requested;
            }
            let next = Settings {
                save_dir,
                hotkey: current.hotkey,
                copy_to_clipboard: sw.get_copy_to_clipboard(),
                autostart: current.autostart,
            };
            if let Some(path) = &settings_path_ui
                && let Err(err) = settings::save_to(path, &next)
            {
                // 快捷键与自启已生效，保留内存新值避免界面与实际脱节。
                sw.set_status(format!("{err}").into());
                return;
            }
            *current = next;
            let saved_message = if settings_path_ui.is_some() {
                "设置已保存"
            } else {
                "设置已应用（未找到设置文件位置，重启后不会保留）"
            };
            sw.set_status(saved_message.into());
            if let Some(app) = weak_app.upgrade() {
                app.set_status(saved_message.into());
            }
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_close_requested(move || {
            if let Some(sw) = weak_settings.upgrade() {
                sw.set_recording(false);
                sw.hide().expect("隐藏设置窗口失败");
            }
        });
    }
}
