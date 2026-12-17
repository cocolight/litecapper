// 非 Windows 平台的占位后端：保留编译与纯逻辑测试（ADR-0004），
// 但不承诺截图行为；调用时明确报错，不静默失败。

use crate::region::Region;

use super::{CaptureBackend, CaptureError, Frame, WindowInfo};

/// 当前平台不支持截图时的后端实现。
#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedBackend;

impl CaptureBackend for UnsupportedBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError> {
        Err(unsupported_error())
    }

    fn capture_region(&self, _region: &Region) -> Result<Frame, CaptureError> {
        Err(unsupported_error())
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>, CaptureError> {
        Err(CaptureError::CaptureFailed(
            "当前平台未实现窗口枚举（首版仅支持 Windows）".to_string(),
        ))
    }
}

fn unsupported_error() -> CaptureError {
    CaptureError::CaptureFailed("当前平台未实现截图后端（首版仅支持 Windows）".to_string())
}
