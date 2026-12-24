// 导出：剪贴板写入、PNG 保存、导出命名（ADR-0003 决策2）。
// 编码与写盘在工作线程执行，UI 线程只发请求与显示结果。

pub mod clipboard;
pub mod naming;
pub mod png;

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::capture::Frame;

/// 导出目标接缝：PNG 与剪贴板各实现一个，便于扩展新目标（ADR-0003 决策5）。
pub trait ExportTarget {
    /// 把一帧导出到该目标，返回该目标的结果描述。
    fn export(&self, frame: &Frame) -> Result<ExportOutcome, ExportError>;
}

/// 单个导出目标的执行结果。用文案交给 UI 的 status，部分失败不被吞。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportOutcome {
    pub target: String,
    pub detail: String,
}

/// 导出失败，带定位上下文。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportError {
    /// 没有可导出的帧。
    NoFrame,
    /// 帧缓冲与宽高不一致。
    InvalidFrame,
    /// PNG 编码或写盘失败。
    PngFailed(String),
    /// 剪贴板写入失败。
    ClipboardFailed(String),
    /// 共享帧槽的锁被污染。
    Poisoned,
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::NoFrame => write!(f, "尚无截图可导出：请先截图或区域截图"),
            ExportError::InvalidFrame => write!(f, "截图数据不完整，无法导出"),
            ExportError::PngFailed(msg) => write!(f, "保存 PNG 失败：{msg}"),
            ExportError::ClipboardFailed(msg) => write!(f, "复制到剪贴板失败：{msg}"),
            ExportError::Poisoned => write!(f, "截图状态异常，请重试"),
        }
    }
}

impl std::error::Error for ExportError {}

/// 最近一帧的共享槽：截图回传时写入，导出按钮读取。
#[derive(Clone, Debug, Default)]
pub struct LatestFrame(Arc<Mutex<Option<Arc<Frame>>>>);

impl LatestFrame {
    /// 保存一帧，覆盖上一次的截图。
    pub fn set(&self, frame: Frame) {
        self.set_shared(Arc::new(frame));
    }

    /// 保存一帧的共享句柄，覆盖上一次的截图；不复制像素。
    pub fn set_shared(&self, frame: Arc<Frame>) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(frame);
        }
    }

    /// 取出最近一帧（克隆出来，不持锁做编码）。
    pub fn get(&self) -> Result<Frame, ExportError> {
        self.get_shared().map(|frame| frame.as_ref().clone())
    }

    /// 取出最近一帧的共享句柄；后台导出、标注和贴图只共享只读帧，不复制像素。
    pub fn get_shared(&self) -> Result<Arc<Frame>, ExportError> {
        let slot = self.0.lock().map_err(|_| ExportError::Poisoned)?;
        slot.as_ref().cloned().ok_or(ExportError::NoFrame)
    }

    /// 是否有可导出的帧。
    pub fn is_empty(&self) -> bool {
        self.0.lock().map(|slot| slot.is_none()).unwrap_or(true)
    }
}

/// 一次导出的选项：保存目录覆盖与是否复制到剪贴板（ROADMAP #12）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportOptions {
    /// 自定义 PNG 保存目录；`None` 时使用默认 `litecapper` 目录。
    pub save_dir: Option<PathBuf>,
    /// 是否同时写入剪贴板。
    pub copy_to_clipboard: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            save_dir: None,
            copy_to_clipboard: true,
        }
    }
}

/// 一次导出的汇总结果：PNG 与剪贴板（关闭时无结果），UI 据此拼 status。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportReport {
    pub png: Result<ExportOutcome, ExportError>,
    pub clipboard: Option<Result<ExportOutcome, ExportError>>,
}

/// 在工作线程执行一次完整导出（PNG + 按选项决定是否写剪贴板）。
pub fn export_both(frame: &Frame, options: &ExportOptions) -> ExportReport {
    let png = match &options.save_dir {
        Some(dir) if is_default_save_dir(dir) => png::PngTarget::with_default_dir(dir.clone()),
        Some(dir) => png::PngTarget::with_dir(dir.clone()),
        None => png::PngTarget::default(),
    };
    export_with_targets(frame, options, &png, &clipboard::ClipboardTarget)
}

/// 只把一帧写入剪贴板，不保存 PNG；供标注工作台的「复制」使用。
pub fn copy_only(frame: &Frame) -> Result<ExportOutcome, ExportError> {
    copy_only_with(frame, &clipboard::ClipboardTarget)
}

/// 使用指定剪贴板目标完成仅复制，便于测试不触碰系统剪贴板的调用边界。
pub fn copy_only_with(
    frame: &Frame,
    clipboard: &dyn ExportTarget,
) -> Result<ExportOutcome, ExportError> {
    clipboard.export(frame)
}

/// 只把一帧保存为 PNG，不写剪贴板；供标注工作台的「保存」使用。
pub fn save_png_only(frame: &Frame, options: &ExportOptions) -> Result<ExportOutcome, ExportError> {
    let png = match &options.save_dir {
        Some(dir) if is_default_save_dir(dir) => png::PngTarget::with_default_dir(dir.clone()),
        Some(dir) => png::PngTarget::with_dir(dir.clone()),
        None => png::PngTarget::default(),
    };
    save_png_only_with(frame, &png)
}

/// 只有实际使用系统默认图片目录时才允许默认目录后备；用户自定义目录失败必须明确报告。
fn is_default_save_dir(dir: &std::path::Path) -> bool {
    let default = naming::export_dir();
    if cfg!(windows) {
        dir.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&default.as_os_str().to_string_lossy())
    } else {
        dir == default
    }
}

/// 使用指定 PNG 目标完成仅保存，便于测试不写真实文件。
pub fn save_png_only_with(
    frame: &Frame,
    png: &dyn ExportTarget,
) -> Result<ExportOutcome, ExportError> {
    png.export(frame)
}

/// 用指定目标执行导出：`copy_to_clipboard=false` 时不调用剪贴板目标。
pub fn export_with_targets(
    frame: &Frame,
    options: &ExportOptions,
    png: &dyn ExportTarget,
    clipboard: &dyn ExportTarget,
) -> ExportReport {
    let png_result = png.export(frame);
    let clipboard_result = if options.copy_to_clipboard {
        Some(clipboard.export(frame))
    } else {
        None
    };
    ExportReport {
        png: png_result,
        clipboard: clipboard_result,
    }
}
