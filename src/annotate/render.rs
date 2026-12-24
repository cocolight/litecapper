// 标注光栅化渲染：底图 RGBA + 标注列表 → 合成后 RGBA（ADR-0005）。
// 预览与导出共用 render()；空标注列表直接返回底图克隆，保证撤销后逐像素恢复。

use tiny_skia::{
    Color as SkColor, FillRule, IntSize, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect,
    Stroke, Transform,
};

use crate::annotate::AnnotateError;
use crate::capture::Frame;

use super::arrow::{self, ArrowGeometry, ArrowHead, ArrowStyle, TaperGeometry};
use super::effects;
use super::model::{Annotation, Color, Point};
use super::text::{draw_text, draw_text_centered};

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
                color,
                stroke_width,
            } => draw_rect(&mut pixmap, *x, *y, *width, *height, *color, *stroke_width),
            Annotation::Ellipse {
                x,
                y,
                width,
                height,
                color,
                stroke_width,
            } => draw_ellipse(&mut pixmap, *x, *y, *width, *height, *color, *stroke_width),
            Annotation::Line {
                from,
                to,
                color,
                stroke_width,
            } => draw_line(&mut pixmap, *from, *to, *color, *stroke_width),
            Annotation::Freehand {
                points,
                color,
                stroke_width,
            } => draw_freehand(&mut pixmap, points, *color, *stroke_width),
            Annotation::Arrow {
                from,
                to,
                color,
                stroke_width,
                arrow_style,
            } => draw_arrow(&mut pixmap, *from, *to, *color, *stroke_width, *arrow_style),
            Annotation::Text {
                x,
                y,
                content,
                font_size,
                color,
            } => draw_text(&mut pixmap, *x, *y, content, *font_size, *color)?,
            Annotation::Mosaic {
                x,
                y,
                width,
                height,
                block_size,
            } => effects::apply_mosaic(&mut pixmap, *x, *y, *width, *height, *block_size),
            Annotation::Blur {
                x,
                y,
                width,
                height,
                radius,
            } => effects::apply_blur(&mut pixmap, *x, *y, *width, *height, *radius),
            Annotation::Spotlight {
                x,
                y,
                width,
                height,
                dim,
            } => effects::apply_spotlight(&mut pixmap, *x, *y, *width, *height, *dim),
            Annotation::Number {
                x,
                y,
                number,
                color,
                radius,
                font_size,
            } => draw_number(&mut pixmap, *x, *y, *number, *color, *radius, *font_size)?,
        }
    }

    frame_from_pixmap(base, &pixmap)
}

/// 以完整冻结帧为绝对坐标渲染，再只返回当前 `region`。
///
/// 标注坐标相对当前裁剪底图；加上 `region` 原点后按原顺序绘制。马赛克、模糊仍在
/// 未裁剪的冻结帧坐标上计算，因此缩小选区不会改变块相位、邻域或被裁掉一侧的取值。
pub fn render_in_region(
    frozen: &Frame,
    region: crate::region::Region,
    annotations: &[Annotation],
) -> Result<Frame, AnnotateError> {
    if annotations.is_empty() {
        return frozen
            .crop(&region)
            .map_err(|_| AnnotateError::InvalidFrame);
    }
    let absolute: Vec<Annotation> = annotations
        .iter()
        .map(|annotation| annotation.translated(region.x, region.y))
        .collect();
    let full = render(frozen, &absolute)?;
    full.crop(&region).map_err(|_| AnnotateError::InvalidFrame)
}

fn pixmap_from_frame(frame: &Frame) -> Result<Pixmap, AnnotateError> {
    let size = IntSize::from_wh(frame.width, frame.height)
        .ok_or_else(|| AnnotateError::RenderFailed("底图尺寸无效".to_string()))?;
    // tiny-skia 使用预乘 alpha；截图底图通常完全不透明，RGBA 本来就是预乘值，整块内存直拷。
    let pixels = frame.rgba.as_chunks::<4>().0;
    let data = if pixels.iter().all(|pixel| pixel[3] == 255) {
        frame.rgba.clone()
    } else {
        let mut data = Vec::with_capacity(frame.rgba.len());
        for pixel in pixels {
            if pixel[3] == 255 {
                data.extend_from_slice(pixel);
            } else {
                let a = u32::from(pixel[3]);
                data.extend_from_slice(&[
                    (u32::from(pixel[0]) * a / 255) as u8,
                    (u32::from(pixel[1]) * a / 255) as u8,
                    (u32::from(pixel[2]) * a / 255) as u8,
                    pixel[3],
                ]);
            }
        }
        data
    };
    Pixmap::from_vec(data, size)
        .ok_or_else(|| AnnotateError::RenderFailed("创建画布失败".to_string()))
}

