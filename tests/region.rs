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

/// 构造 8×6 的冻结帧：每个像素的 (R,G,B) 编码其坐标，便于断言裁剪来源。
fn frozen_frame() -> litecapper::capture::Frame {
    let (width, height) = (8u32, 6u32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[x as u8, y as u8, 0, 255]);
        }
    }
    litecapper::capture::Frame {
        width,
        height,
        rgba,
        origin_x: 100,
        origin_y: 200,
        scale_factor: 1.5,
    }
}

#[test]
fn region_round_trips_to_logical_rectangle_and_point_scales_physically() {
    let region = litecapper::region::Region {
        x: 175,
        y: 140,
        width: 175,
        height: 140,
    };
    let selection = region.to_selection(1.75);
    assert_eq!((selection.x, selection.y), (100.0, 80.0));
    assert_eq!((selection.width, selection.height), (100.0, 80.0));

    assert_eq!(litecapper::region::logical_to_physical(100.4, 1.75), 176);
    assert_eq!(litecapper::region::logical_to_physical(80.4, 1.75), 141);
    assert_eq!(litecapper::region::logical_to_physical(33.6, 0.0), 34);
}

#[test]
fn cancel_action_produces_no_image() {
    // 按 Esc 取消时不产生图像（ROADMAP #3 验收）。
    let frame = frozen_frame();
    let region = litecapper::region::Region {
        x: 0,
        y: 0,
        width: 10,
        height: 10,
    };
    let outcome = capture_flow::capture_region(&frame, 1, RegionAction::Cancel, region);
    assert_eq!(outcome, capture_flow::RegionOutcome::Cancelled);
}

#[test]
fn confirm_action_crops_frame_matching_selection_size_and_pixels() {
    let frame = frozen_frame();
    let region = litecapper::region::Region {
        x: 2,
        y: 1,
        width: 4,
        height: 3,
    };
    let outcome = capture_flow::capture_region(&frame, 2, RegionAction::Confirm, region);
    match outcome {
        capture_flow::RegionOutcome::Captured {
            region: got_region,
            result,
        } => {
            assert_eq!(got_region, region);
            assert_eq!(result.request, 2);
            let cropped = result.outcome.expect("确认路径应裁剪出帧");
            assert_eq!((cropped.width, cropped.height), (4, 3));
            assert!(cropped.has_consistent_buffer());
            assert_eq!((cropped.origin_x, cropped.origin_y), (102, 201));
            assert_eq!(cropped.scale_factor, 1.5);
            for y in 0..3u8 {
                for x in 0..4u8 {
                    let i = (y as usize * 4 + x as usize) * 4;
                    assert_eq!(
                        &cropped.rgba[i..i + 4],
                        &[x + 2, y + 1, 0, 255],
                        "裁剪像素应来自冻结帧对应坐标"
                    );
                }
            }
        }
        capture_flow::RegionOutcome::Cancelled => panic!("确认路径不应取消"),
    }
}
