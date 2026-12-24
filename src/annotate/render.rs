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
    draw_annotations(&mut pixmap, annotations)?;
    frame_from_pixmap(base, &pixmap)
}

/// 在已准备好的底图像素上按顺序绘制全部标注。
fn draw_annotations(pixmap: &mut Pixmap, annotations: &[Annotation]) -> Result<(), AnnotateError> {
    for annotation in annotations {
        match annotation {
            Annotation::Rect {
                x,
                y,
                width,
                height,
                color,
                stroke_width,
            } => draw_rect(pixmap, *x, *y, *width, *height, *color, *stroke_width),
            Annotation::Ellipse {
                x,
                y,
                width,
                height,
                color,
                stroke_width,
            } => draw_ellipse(pixmap, *x, *y, *width, *height, *color, *stroke_width),
            Annotation::Line {
                from,
                to,
                color,
                stroke_width,
            } => draw_line(pixmap, *from, *to, *color, *stroke_width),
            Annotation::Freehand {
                points,
                color,
                stroke_width,
            } => draw_freehand(pixmap, points, *color, *stroke_width),
            Annotation::Arrow {
                from,
                to,
                color,
                stroke_width,
                arrow_style,
            } => draw_arrow(pixmap, *from, *to, *color, *stroke_width, *arrow_style),
            Annotation::Text {
                x,
                y,
                content,
                font_size,
                color,
            } => draw_text(pixmap, *x, *y, content, *font_size, *color)?,
            Annotation::Mosaic {
                x,
                y,
                width,
                height,
                block_size,
            } => effects::apply_mosaic(pixmap, *x, *y, *width, *height, *block_size),
            Annotation::Blur {
                x,
                y,
                width,
                height,
                radius,
            } => effects::apply_blur(pixmap, *x, *y, *width, *height, *radius),
            Annotation::Spotlight {
                x,
                y,
                width,
                height,
                dim,
            } => effects::apply_spotlight(pixmap, *x, *y, *width, *height, *dim),
            Annotation::Number {
                x,
                y,
                number,
                color,
                radius,
                font_size,
            } => draw_number(pixmap, *x, *y, *number, *color, *radius, *font_size)?,
        }
    }
    Ok(())
}

