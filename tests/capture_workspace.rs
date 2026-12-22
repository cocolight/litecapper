// 区域截图编辑草稿与悬浮工具栏定位的纯逻辑测试。

use litecapper::annotate::{Point, ToolKind};
use litecapper::app::capture_workspace::{RegionDraft, ToolbarPlacement, place_toolbar};
use litecapper::capture::Frame;
use litecapper::region::{RegionError, Selection};

fn gradient_frame(width: u32, height: u32) -> Frame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[x as u8, y as u8, (x + y) as u8, 255]);
        }
    }
    Frame {
        width,
        height,
        rgba,
        origin_x: 0,
        origin_y: 0,
        scale_factor: 2.0,
    }
}

fn pixel(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * frame.width + x) * 4) as usize;
    frame.rgba[index..index + 4]
        .try_into()
        .expect("像素应为四个字节")
}

#[test]
fn selection_release_prepares_crop_but_delivery_waits_for_compose() {
    let frozen = gradient_frame(8, 8);
    let selection = Selection {
        x: 1.0,
        y: 2.0,
        width: 2.0,
        height: 2.0,
    };
    let mut draft = RegionDraft::from_frozen(&frozen, selection, 2.0).expect("有效选区应生成草稿");
    assert_eq!((draft.region().x, draft.region().y), (2, 4));
    assert_eq!((draft.region().width, draft.region().height), (4, 4));

    let base = draft.session().base().clone();
    assert_eq!((base.width, base.height), (4, 4));
    assert_eq!(pixel(&base, 0, 0), pixel(&frozen, 2, 4));
    assert_eq!(pixel(&base, 3, 3), pixel(&frozen, 5, 7));
    assert_eq!(
        draft.compose().expect("无标注合成应成功").rgba,
        base.rgba,
        "仅打开草稿不应改写底图"
    );

    draft.session_mut().set_tool(ToolKind::Rect);
    assert!(
        draft
            .session_mut()
            .add_drag(Point { x: 0.0, y: 0.0 }, Point { x: 4.0, y: 4.0 })
    );
    let delivered = draft.compose().expect("带标注合成应成功");
    assert_eq!((delivered.width, delivered.height), (4, 4));
    assert_ne!(delivered.rgba, base.rgba, "交付时合成结果应包含标注");
}

#[test]
fn empty_or_out_of_bounds_selection_creates_no_editable_draft() {
    let frozen = gradient_frame(8, 8);

    let empty = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 2.0,
            y: 2.0,
            width: 0.0,
            height: 1.0,
        },
        1.0,
    );
    assert!(matches!(empty, Err(RegionError::ZeroArea)));

    let outside = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 20.0,
            y: 20.0,
            width: 2.0,
            height: 2.0,
        },
        1.0,
    );
    assert!(matches!(outside, Err(RegionError::OutOfBounds)));
}

#[test]
fn toolbar_prefers_below_selection_and_clamps_horizontally() {
    let selection = Selection {
        x: 100.0,
        y: 100.0,
        width: 400.0,
        height: 300.0,
    };
    let placed = place_toolbar(selection, (1920.0, 1080.0), (760.0, 90.0), 8.0, 8.0);
    assert_eq!(placed.placement, ToolbarPlacement::Below);
    assert_eq!((placed.x, placed.y), (8.0, 408.0));
    assert!(placed.x >= 8.0 && placed.x + placed.width <= 1912.0);
}

#[test]
fn toolbar_flips_above_when_bottom_space_is_insufficient() {
    let selection = Selection {
        x: 700.0,
        y: 800.0,
        width: 400.0,
        height: 200.0,
    };
    let placed = place_toolbar(selection, (1920.0, 1080.0), (760.0, 90.0), 8.0, 8.0);
    assert_eq!(placed.placement, ToolbarPlacement::Above);
    assert_eq!((placed.x, placed.y), (520.0, 702.0));
}

#[test]
fn toolbar_uses_selection_bottom_inside_when_neither_side_fits() {
    let selection = Selection {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    let placed = place_toolbar(selection, (1920.0, 1080.0), (760.0, 90.0), 8.0, 8.0);
    assert_eq!(placed.placement, ToolbarPlacement::InsideBottom);
    assert_eq!((placed.x, placed.y), (580.0, 982.0));

    let high = Selection {
        x: 0.0,
        y: 100.0,
        width: 1920.0,
        height: 960.0,
    };
    let placed = place_toolbar(high, (1920.0, 1080.0), (760.0, 90.0), 8.0, 8.0);
    assert_eq!(placed.placement, ToolbarPlacement::InsideBottom);
    assert_eq!(placed.y, 962.0);
    assert!(placed.y >= 8.0 && placed.y + placed.height <= 1072.0);
}

#[test]
fn toolbar_stays_inside_right_edge_for_right_aligned_selection() {
    let selection = Selection {
        x: 1700.0,
        y: 100.0,
        width: 200.0,
        height: 200.0,
    };
    let placed = place_toolbar(selection, (1920.0, 1080.0), (760.0, 90.0), 8.0, 8.0);
    assert_eq!(placed.placement, ToolbarPlacement::Below);
    assert_eq!(placed.x, 1152.0);
    assert_eq!(placed.x + placed.width, 1912.0);
}

#[test]
fn toolbar_fits_in_narrow_scaled_viewport() {
    let selection = Selection {
        x: 100.0,
        y: 650.0,
        width: 300.0,
        height: 150.0,
    };
    let placed = place_toolbar(selection, (1440.0, 823.0), (760.0, 90.0), 8.0, 8.0);
    assert_eq!(placed.placement, ToolbarPlacement::Above);
    assert_eq!(placed.y, 552.0);
    assert_eq!(placed.x, 8.0);
    assert!(placed.x >= 8.0 && placed.x + placed.width <= 1432.0);
}
