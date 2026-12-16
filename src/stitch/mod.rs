// 长截图拼接：纯 Rust 的行哈希匹配找相邻帧垂直重叠，只追加底部新行（ROADMAP #7）。
// 只追加底行保证首帧顶部的吸顶元素在输出里只出现一次。

use std::fmt;

use crate::capture::Frame;

/// 候选偏移的最小重叠比例（占单帧高度）。
const MIN_OVERLAP_RATIO: f32 = 0.25;
/// 候选偏移的最小重叠行数兜底。
const MIN_OVERLAP_ROWS: u32 = 4;
/// 候选偏移要求的最小匹配行占比（容忍吸顶元素造成的失配）。
const MIN_MATCH_RATIO: f32 = 0.6;
/// 像素级校验的单通道容差。
const PIXEL_TOLERANCE: u8 = 12;

/// 拼接失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StitchError {
    /// 没有任何帧。
    EmptyInput,
    /// 帧缓冲与宽高不一致或尺寸为 0。
    InvalidFrame,
    /// 相邻帧宽高不一致。
    SizeMismatch,
    /// 全程未检测到滚动变化。
    NoScroll,
}

impl fmt::Display for StitchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StitchError::EmptyInput => write!(f, "没有可拼接的帧"),
            StitchError::InvalidFrame => write!(f, "截图数据不完整，无法拼接长图"),
            StitchError::SizeMismatch => write!(f, "相邻帧尺寸不一致，无法拼接长图"),
            StitchError::NoScroll => write!(f, "未检测到可滚动内容：滚动后画面没有变化"),
        }
    }
}

impl std::error::Error for StitchError {}

/// 推入一帧后的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushOutcome {
    /// 检测到滚动偏移 `d`（像素），已追加底部 `d` 行新内容。
    Appended(u32),
    /// 与上一帧完全相同（滚动到底或页面不可滚动）。
    Unchanged,
    /// 画面有变化但找不到可靠重叠区（例如滚动幅度过大）。
    NoOverlap,
}

/// 逐帧拼接器：保留累计图像与上一帧，不保存全部帧。
#[derive(Clone, Debug)]
pub struct Stitcher {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    last: Frame,
    origin_x: i32,
    origin_y: i32,
    scale_factor: f32,
}

impl Stitcher {
    /// 用首帧初始化拼接器。
    pub fn new(first: Frame) -> Result<Self, StitchError> {
        validate_frame(&first)?;
        Ok(Self {
            width: first.width,
            height: first.height,
            rgba: first.rgba.clone(),
            origin_x: first.origin_x,
            origin_y: first.origin_y,
            scale_factor: first.scale_factor,
            last: first,
        })
    }

    /// 当前累计图像高度。
    pub fn height(&self) -> u32 {
        self.height
    }

    /// 推入下一帧：检测到滚动则追加底部新行，否则报告停止原因。
    pub fn push(&mut self, next: Frame) -> Result<PushOutcome, StitchError> {
        validate_frame(&next)?;
        if next.width != self.width || next.height != self.last.height {
            return Err(StitchError::SizeMismatch);
        }
        if frames_equal(&self.last, &next) {
            return Ok(PushOutcome::Unchanged);
        }
        let Some(offset) = find_scroll_offset(&self.last, &next) else {
            return Ok(PushOutcome::NoOverlap);
        };
        let row_bytes = self.width as usize * 4;
        let start = (next.height - offset) as usize * row_bytes;
        self.rgba.extend_from_slice(&next.rgba[start..]);
        self.height += offset;
        self.last = next;
        Ok(PushOutcome::Appended(offset))
    }

    /// 输出累计拼接结果；沿用首帧的原点与缩放因子。
    pub fn finish(self) -> Frame {
        Frame {
            width: self.width,
            height: self.height,
            rgba: self.rgba,
            origin_x: self.origin_x,
            origin_y: self.origin_y,
            scale_factor: self.scale_factor,
        }
    }
}

