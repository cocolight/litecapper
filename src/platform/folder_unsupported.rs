// 非 Windows 平台不提供原生文件夹选择框（ROADMAP #12）。

use std::path::PathBuf;

use super::PlatformError;

/// 非 Windows 平台明确返回不支持，调用方应提示用户直接输入路径。
pub fn pick_folder(_owner_hwnd: Option<isize>) -> Result<Option<PathBuf>, PlatformError> {
    Err(PlatformError::Unsupported)
}
