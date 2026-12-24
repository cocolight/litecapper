// 区域截图编辑草稿与悬浮工具栏定位的纯逻辑测试。

use std::sync::Arc;

use litecapper::annotate::{Annotation, Point, ToolKind};
use litecapper::app::capture_workspace::{
    RegionDraft, TOOLBAR_COMPACT_SIZE, TOOLBAR_WIDE_MIN_VIEWPORT_WIDTH, TOOLBAR_WIDE_SIZE,
    ToolbarDrag, ToolbarPlacement, clamp_toolbar_position, drag_toolbar_position, place_toolbar,
    place_toolbar_status_y, preview_logical_selection, resolve_toolbar, toolbar_size_for_viewport,
    visible_controls_viewport,
};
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

#[test]
fn draft_accepts_shared_frozen_frame_without_copying_its_buffer() {
    let frozen = Arc::new(gradient_frame(40, 30));
    let mut draft = RegionDraft::from_shared_frozen(
        Arc::clone(&frozen),
        Selection {
            x: 5.0,
            y: 5.0,
            width: 30.0,
            height: 20.0,
        },
        1.0,
    )
    .expect("有效选区应创建草稿");
    assert!(Arc::ptr_eq(&draft.frozen_arc(), &frozen));
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::West));
    assert!(
        draft.update_resize((2.0, 0.0), (40, 30), (1, 1)).is_some(),
        "应有调整后的候选几何"
    );
    assert!(draft.commit_resize());
    assert!(
        Arc::ptr_eq(&draft.frozen_arc(), &frozen),
        "编辑与历史不替换冻结帧"
    );
}

fn pixel(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * frame.width + x) * 4) as usize;
    frame.rgba[index..index + 4]
        .try_into()
        .expect("像素应为四个字节")
}

#[test]
fn controls_viewport_subtracts_taskbar_at_200_percent_scale() {
    let viewport = visible_controls_viewport((3840, 2160), 2.0, Some((0, 0, 3840, 2080)));
    assert_eq!(viewport, (1920.0, 1040.0));
}

#[test]
fn controls_viewport_clips_at_fractional_175_percent_scale() {
    let viewport = visible_controls_viewport((2520, 1680), 1.75, Some((0, 0, 2520, 1640)));
    assert!((viewport.0 - 1440.0).abs() < 0.01);
    assert!((viewport.1 - 1640.0 / 1.75).abs() < 0.01);
}

#[test]
fn controls_viewport_without_work_area_uses_full_frozen_logical_size() {
    assert_eq!(
        visible_controls_viewport((3840, 2160), 2.0, None),
        (1920.0, 1080.0)
    );
}

#[test]
fn controls_viewport_falls_back_to_unit_scale_when_scale_is_invalid() {
    let area = Some((0, 0, 1920, 1040));
    assert_eq!(
        visible_controls_viewport((3840, 2160), f32::NAN, area),
        (1920.0, 1040.0)
    );
    assert_eq!(
        visible_controls_viewport((3840, 2160), 0.0, area),
        (1920.0, 1040.0)
    );
    assert_eq!(
        visible_controls_viewport((3840, 2160), -1.0, area),
        (1920.0, 1040.0)
    );
}

