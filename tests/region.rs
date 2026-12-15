// 区域选区的纯逻辑测试：换算、裁剪与取消行为，CI 任意平台可跑。

use litecapper::app::capture_flow;
use litecapper::app::capture_flow::RegionAction;
use litecapper::region::Selection;

#[test]
fn selection_normalizes_reversed_drag() {
    // 从右下拖到左上，应得到同样的左上角与正尺寸。
    let selection = Selection::from_drag((300.0, 200.0), (100.0, 50.0));
    assert_eq!((selection.x, selection.y), (100.0, 50.0));
    assert_eq!((selection.width, selection.height), (200.0, 150.0));
}

#[test]
fn selection_at_175_percent_dpi_converts_to_physical_pixels() {
    // 逻辑 100×80，175% 缩放下应为物理 175×140。
    let selection = Selection::from_drag((100.0, 80.0), (200.0, 160.0));
    let region = selection
        .to_region(1.75, (1920, 1080))
        .expect("有效选区应换算成功");
    assert_eq!(region.x, 175);
    assert_eq!(region.y, 140);
    assert_eq!((region.width, region.height), (175, 140));
}

#[test]
fn selection_is_clamped_to_monitor_bounds() {
    // 选区右下超出显示器，应被裁剪到边界内。
    let selection = Selection::from_drag((900.0, 900.0), (1200.0, 1100.0));
    let region = selection
        .to_region(1.0, (1000, 1000))
        .expect("裁剪后仍有面积");
    assert_eq!((region.x, region.y), (900, 900));
    assert_eq!((region.width, region.height), (100, 100));
}

#[test]
fn zero_area_selection_is_rejected() {
    let selection = Selection::from_drag((50.0, 50.0), (50.0, 50.0));
    assert!(selection.is_empty());
    let err = selection
        .to_region(1.0, (1920, 1080))
        .expect_err("零面积应被拒绝");
    assert_eq!(err, litecapper::region::RegionError::ZeroArea);
}

#[test]
fn cancel_action_produces_no_image() {
    // 按 Esc 取消时，即使后端会成功抓帧，结果也不含任何图像（ROADMAP #3 验收）。
    use litecapper::capture::{CaptureBackend, CaptureError, Frame};
    use litecapper::region::Region;

    struct FixedFrameBackend;

    impl CaptureBackend for FixedFrameBackend {
        fn capture_primary(&self) -> Result<Frame, CaptureError> {
            unreachable!("取消路径不应触发抓屏")
        }

        fn capture_region(&self, region: &Region) -> Result<Frame, CaptureError> {
            unreachable!("取消路径不应抓选区：{region:?}")
        }
    }

    let region = Region {
        x: 0,
        y: 0,
        width: 10,
        height: 10,
    };
    let outcome = capture_flow::capture_region(&FixedFrameBackend, 1, RegionAction::Cancel, region);
    assert_eq!(outcome, capture_flow::RegionOutcome::Cancelled);
}

#[test]
fn confirm_action_captures_frame_matching_selection_size() {
    use litecapper::capture::{CaptureBackend, CaptureError, Frame};
    use litecapper::region::Region;

    struct SizedBackend;

    impl CaptureBackend for SizedBackend {
        fn capture_primary(&self) -> Result<Frame, CaptureError> {
            unreachable!("该测试只走区域抓帧")
        }

        fn capture_region(&self, region: &Region) -> Result<Frame, CaptureError> {
            Ok(Frame {
                width: region.width,
                height: region.height,
                rgba: vec![0; region.width as usize * region.height as usize * 4],
                origin_x: 0,
                origin_y: 0,
                scale_factor: 1.0,
            })
        }
    }

    let region = Region {
        x: 5,
        y: 6,
        width: 40,
        height: 30,
    };
    let outcome = capture_flow::capture_region(&SizedBackend, 2, RegionAction::Confirm, region);
    match outcome {
        capture_flow::RegionOutcome::Captured {
            region: got_region,
            result,
        } => {
            assert_eq!(got_region, region);
            assert_eq!(result.request, 2);
            let frame = result.outcome.expect("确认路径应抓到帧");
            assert_eq!((frame.width, frame.height), (40, 30));
            assert!(frame.has_consistent_buffer());
        }
        capture_flow::RegionOutcome::Cancelled => panic!("确认路径不应取消"),
    }
}
