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

    draft.set_tool(ToolKind::Rect);
    assert!(draft.add_drag(Point { x: 0.0, y: 0.0 }, Point { x: 4.0, y: 4.0 }));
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

fn rich_draft() -> RegionDraft {
    let frozen = gradient_frame(40, 30);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 5.0,
            y: 5.0,
            width: 30.0,
            height: 20.0,
        },
        1.0,
    )
    .expect("有效选区");
    draft.set_tool(ToolKind::Rect);
    assert!(draft.add_drag(Point { x: 1.0, y: 1.0 }, Point { x: 8.0, y: 7.0 }));
    draft.set_tool(ToolKind::Arrow);
    assert!(draft.add_drag(Point { x: 2.0, y: 2.0 }, Point { x: 10.0, y: 8.0 }));
    draft.set_tool(ToolKind::Mosaic);
    assert!(draft.add_drag(Point { x: 4.0, y: 4.0 }, Point { x: 14.0, y: 12.0 }));
    draft.set_tool(ToolKind::Blur);
    assert!(draft.add_drag(Point { x: 6.0, y: 5.0 }, Point { x: 16.0, y: 15.0 }));
    draft.set_tool(ToolKind::Text);
    draft.set_text_anchor(Some(Point { x: 3.0, y: 3.0 }));
    assert!(draft.add_text("锚"));
    draft.set_tool(ToolKind::Number);
    assert!(draft.add_number(Point { x: 20.0, y: 10.0 }));
    draft
}

#[test]
fn committing_resize_translates_all_annotations_without_changing_style_order_or_text() {
    let mut draft = rich_draft();
    let before = draft.annotations().to_vec();
    let old_region = draft.region();
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::West));
    let preview = draft
        .update_resize((2.0, 0.0), (40, 30), (1, 1))
        .expect("调整中");
    assert_eq!(
        preview,
        litecapper::region::Region {
            x: 2,
            y: 5,
            width: 33,
            height: 20
        }
    );
    assert_eq!(draft.region(), old_region);
    assert!(!draft.can_undo(), "未松开不产生历史");
    assert!(draft.commit_resize());
    assert_eq!(draft.region(), preview);
    assert_eq!(draft.annotations().len(), before.len());
    for (old, new) in before.iter().zip(draft.annotations()) {
        assert_eq!(new, &old.translated(3, 0));
    }
    assert!(
        matches!(&draft.annotations()[0], litecapper::annotate::Annotation::Rect { x, y, .. } if *x == 4.0 && *y == 1.0)
    );
    assert!(
        matches!(&draft.annotations()[1], litecapper::annotate::Annotation::Arrow { from, to, .. } if from.x == 5.0 && to.x == 13.0)
    );
    assert!(
        matches!(&draft.annotations()[4], litecapper::annotate::Annotation::Text { x, y, content, .. } if *x == 6.0 && *y == 3.0 && content == "锚")
    );
    assert!(draft.can_undo());
    assert_eq!(draft.compose().unwrap().width, 33);
}

#[test]
fn undo_and_redo_interleave_resize_with_annotation_edits_and_clear_redo_on_new_edit() {
    let frozen = gradient_frame(40, 30);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 5.0,
            y: 5.0,
            width: 30.0,
            height: 20.0,
        },
        1.0,
    )
    .unwrap();
    draft.set_tool(ToolKind::Rect);
    assert!(draft.add_drag(Point { x: 1.0, y: 1.0 }, Point { x: 5.0, y: 5.0 }));
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::East));
    draft.update_resize((40.0, 0.0), (40, 30), (1, 1));
    assert!(draft.commit_resize());
    draft.set_tool(ToolKind::Arrow);
    assert!(draft.add_drag(Point { x: 2.0, y: 2.0 }, Point { x: 9.0, y: 9.0 }));
    assert_eq!((draft.region().width, draft.annotations().len()), (35, 2));
    assert!(draft.undo());
    assert_eq!((draft.region().width, draft.annotations().len()), (35, 1));
    assert!(draft.undo());
    assert_eq!((draft.region().width, draft.annotations().len()), (30, 1));
    assert!(
        matches!(&draft.annotations()[0], litecapper::annotate::Annotation::Rect { x, .. } if *x == 1.0)
    );
    assert!(draft.undo());
    assert_eq!(draft.annotations().len(), 0);
    assert!(draft.redo());
    assert!(draft.redo());
    assert!(draft.redo());
    assert_eq!((draft.region().width, draft.annotations().len()), (35, 2));
    assert!(draft.undo());
    assert!(draft.undo());
    draft.set_tool(ToolKind::Mosaic);
    assert!(draft.add_drag(Point { x: 1.0, y: 1.0 }, Point { x: 4.0, y: 4.0 }));
    assert!(!draft.can_redo());
    assert_eq!(draft.tool(), ToolKind::Mosaic);
}

