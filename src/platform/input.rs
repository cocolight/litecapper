// Windows 平台窗口/滚轮能力：向坐标处窗口投递滚轮消息，以及把主窗口抬到最前。
// 不移动系统光标，避免长截图期间抢夺鼠标。

use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::PlatformError;

/// 滚轮一格对应的鼠标数据单位。
const WHEEL_DELTA: i32 = 120;

/// 解析屏幕坐标处窗口的入口（无状态）。
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollInput;

impl ScrollInput {
    /// 创建输入句柄（无状态）。
    pub fn new() -> Self {
        Self
    }

    /// 解析屏幕物理坐标 `(x, y)` 处的目标窗口，不移动系统光标。
    pub fn wheel_target_at(&self, x: i32, y: i32) -> Result<WheelTarget, PlatformError> {
        let point = POINT { x, y };
        let hwnd = unsafe { wm::WindowFromPoint(point) };
        if hwnd.is_null() {
            return Err(PlatformError::ScrollFailed(format!(
                "坐标 ({x}, {y}) 处没有可滚动窗口"
            )));
        }
        Ok(WheelTarget { hwnd, x, y })
    }
}

/// 屏幕某坐标处的滚轮目标窗口。
#[derive(Clone, Copy, Debug)]
pub struct WheelTarget {
    hwnd: HWND,
    x: i32,
    y: i32,
}

impl WheelTarget {
    /// 向目标窗口投递向下滚轮消息 `notches` 格；不移动系统光标。
    pub fn scroll_down(&self, notches: i32) -> Result<(), PlatformError> {
        if notches <= 0 {
            return Ok(());
        }
        let delta = -notches.saturating_mul(WHEEL_DELTA);
        let delta_word = delta.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16 as u16;
        let wparam: WPARAM = (delta_word as usize) << 16;
        let lparam: LPARAM =
            (isize::from(self.y as i16) & 0xffff) << 16 | (isize::from(self.x as i16) & 0xffff);
        let ok = unsafe { wm::PostMessageW(self.hwnd, wm::WM_MOUSEWHEEL, wparam, lparam) };
        if ok == 0 {
            Err(PlatformError::ScrollFailed(format!(
                "向目标窗口投递滚轮消息失败（{notches} 格）"
            )))
        } else {
            Ok(())
        }
    }
}

/// 把指定顶层窗口抬到最前并激活（临时置顶后恢复，避免长期置顶）。
pub fn bring_window_to_front(hwnd: isize) {
    let hwnd = hwnd as HWND;
    if hwnd.is_null() {
        return;
    }
    unsafe {
        wm::ShowWindow(hwnd, wm::SW_RESTORE);
        wm::SetWindowPos(
            hwnd,
            wm::HWND_TOPMOST,
            0,
            0,
            0,
            0,
            wm::SWP_NOMOVE | wm::SWP_NOSIZE | wm::SWP_SHOWWINDOW,
        );
        wm::SetWindowPos(
            hwnd,
            wm::HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            wm::SWP_NOMOVE | wm::SWP_NOSIZE | wm::SWP_SHOWWINDOW,
        );
        let _ = wm::BringWindowToTop(hwnd);
        let _ = wm::SetForegroundWindow(hwnd);
    }
}
