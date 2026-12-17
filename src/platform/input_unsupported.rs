// 非 Windows 平台占位：滚轮目标与窗口置前明确返回不支持/空操作（ADR-0007 惯例）。

use super::PlatformError;

/// 非 Windows 平台滚动输入占位。
#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollInput;

impl ScrollInput {
    /// 非 Windows 平台不提供滚轮注入。
    pub fn new() -> Self {
        Self
    }

    /// 非 Windows 平台不支持解析滚轮目标窗口。
    pub fn wheel_target_at(&self, _x: i32, _y: i32) -> Result<WheelTarget, PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

/// 非 Windows 平台滚轮目标占位。
#[derive(Clone, Copy, Debug)]
pub struct WheelTarget;

impl WheelTarget {
    /// 非 Windows 平台不支持投递滚轮消息。
    pub fn scroll_down(&self, _notches: i32) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported)
    }
}

/// 非 Windows 平台窗口置前为空操作。
pub fn bring_window_to_front(_hwnd: isize) {}

/// 非 Windows 平台不支持 DWM cloak。
pub fn set_window_cloaked(_hwnd: isize, _cloaked: bool) -> bool {
    false
}

/// 非 Windows 平台恒为 false。
pub fn is_window_visible(_hwnd: isize) -> bool {
    false
}
