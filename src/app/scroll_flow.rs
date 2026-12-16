// 长截图编排：循环滚动 → 等待 → 抓帧 → 拼接（ROADMAP #7）。
// 纯逻辑可单测：滚动驱动、等待与过期判定由调用方注入。

use std::fmt;
use std::time::Duration;

use crate::capture::{CaptureBackend, CaptureError, Frame};
use crate::platform::PlatformError;
use crate::region::Region;
use crate::stitch::{PushOutcome, StitchError, Stitcher};

/// 每步滚轮格数（1 格保证相邻帧有足够重叠）。
pub const DEFAULT_SCROLL_NOTCHES: i32 = 1;
/// 每次滚动后等待画面稳定的时间（毫秒）。
pub const DEFAULT_SETTLE_DELAY_MS: u64 = 250;
/// 最大抓帧数（含首帧），限制内存与无限滚动。
pub const DEFAULT_MAX_FRAMES: usize = 20;
/// 拼接结果最大高度（像素）。
pub const DEFAULT_MAX_HEIGHT: u32 = 16_384;

/// 长截图参数。
#[derive(Clone, Copy, Debug)]
pub struct LongCaptureOptions {
    /// 每步滚动格数。
    pub scroll_notches: i32,
    /// 滚动后等待画面稳定的时间。
    pub settle_delay: Duration,
    /// 最多抓取帧数（含首帧）。
    pub max_frames: usize,
    /// 结果高度上限（像素）。
    pub max_height: u32,
}

impl Default for LongCaptureOptions {
    fn default() -> Self {
        Self {
            scroll_notches: DEFAULT_SCROLL_NOTCHES,
            settle_delay: Duration::from_millis(DEFAULT_SETTLE_DELAY_MS),
            max_frames: DEFAULT_MAX_FRAMES,
            max_height: DEFAULT_MAX_HEIGHT,
        }
    }
}

/// 滚动驱动：向下滚动 `notches` 格。
pub trait ScrollDriver {
    /// 向下滚动指定格数。
    fn scroll_down(&self, notches: i32) -> Result<(), PlatformError>;
}

/// 长截图成功结果。
#[derive(Clone, Debug, PartialEq)]
pub struct LongCaptureOutcome {
    /// 拼接后的长图。
    pub frame: Frame,
    /// 总抓帧数（含首帧）。
    pub frame_count: usize,
    /// 是否因达到帧数/高度上限而停止（而非页面滚动到底）。
    pub stopped_by_limit: bool,
}

/// 长截图失败。
#[derive(Clone, Debug, PartialEq)]
pub enum LongCaptureError {
    /// 滚动输入失败。
    Scroll(PlatformError),
    /// 重复抓帧失败。
    Capture(CaptureError),
    /// 拼接失败。
    Stitch(StitchError),
    /// 全程没有可拼接的新内容。
    NoScroll,
    /// 请求已过期（被新操作取代）。
    Cancelled,
}

impl fmt::Display for LongCaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LongCaptureError::Scroll(err) => write!(f, "长截图滚动失败：{err}"),
            LongCaptureError::Capture(err) => write!(f, "长截图抓帧失败：{err}"),
            LongCaptureError::Stitch(err) => write!(f, "长截图拼接失败：{err}"),
            LongCaptureError::NoScroll => {
                write!(f, "未检测到可滚动内容：请确认选区覆盖可滚动区域后重试")
            }
            LongCaptureError::Cancelled => write!(f, "长截图已取消"),
        }
    }
}

impl std::error::Error for LongCaptureError {}

/// 执行一次长截图：从 `first_frame` 开始，循环滚动抓帧并拼接。
///
/// `wait` 为滚动后的等待函数（生产用 `thread::sleep`，测试传空实现）；
/// `is_current` 在每帧前检查请求是否仍有效，过期立即停止。
pub fn run_long_capture<B, S, W, C>(
    backend: &B,
    scroller: &S,
    region: &Region,
    first_frame: Frame,
    options: &LongCaptureOptions,
    mut wait: W,
    is_current: C,
) -> Result<LongCaptureOutcome, LongCaptureError>
where
    B: CaptureBackend,
    S: ScrollDriver,
    W: FnMut(Duration),
    C: Fn() -> bool,
{
    let mut stitcher = Stitcher::new(first_frame).map_err(LongCaptureError::Stitch)?;
    let first_height = stitcher.height();
    let mut frame_count = 1usize;
    let mut stopped_by_limit = false;

    if options.max_frames <= 1 || options.max_height <= first_height {
        return Err(LongCaptureError::NoScroll);
    }

    loop {
        if !is_current() {
            return Err(LongCaptureError::Cancelled);
        }
        if frame_count >= options.max_frames || stitcher.height() >= options.max_height {
            stopped_by_limit = true;
            break;
        }
        scroller
            .scroll_down(options.scroll_notches)
            .map_err(LongCaptureError::Scroll)?;
        wait(options.settle_delay);
        if !is_current() {
            return Err(LongCaptureError::Cancelled);
        }
        let next = backend
            .capture_region(region)
            .map_err(LongCaptureError::Capture)?;
        frame_count += 1;
        match stitcher.push(next).map_err(LongCaptureError::Stitch)? {
            PushOutcome::Appended(_) => {}
            PushOutcome::Unchanged | PushOutcome::NoOverlap => break,
        }
    }

    if stitcher.height() <= first_height {
        return Err(LongCaptureError::NoScroll);
    }

    Ok(LongCaptureOutcome {
        frame: stitcher.finish(),
        frame_count,
        stopped_by_limit,
    })
}