#[test]
fn changing_future_tool_and_style_is_not_history() {
    let frozen = gradient_frame(40, 30);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 5.0,
            y: 5.0,
            width: 30.0,
            height: 20.0,
        },
        1.0,
    )
    .unwrap();
    draft.set_tool(ToolKind::Rect);
    draft.set_color(litecapper::annotate::COLOR_PALETTE[2]);
    draft.set_size(litecapper::annotate::SizeLevel::Large);
    assert!(!draft.can_undo());
    assert!(draft.add_drag(Point { x: 1.0, y: 1.0 }, Point { x: 5.0, y: 5.0 }));
    draft.set_tool(ToolKind::Arrow);
    draft.set_color(litecapper::annotate::COLOR_PALETTE[3]);
    draft.set_size(litecapper::annotate::SizeLevel::Small);
    assert!(draft.undo());
    assert_eq!(draft.tool(), ToolKind::Arrow);
    assert_eq!(draft.style().color, litecapper::annotate::COLOR_PALETTE[3]);
    assert_eq!(draft.style().size, litecapper::annotate::SizeLevel::Small);
}

#[test]
fn cancel_and_noop_resize_leave_committed_state_and_history_untouched() {
    let mut draft = rich_draft();
    let before = draft.snapshot();
    let prior_undo = draft.undo_depth();
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::West));
    draft.update_resize((2.0, 0.0), (40, 30), (1, 1));
    assert_ne!(draft.effective_snapshot(), before);
    assert!(draft.cancel_resize());
    assert_eq!(draft.snapshot(), before);
    assert_eq!(draft.undo_depth(), prior_undo);
    draft = rich_draft();
    let before = draft.snapshot();
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::East));
    draft.update_resize((35.0, 0.0), (40, 30), (1, 1));
    assert!(!draft.commit_resize());
    assert_eq!(draft.snapshot(), before);
}

#[test]
fn hidden_annotations_survive_shrink_and_mosaic_is_anchored_to_frozen_frame() {
    let frozen = gradient_frame(60, 40);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 5.0,
            y: 5.0,
            width: 30.0,
            height: 24.0,
        },
        1.0,
    )
    .unwrap();
    draft.set_tool(ToolKind::Mosaic);
    assert!(draft.add_drag(Point { x: 2.0, y: 2.0 }, Point { x: 22.0, y: 18.0 }));
    draft.set_tool(ToolKind::Rect);
    assert!(draft.add_drag(Point { x: 4.0, y: 6.0 }, Point { x: 12.0, y: 14.0 }));
    let original = draft.compose().unwrap();
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::West));
    let narrowed = draft.update_resize((25.0, 0.0), (60, 40), (1, 1)).unwrap();
    assert_eq!(narrowed.x, 25);
    let preview = draft.preview_compose().unwrap();
    for y in 0..20u32 {
        for x in 0..10u32 {
            assert_eq!(
                pixel(&preview, x, y),
                pixel(&original, x + 20, y),
                "绝对坐标与块值不因缩小重算"
            );
        }
    }
    assert!(draft.commit_resize());
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::West));
    draft.update_resize((5.0, 0.0), (60, 40), (1, 1));
    assert!(draft.commit_resize());
    assert_eq!(draft.annotations().len(), 2);
    assert_eq!(draft.compose().unwrap().rgba, original.rgba);
}

