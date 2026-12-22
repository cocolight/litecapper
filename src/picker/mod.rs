// 冻结帧取色：原始 RGBA 采样、最近邻放大格、颜色格式与放大镜避让（纯逻辑）。

use crate::capture::Frame;

pub const SAMPLE_RADIUS: i32 = 4;
pub const MAGNIFIER_CELLS: u32 = (SAMPLE_RADIUS * 2 + 1) as u32;
pub const MAGNIFIER_LOGICAL_SIDE: f32 = 120.0;
pub const MAGNIFIER_OFFSET: f32 = 20.0;
pub const MAGNIFIER_MARGIN: f32 = 8.0;

/// 原始冻结帧的一个直通 RGBA8 像素。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// 采样结果；x/y 是完整屏幕物理坐标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelSample {
    pub x: i32,
    pub y: i32,
    pub color: Rgba8,
}

/// Rust 已按最近邻放大的小图，颜色不做预乘或插值。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MagnifierBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 逻辑坐标下的浮点矩形，供避让计算使用。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 取冻结帧内一个真实存在的物理像素；坐标越界返回 `None`。
pub fn sample_pixel(frozen: &Frame, x: u32, y: u32) -> Option<PixelSample> {
    if x >= frozen.width || y >= frozen.height || !frozen.has_consistent_buffer() {
        return None;
    }
    let index = ((y as usize) * frozen.width as usize + x as usize) * 4;
    let px = frozen.rgba.get(index..index + 4)?;
    Some(PixelSample {
        x: frozen.origin_x + x as i32,
        y: frozen.origin_y + y as i32,
        color: Rgba8 {
            r: px[0],
            g: px[1],
            b: px[2],
            a: px[3],
        },
    })
}

/// 每格占多少逻辑像素对应的设备像素，使送交 Slint 的小图按 1:1 显示。
pub fn magnifier_cell_px(scale_factor: f32) -> u32 {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    ((MAGNIFIER_LOGICAL_SIDE / MAGNIFIER_CELLS as f32) * scale)
        .round()
        .max(1.0) as u32
}

/// 小图在 Slint 中应显示的逻辑边长。
pub fn magnifier_grid_logical(scale_factor: f32) -> f32 {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    (MAGNIFIER_CELLS * magnifier_cell_px(scale)) as f32 / scale
}

/// 把以 `center` 为中心的 9×9 原始像素最近邻放大；越界格透明，中心不移动。
pub fn magnify(frozen: &Frame, center: (u32, u32), cell_px: u32) -> Option<MagnifierBitmap> {
    if center.0 >= frozen.width || center.1 >= frozen.height || !frozen.has_consistent_buffer() {
        return None;
    }
    let cell_px = cell_px.max(1);
    let cells = MAGNIFIER_CELLS;
    let side = cells.checked_mul(cell_px)?;
    let total = side.checked_mul(side)?.checked_mul(4)? as usize;
    let mut rgba = vec![0u8; total];
    for gy in 0..cells {
        for gx in 0..cells {
            let dx = gx as i32 - SAMPLE_RADIUS;
            let dy = gy as i32 - SAMPLE_RADIUS;
            let sx = center.0 as i64 + dx as i64;
            let sy = center.1 as i64 + dy as i64;
            if sx < 0 || sy < 0 || sx >= frozen.width as i64 || sy >= frozen.height as i64 {
                continue;
            }
            let src = ((sy as usize) * frozen.width as usize + sx as usize) * 4;
            let px = &frozen.rgba[src..src + 4];
            let x0 = gx * cell_px;
            let y0 = gy * cell_px;
            for yy in y0..y0 + cell_px {
                for xx in x0..x0 + cell_px {
                    let dst = ((yy * side + xx) * 4) as usize;
                    rgba[dst..dst + 4].copy_from_slice(px);
                }
            }
        }
    }
    Some(MagnifierBitmap {
        width: side,
        height: side,
        rgba,
    })
}

/// 界面默认显示格式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    Rgb,
    Hex,
}

pub fn format_rgb(color: Rgba8) -> String {
    format!("{}, {}, {}", color.r, color.g, color.b)
}