fn frame_from_pixmap(base: &Frame, pixmap: &Pixmap) -> Result<Frame, AnnotateError> {
    let raw = pixmap.data();
    // 全不透明时反预乘是恒等变换；整块复制，省掉逐像素分支与追加写入。
    let rgba = if raw.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255) {
        raw.to_vec()
    } else {
        let mut rgba = Vec::with_capacity(base.rgba.len());
        for pixel in raw.as_chunks::<4>().0 {
            let alpha = pixel[3];
            if alpha == 255 {
                rgba.extend_from_slice(pixel);
            } else if alpha == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let a = u32::from(alpha);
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
                    alpha,
                ]);
            }
        }
        rgba
    };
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

fn draw_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Color,
    stroke: f32,
) {
    // 拖动预览的橡皮筋边框画在矩形内侧；把描边中心线向内收半个描边宽，
    // 让渲染外沿与拖动范围一致，避免松开鼠标后矩形看起来变大。
    let inner_width = width - stroke;
    let inner_height = height - stroke;
    let (rx, ry, rw, rh) = if inner_width > 0.0 && inner_height > 0.0 {
        (
            x + stroke / 2.0,
            y + stroke / 2.0,
            inner_width,
            inner_height,
        )
    } else {
        (x, y, width, height)
    };
    let Some(rect) = Rect::from_xywh(rx, ry, rw, rh) else {
        return;
    };
    let path = PathBuilder::from_rect(rect);
    pixmap.stroke_path(
        &path,
        &stroke_paint(color),
        &stroke_style(stroke),
        Transform::identity(),
        None,
    );
}

/// 椭圆描边：中心线向内收半个描边宽，使描边外沿与拖动外接框一致；过小时退回外接框。
fn draw_ellipse(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Color,
    stroke: f32,
) {
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return;
    }
    let (rx, ry) = if width > stroke && height > stroke {
        ((width - stroke) / 2.0, (height - stroke) / 2.0)
    } else {
        (width / 2.0, height / 2.0)
    };
    let center_x = x + width / 2.0;
    let center_y = y + height / 2.0;
    let Some(oval) = Rect::from_xywh(center_x - rx, center_y - ry, rx * 2.0, ry * 2.0) else {
        return;
    };
    let mut builder = PathBuilder::new();
    builder.push_oval(oval);
    if let Some(path) = builder.finish() {
        pixmap.stroke_path(
            &path,
            &stroke_paint(color),
            &stroke_style(stroke),
            Transform::identity(),
            None,
        );
    }
}

/// 直线段描边：不画箭头头部、不加填充，端点即拖动起止点。
fn draw_line(pixmap: &mut Pixmap, from: Point, to: Point, color: Color, stroke_width: f32) {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    if (dx * dx + dy * dy).sqrt() < 1.0 {
        return;
    }
    let mut line = PathBuilder::new();
    line.move_to(from.x, from.y);
    line.line_to(to.x, to.y);
    if let Some(path) = line.finish() {
        pixmap.stroke_path(
            &path,
            &stroke_paint(color),
            &stroke_style(stroke_width),
            Transform::identity(),
            None,
        );
    }
}

