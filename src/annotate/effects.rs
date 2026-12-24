// 马赛克、模糊与聚光灯：处理预乘 RGBA 位图上的矩形区域；马赛克与模糊只改区域内的像素。

use tiny_skia::Pixmap;

/// 对矩形区域做马赛克：按 `block` 边长分块，每块填充块内像素均值。
pub fn apply_mosaic(pixmap: &mut Pixmap, x: f32, y: f32, width: f32, height: f32, block: u32) {
    let Some((left, top, right, bottom)) = clip_region(pixmap, x, y, width, height) else {
        return;
    };
    let block = block.max(1) as usize;
    let width_px = pixmap.width() as usize;
    let data = pixmap.data_mut();

    let mut by = top as usize;
    while by < bottom as usize {
        let cell_bottom = (by + block).min(bottom as usize);
        let mut bx = left as usize;
        while bx < right as usize {
            let cell_right = (bx + block).min(right as usize);
            let count = ((cell_right - bx) * (cell_bottom - by)) as u32;
            let mut sums = [0u32; 4];
            for py in by..cell_bottom {
                for px in bx..cell_right {
                    let index = (py * width_px + px) * 4;
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum += u32::from(data[index + channel]);
                    }
                }
            }
            let averaged = [
                ((sums[0] + count / 2) / count) as u8,
                ((sums[1] + count / 2) / count) as u8,
                ((sums[2] + count / 2) / count) as u8,
                ((sums[3] + count / 2) / count) as u8,
            ];
            for py in by..cell_bottom {
                for px in bx..cell_right {
                    let index = (py * width_px + px) * 4;
                    data[index..index + 4].copy_from_slice(&averaged);
                }
            }
            bx = cell_right;
        }
        by = cell_bottom;
    }
}

/// 对矩形区域做盒式模糊：水平与垂直两趟滑动窗口，窗口在区域边界内裁剪。
// 复杂度 O(区域面积)，不随半径增长。
pub fn apply_blur(pixmap: &mut Pixmap, x: f32, y: f32, width: f32, height: f32, radius: u32) {
    let Some((left, top, right, bottom)) = clip_region(pixmap, x, y, width, height) else {
        return;
    };
    let radius = radius as usize;
    let left = left as usize;
    let top = top as usize;
    let right = right as usize;
    let bottom = bottom as usize;
    let region_w = right - left;
    let region_h = bottom - top;
    let width_px = pixmap.width() as usize;
    let data = pixmap.data_mut();
    let mut temp = vec![0u8; region_w * region_h * 4];

    // 水平方向：从 data 读、写入 temp。
    for row in 0..region_h {
        let py = top + row;
        let first_hi = (left + radius).min(right - 1);
        let mut sums = [0u32; 4];
        for px in left..=first_hi {
            let index = (py * width_px + px) * 4;
            for (channel, sum) in sums.iter_mut().enumerate() {
                *sum += u32::from(data[index + channel]);
            }
        }
        for col in 0..region_w {
            let px = left + col;
            let win_lo = px.saturating_sub(radius).max(left);
            let win_hi = (px + radius).min(right - 1);
            let count = (win_hi - win_lo + 1) as u32;
            let temp_index = (row * region_w + col) * 4;
            for (channel, sum) in sums.iter().enumerate() {
                temp[temp_index + channel] = ((sum + count / 2) / count) as u8;
            }
            if col + 1 < region_w {
                let next_px = px + 1;
                let next_lo = next_px.saturating_sub(radius).max(left);
                let next_hi = (next_px + radius).min(right - 1);
                if next_hi > win_hi {
                    let index = (py * width_px + next_hi) * 4;
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum += u32::from(data[index + channel]);
                    }
                }
                if next_lo > win_lo {
                    let index = (py * width_px + win_lo) * 4;
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum -= u32::from(data[index + channel]);
                    }
                }
            }
        }
    }

    // 垂直方向：从 temp 读、写回 data 的区域。
    for col in 0..region_w {
        let px = left + col;
        let first_hi = (top + radius).min(bottom - 1);
        let mut sums = [0u32; 4];
        for py in top..=first_hi {
            let temp_index = ((py - top) * region_w + col) * 4;
            for (channel, sum) in sums.iter_mut().enumerate() {
                *sum += u32::from(temp[temp_index + channel]);
            }
        }
        for row in 0..region_h {
            let py = top + row;
            let win_lo = py.saturating_sub(radius).max(top);
            let win_hi = (py + radius).min(bottom - 1);
            let count = (win_hi - win_lo + 1) as u32;
            let data_index = (py * width_px + px) * 4;
            for (channel, sum) in sums.iter().enumerate() {
                data[data_index + channel] = ((sum + count / 2) / count) as u8;
            }
            if row + 1 < region_h {
                let next_py = py + 1;
                let next_lo = next_py.saturating_sub(radius).max(top);
                let next_hi = (next_py + radius).min(bottom - 1);
                if next_hi > win_hi {
                    let temp_index = ((next_hi - top) * region_w + col) * 4;
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum += u32::from(temp[temp_index + channel]);
                    }
                }
                if next_lo > win_lo {
                    let temp_index = ((win_lo - top) * region_w + col) * 4;
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum -= u32::from(temp[temp_index + channel]);
                    }
                }
            }
        }
    }
}

