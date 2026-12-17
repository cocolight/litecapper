// 窗口选择截图的纯逻辑测试：交集裁剪、最上层命中与冻结帧裁剪（跨平台可跑）。

use litecapper::capture::Frame;
use litecapper::capture::WindowInfo;
use litecapper::region::Region;

use litecapper::capture::{hit_test, hit_test_logical, is_excluded_window_class, window_region};

fn window(id: u32, x: i32, y: i32, width: u32, height: u32) -> WindowInfo {
    WindowInfo {
        id,
        pid: 1,
        title: format!("窗口 {id}"),
        app_name: "测试应用".to_string(),
        x,
        y,
        width,
        height,
    }
}

#[test]
fn window_region_clips_to_frame_bounds() {
    // 帧位于屏幕原点 (100,200)，大小 800×600。
    let origin = (100, 200);
    let size = (800, 600);

    // 窗口左上越出帧边界：裁剪为帧内区域。
    let clipped =
        window_region(origin, size, &window(1, 50, 150, 200, 200)).expect("部分移出应裁剪出交集");
    assert_eq!(
        clipped,
        Region {
            x: 0,
            y: 0,
            width: 150,
            height: 150,
        }
    );

    // 窗口右下越出帧边界。
    let right_clipped =
        window_region(origin, size, &window(2, 700, 650, 300, 200)).expect("右下越出应裁剪出交集");
    assert_eq!(
        right_clipped,
        Region {
            x: 600,
            y: 450,
            width: 200,
            height: 150,
        }
    );

    // 完全在帧外与零尺寸都返回 None。
    assert_eq!(window_region(origin, size, &window(3, 0, 0, 50, 50)), None);
    assert_eq!(
        window_region(origin, size, &window(4, 120, 220, 0, 10)),
        None
    );
}

#[test]
fn hit_test_prefers_topmost_window() {
    // 列表按从最上层到最下层排列，索引 0 为最上层。
    let windows = vec![window(1, 50, 50, 100, 100), window(2, 0, 0, 300, 300)];
    assert_eq!(
        hit_test(&windows, 100, 100),
        Some(0),
        "重叠处应命中上层窗口"
    );
    assert_eq!(hit_test(&windows, 10, 10), Some(1), "仅下层覆盖处命中下层");
    assert_eq!(hit_test(&windows, 400, 400), None, "空白处不应命中");
}

#[test]
fn hit_test_logical_uses_dpi_and_frame_origin() {
    // 帧物理原点 (100,200)，缩放 175%；窗口 (275,340,175,140)。
    let windows = vec![window(1, 275, 340, 175, 140)];
    let origin = (100, 200);

    // 逻辑点 (100,80) → 物理局部 (175,140) → 屏幕 (275,340)，落在窗口内。
    assert_eq!(
        hit_test_logical(&windows, origin, (100.0, 80.0), 1.75),
        Some(0)
    );
    // 逻辑点 (99,80) → 物理局部约 (173,140) → 屏幕 (273,340)，在窗口左侧外。
    assert_eq!(hit_test_logical(&windows, origin, (99.0, 80.0), 1.75), None);
}

#[test]
fn excluded_shell_classes_are_rejected_as_window_targets() {
    assert!(is_excluded_window_class("WorkerW"));
    assert!(is_excluded_window_class("Progman"));
    assert!(is_excluded_window_class("Shell_TrayWnd"));
    assert!(
        is_excluded_window_class("shell_traywnd"),
        "类名比较忽略大小写"
    );

    assert!(!is_excluded_window_class("Notepad"));
    assert!(!is_excluded_window_class("ApplicationFrameWindow"));
    assert!(!is_excluded_window_class("Chrome_WidgetWin_1"));
}

#[test]
fn window_capture_crops_pixels_from_frozen_frame() {
    let (width, height) = (8u32, 6u32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[x as u8, y as u8, 0, 255]);
        }
    }
    let frame = Frame {
        width,
        height,
        rgba,
        origin_x: 100,
        origin_y: 200,
        scale_factor: 1.5,
    };
    let target = window(1, 102, 201, 4, 3);
    let region = window_region(
        (frame.origin_x, frame.origin_y),
        (frame.width, frame.height),
        &target,
    )
    .expect("窗口应在冻结帧内");
    assert_eq!(
        region,
        Region {
            x: 2,
            y: 1,
            width: 4,
            height: 3,
        }
    );

    let cropped = frame.crop(&region).expect("窗口选区应能从冻结帧裁剪");
    assert_eq!((cropped.width, cropped.height), (4, 3));
    assert_eq!((cropped.origin_x, cropped.origin_y), (102, 201));
    for y in 0..3u8 {
        for x in 0..4u8 {
            let i = (y as usize * 4 + x as usize) * 4;
            assert_eq!(&cropped.rgba[i..i + 4], &[x + 2, y + 1, 0, 255]);
        }
    }
}