fn draw_number(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    number: u32,
    color: Color,
    radius: f32,
    font_size: f32,
) -> Result<(), AnnotateError> {
    let mut circle = PathBuilder::new();
    circle.push_circle(x, y, radius);
    if let Some(path) = circle.finish() {
        pixmap.fill_path(
            &path,
            &fill_paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    draw_text_centered(
        pixmap,
        x,
        y,
        &number.to_string(),
        font_size,
        number_text_color(color),
    )
}

/// 序号徽章的深色数字；与 `#111827` 相同。
const NUMBER_DARK_INK: Color = Color::rgb(17, 24, 39);

/// 浅色底用深色数字，深色底用白字。
/// 阈值 0.25 保留原六色结果：红、蓝、近黑用白字，黄、绿、白用深字。
fn number_text_color(fill: Color) -> Color {
    if relative_luminance(fill) > 0.25 {
        NUMBER_DARK_INK
    } else {
        Color::rgb(255, 255, 255)
    }
}

/// sRGB 相对亮度（WCAG 2.x 定义），只取 RGB，输入为不透明填充色。
fn relative_luminance(color: Color) -> f32 {
    fn linear(channel: u8) -> f32 {
        let value = f32::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

/// 自由画笔：沿简化后的轨迹连续描边，圆头圆角避免转折处出现尖刺与缺口。
fn draw_freehand(pixmap: &mut Pixmap, points: &[Point], color: Color, stroke_width: f32) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    if rest.is_empty() || !stroke_width.is_finite() || stroke_width <= 0.0 {
        return;
    }
    let mut stroke = PathBuilder::new();
    stroke.move_to(first.x, first.y);
    for point in rest {
        stroke.line_to(point.x, point.y);
    }
    let Some(path) = stroke.finish() else {
        return;
    };
    let style = Stroke {
        width: stroke_width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &path,
        &stroke_paint(color),
        &style,
        Transform::identity(),
        None,
    );
}

fn draw_arrow(
    pixmap: &mut Pixmap,
    from: Point,
    to: Point,
    color: Color,
    stroke_width: f32,
    arrow_style: ArrowStyle,
) {
    let Some(geometry) = arrow::geometry(from, to, stroke_width, arrow_style) else {
        return;
    };
    if let Some(taper) = geometry.taper {
        draw_tapered_arrow(pixmap, &geometry, &taper, color);
        return;
    }
    draw_arrow_shaft(pixmap, &geometry, color);
    if arrow_style.is_open() {
        draw_open_head(pixmap, geometry.end_head, color, stroke_width);
        if let Some(start) = geometry.start_head {
            draw_open_head(pixmap, start, color, stroke_width);
        }
    } else {
        draw_solid_head(pixmap, geometry.end_head, color);
        if let Some(start) = geometry.start_head {
            draw_solid_head(pixmap, start, color);
        }
    }
}

// 渐粗实心：尾端、楔形底边、实心头倒钩和尖端组成一个填充多边形，一次填充避免接缝。
fn draw_tapered_arrow(
    pixmap: &mut Pixmap,
    geometry: &ArrowGeometry,
    taper: &TaperGeometry,
    color: Color,
) {
    let head = geometry.end_head;
    let mut builder = PathBuilder::new();
    builder.move_to(taper.tail.x, taper.tail.y);
    builder.line_to(taper.plus_base.x, taper.plus_base.y);
    builder.line_to(head.left.x, head.left.y);
    builder.line_to(head.tip.x, head.tip.y);
    builder.line_to(head.right.x, head.right.y);
    builder.line_to(taper.minus_base.x, taper.minus_base.y);
    builder.close();
    if let Some(path) = builder.finish() {
        pixmap.fill_path(
            &path,
            &fill_paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn draw_arrow_shaft(pixmap: &mut Pixmap, geometry: &ArrowGeometry, color: Color) {
    let mut line = PathBuilder::new();
    line.move_to(geometry.shaft_start.x, geometry.shaft_start.y);
    line.line_to(geometry.shaft_end.x, geometry.shaft_end.y);
    if let Some(path) = line.finish() {
        pixmap.stroke_path(
            &path,
            &stroke_paint(color),
            &stroke_style(geometry.stroke_width),
            Transform::identity(),
            None,
        );
    }
}

// 实心线头：填充以尖端和两个倒钩为顶点的三角形。
fn draw_solid_head(pixmap: &mut Pixmap, head: ArrowHead, color: Color) {
    let mut builder = PathBuilder::new();
    builder.move_to(head.tip.x, head.tip.y);
    builder.line_to(head.left.x, head.left.y);
    builder.line_to(head.right.x, head.right.y);
    builder.close();
    if let Some(path) = builder.finish() {
        pixmap.fill_path(
            &path,
            &fill_paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

// 开口线头：只描边倒钩、尖端、倒钩，不填充，也不画底边。
fn draw_open_head(pixmap: &mut Pixmap, head: ArrowHead, color: Color, stroke_width: f32) {
    let mut builder = PathBuilder::new();
    builder.move_to(head.left.x, head.left.y);
    builder.line_to(head.tip.x, head.tip.y);
    builder.line_to(head.right.x, head.right.y);
    if let Some(path) = builder.finish() {
        let style = Stroke {
            width: stroke_width,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
            ..Stroke::default()
        };
        pixmap.stroke_path(
            &path,
            &stroke_paint(color),
            &style,
            Transform::identity(),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{number_text_color, relative_luminance};
    use crate::annotate::{COLOR_PALETTE, Color};

    #[test]
    fn number_digits_use_dark_text_on_light_badges_and_white_on_dark_badges() {
        let dark = Color::rgb(17, 24, 39);
        let white = Color::rgb(255, 255, 255);
        let expected = [
            white, dark, dark, white, dark, white, dark, dark, dark, dark, white, dark,
        ];
        for (index, (color, ink)) in COLOR_PALETTE.iter().zip(expected).enumerate() {
            assert_eq!(
                number_text_color(*color),
                ink,
                "色板索引 {index} 的徽章字色不符合亮度对比预期"
            );
        }
        assert_eq!(number_text_color(Color::rgb(255, 204, 0)), dark);
        assert_eq!(number_text_color(Color::rgb(255, 255, 255)), dark);
        assert_eq!(number_text_color(Color::rgb(52, 199, 89)), dark);
        assert_eq!(number_text_color(Color::rgb(255, 59, 48)), white);
        assert_eq!(number_text_color(Color::rgb(10, 132, 255)), white);
        assert_eq!(number_text_color(dark), white);

        for (index, color) in COLOR_PALETTE.iter().enumerate().skip(6) {
            let ink = number_text_color(*color);
            let lighter = relative_luminance(*color).max(relative_luminance(ink));
            let darker = relative_luminance(*color).min(relative_luminance(ink));
            let contrast = (lighter + 0.05) / (darker + 0.05);
            assert!(
                contrast >= 4.5,
                "新色索引 {index} 的徽章字色对比度 {contrast:.2} 应不低于 4.5:1"
            );
        }
    }
}
