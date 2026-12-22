// Windows 平台实现：原生 Win32 托盘 + global-hotkey 全局快捷键（ADR-0007、ADR-0010、ADR-0011）。
// 两者都要求在带消息循环的线程（主线程）创建；事件在后台线程接收并回调上报。

use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use super::PlatformError;
use super::PlatformEvent;

use super::hotkey::{HotkeySpec, global_hotkey_text};
use super::tray::TrayIcon;

/// Windows 平台句柄：持有托盘图标、菜单项、快捷键管理器与当前快捷键，释放时一并清理。
pub struct Platform {
    tray: TrayIcon,
    hotkey_manager: Option<GlobalHotKeyManager>,
    current_id: Arc<AtomicU32>,
    current_hotkey: Mutex<Option<HotKey>>,
    warning: Option<String>,
}

impl Platform {
    /// 创建托盘图标并注册初始全局快捷键，事件经 `on_event` 回调上报。
    ///
    /// 只有图标或消息窗口创建失败才返回错误。外壳暂不可用时保留托盘对象并后台重试；
    /// 全局快捷键注册失败不丢弃托盘与管理器，而是通过 [`Platform::warning`] 上报。
    pub fn start(
        on_event: impl Fn(PlatformEvent) + Send + Sync + 'static,
        initial_hotkey: &HotkeySpec,
    ) -> Result<Self, PlatformError> {
        let callback: Arc<dyn Fn(PlatformEvent) + Send + Sync> = Arc::new(on_event);

        let tray = TrayIcon::new(Arc::clone(&callback), &tooltip_text(initial_hotkey))
            .map_err(|err| PlatformError::InitFailed(err.to_string()))?;

        let mut warning = None;
        let (hotkey_manager, initial) = match GlobalHotKeyManager::new() {
            Ok(manager) => match register_hotkey(&manager, initial_hotkey) {
                Ok(hotkey) => (Some(manager), Some(hotkey)),
                Err(message) => {
                    warning = Some(format!("{message}（托盘图标仍可使用）"));
                    (Some(manager), None)
                }
            },
            Err(err) => {
                warning = Some(format!("初始化全局快捷键失败：{err}（托盘图标仍可使用）"));
                (None, None)
            }
        };

        let current_id = Arc::new(AtomicU32::new(0));
        if let Some(hotkey) = initial {
            current_id.store(hotkey.id(), Ordering::Relaxed);
        }

        // 快捷键监听线程始终按当前 id 过滤，热替换后旧键事件自动失效。
        if hotkey_manager.is_some() {
            let callback = Arc::clone(&callback);
            let current_id = Arc::clone(&current_id);
            thread::spawn(move || {
                let receiver = GlobalHotKeyEvent::receiver();
                while let Ok(event) = receiver.recv() {
                    if event.state() == HotKeyState::Pressed
                        && event.id() == current_id.load(Ordering::Relaxed)
                    {
                        callback(PlatformEvent::CaptureRegion);
                    }
                }
            });
        }

        Ok(Self {
            tray,
            hotkey_manager,
            current_id,
            current_hotkey: Mutex::new(initial),
            warning,
        })
    }

    /// 平台启动期间的非致命警告（例如全局快捷键被占用但托盘可用）。
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// 运行中切换全局快捷键：先注册新键，成功后反注册旧键并让旧键事件失效。
    ///
    /// 新键注册失败（被占用或管理器不可用）时保留旧键，返回带原因的 `InitFailed`。
    pub fn change_hotkey(&self, spec: &HotkeySpec) -> Result<(), PlatformError> {
        let manager = self.hotkey_manager.as_ref().ok_or_else(|| {
            PlatformError::InitFailed("全局快捷键管理器不可用（托盘图标仍可使用）".to_string())
        })?;
        let new_hotkey = register_hotkey(manager, spec)?;
        let mut guard = self
            .current_hotkey
            .lock()
            .map_err(|_| PlatformError::InitFailed("快捷键状态异常，请重试".to_string()))?;
        // 先切换过滤 id，再反注册旧键：新键立即生效，旧键事件不再触发。
        self.current_id.store(new_hotkey.id(), Ordering::Relaxed);
        if let Some(old) = guard.replace(new_hotkey) {
            let _ = manager.unregister(old);
        }
        drop(guard);
        let _ = self.tray.set_tooltip(tooltip_text(spec));
        Ok(())
    }
}

/// 托盘悬停提示文案。
fn tooltip_text(spec: &HotkeySpec) -> String {
    format!("litecapper（{spec} 区域截图）")
}

/// 把规格注册为系统全局快捷键。
fn register_hotkey(
    manager: &GlobalHotKeyManager,
    spec: &HotkeySpec,
) -> Result<HotKey, PlatformError> {
    let hotkey = parse_hotkey(spec)?;
    manager
        .register(hotkey)
        .map_err(|err| PlatformError::InitFailed(format!("注册全局快捷键 {spec} 失败：{err}")))?;
    Ok(hotkey)
}

/// 把 `HotkeySpec` 换算成 global-hotkey 的按键组合。
fn parse_hotkey(spec: &HotkeySpec) -> Result<HotKey, PlatformError> {
    let text = global_hotkey_text(spec);
    HotKey::from_str(&text)
        .map_err(|err| PlatformError::InitFailed(format!("快捷键 {spec} 格式无效：{err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_spec_parses_into_global_hotkey() {
        for text in ["Ctrl+Alt+S", "Ctrl+Shift+F2", "Win+Alt+1"] {
            let spec = HotkeySpec::parse(text).expect("规格应合法");
            assert!(
                parse_hotkey(&spec).is_ok(),
                "{text} 应能被 global-hotkey 解析"
            );
        }
    }
}
