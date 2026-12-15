// 标注画布坐标换算：编辑窗口逻辑像素 → 底图物理像素。
// 画布用 image-fit: contain 显示底图，换算需扣除留黑边并乘缩放因子。

use super::model::Point;

/// 拖动起止点归一化为非负矩形 (x, y, width, height)。
pub fn normalize_drag(start: Point, end: Point) -> (f32, f32, f32, f32) {
    let x = start.x.min(end.x);
    let y = start.y.min(end.y);
    (x, y, (end.x - start.x).abs(), (end.y - start.y).abs())
}

/// 把物理像素点裁剪到底图范围内。
pub fn clamp_point(point: Point, image_size: (u32, u32)) -> Point {
    Point {
        x: point.x.clamp(0.0, image_size.0 as f32),
        y: point.y.clamp(0.0, image_size.1 as f32),
    }
}

/// 画布逻辑坐标 → 底图物理像素坐标；点在图像显示区域外时返回 `None`。
///
/// `view_size` 为画布逻辑尺寸，`scale_factor` 为逻辑→物理比例，
/// `image_size` 为底图物理像素尺寸。
pub fn view_to_image(
    view_point: (f32, f32),
    view_size: (f32, f32),
    scale_factor: f32,
    image_size: (u32, u32),
) -> Option<Point> {
    let (image_w, image_h) = (image_size.0 as f32, image_size.1 as f32);
    let point = map_view_point(view_point, view_size, scale_factor, image_size)?;
    if point.x < 0.0 || point.y < 0.0 || point.x > image_w || point.y > image_h {
        return None;
    }
    Some(clamp_point(point, image_size))
}

/// 画布逻辑坐标 → 底图物理像素坐标，超出图像范围时裁剪到边缘。
///
/// 用于拖动终点落在留黑边或画布外时，仍能拖到截图边缘。
pub fn view_to_image_clamped(
    view_point: (f32, f32),
    view_size: (f32, f32),
    scale_factor: f32,
    image_size: (u32, u32),
) -> Option<Point> {
    map_view_point(view_point, view_size, scale_factor, image_size)
        .map(|point| clamp_point(point, image_size))
}

/// 按 image-fit: contain 映射到图像坐标，不做边界检查。
fn map_view_point(
    view_point: (f32, f32),
    view_size: (f32, f32),
    scale_factor: f32,
    image_size: (u32, u32),
) -> Option<Point> {
    let (image_w, image_h) = (image_size.0 as f32, image_size.1 as f32);
    if image_w <= 0.0 || image_h <= 0.0 || view_size.0 <= 0.0 || view_size.1 <= 0.0 {
        return None;
    }
    let scale = if scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };

    // 画布物理像素尺寸与 contain 后的显示比例。
    let view_w = view_size.0 * scale;
    let view_h = view_size.1 * scale;
    let ratio = (view_w / image_w).min(view_h / image_h);
    if ratio <= 0.0 {
        return None;
    }
    let offset_x = (view_w - image_w * ratio) / 2.0;
    let offset_y = (view_h - image_h * ratio) / 2.0;

    let vx = view_point.0 * scale - offset_x;
    let vy = view_point.1 * scale - offset_y;
    Some(Point {
        x: vx / ratio,
        y: vy / ratio,
    })
}
