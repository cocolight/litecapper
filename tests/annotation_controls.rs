// 共享工具/样式命令与唯一笔画缓冲行为。
use litecapper::annotate::{ArrowStyle, Color, Point, ToolKind};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::annotation_controls::{
    StrokeBuffer, select_arrow_style, select_color, select_size, select_stroke_width, select_tool,
};
use litecapper::capture::Frame;

fn session() -> AnnotationSession {
    AnnotationSession::open(Frame {
        width: 64,
        height: 48,
        rgba: vec![255; 64 * 48 * 4],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    })
}
fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

#[test]
fn shared_commands_validate_apply_and_preserve_existing_annotations_and_history() {
    let mut s = session();
    assert_eq!(select_tool(&mut s, 0), Some(ToolKind::Rect));
    assert_eq!(select_color(&mut s, 0), Some((0, Color::rgb(255, 59, 48))));
    assert!(select_size(&mut s, 1).is_some(), "中档有效");
    let arrow = select_arrow_style(&mut s, 2).expect("开口箭头有效");
    let original_tool = s.tool();
    let original_color = s.style().color;
    let original_size = s.style().size;
    let original_arrow = s.style().arrow_style;
    assert_eq!(select_tool(&mut s, 999), None);
    assert_eq!(select_color(&mut s, 999), None);
    assert_eq!(select_size(&mut s, 999), None);
    assert_eq!(select_arrow_style(&mut s, 999), None);
    assert_eq!(s.tool(), original_tool);
    assert_eq!(s.style().color, original_color);
    assert_eq!(s.style().size, original_size);
    assert_eq!(s.style().arrow_style, original_arrow);
    assert!(!s.can_undo(), "样式切换不记历史");
    assert_eq!(arrow, ArrowStyle::SingleOpen);

    assert_eq!(select_color(&mut s, 1), Some((1, Color::rgb(255, 204, 0))));
    assert!(s.add_drag(p(2.0, 2.0), p(12.0, 10.0)), "按当前样式添加矩形");
    let first_color = s.annotations()[0].clone();
    assert_eq!(s.annotations().len(), 1);
    assert_eq!(select_tool(&mut s, 1).unwrap(), ToolKind::Arrow);
    assert_eq!(
        select_size(&mut s, 2).map(|v| v.stroke_width()),
        Some(annotate_high_size())
    );
    assert!(s.add_drag(p(4.0, 4.0), p(40.0, 30.0)));
    assert_eq!(s.annotations().len(), 2);
    assert_eq!(s.annotations()[0], first_color, "改样式不改已有标注");
    assert!(s.undo());
    assert_eq!(s.annotations(), std::slice::from_ref(&first_color));
}

fn annotate_high_size() -> f32 {
    litecapper::annotate::SizeLevel::Large.stroke_width()
}

#[test]
fn stroke_buffer_retains_final_preview_but_only_returns_valid_started_physical_points() {
    let mut b = StrokeBuffer::default();
    b.begin(Some(p(1.0, 1.0)), p(1.0, 1.0));
    assert!(b.is_active());
    assert!(b.push(Some(p(4.0, 2.0)), p(4.0, 2.0)));
    assert!(b.push(None, p(5.0, 2.0)), "无效物理采样仍显示指针轨迹");
    assert_eq!(b.preview(), &[p(1.0, 1.0), p(4.0, 2.0), p(5.0, 2.0)]);
    let points = b.finish(Some(p(8.0, 3.0)), p(8.0, 3.0));
    assert_eq!(points, vec![p(1.0, 1.0), p(4.0, 2.0), p(8.0, 3.0)]);
    assert!(!b.is_active());
    assert_eq!(b.preview().len(), 4, "完成后保留最终显示直到下一笔");
    assert!(!b.push(Some(p(9.0, 9.0)), p(9.0, 9.0)), "结束后移动不追加");
    assert!(b.finish(Some(p(10.0, 10.0)), p(10.0, 10.0)).is_empty());

    b.begin(Some(p(20.0, 20.0)), p(20.0, 20.0));
    assert_eq!(b.preview(), &[p(20.0, 20.0)], "新笔画丢弃上一笔预览");
    b.clear();
    assert!(!b.is_active());
    assert!(b.preview().is_empty());
}

#[test]
fn invalid_start_keeps_pointer_preview_but_never_submits_or_recovers_samples() {
    let mut b = StrokeBuffer::default();
    b.begin(None, p(2.0, 2.0));
    b.push(Some(p(3.0, 3.0)), p(3.0, 3.0));
    assert!(b.finish(Some(p(4.0, 4.0)), p(4.0, 4.0)).is_empty());
    assert_eq!(b.preview(), &[p(2.0, 2.0), p(3.0, 3.0), p(4.0, 4.0)]);
    let mut s = session();
    s.set_tool(ToolKind::Freehand);
    assert!(!s.add_freehand(&[]));
    assert!(!s.can_undo());
}

#[test]
fn completed_buffer_submits_one_reversible_freehand_annotation() {
    let mut s = session();
    s.set_tool(ToolKind::Freehand);
    let mut b = StrokeBuffer::default();
    b.begin(Some(p(8.0, 8.0)), p(8.0, 8.0));
    b.push(Some(p(18.0, 12.0)), p(18.0, 12.0));
    b.push(Some(p(30.0, 24.0)), p(30.0, 24.0));
    let points = b.finish(Some(p(42.0, 30.0)), p(42.0, 30.0));
    assert_eq!(points.len(), 4);
    assert!(s.add_freehand(&points));
    assert_eq!(s.annotations().len(), 1);
    assert!(
        !s.add_freehand(&b.finish(Some(p(1.0, 1.0)), p(1.0, 1.0))),
        "同一轨迹不能重复提交"
    );
    assert!(s.undo());
    assert!(s.annotations().is_empty());
    assert!(s.redo());
    assert_eq!(s.annotations().len(), 1);
    assert_eq!(
        s.annotations()[0],
        litecapper::annotate::Annotation::freehand_from_points(&points).unwrap()
    );
}

