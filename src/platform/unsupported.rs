// 非 Windows 平台占位：明确返回不支持，不静默失败（ADR-0007）。

use super::{PlatformError, PlatformEvent};

/// 非 Windows 平台句柄占位。
pub struct Platform;

impl Platform {
    /// 非 Windows 平台不提供全局快捷键与托盘。
    pub fn start(
        _on_event: impl Fn(PlatformEvent) + Send + Sync + 'static,
    ) -> Result<Self, PlatformError> {
        Err(PlatformError::Unsupported)
    }

    /// 非 Windows 平台启动失败，无警告。
    pub fn warning(&self) -> Option<&str> {
        None
    }
}
