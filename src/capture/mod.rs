// 截图后端契约：调用方只依赖本 trait，不依赖具体抓屏库（ADR-0004）。
// 坐标与像素一律物理像素，逻辑/物理换算不在这里做。

use std::fmt;

/// 一帧截图：RGBA8 物理像素，附所属显示器的原点与缩放因子。
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// RGBA8，长度须等于 width * height * 4。
    pub rgba: Vec<u8>,
    /// 显示器原点（物理像素），多屏负坐标时可能为负。
    pub origin_x: i32,
    pub origin_y: i32,
    pub scale_factor: f32,
}

impl Frame {
    /// 像素缓冲长度是否与宽高匹配。导出与测试据此校验帧完整性。
    pub fn has_consistent_buffer(&self) -> bool {
        let expected = self.width as usize * self.height as usize * 4;
        self.rgba.len() == expected
    }
}

/// 截图失败的分类错误，带足够定位上下文（architecture.md §3）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    /// 找不到主显示器。
    NoPrimaryMonitor,
    /// 后端抓屏失败，含后端给出的上下文。
    CaptureFailed(String),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CaptureError::NoPrimaryMonitor => write!(f, "未找到主显示器"),
            CaptureError::CaptureFailed(msg) => write!(f, "截图失败：{msg}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// 抓屏后端。实现只经此接缝接入，调用方不感知具体库（ADR-0004）。
///
/// 当前覆盖单帧抓主屏（ROADMAP #2）与抓主屏选区（ROADMAP #3）；
/// 窗口抓帧留到对应里程碑扩展，不提前定义空接口。
pub trait CaptureBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError>;

    /// 抓主屏中一段矩形选区；region 为主屏局部坐标的物理像素（ADR-0004 §2/§5）。
    fn capture_region(&self, region: &crate::region::Region) -> Result<Frame, CaptureError>;
}

// 平台实现：Windows 走 xcap；其余平台保留编译，但运行时明确返回不支持，
// 不静默失败，也不在 Linux 引入 xcap 的系统库依赖链（ADR-0004）。
#[cfg(windows)]
mod xcap_backend;
#[cfg(windows)]
pub use xcap_backend::XcapBackend;

#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
pub use unsupported::UnsupportedBackend;