#[test]
fn slint_windows_no_longer_store_or_push_freehand_trajectory() {
    for source in [
        include_str!("../src/ui/windows/annotation_editor.slint"),
        include_str!("../src/ui/windows/region_overlay.slint"),
    ] {
        assert!(!source.contains("freehand-points.push"));
        assert!(!source.contains("freehand-points = []"));
        assert!(source.contains("in-out property <[FreehandPoint]> freehand-points"));
    }
    for source in [
        include_str!("../src/shell/annotation/editor_window/gestures.rs"),
        include_str!("../src/shell/overlay/annotation/gestures.rs"),
    ] {
        assert!(
            source.contains("StrokeBuffer") || source.contains("freehand_model"),
            "宿主使用共享缓冲/发布器"
        );
    }
}

#[test]
fn custom_stroke_width_clamps_steps_and_only_applies_to_new_annotations() {
    let mut s = session();
    assert_eq!(select_stroke_width(&mut s, 0.0), 1.0, "下界夹到 1px");
    assert_eq!(select_stroke_width(&mut s, 99.0), 24.0, "上界夹到 24px");
    assert_eq!(
        select_stroke_width(&mut s, f32::NAN),
        4.0,
        "非法值回退默认宽度"
    );
    assert!(
        select_stroke_width(&mut s, 12.6) == 13.0,
        "按 1px 步进四舍五入"
    );
    assert_eq!(s.stroke_width(), 13.0);
    assert!(!s.can_undo(), "宽度调整不记撤销步");
    s.set_stroke_width(12.0);
    assert!(s.add_drag(p(2.0, 2.0), p(40.0, 30.0)));
    assert!(matches!(
        s.annotations()[0],
        litecapper::annotate::Annotation::Rect { stroke_width, .. } if stroke_width == 12.0
    ));
    let first = s.annotations()[0].clone();
    assert_eq!(select_stroke_width(&mut s, 1.0), 1.0);
    assert_eq!(s.annotations()[0], first, "改宽度不改已有标注");
    assert!(s.undo());
    assert!(s.annotations().is_empty());
    assert!(s.redo());
    assert_eq!(s.stroke_width(), 1.0, "撤销重做不撤销当前宽度");
}

#[test]
fn size_presets_reset_custom_stroke_width_to_their_widths() {
    let mut s = session();
    select_stroke_width(&mut s, 12.0);
    assert_eq!(select_size(&mut s, 0).unwrap().stroke_width(), 2.0);
    assert_eq!(s.stroke_width(), 2.0, "点细档回到 2px 预设");
    s.set_stroke_width(20.0);
    assert_eq!(select_size(&mut s, 2).unwrap().stroke_width(), 7.0);
    assert_eq!(s.stroke_width(), 7.0, "点粗档回到 7px 预设");
    s.set_stroke_width(15.0);
    assert_eq!(select_size(&mut s, 1).unwrap().stroke_width(), 4.0);
    assert_eq!(s.stroke_width(), 4.0, "点中档回到 4px 预设");
}

#[test]
fn custom_width_only_changes_stroke_annotations_not_text_or_effects() {
    use litecapper::annotate::{Annotation, AnnotationStyle, ArrowStyle, SizeLevel, ToolKind};
    let style = AnnotationStyle {
        size: SizeLevel::Large,
        custom_stroke_width: Some(24.0),
        arrow_style: ArrowStyle::SingleSolid,
        ..AnnotationStyle::default()
    };
    for tool in [
        ToolKind::Rect,
        ToolKind::Ellipse,
        ToolKind::Line,
        ToolKind::Arrow,
    ] {
        let a = tool
            .build_from_drag_with_style(p(1.0, 1.0), p(40.0, 30.0), style)
            .unwrap();
        let w = match a {
            Annotation::Rect { stroke_width, .. }
            | Annotation::Ellipse { stroke_width, .. }
            | Annotation::Line { stroke_width, .. }
            | Annotation::Arrow { stroke_width, .. } => stroke_width,
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(w, 24.0);
    }
    let text = Annotation::text_at_with_style(p(1.0, 1.0), "宽度", style).unwrap();
    assert!(matches!(text, Annotation::Text { font_size, .. } if font_size == 44.0));
    let mosaic =
        Annotation::mosaic_from_drag_with_style(p(1.0, 1.0), p(40.0, 30.0), style).unwrap();
    assert!(matches!(mosaic, Annotation::Mosaic { block_size: 20, .. }));
    let blur = Annotation::blur_from_drag_with_style(p(1.0, 1.0), p(40.0, 30.0), style).unwrap();
    assert!(matches!(blur, Annotation::Blur { radius: 14, .. }));
    let spot =
        Annotation::spotlight_from_drag_with_style(p(1.0, 1.0), p(40.0, 30.0), style).unwrap();
    assert!(matches!(spot, Annotation::Spotlight { dim: 192, .. }));
    let number = Annotation::number_at_with_style(p(10.0, 10.0), 1, style);
    assert!(matches!(number, Annotation::Number { radius, .. } if radius == 24.0));
}