#[test]
fn size_label_formats_physical_pixels_and_moves_below_or_inside_when_top_is_tight() {
    use litecapper::app::capture_workspace::{
        SIZE_LABEL_HEIGHT, SIZE_LABEL_WIDTH, format_physical_size, place_size_label,
    };
    let region = litecapper::region::Region {
        x: 0,
        y: 0,
        width: 496,
        height: 419,
    };
    assert_eq!(format_physical_size(region), "496 × 419 px");
    let size = (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT);
    let s = Selection {
        x: 100.0,
        y: 100.0,
        width: 200.0,
        height: 100.0,
    };
    assert_eq!(
        place_size_label(s, (1000.0, 800.0), size, None, 8.0, 8.0),
        Some((116.0, 64.0))
    );
    let top = Selection {
        x: 1.0,
        y: 2.0,
        width: 200.0,
        height: 100.0,
    };
    assert_eq!(
        place_size_label(top, (1000.0, 800.0), size, None, 8.0, 8.0),
        Some((17.0, 110.0))
    );
    let inside = Selection {
        x: 1.0,
        y: 2.0,
        width: 200.0,
        height: 780.0,
    };
    assert_eq!(
        place_size_label(inside, (1000.0, 800.0), size, None, 8.0, 8.0),
        Some((17.0, 10.0))
    );
}

#[test]
fn handle_hit_prefers_nearest_and_corners_win_when_tiny_selection_overlaps() {
    use litecapper::app::capture_workspace::hit_test_resize_handle;
    use litecapper::region::ResizeHandle;
    let region = litecapper::region::Region {
        x: 100,
        y: 100,
        width: 100,
        height: 80,
    };
    let sel = region.to_selection(2.0);
    let hit = |x: f32, y: f32| hit_test_resize_handle(region, (x, y), 2.0, 12.0);
    assert_eq!(hit(sel.x, sel.y), Some(ResizeHandle::NorthWest));
    assert_eq!(
        hit(sel.x + sel.width, sel.y + sel.height),
        Some(ResizeHandle::SouthEast)
    );
    assert_eq!(
        hit(sel.x + sel.width / 2.0, sel.y),
        Some(ResizeHandle::North)
    );
    assert_eq!(
        hit(sel.x, sel.y + sel.height / 2.0),
        Some(ResizeHandle::West)
    );
    assert_eq!(hit(sel.x + 23.0, sel.y + 23.0), None);
    let tiny = litecapper::region::Region {
        x: 10,
        y: 10,
        width: 1,
        height: 1,
    };
    assert_eq!(
        hit_test_resize_handle(tiny, (5.714, 5.714), 1.75, 12.0),
        Some(ResizeHandle::NorthWest)
    );
}

#[test]
fn size_label_goes_inside_top_instead_of_being_hidden_by_below_toolbar() {
    use litecapper::app::capture_workspace::{place_size_label, place_toolbar};
    let selection = Selection {
        x: 0.0,
        y: 2.0,
        width: 1200.0,
        height: 600.0,
    };
    let viewport = (1440.0, 900.0);
    let toolbar = place_toolbar(selection, viewport, (760.0, 90.0), 8.0, 8.0);
    let (x, y) = place_size_label(selection, viewport, (168.0, 28.0), Some(toolbar), 8.0, 8.0)
        .expect("仍有内侧位置");
    assert_eq!(y, 10.0, "下方被工具栏占据时回到选区内侧顶部");
    assert!(y >= 8.0 && y + 28.0 <= 900.0 - 8.0);
    assert!(
        !(x < toolbar.x + toolbar.width
            && x + 168.0 > toolbar.x
            && y < toolbar.y + toolbar.height
            && y + 28.0 > toolbar.y)
    );
}

#[test]
fn size_label_stays_inside_when_large_selection_touches_bottom_and_edges() {
    use litecapper::app::capture_workspace::{place_size_label, place_toolbar};
    let viewport = (1440.0, 960.0);
    for selection in [
        Selection {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 960.0,
        },
        Selection {
            x: 120.0,
            y: 700.0,
            width: 1200.0,
            height: 260.0,
        },
        Selection {
            x: 1300.0,
            y: 0.0,
            width: 140.0,
            height: 960.0,
        },
    ] {
        let toolbar = place_toolbar(selection, viewport, (760.0, 90.0), 8.0, 8.0);
        let (x, y) = place_size_label(selection, viewport, (168.0, 28.0), Some(toolbar), 8.0, 8.0)
            .expect("应能放置");
        assert!(
            x >= 8.0 && x + 168.0 <= 1432.0 && y >= 8.0 && y + 28.0 <= 952.0,
            "完整留在屏内: {x},{y}"
        );
    }
}