#[test]
fn controls_viewport_ignores_invalid_work_area_and_clamps_to_screen() {
    assert_eq!(
        visible_controls_viewport((3840, 2160), 2.0, Some((0, 0, 0, 1040))),
        (1920.0, 1080.0)
    );
    assert_eq!(
        visible_controls_viewport((3840, 2160), 2.0, Some((-1, 0, 3840, 2080))),
        (1920.0, 1080.0)
    );
    assert_eq!(
        visible_controls_viewport((3840, 2160), 2.0, Some((200, 100, 1920, 1040))),
        (1060.0, 570.0)
    );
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
fn effective_region_tracks_preview_resize_without_committing_the_draft() {
    let mut draft = rich_draft();
    let committed = draft.region();
    assert_eq!(draft.effective_region(), committed);

    assert!(draft.begin_resize(litecapper::region::ResizeHandle::West));
    let preview = draft
        .update_resize((2.0, 0.0), (40, 30), (1, 1))
        .expect("调整中应有候选几何");
    assert_eq!(draft.effective_region(), preview);
    assert_eq!(draft.effective_snapshot().region, preview);
    assert_eq!(draft.region(), committed, "未松开前不改已提交选区");

    assert!(draft.commit_resize());
    assert_eq!(draft.effective_region(), preview);
    assert_eq!(draft.region(), preview);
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
fn appended_palette_colors_style_only_future_annotations_and_stay_out_of_history() {
    use litecapper::annotate::{Annotation, COLOR_PALETTE};

    let frozen = gradient_frame(80, 60);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 5.0,
            y: 5.0,
            width: 60.0,
            height: 40.0,
        },
        1.0,
    )
    .unwrap();

    for color in &COLOR_PALETTE[6..] {
        draft.set_color(*color);
        assert_eq!(draft.style().color, *color);
        assert!(draft.annotations().is_empty(), "换色不应生成标注");
        assert!(!draft.can_undo(), "空草稿换色不应产生撤销步");
        assert!(!draft.can_redo(), "换色不应清空或写入重做栈");
    }

    draft.set_tool(ToolKind::Rect);
    draft.set_color(COLOR_PALETTE[6]);
    assert!(draft.add_drag(Point { x: 1.0, y: 1.0 }, Point { x: 12.0, y: 10.0 }));
    let first = draft.annotations().to_vec();
    let first_snapshot = draft.snapshot();
    assert!(matches!(
        &first[0],
        Annotation::Rect { color, .. } if *color == COLOR_PALETTE[6]
    ));

    for color in &COLOR_PALETTE[7..] {
        draft.set_color(*color);
        assert_eq!(
            draft.annotations(),
            first.as_slice(),
            "切到 {color:?} 不得改写已有标注"
        );
        assert_eq!(draft.snapshot(), first_snapshot);
        assert!(draft.can_undo() && !draft.can_redo());
    }

    draft.set_tool(ToolKind::Arrow);
    draft.set_color(COLOR_PALETTE[10]);
    assert!(draft.add_drag(Point { x: 2.0, y: 20.0 }, Point { x: 30.0, y: 20.0 }));
    assert_eq!(draft.annotations().len(), 2);
    assert!(matches!(
        &draft.annotations()[1],
        Annotation::Arrow { color, .. } if *color == COLOR_PALETTE[10]
    ));

    assert!(draft.undo());
    assert_eq!(
        draft.annotations(),
        first.as_slice(),
        "撤销只移除使用新色的第二条"
    );
    assert_eq!(draft.style().color, COLOR_PALETTE[10], "撤销不撤销当前样式");
    assert!(draft.redo());
    assert!(matches!(
        &draft.annotations()[1],
        Annotation::Arrow { color, .. } if *color == COLOR_PALETTE[10]
    ));
    assert!(draft.undo());
    assert!(draft.undo());
    assert!(draft.annotations().is_empty());
    assert_eq!(draft.style().color, COLOR_PALETTE[10]);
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

#[test]
fn full_screen_uses_same_editable_draft_with_toolbar_inside_bottom() {
    let frozen = gradient_frame(1440, 960);
    let selection = Selection {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 960.0,
    };
    let mut draft = RegionDraft::from_frozen(&frozen, selection, 1.0).expect("整屏应落定草稿");
    assert_eq!(
        draft.region(),
        litecapper::region::Region {
            x: 0,
            y: 0,
            width: 1440,
            height: 960
        }
    );
    let toolbar = place_toolbar(selection, (1440.0, 960.0), (800.0, 90.0), 8.0, 8.0);
    assert_eq!(toolbar.placement, ToolbarPlacement::InsideBottom);
    assert_eq!(
        (toolbar.x, toolbar.y, toolbar.width, toolbar.height),
        (320.0, 862.0, 800.0, 90.0)
    );
    assert!(
        toolbar.x >= 0.0
            && toolbar.x + toolbar.width <= 1440.0
            && toolbar.y + toolbar.height <= 960.0
    );
    let (lx, ly) = litecapper::app::capture_workspace::place_size_label(
        selection,
        (1440.0, 960.0),
        (168.0, 28.0),
        Some(toolbar),
        8.0,
        8.0,
    )
    .expect("整屏尺寸标签仍可显示");
    assert_eq!((lx, ly), (636.0, 8.0));
    let baseline = frozen.rgba.clone();
    draft.set_tool(ToolKind::Rect);
    assert!(draft.add_drag(Point { x: 100.0, y: 120.0 }, Point { x: 260.0, y: 220.0 }));
    let annotated = draft.compose().expect("整屏草稿可合成");
    assert_eq!((annotated.width, annotated.height), (1440, 960));
    assert_ne!(
        annotated.rgba, baseline,
        "全屏进入同一草稿后可直接绘制并交付"
    );
    assert!(draft.undo());
    assert_eq!(draft.compose().unwrap().rgba, baseline);
}

#[test]
fn window_region_round_trips_into_same_draft_and_inherits_undo_and_delivery() {
    let frozen = gradient_frame(1440, 960);
    let window = litecapper::region::Region {
        x: 140,
        y: 100,
        width: 640,
        height: 448,
    };
    let mut draft = RegionDraft::from_frozen(&frozen, window.to_selection(1.25), 1.25)
        .expect("窗口命中区域可直接编辑");
    assert_eq!(draft.region(), window, "显示边界按物理像素完整保留窗口交集");
    draft.set_tool(ToolKind::Arrow);
    assert!(draft.add_drag(Point { x: 12.0, y: 16.0 }, Point { x: 180.0, y: 120.0 }));
    let annotated = draft.compose().expect("窗口草稿可合成");
    assert_eq!((annotated.width, annotated.height), (640, 448));
    assert!(draft.undo());
    assert_eq!(
        draft.compose().unwrap().rgba,
        frozen.crop(&window).unwrap().rgba,
        "撤销后仍是窗口对应原始像素"
    );
}

#[test]
fn fractional_dpi_full_screen_preview_keeps_logical_size_before_and_after_annotation() {
    // 模拟全屏冻结：抓屏是 700×350 物理像素，Windows 缩放为 175%。
    let mut frozen = gradient_frame(700, 350);
    frozen.scale_factor = 1.75;
    let full = Selection {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 200.0,
    };
    let mut draft =
        RegionDraft::from_frozen(&frozen, full, frozen.scale_factor).expect("整屏应落定草稿");
    let initial = draft.session().base().clone();

    // 模拟遮罩窗口 show 前仍报告占位因子 1.0：初始预览必须仍按帧携带的 1.75 摆回 400×200。
    let shown = preview_logical_selection(&initial, draft.region());
    assert_eq!(initial.width, 700);
    assert_eq!(
        (shown.x, shown.y, shown.width, shown.height),
        (0.0, 0.0, 400.0, 200.0)
    );
    assert_ne!(
        shown.width, initial.width as f32,
        "首帧不能再按物理宽度铺入逻辑选区"
    );

    draft.set_tool(ToolKind::Rect);
    assert!(draft.add_drag(Point { x: 30.0, y: 40.0 }, Point { x: 150.0, y: 120.0 }));
    let composed = draft.compose().expect("整屏可合成带标注预览");
    let shown_after = preview_logical_selection(&composed, draft.region());
    assert_eq!(
        composed.scale_factor, 1.75,
        "合成帧沿用底图的抓屏缩放元数据"
    );
    assert_eq!(
        shown_after, shown,
        "标注后的重渲染与初始预览使用同一逻辑几何"
    );
}

#[test]
fn fractional_dpi_preview_keeps_window_offset_and_falls_back_for_invalid_scale() {
    let mut frozen = gradient_frame(700, 350);
    frozen.scale_factor = 1.75;
    let window = litecapper::region::Region {
        x: 350,
        y: 175,
        width: 350,
        height: 175,
    };
    let shown = preview_logical_selection(&frozen, window);
    assert_eq!(
        (shown.x, shown.y, shown.width, shown.height),
        (200.0, 100.0, 200.0, 100.0)
    );
    for invalid in [0.0, -1.75, f32::NAN, f32::INFINITY] {
        frozen.scale_factor = invalid;
        assert_eq!(
            preview_logical_selection(&frozen, window),
            window.to_selection(1.0),
            "无效帧缩放元数据回退为逻辑与物理一一对应：{invalid}"
        );
    }
}

#[test]
fn toolbar_drag_follows_pointer_and_respects_grab_offset() {
    let viewport = (1440.0, 840.0);
    let size = (800.0, 90.0);
    let start = (320.0, 742.0);
    let pressed_pointer = (start.0 + 780.0, start.1 + 15.0);
    let drag = ToolbarDrag::begin(start, pressed_pointer);

    let moved = drag_toolbar_position(
        drag,
        (pressed_pointer.0 - 120.0, pressed_pointer.1 - 200.0),
        size,
        viewport,
        8.0,
    );
    assert_eq!(moved, (200.0, 542.0), "整个工具栏应保持抓取角度跟随指针");
    assert_eq!(moved.0 + size.0, 1000.0, "移动不改变工具栏宽度");
    assert_eq!(moved.1 + size.1, 632.0, "移动不改变工具栏高度");
}

#[test]
fn toolbar_drag_clamps_each_edge_without_losing_grab_when_pointer_returns() {
    let viewport = (1440.0, 840.0);
    let size = (800.0, 90.0);
    let start = (320.0, 400.0);
    let pressed_pointer = (start.0 + 780.0, start.1 + 18.0);
    let drag = ToolbarDrag::begin(start, pressed_pointer);

    let top_left = drag_toolbar_position(drag, (-2000.0, -2000.0), size, viewport, 8.0);
    assert_eq!(top_left, (8.0, 8.0), "左上角保留 8px 可见边距");
    let bottom_right = drag_toolbar_position(drag, (6000.0, 6000.0), size, viewport, 8.0);
    assert_eq!(bottom_right, (632.0, 742.0), "右下角完整留在可见工作区内");
    assert!(
        bottom_right.1 + size.1 <= viewport.1 - 8.0,
        "底边不压入任务栏让出的区域"
    );

    let back = drag_toolbar_position(
        drag,
        (380.0 + drag.grab_offset.0, 250.0 + drag.grab_offset.1),
        size,
        viewport,
        8.0,
    );
    assert_eq!(
        back,
        (380.0, 250.0),
        "从边界回移时按同一抓取偏移恢复，无累计漂移"
    );
}

#[test]
fn toolbar_drag_geometry_is_safe_for_invalid_or_oversized_inputs() {
    let viewport = (1440.0, 840.0);
    assert_eq!(
        clamp_toolbar_position((f32::NAN, f32::INFINITY), (f32::NAN, -10.0), viewport, 8.0),
        (8.0, 8.0),
        "非法位置和尺寸回退到可见安全区，不产生 NaN 或负坐标"
    );
    assert_eq!(
        clamp_toolbar_position((300.0, 200.0), (2000.0, 1200.0), viewport, 8.0),
        (0.0, 0.0),
        "工具栏超过视口时停在原点，不产生越界负值"
    );
    let drag = ToolbarDrag::begin((100.0, 100.0), (124.0, 112.0));
    assert_eq!(
        drag_toolbar_position(drag, (f32::NAN, 500.0), (800.0, 90.0), viewport, 8.0),
        (100.0, 100.0),
        "异常指针事件保持上次起始位置"
    );
}

#[test]
fn manual_toolbar_position_survives_selection_changes_while_auto_layout_follows() {
    let viewport = (1920.0, 1080.0);
    let size = (800.0, 90.0);
    let first = Selection {
        x: 100.0,
        y: 100.0,
        width: 400.0,
        height: 300.0,
    };
    let second = Selection {
        x: 900.0,
        y: 500.0,
        width: 300.0,
        height: 200.0,
    };
    let auto_first = place_toolbar(first, viewport, size, 8.0, 8.0);
    let auto_second = place_toolbar(second, viewport, size, 8.0, 8.0);
    assert_ne!((auto_first.x, auto_first.y), (auto_second.x, auto_second.y));

    let manual = Some((1000.0, 120.0));
    let before = resolve_toolbar(auto_first, manual, viewport, 8.0);
    let after = resolve_toolbar(auto_second, manual, viewport, 8.0);
    assert_eq!(before.placement, ToolbarPlacement::Manual);
    assert_eq!(after.placement, ToolbarPlacement::Manual);
    assert_eq!((before.x, before.y), (1000.0, 120.0));
    assert_eq!(
        (after.x, after.y),
        (before.x, before.y),
        "选区移动或撤销后保持手动绝对位置"
    );
    assert_eq!((after.width, after.height), size);
    assert_eq!(
        resolve_toolbar(auto_second, Some((9999.0, 9999.0)), viewport, 8.0).x,
        1112.0,
        "手动位置仍受可见工作区约束"
    );
    assert_eq!(
        resolve_toolbar(auto_second, None, viewport, 8.0),
        auto_second,
        "没有手动摆放时继续使用选区自动布局"
    );
}

#[test]
fn toolbar_status_stays_visible_when_toolbar_dragged_to_top_or_bottom() {
    let viewport = (1440.0, 840.0);
    let size = (800.0, 90.0);
    let selection = Selection {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 840.0,
    };
    let at = |x, y| {
        resolve_toolbar(
            place_toolbar(selection, viewport, size, 8.0, 8.0),
            Some((x, y)),
            viewport,
            8.0,
        )
    };
    let top = at(320.0, 8.0);
    let top_status = place_toolbar_status_y(top, selection, viewport, 8.0);
    assert_eq!(top_status, 104.0, "工具栏贴顶时状态条改放其下方");
    assert!(top_status >= 8.0 && top_status + 24.0 <= viewport.1 - 8.0);
    let bottom = at(320.0, 742.0);
    let bottom_status = place_toolbar_status_y(bottom, selection, viewport, 8.0);
    assert_eq!(
        bottom_status, 714.0,
        "工具栏贴底时状态条改放其上方，不落入任务栏"
    );
    assert!(bottom_status >= 8.0 && bottom_status + 24.0 <= viewport.1 - 8.0);
    let middle = at(500.0, 330.0);
    assert_eq!(
        place_toolbar_status_y(middle, selection, viewport, 8.0),
        302.0,
        "空间足够时沿用选区内的原有方向"
    );
}
#[test]
fn toolbar_size_uses_full_labels_when_viewport_fits_and_compact_on_narrow_screens() {
    assert_eq!(TOOLBAR_WIDE_SIZE, (900.0, 90.0));
    assert_eq!(TOOLBAR_COMPACT_SIZE, (780.0, 90.0));
    assert_eq!(TOOLBAR_WIDE_MIN_VIEWPORT_WIDTH, 916.0);
    assert_eq!(
        toolbar_size_for_viewport((1920.0, 1080.0)),
        TOOLBAR_WIDE_SIZE
    );
    assert_eq!(
        toolbar_size_for_viewport((1440.0, 823.0)),
        TOOLBAR_WIDE_SIZE
    );
    assert_eq!(
        toolbar_size_for_viewport((916.0, 600.0)),
        TOOLBAR_WIDE_SIZE,
        "刚好放下 900 加两侧边距"
    );
    assert_eq!(
        toolbar_size_for_viewport((915.0, 600.0)),
        TOOLBAR_COMPACT_SIZE
    );
    assert_eq!(
        toolbar_size_for_viewport((800.0, 600.0)),
        TOOLBAR_COMPACT_SIZE
    );
    assert_eq!(
        toolbar_size_for_viewport((f32::NAN, 600.0)),
        TOOLBAR_COMPACT_SIZE
    );
    assert_eq!(
        toolbar_size_for_viewport((f32::INFINITY, 600.0)),
        TOOLBAR_COMPACT_SIZE,
        "非有限视口回退紧凑版"
    );
    assert_eq!(
        toolbar_size_for_viewport((320.0, 600.0)),
        TOOLBAR_COMPACT_SIZE
    );
}

#[test]
fn wide_and_compact_toolbars_stay_inside_workspace_and_status_bar_stays_visible() {
    let selections = [
        Selection {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 840.0,
        },
        Selection {
            x: 100.0,
            y: 650.0,
            width: 300.0,
            height: 150.0,
        },
        Selection {
            x: 1080.0,
            y: 90.0,
            width: 320.0,
            height: 180.0,
        },
        Selection {
            x: 680.0,
            y: 420.0,
            width: 100.0,
            height: 80.0,
        },
    ];
    for viewport in [
        (1440.0, 823.0),
        (1920.0, 1040.0),
        (916.0, 500.0),
        (915.0, 600.0),
        (800.0, 600.0),
    ] {
        let size = toolbar_size_for_viewport(viewport);
        assert_eq!(size.1, 90.0, "容量策略不改变高度");
        for selection in selections {
            if selection.x + selection.width > viewport.0
                || selection.y + selection.height > viewport.1
            {
                continue;
            }
            let placed = place_toolbar(selection, viewport, size, 8.0, 8.0);
            assert!(
                placed.x >= 8.0 && placed.x + placed.width <= viewport.0 - 8.0 + 0.001,
                "横向不溢出 {viewport:?}: {placed:?}"
            );
            assert!(
                placed.y >= 8.0 && placed.y + placed.height <= viewport.1 - 8.0 + 0.001,
                "纵向不压任务栏 {viewport:?}: {placed:?}"
            );
            assert_eq!((placed.width, placed.height), size);
            let status_y = place_toolbar_status_y(placed, selection, viewport, 8.0);
            assert!(
                status_y >= 8.0 && status_y + 24.0 <= viewport.1 - 8.0 + 0.001,
                "状态条完整可见 {viewport:?}: {status_y}"
            );
            assert!(
                status_y + 24.0 <= placed.y + 0.001 || status_y >= placed.y + placed.height - 0.001,
                "状态条不压工具栏"
            );
        }
    }
}

#[test]
fn dragging_and_manual_placement_clamp_actual_wide_and_compact_sizes() {
    for viewport in [
        (1440.0, 823.0),
        (800.0, 600.0),
        (915.0, 600.0),
        (916.0, 600.0),
    ] {
        let size = toolbar_size_for_viewport(viewport);
        let drag = ToolbarDrag::begin((100.0, 100.0), (120.0, 110.0));
        for pointer in [(9999.0, 9999.0), (-9999.0, -9999.0)] {
            let dragged = drag_toolbar_position(drag, pointer, size, viewport, 8.0);
            assert!(
                dragged.0 >= 8.0 && dragged.0 + size.0 <= viewport.0 - 8.0 + 0.001,
                "拖动后横向仍完整在工作区 {viewport:?}: {dragged:?}"
            );
            assert!(
                dragged.1 >= 8.0 && dragged.1 + size.1 <= viewport.1 - 8.0 + 0.001,
                "拖动后纵向仍完整在工作区 {viewport:?}: {dragged:?}"
            );
        }
        let clamped = clamp_toolbar_position((9999.0, 9999.0), size, viewport, 8.0);
        assert!((clamped.0 - (viewport.0 - size.0 - 8.0)).abs() < 0.001);
        assert!((clamped.1 - (viewport.1 - size.1 - 8.0)).abs() < 0.001);

        let selection = Selection {
            x: 40.0,
            y: 40.0,
            width: 200.0,
            height: 120.0,
        };
        let automatic = place_toolbar(selection, viewport, size, 8.0, 8.0);
        let manual = resolve_toolbar(automatic, Some((9999.0, 9999.0)), viewport, 8.0);
        assert_eq!(manual.placement, ToolbarPlacement::Manual);
        assert_eq!(
            (manual.width, manual.height),
            size,
            "手动摆放沿用当前容量尺寸"
        );
        assert!(manual.x >= 8.0 && manual.x + manual.width <= viewport.0 - 8.0 + 0.001);
        assert!(manual.y >= 8.0 && manual.y + manual.height <= viewport.1 - 8.0 + 0.001);
    }
}

#[test]
fn ellipse_and_line_are_screen_anchored_across_region_move_and_resize() {
    let frozen = gradient_frame(40, 30);
    let selection = Selection {
        x: 5.0,
        y: 5.0,
        width: 30.0,
        height: 20.0,
    };
    let mut draft = RegionDraft::from_frozen(&frozen, selection, 1.0).expect("有效选区");
    draft.set_color(litecapper::annotate::Color::rgb(52, 199, 89));
    draft.set_tool(ToolKind::Ellipse);
    assert!(draft.add_drag(Point { x: 3.0, y: 3.0 }, Point { x: 15.0, y: 10.0 }));
    draft.set_tool(ToolKind::Line);
    assert!(draft.add_drag(Point { x: 4.0, y: 12.0 }, Point { x: 20.0, y: 8.0 }));
    let original_annotations = draft.annotations().to_vec();
    let original = draft.compose().expect("初始草稿可合成");

    // 整区移动：预览与提交后同一屏幕像素的底图和标注保持原位。
    assert!(draft.begin_move((10.0, 10.0)));
    let moved = draft.update_move((14.0, 13.0), (40, 30)).expect("移动预览");
    assert_eq!(
        moved,
        litecapper::region::Region {
            x: 9,
            y: 8,
            width: 30,
            height: 20
        }
    );
    let preview = draft.preview_compose().expect("移动预览可合成");
    assert_eq!((preview.width, preview.height), (30, 20));
    for y in 3..20u32 {
        for x in 4..30u32 {
            assert_eq!(
                pixel(&preview, x - 4, y - 3),
                pixel(&original, x, y),
                "椭圆与直线应随屏幕内容保持原位"
            );
        }
    }
    assert!(draft.commit_move());
    for (old, new) in original_annotations.iter().zip(draft.annotations()) {
        assert_eq!(
            new,
            &old.translated(-4, -3),
            "选区向右下移动后本地坐标按物理像素反向平移"
        );
    }
    assert!(draft.undo());
    assert_eq!(draft.annotations(), original_annotations.as_slice());
    assert_eq!(
        draft.region(),
        litecapper::region::Region {
            x: 5,
            y: 5,
            width: 30,
            height: 20
        }
    );
    assert!(draft.redo());
    assert_eq!(draft.region(), moved);
    assert!(draft.undo(), "回到移动前再做调整，便于与初始画面逐像素对比");

    // 调整西边：选区向左扩 3 像素，标注本地坐标右移 3，原屏幕像素内容不变。
    let before_resize = draft.compose().expect("移动后仍可合成");
    assert_eq!(before_resize.rgba, original.rgba);
    assert!(draft.begin_resize(litecapper::region::ResizeHandle::West));
    let resized = draft
        .update_resize((2.0, 0.0), (40, 30), (1, 1))
        .expect("调整预览");
    assert_eq!(
        resized,
        litecapper::region::Region {
            x: 2,
            y: 5,
            width: 33,
            height: 20
        }
    );
    assert!(draft.commit_resize());
    let after_resize = draft.compose().expect("调整后可合成");
    assert_eq!((after_resize.width, after_resize.height), (33, 20));
    for y in 0..20u32 {
        for x in 0..30u32 {
            assert_eq!(
                pixel(&after_resize, x + 3, y),
                pixel(&before_resize, x, y),
                "扩大选区不应让椭圆或直线漂移"
            );
        }
    }
    let resized_annotations = draft.annotations().to_vec();
    assert!(
        matches!(&resized_annotations[0], Annotation::Ellipse { x, y, .. } if *x == 6.0 && *y == 3.0)
    );
    assert!(
        matches!(&resized_annotations[1], Annotation::Line { from, to, .. } if from.x == 7.0 && to.x == 23.0)
    );
    assert!(draft.undo());
    assert_eq!(
        draft.annotations(),
        original_annotations.as_slice(),
        "撤销调整回到调整前的标注"
    );
    assert_eq!(
        draft.region(),
        litecapper::region::Region {
            x: 5,
            y: 5,
            width: 30,
            height: 20
        }
    );
    assert!(draft.redo());
    assert_eq!(draft.annotations(), resized_annotations.as_slice());
}