pub fn format_hex(color: Rgba8) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

impl ColorFormat {
    /// 按一下 Shift 切换一次显示格式；与是否仍按住修饰键无关。
    pub fn toggled(self) -> Self {
        match self {
            Self::Rgb => Self::Hex,
            Self::Hex => Self::Rgb,
        }
    }

    pub fn format(self, color: Rgba8) -> String {
        match self {
            Self::Rgb => format_rgb(color),
            Self::Hex => format_hex(color),
        }
    }
}

/// 放大镜逻辑外框宽高；调用方给网格逻辑边长与信息区高度。
pub fn widget_size(grid_side: f32, info_height: f32) -> (f32, f32) {
    (
        MAGNIFIER_LOGICAL_SIDE.max(grid_side.max(0.0)),
        grid_side.max(0.0) + info_height.max(0.0),
    )
}

/// 放大镜相对指针的方向；选中后保持，直到该方向确实放不下。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MagnifierSide {
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

/// 一次稳定放置的结果：位置与方向一起返回，调用方记住方向供下次移动继续使用。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagnifierPlacement {
    pub x: f32,
    pub y: f32,
    pub side: MagnifierSide,
}

/// 放置放大镜：屏幕和工具栏硬避让。已有方向仍合法就保持；仅首次或方向失效时重选，
/// 重选时优先不覆盖选区，否则按右下、左下、右上、左上取首个合法方向。
pub fn place_magnifier(
    pointer: (f32, f32),
    viewport: (f32, f32),
    widget: (f32, f32),
    toolbar: Option<LogicalRect>,
    selection: Option<LogicalRect>,
    previous: Option<MagnifierSide>,
) -> Option<MagnifierPlacement> {
    if !pointer.0.is_finite() || !pointer.1.is_finite() || viewport.0 <= 0.0 || viewport.1 <= 0.0 {
        return None;
    }
    let (w, h) = widget;
    let offset = MAGNIFIER_OFFSET;
    let margin = MAGNIFIER_MARGIN;
    let max_x = viewport.0 - margin - w;
    let max_y = viewport.1 - margin - h;
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 || max_x < margin || max_y < margin
    {
        return None;
    }
    let right = pointer.0 + offset;
    let left = pointer.0 - offset - w;
    let below = pointer.1 + offset;
    let above = pointer.1 - offset - h;
    let candidates = [
        (MagnifierSide::BottomRight, right, below),
        (MagnifierSide::BottomLeft, left, below),
        (MagnifierSide::TopRight, right, above),
        (MagnifierSide::TopLeft, left, above),
    ];
    let valid = |x: f32, y: f32| -> bool {
        if x < margin || x > max_x || y < margin || y > max_y {
            return false;
        }
        let rect = LogicalRect {
            x,
            y,
            width: w,
            height: h,
        };
        !rect.contains(pointer.0, pointer.1) && !toolbar.is_some_and(|bar| rect.overlaps(&bar))
    };
    if let Some(previous) = previous
        && let Some(&(_, x, y)) = candidates.iter().find(|(side, _, _)| *side == previous)
        && valid(x, y)
    {
        return Some(MagnifierPlacement {
            x,
            y,
            side: previous,
        });
    }
    let mut fallback = None;
    for (side, x, y) in candidates {
        if !valid(x, y) {
            continue;
        }
        let rect = LogicalRect {
            x,
            y,
            width: w,
            height: h,
        };
        let clears = selection.is_none_or(|sel| rect.overlap_area(&sel) <= 0.0);
        if clears {
            return Some(MagnifierPlacement { x, y, side });
        }
        if fallback.is_none() {
            fallback = Some(MagnifierPlacement { x, y, side });
        }
    }
    fallback
}

impl LogicalRect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        self.overlap_area(other) > 0.0
    }

    pub fn overlap_area(&self, other: &Self) -> f32 {
        let w = (self.x + self.width).min(other.x + other.width) - self.x.max(other.x);
        let h = (self.y + self.height).min(other.y + other.height) - self.y.max(other.y);
        if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
    }
}