#[test]
fn move_preview_keeps_pixels_screen_anchored_and_commits_one_history_step() {
    let mut draft = rich_draft();
    let before = draft.snapshot();
    let original = draft.compose().unwrap();
    assert!(draft.begin_move((10.0, 10.0)));
    assert!(draft.is_moving() && draft.is_adjusting_geometry() && !draft.is_resizing());
    let moved = draft.update_move((14.0, 13.0), (40, 30)).unwrap();
    assert_eq!(
        moved,
        litecapper::region::Region {
            x: 9,
            y: 8,
            width: 30,
            height: 20
        }
    );
    assert_eq!(draft.region(), before.region, "拖动中已提交快照不变");
    assert_eq!(draft.undo_depth(), 6);
    assert!(!draft.can_undo());
    let preview = draft.preview_compose().unwrap();
    assert_eq!((preview.width, preview.height), (30, 20));
    for y in 3..20u32 {
        for x in 4..30u32 {
            assert_eq!(
                pixel(&preview, x - 4, y - 3),
                pixel(&original, x, y),
                "同一屏幕像素的底图和标注保持原位"
            );
        }
    }
    assert!(draft.commit_move());
    assert_eq!(draft.region(), moved);
    assert_eq!(draft.annotations().len(), before.annotations.len());
    assert!(draft.can_undo());
    assert_eq!(draft.undo_depth(), 7);
    assert!(draft.undo());
    assert_eq!(draft.snapshot(), before);
    assert!(draft.redo());
    assert_eq!(draft.region(), moved);
    assert_eq!(draft.compose().unwrap().rgba, preview.rgba);
}

#[test]
fn moving_cancel_noop_and_later_retyping_share_undo_redo_with_resize_and_annotations() {
    let mut draft = rich_draft();
    let before = draft.snapshot();
    assert!(draft.begin_move((10.0, 10.0)));
    draft.update_move((16.0, 13.0), (40, 30));
    assert!(draft.cancel_move());
    assert_eq!(draft.snapshot(), before);
    assert_eq!(draft.undo_depth(), 6);
    assert!(!draft.cancel_move());
    assert!(draft.begin_move((10.0, 10.0)));
    assert_eq!(
        draft.update_move((10.0, 10.0), (40, 30)),
        Some(before.region)
    );
    assert!(!draft.commit_move(), "单击未移动不入历史");
    assert_eq!(draft.snapshot(), before);
    assert_eq!(draft.undo_depth(), 6);
    assert!(draft.begin_move((10.0, 10.0)));
    assert!(!draft.commit_move(), "未收到拖动坐标直接松开也不算改变");
    assert_eq!(draft.undo_depth(), 6);

    assert!(draft.begin_move((10.0, 10.0)));
    draft.update_move((13.0, 12.0), (40, 30));
    assert!(draft.commit_move());
    let moved = draft.region();
    assert_eq!((moved.x, moved.y), (8, 7));
    draft.set_tool(ToolKind::Rect);
    assert!(draft.add_drag(Point { x: 1.0, y: 1.0 }, Point { x: 4.0, y: 4.0 }));
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::East));
    draft.update_resize((40.0, 0.0), (40, 30), (1, 1));
    assert!(draft.commit_resize());
    let resized = draft.region();
    assert!(draft.undo());
    assert_eq!(draft.region(), moved, "先撤销尺寸调整");
    assert!(draft.undo());
    assert_eq!(draft.annotations().len(), 6, "再撤销移动后新增的标注");
    assert_eq!(draft.region(), moved);
    assert!(draft.undo());
    assert_eq!(draft.region(), before.region, "最后撤销整区移动");
    assert_eq!(draft.annotations(), before.annotations);
    assert!(draft.redo());
    assert_eq!(draft.region(), moved);
    assert!(draft.undo());
    assert!(draft.can_redo());
    assert!(draft.begin_move((10.0, 10.0)));
    assert!(!draft.commit_move(), "原点直接提交不改变快照");
    assert!(draft.can_redo(), "未改变位置的点击不清空重做");
    assert!(draft.begin_move((10.0, 10.0)));
    draft.update_move((12.0, 10.0), (40, 30));
    assert!(draft.commit_move());
    assert!(!draft.can_redo(), "真正的新移动才清空重做栈");
    assert_eq!(
        draft.region(),
        litecapper::region::Region {
            x: 7,
            y: 5,
            width: 30,
            height: 20
        }
    );
    assert_ne!(draft.region(), resized);
    assert_eq!(draft.region().width, before.region.width);
}
