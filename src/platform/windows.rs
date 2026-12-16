// Windows 平台实现：tray-icon 托盘图标 + global-hotkey 全局快捷键（ADR-0007）。
// 两者都要求在带消息循环的线程（主线程）创建；事件在后台线程接收并回调上报。

use std::sync::Arc;
use std::thread;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::PlatformError;
use super::PlatformEvent;

use super::event_from_menu_id;
use super::tray_icon_rgba;

/// Windows 平台句柄：持有托盘图标、菜单项与快捷键管理器，释放时一并清理。
pub struct Platform {
    _tray: TrayIcon,
    _hotkey_manager: GlobalHotKeyManager,
    _show_item: MenuItem,
    _quit_item: MenuItem,
}

impl Platform {
    /// 创建托盘图标并注册全局快捷键，事件经 `on_event` 回调上报。
    ///
    /// 需在主线程且消息循环启动前后可创建；事件由该线程的消息循环分发。
    pub fn start(
        on_event: impl Fn(PlatformEvent) + Send + Sync + 'static,
    ) -> Result<Self, PlatformError> {
        let callback: Arc<dyn Fn(PlatformEvent) + Send + Sync> = Arc::new(on_event);

        let menu = Menu::new();
        let show_item = MenuItem::with_id(super::MENU_ID_SHOW, "显示主窗口", true, None);
        let quit_item = MenuItem::with_id(super::MENU_ID_QUIT, "退出", true, None);
        menu.append_items(&[&show_item, &quit_item])
            .map_err(|err| PlatformError::InitFailed(format!("创建托盘菜单失败：{err}")))?;

        let icon = Icon::from_rgba(
            tray_icon_rgba(),
            super::TRAY_ICON_SIZE,
            super::TRAY_ICON_SIZE,
        )
        .map_err(|err| PlatformError::InitFailed(format!("创建托盘图标失败：{err}")))?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(format!(
                "litecapper（{} 区域截图）",
                super::HOTKEY_DESCRIPTION
            ))
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|err| PlatformError::InitFailed(format!("创建托盘图标失败：{err}")))?;

        let hotkey_manager = GlobalHotKeyManager::new()
            .map_err(|err| PlatformError::InitFailed(format!("初始化全局快捷键失败：{err}")))?;
        let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyS);
        hotkey_manager.register(hotkey).map_err(|err| {
            PlatformError::InitFailed(format!(
                "注册全局快捷键 {} 失败：{err}",
                super::HOTKEY_DESCRIPTION
            ))
        })?;
        let hotkey_id = hotkey.id();

        // 菜单事件（后台线程阻塞接收，避免轮询占用 CPU）。
        {
            let callback = Arc::clone(&callback);
            thread::spawn(move || {
                let receiver = MenuEvent::receiver();
                while let Ok(event) = receiver.recv() {
                    if let Some(action) = event_from_menu_id(event.id.0.as_str()) {
                        callback(action);
                    }
                }
            });
        }

        // 托盘左键单击显示主窗口。
        {
            let callback = Arc::clone(&callback);
            thread::spawn(move || {
                let receiver = TrayIconEvent::receiver();
                while let Ok(event) = receiver.recv() {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        callback(PlatformEvent::ShowWindow);
                    }
                }
            });
        }

        // 全局快捷键按下进入区域截图。
        {
            let callback = Arc::clone(&callback);
            thread::spawn(move || {
                let receiver = GlobalHotKeyEvent::receiver();
                while let Ok(event) = receiver.recv() {
                    if event.state() == HotKeyState::Pressed && event.id() == hotkey_id {
                        callback(PlatformEvent::CaptureRegion);
                    }
                }
            });
        }

        Ok(Self {
            _tray: tray,
            _hotkey_manager: hotkey_manager,
            _show_item: show_item,
            _quit_item: quit_item,
        })
    }
}
