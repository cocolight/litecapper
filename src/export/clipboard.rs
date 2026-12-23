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

/// 文本剪贴板的窄入口；只供颜色值复制使用，不改变图像导出契约。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextClipboardError {
    Unsupported,
    Failed(String),
}

impl std::fmt::Display for TextClipboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(f, "当前平台未实现文本剪贴板（仅支持 Windows）"),
            Self::Failed(reason) => write!(f, "写入文本剪贴板失败：{reason}"),
        }
    }
}

impl std::error::Error for TextClipboardError {}

/// 写入纯文本；非 Windows 明确返回不支持，绝不静默成功。
#[cfg(windows)]
pub fn copy_text(text: &str) -> Result<(), TextClipboardError> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| TextClipboardError::Failed(e.to_string()))?;
    clipboard
        .set_text(text.to_owned())
        .map_err(|e| TextClipboardError::Failed(e.to_string()))
}

/// 写入纯文本；非 Windows 明确返回不支持，绝不静默成功。
#[cfg(not(windows))]
pub fn copy_text(_text: &str) -> Result<(), TextClipboardError> {
    Err(TextClipboardError::Unsupported)
}

#[cfg(not(windows))]
impl ExportTarget for ClipboardTarget {
    fn export(&self, _frame: &Frame) -> Result<ExportOutcome, ExportError> {
        Err(ExportError::ClipboardFailed(
            "当前平台未实现剪贴板导出（首版仅支持 Windows）".to_string(),
        ))
    }
}
