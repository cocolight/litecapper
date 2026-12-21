// 非 Windows 平台不提供开机自启（ROADMAP #12）。

use super::PlatformError;

/// 非 Windows 平台明确返回不支持。
pub fn set_autostart(_enabled: bool) -> Result<(), PlatformError> {
    Err(PlatformError::Unsupported)
}
