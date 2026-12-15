// 导出的纯逻辑测试：命名、帧槽与错误文案，CI 任意平台可跑。

use litecapper::capture::Frame;
use litecapper::export::{ExportError, LatestFrame};

fn sample_frame() -> Frame {
    Frame {
        width: 2,
        height: 2,
        rgba: vec![0; 16],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

#[test]
fn latest_frame_is_empty_until_a_capture_arrives() {
    let slot = LatestFrame::default();
    assert!(slot.is_empty());
    assert_eq!(slot.get(), Err(ExportError::NoFrame));
}

#[test]
fn latest_frame_returns_the_most_recent_capture() {
    let slot = LatestFrame::default();
    let mut first = sample_frame();
    first.width = 1;
    let mut second = sample_frame();
    second.width = 9;

    slot.set(first);
    slot.set(second);

    let frame = slot.get().expect("应取到最近一帧");
    assert_eq!(frame.width, 9, "应保留最后一次截图");
}

#[test]
fn export_error_messages_are_user_facing() {
    assert!(ExportError::NoFrame.to_string().contains("请先截图"));
    assert!(ExportError::InvalidFrame.to_string().contains("数据不完整"));
    let png_err = ExportError::PngFailed("磁盘满".to_string()).to_string();
    assert!(png_err.contains("磁盘满"));
    let clip_err = ExportError::ClipboardFailed("被占用".to_string()).to_string();
    assert!(clip_err.contains("被占用"));
}
