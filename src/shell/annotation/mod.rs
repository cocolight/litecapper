// 标注 UI 公共适配：仅放 Slint 相关的颜色、色板与图像转换。
use litecapper::annotate;
use litecapper::capture::Frame;
use slint::{ModelRc, VecModel};

use crate::{FreehandPoint, PaletteSwatch};

pub(in crate::shell) mod editor_window;
pub(in crate::shell) mod preview;

#[cfg(test)]
mod toolbar_layout_tests;

pub(in crate::shell) fn frame_to_image(frame: &Frame) -> slint::Image {
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &frame.rgba,
        frame.width,
        frame.height,
    );
    slint::Image::from_rgba8(buffer)
}

pub(in crate::shell) fn slint_color(color: annotate::Color) -> slint::Color {
    slint::Color::from_rgb_u8(color.r, color.g, color.b)
}

/// 把领域色板的颜色与名称原样交给界面，两个标注窗口共用这一来源。
pub(in crate::shell) fn palette_model() -> ModelRc<PaletteSwatch> {
    let entries: Vec<PaletteSwatch> = annotate::COLOR_PALETTE
        .iter()
        .enumerate()
        .map(|(index, color)| PaletteSwatch {
            value: slint_color(*color),
            label: annotate::palette_name(index as i32)
                .unwrap_or_default()
                .into(),
        })
        .collect();
    ModelRc::new(VecModel::from(entries))
}

/// 把 Rust 笔画缓冲的视图轨迹发布为 Slint 只读预览模型。
pub(in crate::shell) fn freehand_model(points: &[annotate::Point]) -> ModelRc<FreehandPoint> {
    let entries: Vec<FreehandPoint> = points
        .iter()
        .map(|point| FreehandPoint {
            x: point.x,
            y: point.y,
        })
        .collect();
    ModelRc::new(VecModel::from(entries))
}

/// 将 Rust 唯一计算出的箭头预览几何按固定槽位发布；空值清空预览。
pub(in crate::shell) fn arrow_preview_model(
    geometry: Option<annotate::arrow::ArrowPreviewGeometry>,
) -> ModelRc<f32> {
    let values: Vec<f32> = geometry.map_or_else(Vec::new, |g| {
        vec![
            g.shaft_start.x,
            g.shaft_start.y,
            g.shaft_end.x,
            g.shaft_end.y,
            g.start.x,
            g.start.y,
            g.end.x,
            g.end.y,
            g.end_left.x,
            g.end_left.y,
            g.end_right.x,
            g.end_right.y,
            g.start_left.x,
            g.start_left.y,
            g.start_right.x,
            g.start_right.y,
            g.taper_plus.x,
            g.taper_plus.y,
            g.taper_minus.x,
            g.taper_minus.y,
            g.double as u8 as f32,
            g.open as u8 as f32,
            g.tapered as u8 as f32,
        ]
    });
    ModelRc::new(VecModel::from(values))
}