/// 判断一条非破坏性标注能否只在区域内合成而不改变像素。
///
/// tiny-skia 对跨画布边界的描边可能产生不同的抗锯齿覆盖：完整落在区域内与完全在区域外
/// 都不受影响，只有包围盒横跨边界时需要更大的依赖子画布。文字按目标像素逐个混合，越界像素直接
/// 忽略，因此任意位置都与整帧结果一致。
fn can_render_on_local_canvas(annotation: &Annotation, width: f32, height: f32) -> bool {
    if matches!(
        annotation,
        Annotation::Mosaic { .. } | Annotation::Blur { .. } | Annotation::Spotlight { .. }
    ) {
        return false;
    }
    if matches!(annotation, Annotation::Text { .. }) {
        return true;
    }
    let (x, y, w, h) = annotation.bounds();
    if ![x, y, w, h, width, height]
        .iter()
        .all(|value| value.is_finite())
    {
        return false;
    }
    let right = x + w;
    let bottom = y + h;
    let inside = x >= 0.0 && y >= 0.0 && right <= width && bottom <= height;
    let outside = right <= 0.0 || bottom <= 0.0 || x >= width || y >= height;
    inside || outside
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PixelRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl PixelRect {
    fn intersects(self, other: Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    fn clipped(self, bounds: Self) -> Option<Self> {
        let rect = Self {
            left: self.left.max(bounds.left),
            top: self.top.max(bounds.top),
            right: self.right.min(bounds.right),
            bottom: self.bottom.min(bounds.bottom),
        };
        (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
    }

    fn covers(self, other: Self) -> bool {
        other.left >= self.left
            && other.top >= self.top
            && other.right <= self.right
            && other.bottom <= self.bottom
    }
}

fn annotation_extent(annotation: &Annotation) -> Option<PixelRect> {
    if matches!(annotation, Annotation::Text { .. }) {
        return None;
    }
    let (x, y, width, height) = annotation.bounds();
    if ![x, y, width, height].iter().all(|value| value.is_finite()) {
        return None;
    }
    // 序号徽章里的字形由字体直接混合，给框外留出字号的保守余量。
    let pad = match annotation {
        Annotation::Number { font_size, .. } if font_size.is_finite() && *font_size > 0.0 => {
            font_size.ceil() as i32
        }
        _ => 0,
    };
    Some(PixelRect {
        left: x.floor() as i32 - pad,
        top: y.floor() as i32 - pad,
        right: (x + width).ceil() as i32 + pad,
        bottom: (y + height).ceil() as i32 + pad,
    })
}

/// 为局部子画布挑选会影响目标选区的标注，返回画布范围（选区局部像素坐标）与保留下标。
fn plan_local_canvas(
    annotation_count: usize,
    annotations: &[Annotation],
    canvas: PixelRect,
    target: PixelRect,
) -> Option<(PixelRect, Vec<usize>)> {
    let mut relevant = vec![target];
    let mut keep = vec![false; annotation_count];
    for (index, annotation) in annotations.iter().enumerate().rev() {
        match annotation {
            Annotation::Text { .. } => keep[index] = true,
            Annotation::Mosaic { .. } | Annotation::Blur { .. } => {
                let extent = annotation_extent(annotation)?.clipped(canvas)?;
                if relevant.iter().any(|rect| extent.intersects(*rect)) {
                    keep[index] = true;
                    relevant.push(extent);
                }
            }
            Annotation::Spotlight { .. } => {
                let raw = annotation_extent(annotation)?;
                let bright = raw.clipped(canvas);
                let affects = match bright {
                    None => true,
                    Some(bright) => relevant.iter().any(|rect| !bright.covers(*rect)),
                };
                keep[index] = affects;
            }
            _ => {
                let extent = annotation_extent(annotation)?;
                if extent
                    .clipped(canvas)
                    .is_some_and(|extent| relevant.iter().any(|rect| extent.intersects(*rect)))
                {
                    keep[index] = true;
                }
            }
        }
    }
    let mut window = target;
    for (index, annotation) in annotations.iter().enumerate() {
        if keep[index]
            && let Some(extent) = annotation_extent(annotation).and_then(|r| r.clipped(canvas))
        {
            window.left = window.left.min(extent.left);
            window.top = window.top.min(extent.top);
            window.right = window.right.max(extent.right);
            window.bottom = window.bottom.max(extent.bottom);
        }
    }
    let kept: Vec<usize> = keep
        .into_iter()
        .enumerate()
        .filter_map(|(index, keep)| keep.then_some(index))
        .collect();
    Some((window, kept))
}

/// 只合成当前 `region`，输出与整帧渲染后裁剪逐像素一致。
///
/// 标注坐标相对当前裁剪底图。仅含可在局部画布安全绘制的矢量、文字、序号时，直接在局部
/// 底图上按原顺序绘制，分配与光栅化限于选区。马赛克、模糊、聚光灯依赖完整冻结帧的
/// 块相位、邻域或前后顺序，这类效果与跨界描边只扩大到最小依赖子画布并按绝对坐标渲染，
/// 再裁到目标选区；无法局部复现时才回退到整帧绝对坐标渲染再裁剪。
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
    if annotations.iter().all(|annotation| {
        can_render_on_local_canvas(annotation, region.width as f32, region.height as f32)
    }) {
        // 标注已是 region 局部坐标：裁剪后的底图与它们同一坐标系，无需平移或整帧副本。
        let local = frozen
            .crop(&region)
            .map_err(|_| AnnotateError::InvalidFrame)?;
        // tiny-skia 在非完全不透明底图上可能有单像素覆盖舍入差异；这类底图不走局部直绘，转入下方依赖子画布规划，必要时回退整帧。
        if local
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255)
        {
            return render(&local, annotations);
        }
    }

    // 效果与跨界描边：只扩大到会影响目标的相关标注范围，仍可远小于完整冻结帧。
    let canvas = PixelRect {
        left: -region.x,
        top: -region.y,
        right: frozen.width as i32 - region.x,
        bottom: frozen.height as i32 - region.y,
    };
    let target = PixelRect {
        left: 0,
        top: 0,
        right: region.width as i32,
        bottom: region.height as i32,
    };
    if canvas.left < 0
        && canvas.top < 0
        && canvas.right > canvas.left
        && canvas.bottom > canvas.top
        && let Some((window, kept)) =
            plan_local_canvas(annotations.len(), annotations, canvas, target)
        && (window.left > canvas.left
            || window.top > canvas.top
            || window.right < canvas.right
            || window.bottom < canvas.bottom)
    {
        let sub_region = crate::region::Region {
            x: region.x + window.left,
            y: region.y + window.top,
            width: (window.right - window.left) as u32,
            height: (window.bottom - window.top) as u32,
        };
        if let Ok(local) = frozen.crop(&sub_region)
            && local
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        {
            let shifted: Vec<Annotation> = kept
                .into_iter()
                .map(|index| annotations[index].translated(-window.left, -window.top))
                .collect();
            if let Ok(rendered) = render(&local, &shifted) {
                let target_in_window = crate::region::Region {
                    x: target.left - window.left,
                    y: target.top - window.top,
                    width: region.width,
                    height: region.height,
                };
                return rendered
                    .crop(&target_in_window)
                    .map_err(|_| AnnotateError::InvalidFrame);
            }
        }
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
    // 矩形描边画在标注外接框内侧；把描边中心线向内收半个描边宽，
    // 让成品外沿与标注的 x、y、宽高一致，不向外多占像素。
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
    use super::{
        PixelRect, can_render_on_local_canvas, number_text_color, plan_local_canvas,
        relative_luminance,
    };
    use crate::annotate::{Annotation, COLOR_PALETTE, Color, Point};

    #[test]
    fn local_canvas_eligibility_keeps_cross_boundary_vectors_and_effects_on_full_frame() {
        let rect = |x1, y1, x2, y2| {
            Annotation::rect_from_drag(Point { x: x1, y: y1 }, Point { x: x2, y: y2 }).unwrap()
        };
        let inside = rect(3.0, 4.0, 62.0, 39.0);
        let crossing = rect(62.0, 10.0, 118.0, 50.0);
        let outside = rect(120.0, 10.0, 150.0, 50.0);
        let ellipse_crossing =
            Annotation::ellipse_from_drag(Point { x: 42.0, y: 18.0 }, Point { x: 118.0, y: 63.0 })
                .unwrap();
        let text = Annotation::text_at(Point { x: 100.0, y: 60.0 }, "跨边界文字").unwrap();
        let mosaic =
            Annotation::mosaic_from_drag(Point { x: 10.0, y: 10.0 }, Point { x: 40.0, y: 30.0 })
                .unwrap();
        let (width, height) = (112.0, 80.0);

        assert!(can_render_on_local_canvas(&inside, width, height));
        assert!(can_render_on_local_canvas(&outside, width, height));
        assert!(can_render_on_local_canvas(&text, width, height));
        assert!(!can_render_on_local_canvas(
            &ellipse_crossing,
            width,
            height
        ));
        assert!(!can_render_on_local_canvas(&mosaic, width, height));
        assert!(!can_render_on_local_canvas(&crossing, width, height));
    }

    #[test]
    fn render_plan_expands_only_for_effects_and_annotations_they_can_influence() {
        let annotations = vec![
            Annotation::rect_from_drag(Point { x: 40.0, y: 70.0 }, Point { x: 80.0, y: 90.0 })
                .unwrap(),
            Annotation::rect_from_drag(Point { x: 160.0, y: 160.0 }, Point { x: 190.0, y: 190.0 })
                .unwrap(),
            Annotation::rect_from_drag(Point { x: 85.0, y: 85.0 }, Point { x: 100.0, y: 100.0 })
                .unwrap(),
            Annotation::blur_from_drag(Point { x: 70.0, y: 70.0 }, Point { x: 130.0, y: 95.0 })
                .unwrap(),
            Annotation::text_at(Point { x: 90.0, y: 90.0 }, "始终保留").unwrap(),
            Annotation::spotlight_from_drag(
                Point { x: 75.0, y: 75.0 },
                Point { x: 125.0, y: 125.0 },
            )
            .unwrap(),
        ];
        let canvas = PixelRect {
            left: -50,
            top: -50,
            right: 250,
            bottom: 250,
        };
        let target = PixelRect {
            left: 80,
            top: 80,
            right: 120,
            bottom: 120,
        };
        let (window, kept) =
            plan_local_canvas(annotations.len(), &annotations, canvas, target).expect("有效计划");
        assert_eq!(
            window,
            PixelRect {
                left: 40,
                top: 70,
                right: 130,
                bottom: 120
            }
        );
        assert_eq!(
            kept,
            vec![0, 2, 3, 4],
            "远处矢量与覆盖相关范围的聚光灯不参与"
        );
        assert!(window.left > canvas.left && window.right < canvas.right);
    }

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