/// 把多帧一次性拼接为一张长图；至少需要一次有效滚动。
pub fn stitch_frames(frames: &[Frame]) -> Result<Frame, StitchError> {
    let Some((first, rest)) = frames.split_first() else {
        return Err(StitchError::EmptyInput);
    };
    let mut stitcher = Stitcher::new(first.clone())?;
    let mut appended = false;
    for next in rest {
        match stitcher.push(next.clone())? {
            PushOutcome::Appended(_) => appended = true,
            PushOutcome::Unchanged | PushOutcome::NoOverlap => break,
        }
    }
    if !appended {
        return Err(StitchError::NoScroll);
    }
    Ok(stitcher.finish())
}

/// 在连续两帧之间查找向下滚动偏移 `d`（像素）。
///
/// 比较 `upper[d..H]` 与 `lower[0..H-d]`；先用行哈希筛出候选，再做像素级校验。
pub fn find_scroll_offset(upper: &Frame, lower: &Frame) -> Option<u32> {
    if upper.width != lower.width || upper.height != lower.height {
        return None;
    }
    let height = upper.height;
    let width = upper.width;
    if width == 0 || height < 2 {
        return None;
    }
    if !upper.has_consistent_buffer() || !lower.has_consistent_buffer() {
        return None;
    }

    let min_overlap = ((height as f32 * MIN_OVERLAP_RATIO).ceil() as u32)
        .max(MIN_OVERLAP_ROWS)
        .min(height - 1);
    let max_offset = height - min_overlap;
    if max_offset == 0 {
        return None;
    }

    let upper_rows = row_hashes(upper);
    let lower_rows = row_hashes(lower);

    let mut best: Option<(u32, u32)> = None;
    for offset in 1..=max_offset {
        let overlap = height - offset;
        let mut matched = 0u32;
        for y in 0..overlap {
            if upper_rows[(y + offset) as usize] == lower_rows[y as usize] {
                matched += 1;
            }
        }
        let ratio = matched as f32 / overlap as f32;
        if ratio < MIN_MATCH_RATIO {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_offset, best_matched)) => {
                matched > best_matched || (matched == best_matched && offset < best_offset)
            }
        };
        if better {
            best = Some((offset, matched));
        }
    }

    let (offset, _) = best?;
    if pixel_verification_passes(upper, lower, offset) {
        Some(offset)
    } else {
        None
    }
}

fn validate_frame(frame: &Frame) -> Result<(), StitchError> {
    if frame.width == 0 || frame.height == 0 || !frame.has_consistent_buffer() {
        return Err(StitchError::InvalidFrame);
    }
    Ok(())
}

fn frames_equal(a: &Frame, b: &Frame) -> bool {
    a.width == b.width && a.height == b.height && a.rgba == b.rgba
}

/// 每行的 FNV-1a 64 位哈希，用于快速找整行相同的候选偏移。
fn row_hashes(frame: &Frame) -> Vec<u64> {
    let stride = frame.width as usize * 4;
    let mut hashes = Vec::with_capacity(frame.height as usize);
    for y in 0..frame.height as usize {
        let row = &frame.rgba[y * stride..(y + 1) * stride];
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in row {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hashes.push(hash);
    }
    hashes
}

/// 对候选偏移做像素级校验：重叠区域至少达到匹配占比阈值。
fn pixel_verification_passes(upper: &Frame, lower: &Frame, offset: u32) -> bool {
    let width = upper.width as usize;
    let height = upper.height as usize;
    let row_bytes = width * 4;
    let overlap = height - offset as usize;
    let mut matched_rows = 0usize;
    for y in 0..overlap {
        let a_start = (y + offset as usize) * row_bytes;
        let b_start = y * row_bytes;
        let a_row = &upper.rgba[a_start..a_start + row_bytes];
        let b_row = &lower.rgba[b_start..b_start + row_bytes];
        let mut matched_pixels = 0usize;
        for x in 0..width {
            let i = x * 4;
            let close = (0..3).all(|c| a_row[i + c].abs_diff(b_row[i + c]) <= PIXEL_TOLERANCE);
            if close {
                matched_pixels += 1;
            }
        }
        if matched_pixels as f32 / width as f32 >= MIN_MATCH_RATIO {
            matched_rows += 1;
        }
    }
    matched_rows as f32 / overlap as f32 >= MIN_MATCH_RATIO
}
