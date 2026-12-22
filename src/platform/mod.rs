// 平台能力：全局快捷键与托盘常驻（Windows 优先，非 Windows 明确不支持，ADR-0007）。
// 事件以 PlatformEvent 回调上报，不依赖 Slint 类型。

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Platform;
#[cfg(windows)]
mod tray;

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

pub mod hotkey;
pub use hotkey::{HotkeyError, HotkeyKey, HotkeySpec, KeyRecord};

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
pub use autostart::set_autostart;

#[cfg(not(windows))]
mod autostart_unsupported;
#[cfg(not(windows))]
pub use autostart_unsupported::set_autostart;

#[cfg(windows)]
mod folder;
#[cfg(windows)]
pub use folder::pick_folder;

#[cfg(not(windows))]
mod folder_unsupported;
#[cfg(not(windows))]
pub use folder_unsupported::pick_folder;

/// 主屏工作区（物理像素）：左上角坐标与宽高，不含任务栏等系统占用区域。
#[cfg(windows)]
pub fn primary_work_area() -> Option<(i32, i32, u32, u32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::HiDpi;
    use windows_sys::Win32::UI::WindowsAndMessaging;

    // 未声明 DPI 感知的进程（如纯逻辑测试）会让系统返回逻辑像素；统一先请求按显示器感知。
    unsafe {
        let _ =
            HiDpi::SetProcessDpiAwarenessContext(HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut rect: RECT = unsafe { std::mem::zeroed() };
    if unsafe {
        WindowsAndMessaging::SystemParametersInfoW(
            WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            (&mut rect as *mut RECT).cast(),
            0,
        )
    } == 0
    {
        return None;
    }
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    Some((rect.left, rect.top, width, height))
}

/// 非 Windows 平台不提供主屏工作区。
#[cfg(not(windows))]
pub fn primary_work_area() -> Option<(i32, i32, u32, u32)> {
    None
}

use std::fmt;

/// 托盘菜单项 id：显示主窗口。
pub const MENU_ID_SHOW: &str = "show";
/// 托盘菜单项 id：打开设置。
pub const MENU_ID_SETTINGS: &str = "settings";
/// 托盘菜单项 id：打开关于。
pub const MENU_ID_ABOUT: &str = "about";
/// 托盘菜单项 id：退出。
pub const MENU_ID_QUIT: &str = "quit";
/// 托盘右键菜单的一项；顺序即显示顺序。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub id: &'static str,
    pub label: &'static str,
}
/// 托盘右键菜单：显示主界面、设置、关于、退出。
pub const TRAY_MENU: [TrayMenuEntry; 4] = [
    TrayMenuEntry {
        id: MENU_ID_SHOW,
        label: "显示主界面",
    },
    TrayMenuEntry {
        id: MENU_ID_SETTINGS,
        label: "设置",
    },
    TrayMenuEntry {
        id: MENU_ID_ABOUT,
        label: "关于",
    },
    TrayMenuEntry {
        id: MENU_ID_QUIT,
        label: "退出",
    },
];
/// 开机自启在注册表 Run 项下的值名。
pub const AUTOSTART_VALUE_NAME: &str = "Litecapper";
/// 开机自启注册表路径（当前用户）。
pub const AUTOSTART_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// 程序化生成的托盘图标边长（像素）。
pub const TRAY_ICON_SIZE: u32 = 32;

/// 开机自启命令行：始终给可执行文件路径加引号，避免路径含空格时被拆开。
pub fn autostart_command(exe_path: &str) -> String {
    format!("\"{exe_path}\"")
}

/// 平台层上报的应用动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    /// 显示并恢复主窗口（托盘左键或菜单「显示主窗口」）。
    ShowWindow,
    /// 显示并置前设置窗口（托盘菜单「设置」）。
    ShowSettings,
    /// 显示并置前关于窗口（托盘菜单「关于」）。
    ShowAbout,
    /// 进入区域截图（全局快捷键）。
    CaptureRegion,
    /// 退出进程（托盘菜单「退出」）。
    Quit,
}

/// 菜单 id → 平台事件；未知 id 返回 `None`。
pub fn event_from_menu_id(id: &str) -> Option<PlatformEvent> {
    match id {
        MENU_ID_SHOW => Some(PlatformEvent::ShowWindow),
        MENU_ID_SETTINGS => Some(PlatformEvent::ShowSettings),
        MENU_ID_ABOUT => Some(PlatformEvent::ShowAbout),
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
    /// 开机自启注册表写入/删除失败。
    AutostartFailed(String),
    /// 文件夹选择框打开失败。
    FolderFailed(String),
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
            PlatformError::AutostartFailed(msg) => write!(f, "设置开机自启失败：{msg}"),
            PlatformError::FolderFailed(msg) => write!(f, "打开文件夹选择框失败：{msg}"),
        }
    }
}

impl std::error::Error for PlatformError {}
