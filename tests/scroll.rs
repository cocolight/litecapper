// 长截图编排测试：用假后端/假滚动驱动验证自动滚动循环、上限、错误与过期停止（跨平台可跑）。

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::Duration;

use litecapper::app::scroll_flow::run_long_capture;

use litecapper::app::scroll_flow::{LongCaptureError, LongCaptureOptions, ScrollDriver};
use litecapper::capture::{CaptureBackend, CaptureError, Frame};
use litecapper::platform::PlatformError;
use litecapper::region::Region;

const WIDTH: u32 = 12;
const VIEW_HEIGHT: u32 = 32;

fn source_row(index: u32) -> Vec<u8> {
    let mut row = Vec::with_capacity(WIDTH as usize * 4);
    for x in 0..WIDTH {
        let noise = ((x * 13) % 17) as u8;
        row.extend_from_slice(&[
            ((index * 37 + 11) % 241) as u8 ^ noise,
            ((index * 73 + 29) % 251) as u8,
            ((index * 109 + 47) % 239) as u8,
            255,
        ]);
    }
    row
}

fn frame_at(scroll: u32) -> Frame {
    let mut rgba = Vec::with_capacity((WIDTH * VIEW_HEIGHT * 4) as usize);
    for y in 0..VIEW_HEIGHT {
        rgba.extend_from_slice(&source_row(scroll + y));
    }
    Frame {
        width: WIDTH,
        height: VIEW_HEIGHT,
        rgba,
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

fn region() -> Region {
    Region {
        x: 0,
        y: 0,
        width: WIDTH,
        height: VIEW_HEIGHT,
    }
}

struct ScriptedBackend {
    frames: RefCell<VecDeque<Result<Frame, CaptureError>>>,
    calls: Cell<usize>,
}

impl ScriptedBackend {
    fn new(frames: impl IntoIterator<Item = Result<Frame, CaptureError>>) -> Self {
        Self {
            frames: RefCell::new(frames.into_iter().collect()),
            calls: Cell::new(0),
        }
    }
}

impl CaptureBackend for ScriptedBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError> {
        unreachable!("长截图只走区域抓帧")
    }

    fn capture_region(&self, _region: &Region) -> Result<Frame, CaptureError> {
        self.calls.set(self.calls.get() + 1);
        self.frames
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Err(CaptureError::CaptureFailed("脚本帧已用完".to_string())))
    }

    fn list_windows(&self) -> Result<Vec<litecapper::capture::WindowInfo>, CaptureError> {
        unreachable!("长截图不枚举窗口")
    }
}

struct RecordingScroller {
    calls: RefCell<Vec<i32>>,
}

