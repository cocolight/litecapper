// 剪贴板导出目标：Windows 用 arboard 写 RGBA8；其余平台明确返回不支持（ADR-0004）。

use super::{ExportError, ExportOutcome, ExportTarget};
use crate::capture::Frame;

/// 系统剪贴板导出目标。
#[derive(Clone, Copy, Debug, Default)]
pub struct ClipboardTarget;

#[cfg(windows)]
impl ExportTarget for ClipboardTarget {
    fn export(&self, frame: &Frame) -> Result<ExportOutcome, ExportError> {
        use arboard::{Clipboard, ImageData};
        use std::borrow::Cow;

        if !frame.has_consistent_buffer() {
            return Err(ExportError::InvalidFrame);
        }
        let mut clipboard = Clipboard::new()
            .map_err(|e| ExportError::ClipboardFailed(format!("打开剪贴板失败：{e}")))?;
        let image = ImageData {
            width: frame.width as usize,
            height: frame.height as usize,
            bytes: Cow::Borrowed(&frame.rgba),
        };
        clipboard
            .set_image(image)
            .map_err(|e| ExportError::ClipboardFailed(format!("写入剪贴板失败：{e}")))?;
        Ok(ExportOutcome {
            target: "剪贴板".to_string(),
            detail: format!("{}×{} 图像", frame.width, frame.height),
        })
    }
}

#[cfg(not(windows))]
impl ExportTarget for ClipboardTarget {
    fn export(&self, _frame: &Frame) -> Result<ExportOutcome, ExportError> {
        Err(ExportError::ClipboardFailed(
            "当前平台未实现剪贴板导出（首版仅支持 Windows）".to_string(),
        ))
    }
}
