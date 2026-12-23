// 区域选区的纯逻辑测试：换算、裁剪与取消行为，CI 任意平台可跑。

use litecapper::app::capture_flow;
use litecapper::app::capture_flow::RegionAction;
use litecapper::region::{Region, ResizeHandle, Selection, move_region, resize_region};

#[test]
fn selection_normalizes_reversed_drag() {
    // 从右下拖到左上，应得到同样的左上角与正尺寸。
    let selection = Selection::from_drag((300.0, 200.0), (100.0, 50.0));
    assert_eq!((selection.x, selection.y), (100.0, 50.0));
    assert_eq!((selection.width, selection.height), (200.0, 150.0));
}

#[test]
fn moving_region_preserves_size_rounds_total_delta_once_and_clamps_all_edges() {
    let original = Region {
        x: 100,
        y: 80,
        width: 120,
        height: 90,
    };
    let vp = (400, 300);
    let moved = move_region(original, (10.0, -8.0), 1.25, vp);
    assert_eq!(
        moved,
        Region {
            x: 113,
            y: 70,
            width: 120,
            height: 90
        },
        "+12.5 四舍五入为 +13，-10 精确落整，宽高不变"
    );
    let stepped = move_region(original, (33.0, 31.0), 1.25, vp);
    assert_eq!(
        stepped,
        Region {
            x: 141,
            y: 119,
            width: 120,
            height: 90
        },
        "累计位移换算后四舍五入而非逐帧累计误差"
    );
    assert_eq!(
        move_region(original, (1000.0, 1000.0), 1.0, vp),
        Region {
            x: 280,
            y: 210,
            width: 120,
            height: 90
        }
    );
    assert_eq!(
        move_region(original, (-1000.0, -1000.0), 1.0, vp),
        Region {
            x: 0,
            y: 0,
            width: 120,
            height: 90
        }
    );
    let full = Region {
        x: 0,
        y: 0,
        width: 400,
        height: 300,
    };
    assert_eq!(
        move_region(full, (80.0, 40.0), 1.0, vp),
        full,
        "铺满主屏时两个轴都不可移动"
    );
    for bad in [(f32::NAN, 0.0), (0.0, f32::INFINITY)] {
        assert_eq!(move_region(original, bad, 2.0, vp), original);
    }
    assert_eq!(move_region(original, (10.0, 10.0), 2.0, (0, 0)), original);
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

fn resize(handle: ResizeHandle, pointer: (f32, f32), scale: f32, min: (u32, u32)) -> Region {
    resize_region(
        Region {
            x: 100,
            y: 100,
            width: 100,
            height: 80,
        },
        handle,
        pointer,
        scale,
        (400, 300),
        min,
    )
}

#[test]
fn each_edge_handle_changes_only_its_axis() {
    assert_eq!(
        resize(ResizeHandle::West, (80.0, 10.0), 1.0, (1, 1)),
        Region {
            x: 80,
            y: 100,
            width: 120,
            height: 80
        }
    );
    assert_eq!(
        resize(ResizeHandle::East, (220.0, 10.0), 1.0, (1, 1)),
        Region {
            x: 100,
            y: 100,
            width: 120,
            height: 80
        }
    );
    assert_eq!(
        resize(ResizeHandle::North, (0.0, 70.0), 1.0, (1, 1)),
        Region {
            x: 100,
            y: 70,
            width: 100,
            height: 110
        }
    );
    assert_eq!(
        resize(ResizeHandle::South, (0.0, 220.0), 1.0, (1, 1)),
        Region {
            x: 100,
            y: 100,
            width: 100,
            height: 120
        }
    );
}

#[test]
fn each_corner_handle_changes_both_axes() {
    assert_eq!(
        resize(ResizeHandle::NorthWest, (80.0, 70.0), 1.0, (1, 1)),
        Region {
            x: 80,
            y: 70,
            width: 120,
            height: 110
        }
    );
    assert_eq!(
        resize(ResizeHandle::NorthEast, (220.0, 70.0), 1.0, (1, 1)),
        Region {
            x: 100,
            y: 70,
            width: 120,
            height: 110
        }
    );
    assert_eq!(
        resize(ResizeHandle::SouthEast, (220.0, 220.0), 1.0, (1, 1)),
        Region {
            x: 100,
            y: 100,
            width: 120,
            height: 120
        }
    );
    assert_eq!(
        resize(ResizeHandle::SouthWest, (80.0, 220.0), 1.0, (1, 1)),
        Region {
            x: 80,
            y: 100,
            width: 120,
            height: 120
        }
    );
}

#[test]
fn crossing_opposite_edge_pins_to_minimum_without_flipping() {
    let min = (12, 9);
    assert_eq!(
        resize(ResizeHandle::West, (390.0, 0.0), 1.0, min),
        Region {
            x: 188,
            y: 100,
            width: 12,
            height: 80
        }
    );
    assert_eq!(
        resize(ResizeHandle::East, (0.0, 0.0), 1.0, min),
        Region {
            x: 100,
            y: 100,
            width: 12,
            height: 80
        }
    );
    assert_eq!(
        resize(ResizeHandle::North, (0.0, 290.0), 1.0, min),
        Region {
            x: 100,
            y: 171,
            width: 100,
            height: 9
        }
    );
    assert_eq!(
        resize(ResizeHandle::South, (0.0, 0.0), 1.0, min),
        Region {
            x: 100,
            y: 100,
            width: 100,
            height: 9
        }
    );
    assert_eq!(
        resize(ResizeHandle::SouthEast, (-50.0, -50.0), 1.0, min),
        Region {
            x: 100,
            y: 100,
            width: 12,
            height: 9
        }
    );
    assert_eq!(
        resize(ResizeHandle::NorthWest, (500.0, 400.0), 1.0, min),
        Region {
            x: 188,
            y: 171,
            width: 12,
            height: 9
        }
    );
}

#[test]
fn region_stays_inside_viewport_when_pointer_goes_outside() {
    let min = (1, 1);
    assert_eq!(
        resize(ResizeHandle::West, (-20.0, 0.0), 1.0, min),
        Region {
            x: 0,
            y: 100,
            width: 200,
            height: 80
        }
    );
    assert_eq!(
        resize(ResizeHandle::East, (999.0, 0.0), 1.0, min),
        Region {
            x: 100,
            y: 100,
            width: 300,
            height: 80
        }
    );
    assert_eq!(
        resize(ResizeHandle::North, (0.0, -20.0), 1.0, min),
        Region {
            x: 100,
            y: 0,
            width: 100,
            height: 180
        }
    );
    assert_eq!(
        resize(ResizeHandle::South, (0.0, 999.0), 1.0, min),
        Region {
            x: 100,
            y: 100,
            width: 100,
            height: 200
        }
    );
}

#[test]
fn minimum_size_is_one_physical_pixel_at_fractional_display_scales() {
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        let r = resize(ResizeHandle::West, (300.0, 0.0), scale, (1, 1));
        assert_eq!((r.x, r.width), (199, 1), "{scale}");
        let r = resize(ResizeHandle::North, (0.0, 300.0), scale, (1, 1));
        assert_eq!((r.y, r.height), (179, 1), "{scale}");
    }
}

