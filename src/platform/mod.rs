// 平台能力：全局快捷键与托盘常驻（Windows 优先，非 Windows 明确不支持，ADR-0007）。
// 事件以 PlatformEvent 回调上报，不依赖 Slint 类型。

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Platform;

#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
pub use unsupported::Platform;

#[cfg(windows)]
mod input;
#[cfg(windows)]
pub use input::ScrollInput;
#[cfg(windows)]
pub use input::WheelTarget;

#[cfg(windows)]
pub use input::bring_window_to_front;
#[cfg(windows)]
pub use input::is_window_visible;
#[cfg(windows)]
pub use input::set_window_cloaked;

#[cfg(not(windows))]
mod input_unsupported;
#[cfg(not(windows))]
pub use input_unsupported::ScrollInput;
#[cfg(not(windows))]
pub use input_unsupported::WheelTarget;

#[cfg(not(windows))]
pub use input_unsupported::bring_window_to_front;
#[cfg(not(windows))]
pub use input_unsupported::is_window_visible;
#[cfg(not(windows))]
pub use input_unsupported::set_window_cloaked;

use std::fmt;

/// 托盘菜单项 id：显示主窗口。
pub const MENU_ID_SHOW: &str = "show";
/// 托盘菜单项 id：退出。
pub const MENU_ID_QUIT: &str = "quit";
/// 默认全局快捷键文案（Windows 实现注册同一组合）。
pub const HOTKEY_DESCRIPTION: &str = "Ctrl+Alt+S";
/// 程序化生成的托盘图标边长（像素）。
pub const TRAY_ICON_SIZE: u32 = 32;

/// 平台层上报的应用动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    /// 显示并恢复主窗口（托盘左键或菜单「显示主窗口」）。
    ShowWindow,
    /// 进入区域截图（全局快捷键）。
    CaptureRegion,
    /// 退出进程（托盘菜单「退出」）。
    Quit,
}

/// 菜单 id → 平台事件；未知 id 返回 `None`。
pub fn event_from_menu_id(id: &str) -> Option<PlatformEvent> {
    match id {
        MENU_ID_SHOW => Some(PlatformEvent::ShowWindow),
        MENU_ID_QUIT => Some(PlatformEvent::Quit),
        _ => None,
    }
}

/// 生成托盘图标 RGBA8：深色圆底加红色圆点，避免引入二进制资源文件。
pub fn tray_icon_rgba() -> Vec<u8> {
    let size = TRAY_ICON_SIZE;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    let center = (size as f32 - 1.0) / 2.0;
    let radius = size as f32 / 2.0 - 1.0;
    let dot_radius = radius * 0.45;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= dot_radius {
                data.extend_from_slice(&[255, 59, 48, 255]);
            } else if dist <= radius {
                data.extend_from_slice(&[40, 44, 52, 255]);
            } else {
                data.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    data
}

/// 平台初始化失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformError {
    /// 当前平台未实现全局快捷键、托盘或滚动输入。
    Unsupported,
    /// 托盘或快捷键初始化失败，含定位上下文。
    InitFailed(String),
    /// 光标移动或滚轮注入失败，含定位上下文。
    ScrollFailed(String),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlatformError::Unsupported => {
                write!(
                    f,
                    "当前平台未实现全局快捷键、托盘或滚动输入（首版仅支持 Windows）"
                )
            }
            PlatformError::InitFailed(msg) => write!(f, "初始化全局快捷键与托盘失败：{msg}"),
            PlatformError::ScrollFailed(msg) => write!(f, "滚动输入失败：{msg}"),
        }
    }
}

impl std::error::Error for PlatformError {}
