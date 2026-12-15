// 导出：剪贴板写入、PNG 保存、导出命名（ADR-0003 决策2）。
// 编码与写盘在工作线程执行，UI 线程只发请求与显示结果。

pub mod clipboard;
pub mod naming;
pub mod png;

use std::fmt;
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
pub struct LatestFrame(Arc<Mutex<Option<Frame>>>);

impl LatestFrame {
    /// 保存一帧，覆盖上一次的截图。
    pub fn set(&self, frame: Frame) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(frame);
        }
    }

    /// 取出最近一帧（克隆出来，不持锁做编码）。
    pub fn get(&self) -> Result<Frame, ExportError> {
        let slot = self.0.lock().map_err(|_| ExportError::Poisoned)?;
        slot.clone().ok_or(ExportError::NoFrame)
    }

    /// 是否有可导出的帧。
    pub fn is_empty(&self) -> bool {
        self.0.lock().map(|slot| slot.is_none()).unwrap_or(true)
    }
}

/// 一次导出的汇总结果：两个目标各自成功或失败，UI 据此拼 status。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportReport {
    pub png: Result<ExportOutcome, ExportError>,
    pub clipboard: Result<ExportOutcome, ExportError>,
}

/// 在工作线程执行一次完整导出（PNG + 剪贴板）。
pub fn export_both(frame: Frame) -> ExportReport {
    let png = png::PngTarget::default().export(&frame);
    let clipboard = clipboard::ClipboardTarget.export(&frame);
    ExportReport { png, clipboard }
}
