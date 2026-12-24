// 贴图纯逻辑测试：缩放保持宽高比与上下限、多贴图独立、关闭互不影响与来源帧像素一致。

use std::sync::Arc;

use litecapper::app::pin_flow::{PinError, PinManager};
use litecapper::capture::Frame;
use litecapper::pin;

fn frame(width: u32, height: u32, seed: u8) -> Frame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[
                seed.wrapping_add((x * 13 + y * 7) as u8),
                seed.wrapping_add((x * 5 + y * 29) as u8),
                seed.wrapping_add((x * 17 + y * 3) as u8),
                255,
            ]);
        }
    }
    Frame {
        width,
        height,
        rgba,
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

#[test]
fn shared_pin_reuses_source_frame_and_stays_valid_after_removal() {
    let mut manager = PinManager::new();
    let shared = Arc::new(frame(8, 6, 3));
    let record = manager
        .add_shared(Arc::clone(&shared))
        .expect("有效共享帧应可贴图");
    assert!(
        Arc::ptr_eq(&record.frame_arc(), &shared),
        "创建贴图不应复制像素"
    );
    let retained = record.frame_arc();
    let id = record.id();

    assert!(manager.remove(id));
    assert_eq!(retained.width, 8);
    assert!(Arc::ptr_eq(&retained, &shared), "关闭贴图不影响其他持有者");
}

#[test]
fn pin_view_initial_window_size_matches_frame_physical_pixels() {
    let view = pin::PinView::new(800, 600);
    assert_eq!(view.frame_size(), (800, 600));
    assert_eq!(view.zoom(), 1.0);
    let (width, height) = view.window_size();
    assert!((width - 800.0).abs() < f32::EPSILON);
    assert!((height - 600.0).abs() < f32::EPSILON);
    assert!((view.aspect_ratio() - 4.0 / 3.0).abs() < 1e-6);
}

#[test]
fn pin_view_wheel_zoom_preserves_aspect_ratio() {
    let mut view = pin::PinView::new(1920, 1080);
    let expected_ratio = view.aspect_ratio();

    assert!(view.apply_wheel(pin::WHEEL_NOTCH_DELTA), "向上滚应放大");
    assert!((view.zoom() - pin::ZOOM_PER_NOTCH).abs() < 1e-5);
    let (width, height) = view.window_size();
    assert!(width > 1920.0 && height > 1080.0);
    assert!((width / height - expected_ratio).abs() < 1e-4);

    assert!(view.apply_wheel(-pin::WHEEL_NOTCH_DELTA), "向下滚应缩小");
    assert!((view.zoom() - 1.0).abs() < 1e-5);
    assert!(!view.apply_wheel(0.0), "零滚动量不应改变倍率");
    assert!(!view.apply_wheel(f32::NAN), "非法滚动量不应改变倍率");

    // 连续小幅滚动应产生细小的连续缩放，而不是整档跳变。
    let mut smooth = pin::PinView::new(800, 600);
    assert!(smooth.apply_wheel(6.0));
    let small_zoom = smooth.zoom();
    assert!(small_zoom > 1.0 && small_zoom < pin::ZOOM_PER_NOTCH);

    // 连续无规则缩放后窗口宽高仍严格保持来源帧比例。
    for delta in [60.0, 60.0, -24.0, 60.0, -120.0, -24.0, 24.0, -60.0, 60.0] {
        view.apply_wheel(delta);
        let (width, height) = view.window_size();
        assert!(
            (width / height - expected_ratio).abs() < 1e-4,
            "缩放后宽高比应保持 {expected_ratio}，实际 {}",
            width / height
        );
    }
}

#[test]
fn pin_view_zoom_clamps_to_bounds_and_minimum_side() {
    let mut view = pin::PinView::new(1000, 500);
    for _ in 0..200 {
        view.zoom_in();
    }
    assert!(
        (view.zoom() - pin::MAX_ZOOM).abs() < 1e-5,
        "倍率上限应为 {}",
        pin::MAX_ZOOM
    );
    let (width, height) = view.window_size();
    assert!((width - 1000.0 * pin::MAX_ZOOM).abs() < 1e-2);
    assert!((height - 500.0 * pin::MAX_ZOOM).abs() < 1e-2);

    for _ in 0..500 {
        view.zoom_out();
    }
    assert!(view.zoom() >= pin::MIN_ZOOM - 1e-5);
    let (width, height) = view.window_size();
    assert!(
        width.min(height) >= pin::MIN_SIDE - 1e-3,
        "缩放到下限时较短边不应小于 {}，实际 {}",
        pin::MIN_SIDE,
        width.min(height)
    );
    assert!((width / height - 2.0).abs() < 1e-4);

    // 极小帧在 1:1 已小于最小边，进一步缩小应被拒绝而不是反向放大。
    let mut tiny = pin::PinView::new(40, 30);
    assert!(!tiny.zoom_out(), "1:1 已处于最小尺寸时不应再缩小");
    assert_eq!(tiny.zoom(), 1.0);
    assert!(tiny.zoom_in());
    assert!(tiny.zoom() > 1.0);
}

#[test]
fn pin_manager_keeps_multiple_pins_independent() {
    let mut manager = PinManager::new();
    assert!(manager.is_empty());

    let source_a = frame(80, 60, 1);
    let source_b = frame(120, 30, 2);
    let record_a = manager.add(source_a.clone()).expect("有效帧应可贴图");
    let record_b = manager.add(source_b.clone()).expect("有效帧应可贴图");
    assert_eq!(record_a.id(), 1);
    assert_eq!(record_b.id(), 2);
    assert_eq!(manager.len(), 2);
    assert_eq!(
        manager.get(1).expect("应可查询第一张").frame().rgba,
        source_a.rgba
    );
    assert_eq!(
        manager.get(2).expect("应可查询第二张").frame().rgba,
        source_b.rgba
    );

    // 只缩放第一张，第二张尺寸与倍率保持不变。
    let size_a = manager.apply_wheel(1, 60.0).expect("第一张应被放大");
    assert!(size_a.0 > 80.0 && size_a.1 > 60.0);
    assert!(manager.get(1).expect("第一张应存在").view().zoom() > 1.0);
    let view_b = manager.get(2).expect("第二张应存在").view();
    assert_eq!(view_b.zoom(), 1.0);
    assert_eq!(view_b.window_size(), (120.0, 30.0));
    assert!(
        manager.apply_wheel(2, -60.0).is_none(),
        "1:1 时缩小到最小边应无变化"
    );
    assert_eq!(manager.apply_wheel(99, 60.0), None, "不存在的 id 应忽略");

    // 关闭第一张不影响第二张。
    assert!(manager.remove(1));
    assert!(!manager.remove(1), "重复关闭应返回 false");
    assert_eq!(manager.len(), 1);
    assert!(manager.get(1).is_none());
    let remaining = manager.get(2).expect("第二张应保留");
    assert_eq!(remaining.frame().rgba, source_b.rgba);
    assert_eq!(remaining.view().zoom(), 1.0);

    // 关闭全部后 id 继续递增。
    assert!(manager.remove(2));
    assert!(manager.is_empty());
    let record_c = manager.add(frame(30, 30, 3)).expect("新贴图应可创建");
    assert_eq!(record_c.id(), 3);
    assert_eq!(manager.len(), 1);
}

#[test]
fn pin_initial_position_stays_inside_work_area() {
    let work_area = (120, 60, 1200, 800);
    let anchor = (120, 60);

    // 窗口小于工作区时按槽位错开，并循环使用槽位。
    assert_eq!(
        pin::initial_window_position(work_area, (800, 600), 0, anchor),
        (120, 60)
    );
    assert_eq!(
        pin::initial_window_position(work_area, (800, 600), 1, anchor),
        (120 + pin::CASCADE_STEP, 60 + pin::CASCADE_STEP)
    );
    let last = pin::initial_window_position(work_area, (800, 600), pin::CASCADE_SLOTS - 1, anchor);
    assert_eq!(
        last,
        (
            120 + pin::CASCADE_STEP * (pin::CASCADE_SLOTS - 1) as i32,
            60 + pin::CASCADE_STEP * (pin::CASCADE_SLOTS - 1) as i32
        )
    );
    assert_eq!(
        pin::initial_window_position(work_area, (800, 600), pin::CASCADE_SLOTS, anchor),
        (120, 60)
    );

    // 错位不得把窗口推出工作区右/下边界，关闭按钮必须仍在屏幕内。
    let near_edge =
        pin::initial_window_position(work_area, (1100, 700), pin::CASCADE_SLOTS - 1, anchor);
    assert_eq!(near_edge, (120 + 100, 60 + 100));
    assert!(near_edge.0 + 1100 <= 120 + 1200);
    assert!(near_edge.1 + 700 <= 60 + 800);

    // 全屏贴图与工作区同宽或更高时贴齐左上角，不产生负偏移或越界。
    let screen = (0, 0, 2520, 1610);
    assert_eq!(
        pin::initial_window_position(screen, (2520, 1680), 0, (0, 0)),
        (0, 0)
    );
    assert_eq!(
        pin::initial_window_position(screen, (2520, 1680), 3, (0, 0)),
        (0, 0)
    );
}

#[test]
fn pin_initial_position_follows_region_capture_origin() {
    let screen = (0, 0, 2520, 1610);

    // 区域贴图默认出现在原选区位置附近，而不是屏幕左上角；多张在该位置附近错开。
    let region_origin = (700, 400);
    assert_eq!(
        pin::initial_window_position(screen, (800, 600), 0, region_origin),
        (700, 400)
    );
    assert_eq!(
        pin::initial_window_position(screen, (800, 600), 1, region_origin),
        (700 + pin::CASCADE_STEP, 400 + pin::CASCADE_STEP)
    );

    // 选区靠近屏幕边缘时收回工作区，保证窗口完整可见。
    let edge_origin = (2000, 1200);
    assert_eq!(
        pin::initial_window_position(screen, (800, 600), 0, edge_origin),
        (2520 - 800, 1610 - 600)
    );
    assert_eq!(
        pin::initial_window_position(screen, (800, 600), 0, (-50, -30)),
        (0, 0)
    );
}

#[cfg(windows)]
#[test]
fn windows_primary_work_area_has_positive_size() {
    let area = litecapper::platform::primary_work_area().expect("Windows 应能查询主屏工作区");
    assert!(area.2 > 0 && area.3 > 0, "工作区尺寸应为正：{area:?}");
}

#[test]
fn pin_manager_rejects_invalid_frame() {
    let mut manager = PinManager::new();
    let inconsistent = Frame {
        width: 2,
        height: 2,
        rgba: vec![0; 4],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    };
    assert_eq!(
        manager.add(inconsistent).err(),
        Some(PinError::InvalidFrame)
    );
    assert!(manager.is_empty(), "无效帧不应改变贴图列表");

    let zero_area = Frame {
        width: 0,
        height: 2,
        rgba: Vec::new(),
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    };
    assert_eq!(manager.add(zero_area).err(), Some(PinError::InvalidFrame));
    assert!(PinError::InvalidFrame.to_string().contains("数据不完整"));
}
