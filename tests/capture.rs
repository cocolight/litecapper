// 抓屏流程的纯逻辑测试：不依赖真实显示器，CI 任意平台可跑。

use litecapper::app::capture_flow;
use litecapper::capture::{CaptureBackend, CaptureError, Frame};
use litecapper::region::Region;

/// 返回固定尺寸帧的假后端，用来断言 capture() 的结果绑定行为。
struct FixedFrameBackend;

impl CaptureBackend for FixedFrameBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError> {
        Ok(Frame {
            width: 2,
            height: 3,
            rgba: vec![0; 24],
            origin_x: 0,
            origin_y: 0,
            scale_factor: 1.0,
        })
    }

    fn capture_region(&self, region: &Region) -> Result<Frame, CaptureError> {
        // 按请求的选区尺寸产出等尺寸帧，便于断言「帧尺寸等于选区尺寸」。
        let len = region.width as usize * region.height as usize * 4;
        Ok(Frame {
            width: region.width,
            height: region.height,
            rgba: vec![0; len],
            origin_x: 0,
            origin_y: 0,
            scale_factor: 1.0,
        })
    }
}

/// 恒定失败的假后端，用来断言错误是否被原样透传。
struct FailingBackend;

impl CaptureBackend for FailingBackend {
    fn capture_primary(&self) -> Result<Frame, CaptureError> {
        Err(CaptureError::NoPrimaryMonitor)
    }

    fn capture_region(&self, _region: &Region) -> Result<Frame, CaptureError> {
        Err(CaptureError::NoPrimaryMonitor)
    }
}

#[test]
fn frame_buffer_consistency_matches_rgba_length() {
    let mut frame = Frame {
        width: 2,
        height: 3,
        rgba: vec![0; 24],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    };
    assert!(frame.has_consistent_buffer());

    frame.rgba.pop();
    assert!(!frame.has_consistent_buffer());
}

#[test]
fn epoch_keeps_only_the_latest_request_as_current() {
    let epoch = capture_flow::Epoch::default();
    let first = epoch.begin();
    let second = epoch.begin();

    assert!(!epoch.is_current(first), "先发的请求应被后发的判为过期");
    assert!(epoch.is_current(second), "最新请求应判为有效");
}

#[test]
fn capture_binds_request_number_to_successful_frame() {
    let result = capture_flow::capture(&FixedFrameBackend, 7);

    assert_eq!(result.request, 7);
    let frame = result.outcome.expect("假后端应返回成功帧");
    assert_eq!((frame.width, frame.height), (2, 3));
    assert!(frame.has_consistent_buffer());
}

#[test]
fn capture_propagates_backend_error_without_losing_request_number() {
    let result = capture_flow::capture(&FailingBackend, 3);

    assert_eq!(result.request, 3);
    assert_eq!(result.outcome, Err(CaptureError::NoPrimaryMonitor));
}

#[test]
fn capture_error_display_contains_context() {
    let err = CaptureError::CaptureFailed("测试后端异常".to_string());
    assert!(err.to_string().contains("测试后端异常"));
}
