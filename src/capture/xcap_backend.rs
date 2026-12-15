// Windows 截图后端：xcap 0.10.1（ADR-0004）。坐标对外一律物理像素。

use xcap::Monitor;

use crate::region::Region;

use super::{CaptureBackend, CaptureError, Frame};

/// 基于 xcap 的主屏抓帧实现。
#[derive(Clone, Copy, Debug, Default)]
pub struct XcapBackend;

impl CaptureBackend for XcapBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError> {
        let monitors = Monitor::all()
            .map_err(|e| CaptureError::CaptureFailed(format!("枚举显示器失败：{e}")))?;

        let monitor = monitors
            .into_iter()
            .find(|m| m.is_primary().unwrap_or(false))
            .ok_or(CaptureError::NoPrimaryMonitor)?;

        let image = monitor
            .capture_image()
            .map_err(|e| CaptureError::CaptureFailed(format!("主屏抓帧失败：{e}")))?;

        // 帧宽高取抓帧结果的物理像素尺寸，不取显示器逻辑尺寸。
        let width = image.width();
        let height = image.height();
        let rgba = image.into_raw();

        let origin_x = monitor
            .x()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let origin_y = monitor
            .y()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let scale_factor = monitor
            .scale_factor()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取缩放因子失败：{e}")))?;

        Ok(Frame {
            width,
            height,
            rgba,
            origin_x,
            origin_y,
            scale_factor,
        })
    }

    fn capture_region(&self, region: &Region) -> Result<Frame, CaptureError> {
        let monitors = Monitor::all()
            .map_err(|e| CaptureError::CaptureFailed(format!("枚举显示器失败：{e}")))?;

        let monitor = monitors
            .into_iter()
            .find(|m| m.is_primary().unwrap_or(false))
            .ok_or(CaptureError::NoPrimaryMonitor)?;

        // xcap 的 capture_region 接受 u32；Region.x/y 已裁剪为非负。
        let image = monitor
            .capture_region(
                region.x as u32,
                region.y as u32,
                region.width,
                region.height,
            )
            .map_err(|e| CaptureError::CaptureFailed(format!("区域抓帧失败：{e}")))?;

        let width = image.width();
        let height = image.height();
        let rgba = image.into_raw();

        let origin_x = monitor
            .x()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let origin_y = monitor
            .y()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取显示器原点失败：{e}")))?;
        let scale_factor = monitor
            .scale_factor()
            .map_err(|e| CaptureError::CaptureFailed(format!("读取缩放因子失败：{e}")))?;

        Ok(Frame {
            width,
            height,
            rgba,
            origin_x,
            origin_y,
            scale_factor,
        })
    }
}