/// 矩形聚光灯：高亮区内完全不变，区外只按 dim 压暗预乘 RGB，alpha 不变。
/// 区域按物理像素向外取整；合法矩形完全在画布外时整幅压暗，零面积或非有限输入无操作。
pub fn apply_spotlight(pixmap: &mut Pixmap, x: f32, y: f32, width: f32, height: f32, dim: u8) {
    if dim == 0
        || !x.is_finite()
        || !y.is_finite()
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
    {
        return;
    }
    let bright = clip_region(pixmap, x, y, width, height);
    let keep = u32::from(255 - dim);
    // 与逐通道 (channel * keep + 127) / 255 完全相同的四舍五入，只预计算一次。
    let scale: [u8; 256] = std::array::from_fn(|value| ((value as u32 * keep + 127) / 255) as u8);
    fn dim_row(row: &mut [u8], scale: &[u8; 256]) {
        for pixel in row.as_chunks_mut::<4>().0 {
            pixel[0] = scale[usize::from(pixel[0])];
            pixel[1] = scale[usize::from(pixel[1])];
            pixel[2] = scale[usize::from(pixel[2])];
        }
    }
    let width_px = pixmap.width() as usize;
    let row_bytes = width_px * 4;
    if row_bytes == 0 {
        return;
    }
    let data = pixmap.data_mut();
    for (py, row) in data.chunks_exact_mut(row_bytes).enumerate() {
        let py = py as u32;
        match bright {
            Some((left, top, right, bottom)) if py >= top && py < bottom => {
                let split_left = left as usize * 4;
                let split_right = right as usize * 4;
                dim_row(&mut row[..split_left], &scale);
                dim_row(&mut row[split_right..], &scale);
            }
            _ => dim_row(row, &scale),
        }
    }
}

/// 把标注矩形裁剪到位图像素范围，返回 (left, top, right, bottom)，右/下为开区间。
fn clip_region(
    pixmap: &Pixmap,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Option<(u32, u32, u32, u32)> {
    if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
        return None;
    }
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let max_w = pixmap.width() as f32;
    let max_h = pixmap.height() as f32;
    let left = x.floor().clamp(0.0, max_w) as u32;
    let top = y.floor().clamp(0.0, max_h) as u32;
    let right = (x + width).ceil().clamp(0.0, max_w) as u32;
    let bottom = (y + height).ceil().clamp(0.0, max_h) as u32;
    if right <= left || bottom <= top {
        return None;
    }
    Some((left, top, right, bottom))
}
