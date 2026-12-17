// 文字标注渲染：cosmic-text 负责系统字体发现、排版与字形光栅化（ADR-0006）。

use std::sync::{Mutex, OnceLock};

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache,
};
use tiny_skia::Pixmap;

use super::model::Color;
use crate::annotate::AnnotateError;

/// 进程级字体系统缓存：首次字体发现较慢，后续复用。
fn font_system() -> &'static Mutex<FontSystem> {
    static FONT_SYSTEM: OnceLock<Mutex<FontSystem>> = OnceLock::new();
    FONT_SYSTEM.get_or_init(|| Mutex::new(FontSystem::new()))
}

/// 预热进程级字体系统；首次文字或序号标注会触发系统字体发现，可在启动时后台调用。
pub fn warm_up_font_system() {
    let _ = font_system();
}

/// 把一段文字画到 `pixmap` 上，`(x, y)` 为文字左上角物理像素坐标。
pub fn draw_text(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    content: &str,
    font_size: f32,
    color: Color,
) -> Result<(), AnnotateError> {
    if content.trim().is_empty() {
        return Ok(());
    }
    if !font_size.is_finite() || font_size <= 0.0 {
        return Err(AnnotateError::TextFailed("字号无效".to_string()));
    }

    let mut font_system = font_system()
        .lock()
        .map_err(|_| AnnotateError::TextFailed("字体系统状态异常".to_string()))?;
    let metrics = Metrics::new(font_size, font_size * 1.25);
    let mut buffer = Buffer::new(&mut font_system, metrics);
    let text_color = TextColor::rgba(color.r, color.g, color.b, color.a);
    let attrs = Attrs::new().family(Family::SansSerif).color(text_color);
    buffer.set_text(content, &attrs, Shaping::Advanced, None);

    draw_buffer(
        &mut font_system,
        &mut buffer,
        pixmap,
        x.round() as i32,
        y.round() as i32,
        color,
    )
}

/// 把一段文字以 `(center_x, center_y)` 为中心画到 `pixmap` 上（序号徽章数字居中用）。
pub fn draw_text_centered(
    pixmap: &mut Pixmap,
    center_x: f32,
    center_y: f32,
    content: &str,
    font_size: f32,
    color: Color,
) -> Result<(), AnnotateError> {
    if content.trim().is_empty() {
        return Ok(());
    }
    if !font_size.is_finite() || font_size <= 0.0 {
        return Err(AnnotateError::TextFailed("字号无效".to_string()));
    }

    let mut font_system = font_system()
        .lock()
        .map_err(|_| AnnotateError::TextFailed("字体系统状态异常".to_string()))?;
    let line_height = font_size * 1.25;
    let metrics = Metrics::new(font_size, line_height);
    let mut buffer = Buffer::new(&mut font_system, metrics);
    let text_color = TextColor::rgba(color.r, color.g, color.b, color.a);
    let attrs = Attrs::new().family(Family::SansSerif).color(text_color);
    buffer.set_text(content, &attrs, Shaping::Advanced, None);

    let line_width = buffer
        .borrow_with(&mut font_system)
        .layout_runs()
        .next()
        .map(|run| run.line_w)
        .unwrap_or(0.0);
    let origin_x = (center_x - line_width / 2.0).round() as i32;
    let origin_y = (center_y - line_height / 2.0).round() as i32;
    draw_buffer(
        &mut font_system,
        &mut buffer,
        pixmap,
        origin_x,
        origin_y,
        color,
    )
}

/// 按给定原点把已排版的 buffer 字形混合到 pixmap 上。
fn draw_buffer(
    font_system: &mut FontSystem,
    buffer: &mut Buffer,
    pixmap: &mut Pixmap,
    origin_x: i32,
    origin_y: i32,
    color: Color,
) -> Result<(), AnnotateError> {
    let text_color = TextColor::rgba(color.r, color.g, color.b, color.a);
    let mut cache = SwashCache::new();
    let mut drawn = false;
    buffer.draw(
        font_system,
        &mut cache,
        text_color,
        |gx, gy, w, h, pixel_color| {
            let [r, g, b, coverage] = pixel_color.as_rgba();
            let alpha = (u32::from(coverage) * u32::from(color.a) / 255) as u8;
            if alpha == 0 {
                return;
            }
            drawn = true;
            for dy in 0..h {
                for dx in 0..w {
                    blend_pixel(
                        pixmap,
                        origin_x + gx + dx as i32,
                        origin_y + gy + dy as i32,
                        [r, g, b, alpha],
                    );
                }
            }
        },
    );

    if !drawn {
        return Err(AnnotateError::TextFailed(
            "未找到可用字体或文字无法渲染".to_string(),
        ));
    }
    Ok(())
}

/// 把直通 alpha 的源像素按 source-over 混合进预乘 alpha 的 pixmap。
fn blend_pixel(pixmap: &mut Pixmap, x: i32, y: i32, src: [u8; 4]) {
    if x < 0 || y < 0 {
        return;
    }
    let width = pixmap.width();
    let height = pixmap.height();
    let (ux, uy) = (x as u32, y as u32);
    if ux >= width || uy >= height {
        return;
    }
    let src_a = u32::from(src[3]);
    if src_a == 0 {
        return;
    }
    let index = ((uy * width + ux) * 4) as usize;
    let data = pixmap.data_mut();
    let inv = 255 - src_a;
    let sr = u32::from(src[0]) * src_a / 255;
    let sg = u32::from(src[1]) * src_a / 255;
    let sb = u32::from(src[2]) * src_a / 255;
    let dst_a = u32::from(data[index + 3]);
    data[index] = (sr + (u32::from(data[index]) * inv + 127) / 255).min(255) as u8;
    data[index + 1] = (sg + (u32::from(data[index + 1]) * inv + 127) / 255).min(255) as u8;
    data[index + 2] = (sb + (u32::from(data[index + 2]) * inv + 127) / 255).min(255) as u8;
    data[index + 3] = (src_a + (dst_a * inv + 127) / 255).min(255) as u8;
}
