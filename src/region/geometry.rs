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

        let x0 = logical_to_physical(self.x, scale).clamp(0, monitor_width as i32);
        let y0 = logical_to_physical(self.y, scale).clamp(0, monitor_height as i32);
        let x1 = logical_to_physical(self.x + self.width, scale).clamp(0, monitor_width as i32);
        let y1 = logical_to_physical(self.y + self.height, scale).clamp(0, monitor_height as i32);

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

/// 逻辑像素坐标换算为物理像素（四舍五入）；缩放因子不大于 0 时按 1.0 处理。
///
/// 选区换算、指针命中与遮罩高亮共用这一规则，界面不自行做 DPI 乘法。
pub fn logical_to_physical(value: f32, scale_factor: f32) -> i32 {
    let scale = if scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    (value * scale).round() as i32
}

/// 把逻辑坐标定位到真实覆盖的物理像素索引。
///
/// 像素 `i` 覆盖物理区间 `[i, i + 1)`，所以取色与命中必须向下取整；
/// 结果夹在有效范围内，`extent == 0` 或坐标非有限时返回 `None`。
pub fn logical_to_pixel_index(value: f32, scale_factor: f32, extent: u32) -> Option<u32> {
    if extent == 0 || !value.is_finite() {
        return None;
    }
    let scale = if scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let physical = (value * scale).floor();
    Some(physical.clamp(0.0, (extent - 1) as f32) as u32)
}

/// 选区八个可拖动的方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeHandle {
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
}

impl ResizeHandle {
    /// 是否移动左边界。
    pub fn moves_left(self) -> bool {
        matches!(self, Self::West | Self::NorthWest | Self::SouthWest)
    }

    /// 是否移动右边界。
    pub fn moves_right(self) -> bool {
        matches!(self, Self::East | Self::NorthEast | Self::SouthEast)
    }

    /// 是否移动上边界。
    pub fn moves_top(self) -> bool {
        matches!(self, Self::North | Self::NorthWest | Self::NorthEast)
    }

    /// 是否移动下边界。
    pub fn moves_bottom(self) -> bool {
        matches!(self, Self::South | Self::SouthWest | Self::SouthEast)
    }
}

/// 拖动一个手柄得到新的物理像素选区。
///
/// 对边固定不动；指针越过对边时钉在最小尺寸处，不翻转。最小尺寸用物理像素表达，
/// 因而这里直接返回 `Region`，`Selection` 仅用于遮罩显示。
pub fn resize_region(
    original: Region,
    handle: ResizeHandle,
    pointer_logical: (f32, f32),
    scale_factor: f32,
    viewport_physical: (u32, u32),
    min_size: (u32, u32),
) -> Region {
    let vw = viewport_physical.0.min(i32::MAX as u32) as i32;
    let vh = viewport_physical.1.min(i32::MAX as u32) as i32;
    if vw == 0 || vh == 0 {
        return original;
    }
    let min_w = min_size.0.max(1).min(vw as u32) as i32;
    let min_h = min_size.1.max(1).min(vh as u32) as i32;
    let (mut left, mut right) = axis_bounds(original.x, original.width, vw, min_w);
    let (mut top, mut bottom) = axis_bounds(original.y, original.height, vh, min_h);
    if !pointer_logical.0.is_finite() || !pointer_logical.1.is_finite() {
        return Region {
            x: left,
            y: top,
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        };
    }

    let px = logical_to_physical(pointer_logical.0, scale_factor).clamp(0, vw);
    let py = logical_to_physical(pointer_logical.1, scale_factor).clamp(0, vh);
    if handle.moves_left() {
        left = px.min(right - min_w);
    }
    if handle.moves_right() {
        right = px.max(left + min_w).min(vw);
    }
    if handle.moves_top() {
        top = py.min(bottom - min_h);
    }
    if handle.moves_bottom() {
        bottom = py.max(top + min_h).min(vh);
    }
    Region {
        x: left,
        y: top,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    }
}

fn axis_bounds(start: i32, length: u32, extent: i32, min: i32) -> (i32, i32) {
    let extent_i64 = i64::from(extent);
    let span = i64::from(length);
    let mut lo = i64::from(start).clamp(0, extent_i64);
    let mut hi = (i64::from(start) + span).clamp(0, extent_i64);
    let min = i64::from(min);
    if hi - lo < min {
        hi = (lo + min).min(extent_i64);
        lo = (hi - min).max(0);
    }
    (lo as i32, hi as i32)
}

/// 整体移动选区的逻辑指针增量；返回保持宽高的物理像素区域并夹在主屏内。
///
/// 位移始终相对按下时累计一次换算与取整，不逐帧相加，避免分数 DPI 下漂移。
pub fn move_region(
    original: Region,
    pointer_delta_logical: (f32, f32),
    scale_factor: f32,
    viewport_physical: (u32, u32),
) -> Region {
    if !pointer_delta_logical.0.is_finite()
        || !pointer_delta_logical.1.is_finite()
        || viewport_physical.0 == 0
        || viewport_physical.1 == 0
    {
        return original;
    }
    let vw = viewport_physical.0.min(i32::MAX as u32) as i32;
    let vh = viewport_physical.1.min(i32::MAX as u32) as i32;
    let max_x = (vw.saturating_sub(original.width.min(i32::MAX as u32) as i32)).max(0);
    let max_y = (vh.saturating_sub(original.height.min(i32::MAX as u32) as i32)).max(0);
    let dx = logical_to_physical(pointer_delta_logical.0, scale_factor);
    let dy = logical_to_physical(pointer_delta_logical.1, scale_factor);
    Region {
        x: original.x.saturating_add(dx).clamp(0, max_x),
        y: original.y.saturating_add(dy).clamp(0, max_y),
        width: original.width,
        height: original.height,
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

    /// 反向换算为遮罩使用的逻辑像素矩形（与 `Selection::to_region` 使用同一缩放规则）。
    pub fn to_selection(&self, scale_factor: f32) -> Selection {
        let scale = if scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        Selection {
            x: self.x as f32 / scale,
            y: self.y as f32 / scale,
            width: self.width as f32 / scale,
            height: self.height as f32 / scale,
        }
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
