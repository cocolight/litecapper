// 选区几何：逻辑像素（Slint 坐标）与物理像素（抓屏坐标）的换算集中在此，
// 界面代码不自行换算（ADR-0004 §5）。

use std::fmt;

/// 逻辑像素下的拖选矩形，x/y 为左上角，width/height 为非负尺寸。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Selection {
    /// 由拖动起点与终点构造选区，自动处理反向拖动。
    pub fn from_drag(start: (f32, f32), end: (f32, f32)) -> Selection {
        let x = start.0.min(end.0);
        let y = start.1.min(end.1);
        Selection {
            x,
            y,
            width: start.0.max(end.0) - x,
            height: start.1.max(end.1) - y,
        }
    }

    /// 选区面积为零（点击未拖动）。
    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    /// 换算为显示器局部坐标的物理像素选区，并裁剪到显示器范围内。
    ///
    /// `scale_factor` 为逻辑→物理比例；`monitor_size` 为显示器物理像素尺寸。
    pub fn to_region(
        &self,
        scale_factor: f32,
        monitor_size: (u32, u32),
    ) -> Result<Region, RegionError> {
        if self.is_empty() {
            return Err(RegionError::ZeroArea);
        }

        let scale = if scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let (monitor_width, monitor_height) = monitor_size;
        let physical = |value: f32| -> i32 { (value * scale).round() as i32 };

        let x0 = physical(self.x).clamp(0, monitor_width as i32);
        let y0 = physical(self.y).clamp(0, monitor_height as i32);
        let x1 = physical(self.x + self.width).clamp(0, monitor_width as i32);
        let y1 = physical(self.y + self.height).clamp(0, monitor_height as i32);

        let width = x1 - x0;
        let height = y1 - y0;
        if width <= 0 || height <= 0 {
            return Err(RegionError::OutOfBounds);
        }

        Ok(Region {
            x: x0,
            y: y0,
            width: width as u32,
            height: height as u32,
        })
    }
}

/// 显示器局部坐标的物理像素选区，用于从冻结帧裁剪（`Frame::crop`）及 `CaptureBackend::capture_region`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// 相对显示器左上角的物理像素偏移（首版遮罩仅覆盖主屏，非负）。
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    /// 选区像素数，用于校验抓帧结果尺寸。
    pub fn pixel_count(&self) -> u64 {
        self.width as u64 * self.height as u64
    }
}

/// 选区非法：空选区或完全落在显示器之外。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionError {
    ZeroArea,
    OutOfBounds,
}

impl fmt::Display for RegionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegionError::ZeroArea => write!(f, "选区为空：请先拖出一个矩形范围"),
            RegionError::OutOfBounds => write!(f, "选区超出屏幕范围"),
        }
    }
}

impl std::error::Error for RegionError {}