#[test]
fn non_finite_pointer_keeps_region_unchanged() {
    let original = Region {
        x: 100,
        y: 100,
        width: 100,
        height: 80,
    };
    for pointer in [
        (f32::NAN, 10.0),
        (10.0, f32::INFINITY),
        (f32::NEG_INFINITY, f32::NAN),
    ] {
        assert_eq!(
            resize_region(
                original,
                ResizeHandle::SouthEast,
                pointer,
                1.0,
                (400, 300),
                (1, 1)
            ),
            original
        );
    }
}

#[test]
fn resized_region_round_trips_through_logical_selection_at_each_scale() {
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        let r = resize(ResizeHandle::NorthEast, (187.4, 61.3), scale, (1, 1));
        let round_trip = r
            .to_selection(scale)
            .to_region(scale, (400, 300))
            .expect("调整后仍有效");
        assert_eq!(round_trip, r, "{scale}");
    }
}

#[test]
fn pointer_pixel_index_floors_and_clamps_to_real_pixels() {
    use litecapper::region::logical_to_pixel_index;
    assert_eq!(logical_to_pixel_index(10.9, 1.75, 1920), Some(19));
    assert_eq!(logical_to_pixel_index(0.0, 1.0, 8), Some(0));
    assert_eq!(logical_to_pixel_index(8.0, 1.0, 8), Some(7));
    assert_eq!(logical_to_pixel_index(-3.0, 1.0, 8), Some(0));
    assert_eq!(logical_to_pixel_index(100.0, 1.0, 8), Some(7));
    assert_eq!(logical_to_pixel_index(4.0, 0.0, 8), Some(4));
    assert_eq!(logical_to_pixel_index(f32::NAN, 1.0, 8), None);
    assert_eq!(logical_to_pixel_index(0.0, 1.0, 0), None);
}
