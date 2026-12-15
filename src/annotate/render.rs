// 标注光栅化渲染：底图 RGBA + 标注列表 → 合成后 RGBA（ADR-0005）。
// 预览与导出共用 render()；空标注列表直接返回底图克隆，保证撤销后逐像素恢复。

use tiny_skia::{
    Color as SkColor, FillRule, IntSize, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

use crate::annotate::AnnotateError;
use crate::capture::Frame;

use super::model::{Annotation, Color, Point};
use super::model::{DEFAULT_COLOR, DEFAULT_STROKE_WIDTH};
use super::text::draw_text;

/// 把标注叠加到底图上，输出同尺寸、同元数据的合成帧。
pub fn render(base: &Frame, annotations: &[Annotation]) -> Result<Frame, AnnotateError> {
    if !base.has_consistent_buffer() {
        return Err(AnnotateError::InvalidFrame);
    }
    if annotations.is_empty() {
        return Ok(base.clone());
    }

    let mut pixmap = pixmap_from_frame(base)?;
    for annotation in annotations {
        match annotation {
            Annotation::Rect {
                x,
                y,
                width,
                height,
            } => draw_rect(&mut pixmap, *x, *y, *width, *height, DEFAULT_COLOR),
            Annotation::Arrow { from, to } => draw_arrow(&mut pixmap, *from, *to, DEFAULT_COLOR),
            Annotation::Text {
                x,
                y,
                content,
                font_size,
            } => draw_text(&mut pixmap, *x, *y, content, *font_size, DEFAULT_COLOR)?,
        }
    }

    frame_from_pixmap(base, &pixmap)
}

fn pixmap_from_frame(frame: &Frame) -> Result<Pixmap, AnnotateError> {
    let size = IntSize::from_wh(frame.width, frame.height)
        .ok_or_else(|| AnnotateError::RenderFailed("底图尺寸无效".to_string()))?;
    // tiny-skia 使用预乘 alpha；截图底图通常 alpha=255，仍需按规则转换。
    let mut data = Vec::with_capacity(frame.rgba.len());
    for pixel in frame.rgba.as_chunks::<4>().0 {
        let a = u32::from(pixel[3]);
        data.extend_from_slice(&[
            (u32::from(pixel[0]) * a / 255) as u8,
            (u32::from(pixel[1]) * a / 255) as u8,
            (u32::from(pixel[2]) * a / 255) as u8,
            pixel[3],
        ]);
    }
    Pixmap::from_vec(data, size)
        .ok_or_else(|| AnnotateError::RenderFailed("创建画布失败".to_string()))
}

fn frame_from_pixmap(base: &Frame, pixmap: &Pixmap) -> Result<Frame, AnnotateError> {
    let mut rgba = Vec::with_capacity(base.rgba.len());
    for pixel in pixmap.data().as_chunks::<4>().0 {
        let a = u32::from(pixel[3]);
        let unpremultiply = |channel: u8| -> u8 {
            (u32::from(channel) * 255)
                .checked_div(a)
                .unwrap_or(0)
                .min(255) as u8
        };
        rgba.extend_from_slice(&[
            unpremultiply(pixel[0]),
            unpremultiply(pixel[1]),
            unpremultiply(pixel[2]),
            pixel[3],
        ]);
    }
    Ok(Frame {
        width: base.width,
        height: base.height,
        rgba,
        origin_x: base.origin_x,
        origin_y: base.origin_y,
        scale_factor: base.scale_factor,
    })
}

fn sk_color(color: Color) -> SkColor {
    SkColor::from_rgba8(color.r, color.g, color.b, color.a)
}

fn stroke_paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(sk_color(color));
    paint.anti_alias = true;
    paint
}

fn fill_paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(sk_color(color));
    paint.anti_alias = true;
    paint
}

fn stroke_style(width: f32) -> Stroke {
    Stroke {
        width,
        ..Stroke::default()
    }
}

fn draw_rect(pixmap: &mut Pixmap, x: f32, y: f32, width: f32, height: f32, color: Color) {
    let Some(rect) = Rect::from_xywh(x, y, width, height) else {
        return;
    };
    let path = PathBuilder::from_rect(rect);
    pixmap.stroke_path(
        &path,
        &stroke_paint(color),
        &stroke_style(DEFAULT_STROKE_WIDTH),
        Transform::identity(),
        None,
    );
}

fn draw_arrow(pixmap: &mut Pixmap, from: Point, to: Point, color: Color) {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let length = (dx * dx + dy * dy).sqrt();
    if length < 1.0 {
        return;
    }
    let dir = (dx / length, dy / length);
    let head_len = (DEFAULT_STROKE_WIDTH * 4.0).max(14.0).min(length * 0.6);
    let head_half = head_len * 0.5;

    // 线段终点收在箭头底边中点，避免线头从箭头尖露出。
    let base_x = to.x - dir.0 * head_len;
    let base_y = to.y - dir.1 * head_len;
    let mut line = PathBuilder::new();
    line.move_to(from.x, from.y);
    line.line_to(base_x + dir.0 * 1.0, base_y + dir.1 * 1.0);
    if let Some(path) = line.finish() {
        pixmap.stroke_path(
            &path,
            &stroke_paint(color),
            &stroke_style(DEFAULT_STROKE_WIDTH),
            Transform::identity(),
            None,
        );
    }

    // 实心三角形箭头头部。
    let perp = (-dir.1, dir.0);
    let left = (base_x + perp.0 * head_half, base_y + perp.1 * head_half);
    let right = (base_x - perp.0 * head_half, base_y - perp.1 * head_half);
    let mut head = PathBuilder::new();
    head.move_to(to.x, to.y);
    head.line_to(left.0, left.1);
    head.line_to(right.0, right.1);
    head.close();
    if let Some(path) = head.finish() {
        pixmap.fill_path(
            &path,
            &fill_paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}
