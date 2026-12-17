// Windows 截图后端：xcap 0.10.1（ADR-0004）。坐标对外一律物理像素。

use xcap::Monitor;

use crate::region::Region;

use super::{CaptureBackend, CaptureError, Frame, WindowInfo};

/// 基于 xcap 的主屏抓帧实现。
#[derive(Clone, Copy, Debug, Default)]
pub struct XcapBackend;

impl CaptureBackend for XcapBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError> {
        let monitors = Monitor::all()
            .map_err(|e| CaptureError::CaptureFailed(format!("枚举显示器失败：{e}")))?;

        let monitor = monitors
            .into_iter()
            .find(|m| m.is_primary().unwrap_or(false))
            .ok_or(CaptureError::NoPrimaryMonitor)?;

        let image = monitor
            .capture_image()
            .map_err(|e| CaptureError::CaptureFailed(format!("主屏抓帧失败：{e}")))?;

        // 帧宽高取抓帧结果的物理像素尺寸，不取显示器逻辑尺寸。
        let width = image.width();
        let height = image.height();
        let rgba = image.into_raw();

        let origin_x = monitor
            .x()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let origin_y = monitor
            .y()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let scale_factor = monitor
            .scale_factor()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取缩放因子失败：{e}")))?;

        Ok(Frame {
            width,
            height,
            rgba,
            origin_x,
            origin_y,
            scale_factor,
        })
    }

    fn capture_region(&self, region: &Region) -> Result<Frame, CaptureError> {
        let monitors = Monitor::all()
            .map_err(|e| CaptureError::CaptureFailed(format!("枚举显示器失败：{e}")))?;

        let monitor = monitors
            .into_iter()
            .find(|m| m.is_primary().unwrap_or(false))
            .ok_or(CaptureError::NoPrimaryMonitor)?;

        // xcap 的 capture_region 接受 u32；Region.x/y 已裁剪为非负。
        let image = monitor
            .capture_region(
                region.x as u32,
                region.y as u32,
                region.width,
                region.height,
            )
            .map_err(|e| CaptureError::CaptureFailed(format!("区域抓帧失败：{e}")))?;

        let width = image.width();
        let height = image.height();
        let rgba = image.into_raw();

        let origin_x = monitor
            .x()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let origin_y = monitor
            .y()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let scale_factor = monitor
            .scale_factor()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取缩放因子失败：{e}")))?;

        Ok(Frame {
            width,
            height,
            rgba,
            origin_x,
            origin_y,
            scale_factor,
        })
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>, CaptureError> {
        let windows = xcap::Window::all()
            .map_err(|e| CaptureError::CaptureFailed(format!("枚举窗口失败：{e}")))?;
        let own_pid = std::process::id();
        let mut targets = Vec::new();

        for window in windows {
            // 逐个窗口读取属性失败时跳过该窗口，不拖垮整次枚举。
            let Ok(pid) = window.pid() else {
                continue;
            };
            if pid == own_pid {
                continue;
            }
            if window.is_minimized().unwrap_or(false) {
                continue;
            }
            let id = window.id().unwrap_or(0);
            if !is_selectable_win32_window(id) {
                continue;
            }
            let (Ok(x), Ok(y), Ok(width), Ok(height)) =
                (window.x(), window.y(), window.width(), window.height())
            else {
                continue;
            };
            if width == 0 || height == 0 {
                continue;
            }
            targets.push(WindowInfo {
                id,
                pid,
                title: window.title().unwrap_or_default(),
                app_name: window.app_name().unwrap_or_default(),
                x,
                y,
                width,
                height,
            });
        }
        Ok(targets)
    }
}

/// 用 Win32 窗口类与扩展样式过滤工具窗口、桌面/任务栏等系统外壳窗口。
#[cfg(windows)]
fn is_selectable_win32_window(hwnd_id: u32) -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging as win;

    if hwnd_id == 0 {
        return false;
    }
    // xcap 的 Window::id 即 HWND 数值；HWND 为指针宽度，按 usize 还原。
    let hwnd = hwnd_id as usize as HWND;
    // SAFETY: hwnd 来自刚枚举到的窗口；GetClassNameW 写入固定长度缓冲区并按返回长度截取。
    unsafe {
        let ex_style = win::GetWindowLongPtrW(hwnd, win::GWL_EXSTYLE) as u32;
        if ex_style & win::WS_EX_TOOLWINDOW != 0 {
            return false;
        }
        let mut buffer = [0u16; 256];
        let len = win::GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        if len <= 0 {
            return false;
        }
        let class_name = OsString::from_wide(&buffer[..len as usize]);
        let class_name = class_name.to_string_lossy();
        !super::is_excluded_window_class(&class_name)
    }
}