impl RecordingScroller {
    fn new() -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl ScrollDriver for RecordingScroller {
    fn scroll_down(&self, notches: i32) -> Result<(), PlatformError> {
        self.calls.borrow_mut().push(notches);
        Ok(())
    }
}

struct FailingScroller;

impl ScrollDriver for FailingScroller {
    fn scroll_down(&self, _notches: i32) -> Result<(), PlatformError> {
        Err(PlatformError::ScrollFailed("注入被拒绝".to_string()))
    }
}

#[test]
fn long_capture_scrolls_until_frames_stop_changing() {
    let backend = ScriptedBackend::new([Ok(frame_at(10)), Ok(frame_at(20)), Ok(frame_at(20))]);
    let scroller = RecordingScroller::new();
    let mut waits = 0usize;
    let options = LongCaptureOptions::default();

    let outcome = run_long_capture(
        &backend,
        &scroller,
        &region(),
        frame_at(0),
        &options,
        |_| waits += 1,
        || true,
    )
    .expect("滚动到底应拼接成功");

    assert!(!outcome.stopped_by_limit);
    assert_eq!(outcome.frame_count, 4, "首帧 + 3 次抓帧（含稳定帧）");
    assert_eq!(outcome.frame.height, 52, "32 + 10 + 10，重叠区不重复");
    assert!(outcome.frame.height > VIEW_HEIGHT);
    assert_eq!(scroller.calls.borrow().as_slice(), &[1, 1, 1]);
    assert_eq!(waits, 3, "每次滚动后等待一次");
    assert_eq!(backend.calls.get(), 3);

    for y in 0..52u32 {
        let start = (y * WIDTH * 4) as usize;
        assert_eq!(
            &outcome.frame.rgba[start..start + (WIDTH * 4) as usize],
            source_row(y).as_slice(),
            "输出第 {y} 行应连续无重复"
        );
    }
}

#[test]
fn long_capture_stops_at_max_frames_limit() {
    let backend = ScriptedBackend::new([
        Ok(frame_at(10)),
        Ok(frame_at(20)),
        Ok(frame_at(30)),
        Ok(frame_at(40)),
    ]);
    let scroller = RecordingScroller::new();
    let options = LongCaptureOptions {
        max_frames: 3,
        ..LongCaptureOptions::default()
    };

    let outcome = run_long_capture(
        &backend,
        &scroller,
        &region(),
        frame_at(0),
        &options,
        |_| {},
        || true,
    )
    .expect("达到帧数上限应返回已拼接部分");

    assert!(outcome.stopped_by_limit);
    assert_eq!(outcome.frame_count, 3);
    assert_eq!(outcome.frame.height, 52);
    assert_eq!(scroller.calls.borrow().len(), 2);
    assert_eq!(backend.calls.get(), 2);
}

#[test]
fn long_capture_errors_when_content_does_not_scroll() {
    let backend = ScriptedBackend::new([Ok(frame_at(0))]);
    let scroller = RecordingScroller::new();
    let options = LongCaptureOptions::default();

    let err = run_long_capture(
        &backend,
        &scroller,
        &region(),
        frame_at(0),
        &options,
        |_| {},
        || true,
    )
    .expect_err("画面不变应报未检测到滚动");

    assert_eq!(err, LongCaptureError::NoScroll);
    assert_eq!(scroller.calls.borrow().len(), 1);
}

#[test]
fn long_capture_propagates_scroll_error() {
    let backend = ScriptedBackend::new([Ok(frame_at(10))]);
    let options = LongCaptureOptions::default();

    let err = run_long_capture(
        &backend,
        &FailingScroller,
        &region(),
        frame_at(0),
        &options,
        |_| {},
        || true,
    )
    .expect_err("滚动失败应返回错误");

    assert_eq!(
        err,
        LongCaptureError::Scroll(PlatformError::ScrollFailed("注入被拒绝".to_string()))
    );
    assert_eq!(backend.calls.get(), 0, "滚动失败时不应抓帧");
    let message = err.to_string();
    assert!(message.contains("注入被拒绝"));
}

#[test]
fn long_capture_stops_when_request_becomes_stale() {
    let backend = ScriptedBackend::new([Ok(frame_at(10))]);
    let scroller = RecordingScroller::new();
    let options = LongCaptureOptions::default();
    let checks = Cell::new(0usize);

    let err = run_long_capture(
        &backend,
        &scroller,
        &region(),
        frame_at(0),
        &options,
        |_: Duration| {},
        || {
            let n = checks.get();
            checks.set(n + 1);
            n == 0
        },
    )
    .expect_err("请求过期应停止");

    assert_eq!(err, LongCaptureError::Cancelled);
    assert_eq!(scroller.calls.borrow().len(), 1);
    assert_eq!(backend.calls.get(), 0, "过期后不应再抓帧");
}

#[test]
fn long_capture_propagates_capture_error() {
    let backend = ScriptedBackend::new([Err(CaptureError::CaptureFailed("抓屏忙".to_string()))]);
    let scroller = RecordingScroller::new();
    let options = LongCaptureOptions::default();

    let err = run_long_capture(
        &backend,
        &scroller,
        &region(),
        frame_at(0),
        &options,
        |_| {},
        || true,
    )
    .expect_err("抓帧失败应返回错误");

    assert!(matches!(err, LongCaptureError::Capture(_)));
    assert!(err.to_string().contains("抓屏忙"));
}
