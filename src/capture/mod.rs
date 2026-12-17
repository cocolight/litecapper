// 截图后端契约：调用方只依赖本 trait，不依赖具体抓屏库（ADR-0004）。
// 坐标与像素一律物理像素，逻辑/物理换算不在这里做。

use std::fmt;

pub mod window;

pub use window::*;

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

    /// 从本帧裁剪出 `region` 指定的物理像素区域，不重新抓屏。
    ///
    /// 区域截图先抓整屏作为冻结底图，确认选区后从这里裁剪，避免隐藏遮罩后再抓屏的竞态。
    pub fn crop(
        &self,
        region: &crate::region::Region,
    ) -> Result<Frame, crate::region::RegionError> {
        use crate::region::RegionError;

        if region.width == 0 || region.height == 0 {
            return Err(RegionError::ZeroArea);
        }
        if region.x < 0 || region.y < 0 || !self.has_consistent_buffer() {
            return Err(RegionError::OutOfBounds);
        }
        let x = region.x as u32;
        let y = region.y as u32;
        let (Some(right), Some(bottom)) =
            (x.checked_add(region.width), y.checked_add(region.height))
        else {
            return Err(RegionError::OutOfBounds);
        };
        if right > self.width || bottom > self.height {
            return Err(RegionError::OutOfBounds);
        }

        let source_stride = self.width as usize * 4;
        let row_bytes = region.width as usize * 4;
        let mut rgba = Vec::with_capacity(row_bytes * region.height as usize);
        for row in y..bottom {
            let start = row as usize * source_stride + x as usize * 4;
            rgba.extend_from_slice(&self.rgba[start..start + row_bytes]);
        }

        Ok(Frame {
            width: region.width,
            height: region.height,
            rgba,
            origin_x: self.origin_x + region.x,
            origin_y: self.origin_y + region.y,
            scale_factor: self.scale_factor,
        })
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
/// 当前覆盖单帧抓主屏（ROADMAP #2）、抓主屏选区（ROADMAP #3）与可见窗口枚举（ROADMAP #9）。
pub trait CaptureBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError>;

    /// 抓主屏中一段矩形选区；region 为主屏局部坐标的物理像素（ADR-0004 §2/§5）。
    /// 长截图对同一 region 重复调用本方法抓帧（ROADMAP #7），不另加接口。
    fn capture_region(&self, region: &crate::region::Region) -> Result<Frame, CaptureError>;

    /// 枚举可见顶层窗口，按从最上层到最下层排序，并排除本进程窗口与最小化窗口。
    fn list_windows(&self) -> Result<Vec<WindowInfo>, CaptureError>;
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
