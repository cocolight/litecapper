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
    _hotkey_manager: Option<GlobalHotKeyManager>,
    _show_item: MenuItem,
    _quit_item: MenuItem,
    warning: Option<String>,
}

impl Platform {
    /// 创建托盘图标并注册全局快捷键，事件经 `on_event` 回调上报。
    ///
    /// 托盘图标注册失败时返回错误（调用方回退为无托盘模式，关窗即退出）；
    /// 全局快捷键注册失败不丢弃托盘，而是通过 [`Platform::warning`] 上报。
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
            .with_icon(icon.clone())
            .with_menu_on_left_click(false)
            .build()
            .map_err(|err| PlatformError::InitFailed(format!("创建托盘图标失败：{err}")))?;
        // tray-icon 会静默忽略 NIM_ADD 失败；经公开 API 再设置一次图标，
        // 由库使用真实内部 ID 校验 NIM_MODIFY 并返回系统错误。
        tray.set_icon(Some(icon))
            .map_err(|err| PlatformError::InitFailed(format!("注册系统托盘图标失败：{err}")))?;

        let hotkey_setup = (|| -> Result<(GlobalHotKeyManager, u32), String> {
            let manager =
                GlobalHotKeyManager::new().map_err(|err| format!("初始化全局快捷键失败：{err}"))?;
            let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyS);
            manager.register(hotkey).map_err(|err| {
                format!("注册全局快捷键 {} 失败：{err}", super::HOTKEY_DESCRIPTION)
            })?;
            Ok((manager, hotkey.id()))
        })();
        let (hotkey_manager, warning, hotkey_id) = match hotkey_setup {
            Ok((manager, hotkey_id)) => (Some(manager), None, Some(hotkey_id)),
            Err(message) => (None, Some(format!("{message}（托盘图标仍可使用）")), None),
        };

        // 全局快捷键按下进入区域截图。
        if let Some(hotkey_id) = hotkey_id {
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

        Ok(Self {
            _tray: tray,
            _hotkey_manager: hotkey_manager,
            _show_item: show_item,
            _quit_item: quit_item,
            warning,
        })
    }

    /// 平台启动期间的非致命警告（例如全局快捷键被占用但托盘可用）。
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }
}
