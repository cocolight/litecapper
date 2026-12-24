// 自由画笔测试：轨迹采样简化、样式、渲染、选择删除、撤销重做、DPI 映射与选区锚定。

use litecapper::annotate::freehand::{MAX_STROKE_POINTS, path_length, simplify_stroke};
use litecapper::annotate::{self, Annotation, AnnotationStyle, Point, SizeLevel, ToolKind};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::capture_workspace::RegionDraft;
use litecapper::capture::Frame;
use litecapper::region::Selection;

fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn solid_frame(width: u32, height: u32, rgba: [u8; 4]) -> Frame {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        data.extend_from_slice(&rgba);
    }
    Frame {
        width,
        height,
        rgba: data,
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

fn pixel(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * frame.width + x) * 4) as usize;
    frame.rgba[index..index + 4]
        .try_into()
        .expect("像素应为四个字节")
}

fn changed_pixel_count(before: &Frame, after: &Frame) -> usize {
    before
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count()
}

fn distance(a: Point, b: Point) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

fn distance_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f32::EPSILON {
        return distance(p, a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0);
    distance(p, point(a.x + t * dx, a.y + t * dy))
}

fn distance_to_polyline(p: Point, polyline: &[Point]) -> f32 {
    polyline
        .windows(2)
        .map(|pair| distance_to_segment(p, pair[0], pair[1]))
        .fold(f32::INFINITY, f32::min)
}

fn dense_zigzag() -> Vec<Point> {
    let vertices = [
        point(20.0, 60.0),
        point(50.0, 30.0),
        point(80.0, 70.0),
        point(110.0, 30.0),
        point(140.0, 60.0),
    ];
    let mut raw = Vec::new();
    for pair in vertices.windows(2) {
        for step in 0..=12 {
            let t = step as f32 / 12.0;
            raw.push(point(
                pair[0].x + (pair[1].x - pair[0].x) * t,
                pair[0].y + (pair[1].y - pair[0].y) * t,
            ));
        }
    }
    raw
}

#[test]
fn light_tap_and_tiny_jitter_do_not_create_stroke() {
    assert!(simplify_stroke(&[]).is_none());
    assert!(simplify_stroke(&[point(10.0, 10.0)]).is_none());
    let repeated = vec![point(10.0, 10.0); 30];
    assert!(simplify_stroke(&repeated).is_none(), "按住不动不是笔画");
    let jitter = [
        point(10.0, 10.0),
        point(10.8, 10.1),
        point(11.3, 10.3),
        point(11.9, 10.1),
    ];
    assert!(path_length(&jitter) < 4.0);
    assert!(
        simplify_stroke(&jitter).is_none(),
        "轻点抖动不足最小轨迹长度"
    );
    assert!(Annotation::freehand_from_points(&repeated).is_none());
}

#[test]
fn dense_underline_is_simplified_without_losing_endpoints() {
    let raw: Vec<Point> = (0..=300)
        .map(|i| {
            let x = i as f32;
            point(x, 50.0 + 0.3 * (x * 0.9).sin())
        })
        .collect();
    let simplified = simplify_stroke(&raw).expect("下划线应形成笔画");
    assert!(
        simplified.len() <= 4,
        "直线下划线的微小抖动应被压平，实际 {} 点",
        simplified.len()
    );
    assert_eq!(simplified.first().copied(), Some(raw[0]));
    assert_eq!(simplified.last().copied(), Some(*raw.last().unwrap()));
}

#[test]
fn check_mark_keeps_corner_shape_with_few_points() {
    let mut raw = Vec::new();
    for step in 0..=40 {
        let t = step as f32;
        raw.push(point(10.0 + t, 80.0 - 1.5 * t));
    }
    for step in 1..=40 {
        let t = step as f32;
        raw.push(point(50.0 + t, 20.0 + 1.5 * t));
    }
    let simplified = simplify_stroke(&raw).expect("勾应形成笔画");
    assert!(
        simplified.len() >= 3 && simplified.len() <= 10,
        "勾应保留转折且不过量，实际 {} 点",
        simplified.len()
    );
    assert_eq!(simplified.first().copied(), Some(raw[0]));
    assert_eq!(simplified.last().copied(), Some(*raw.last().unwrap()));
    let deviation = raw
        .iter()
        .map(|p| distance_to_polyline(*p, &simplified))
        .fold(0.0f32, f32::max);
    assert!(
        deviation <= 2.2,
        "简化后勾的转折偏差应很小，实际 {deviation}"
    );
}

#[test]
fn hand_drawn_circle_is_smooth_and_bounded() {
    let raw: Vec<Point> = (0..=240)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / 240.0;
            let radius = 100.0 + 0.25 * (i as f32 * 1.3).sin();
            point(160.0 + radius * angle.cos(), 140.0 + radius * angle.sin())
        })
        .collect();
    let simplified = simplify_stroke(&raw).expect("手绘圈应形成笔画");
    assert!(
        simplified.len() >= 8,
        "圆应保留足够采样，实际 {} 点",
        simplified.len()
    );
    assert!(simplified.len() <= MAX_STROKE_POINTS);
    assert_eq!(simplified.first().copied(), Some(raw[0]));
    assert_eq!(simplified.last().copied(), Some(*raw.last().unwrap()));
    let deviation = raw
        .iter()
        .map(|p| distance_to_polyline(*p, &simplified))
        .fold(0.0f32, f32::max);
    assert!(
        deviation <= 2.5,
        "圆轮廓不应出现明显折线偏差，实际 {deviation}"
    );
    for p in &simplified {
        let radius = distance(*p, point(160.0, 140.0));
        assert!(
            (98.5..=101.5).contains(&radius),
            "采样点应仍在圆轮廓附近，实际半径 {radius}"
        );
    }
}

#[test]
fn very_long_wavy_trace_is_capped_and_keeps_endpoints() {
    let raw: Vec<Point> = (0..5000)
        .map(|i| {
            let t = i as f32;
            point(t * 0.5, 100.0 + 30.0 * (t * 0.08).sin())
        })
        .collect();
    let simplified = simplify_stroke(&raw).expect("长波浪线应形成笔画");
    assert!(simplified.len() >= 2);
    assert!(
        simplified.len() <= MAX_STROKE_POINTS,
        "单条笔画点数应有上限，实际 {} 点",
        simplified.len()
    );
    assert_eq!(simplified.first().copied(), Some(raw[0]));
    assert_eq!(simplified.last().copied(), Some(*raw.last().unwrap()));
    assert!(
        path_length(&simplified) > 1000.0,
        "简化不能把长轨迹压成短线"
    );
}

#[test]
fn non_finite_samples_are_ignored() {
    let raw = [
        point(0.0, 0.0),
        point(f32::NAN, 2.0),
        point(10.0, 0.0),
        point(20.0, f32::INFINITY),
        point(30.0, 0.0),
    ];
    let simplified = simplify_stroke(&raw).expect("有效采样仍应形成笔画");
    assert!(
        simplified
            .iter()
            .all(|p| p.x.is_finite() && p.y.is_finite())
    );
    assert_eq!(simplified.first().copied(), Some(point(0.0, 0.0)));
    assert_eq!(simplified.last().copied(), Some(point(30.0, 0.0)));
    assert!(simplify_stroke(&[point(f32::NAN, f32::NAN), point(f32::INFINITY, 1.0)]).is_none());
}

#[test]
fn freehand_uses_selected_color_and_three_stroke_widths() {
    let raw = [
        point(10.0, 10.0),
        point(20.0, 10.0),
        point(30.0, 10.0),
        point(40.0, 10.0),
    ];
    let color = annotate::Color::rgb(255, 204, 0);
    for (size, expected) in [
        (SizeLevel::Small, 2.0),
        (SizeLevel::Medium, 4.0),
        (SizeLevel::Large, 7.0),
    ] {
        let annotation = Annotation::freehand_from_points_with_style(
            &raw,
            AnnotationStyle {
                color,
                size,
                ..AnnotationStyle::default()
            },
        )
        .expect("有效轨迹应构造画笔");
        match annotation {
            Annotation::Freehand {
                points,
                color: c,
                stroke_width,
            } => {
                assert_eq!(c, color);
                assert_eq!(stroke_width, expected);
                assert!(points.len() >= 2);
            }
            other => panic!("应为自由画笔，实际 {other:?}"),
        }
    }
}

#[test]
fn freehand_translates_all_points_and_reports_padded_bounds() {
    let raw = [point(10.0, 20.0), point(30.0, 20.0), point(50.0, 20.0)];
    let annotation = Annotation::freehand_from_points(&raw).expect("水平轨迹应有效");
    assert_eq!(
        annotation.bounds(),
        (7.0, 17.0, 46.0, 6.0),
        "包围盒含半个描边与 1px 抗锯齿余量"
    );
    match annotation.translated(5, -3) {
        Annotation::Freehand {
            points,
            color,
            stroke_width,
        } => {
            assert_eq!(color, annotate::Color::rgb(255, 59, 48));
            assert_eq!(stroke_width, 4.0);
            assert_eq!(points.first().copied(), Some(point(15.0, 17.0)));
            assert_eq!(points.last().copied(), Some(point(55.0, 17.0)));
            assert!(points.iter().all(|p| p.y == 17.0));
        }
        other => panic!("平移后仍应为自由画笔，实际 {other:?}"),
    }
}

#[test]
fn render_freehand_draws_continuous_round_capped_stroke_within_bounds() {
    let base = solid_frame(160, 120, [255, 255, 255, 255]);
    let style = AnnotationStyle {
        color: annotate::Color::rgb(10, 132, 255),
        size: SizeLevel::Large,
        ..AnnotationStyle::default()
    };
    let stroke = Annotation::freehand_from_points_with_style(&dense_zigzag(), style)
        .expect("锯齿轨迹应有效");
    let bounds = stroke.bounds();
    let rendered = annotate::render(&base, &[stroke]).expect("画笔渲染应成功");
    assert!(changed_pixel_count(&base, &rendered) > 0);
    for (x, y) in [(35, 45), (65, 50), (95, 50), (125, 45)] {
        assert_ne!(
            pixel(&rendered, x, y),
            pixel(&base, x, y),
            "连续笔画应覆盖各段 ({x},{y})"
        );
    }
    assert_ne!(
        pixel(&rendered, 18, 60),
        pixel(&base, 18, 60),
        "粗笔画圆头端点应延伸到起点外侧"
    );
    let near = pixel(&rendered, 35, 45);
    assert!(
        near[2] > near[0] && near[2] > near[1],
        "笔画应呈现所选蓝色，实际 {near:?}"
    );
    assert_eq!(pixel(&rendered, 0, 0), pixel(&base, 0, 0));
    assert_eq!(pixel(&rendered, 159, 119), pixel(&base, 159, 119));
    for y in 0..rendered.height {
        for x in 0..rendered.width {
            if pixel(&rendered, x, y) != pixel(&base, x, y) {
                let xf = x as f32;
                let yf = y as f32;
                assert!(
                    xf >= bounds.0 - 1.0
                        && xf <= bounds.0 + bounds.2 + 1.0
                        && yf >= bounds.1 - 1.0
                        && yf <= bounds.1 + bounds.3 + 1.0,
                    "笔画像素 ({x},{y}) 不应越出包围盒 {bounds:?}"
                );
            }
        }
    }
}

#[test]
fn wider_freehand_stroke_covers_more_pixels_than_thin_stroke() {
    let base = solid_frame(160, 120, [255, 255, 255, 255]);
    let raw = dense_zigzag();
    let large = Annotation::freehand_from_points_with_style(
        &raw,
        AnnotationStyle {
            color: annotate::Color::rgb(52, 199, 89),
            size: SizeLevel::Large,
            ..AnnotationStyle::default()
        },
    )
    .unwrap();
    let small = Annotation::freehand_from_points_with_style(
        &raw,
        AnnotationStyle {
            color: annotate::Color::rgb(255, 59, 48),
            size: SizeLevel::Small,
            ..AnnotationStyle::default()
        },
    )
    .unwrap();
    let large_frame = annotate::render(&base, &[large]).expect("粗笔画可渲染");
    let small_frame = annotate::render(&base, &[small]).expect("细笔画可渲染");
    assert!(
        changed_pixel_count(&base, &large_frame) > changed_pixel_count(&base, &small_frame),
        "7px 笔画覆盖应多于 2px"
    );
    let green = pixel(&large_frame, 35, 45);
    assert!(
        green[1] > green[0] && green[1] > green[2],
        "粗笔画应使用所选绿色，实际 {green:?}"
    );
}

#[test]
fn each_stroke_is_one_history_step_and_undo_restores_pixels_exactly() {
    let base = solid_frame(180, 120, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base.clone());
    session.set_tool(ToolKind::Freehand);
    session.set_color(annotate::Color::rgb(10, 132, 255));
    session.set_size(SizeLevel::Large);
    let first_raw = dense_zigzag();
    assert!(session.add_freehand(&first_raw));
    assert_eq!(session.annotations().len(), 1);
    let first_annotation = session.annotations()[0].clone();
    assert!(matches!(first_annotation, Annotation::Freehand { .. }));
    let first_frame = session.compose().expect("第一笔可合成");
    let second_raw: Vec<Point> = (0..=120)
        .map(|i| point(20.0 + i as f32, 100.0 + 0.2 * (i as f32 * 0.7).sin()))
        .collect();
    assert!(session.add_freehand(&second_raw));
    assert_eq!(session.annotations().len(), 2);
    let both_frame = session.compose().expect("两笔可合成");
    assert_ne!(first_frame.rgba, both_frame.rgba);
    assert!(session.undo(), "一次松开只记一步");
    assert_eq!(
        session.annotations(),
        std::slice::from_ref(&first_annotation)
    );
    assert_eq!(session.compose().unwrap().rgba, first_frame.rgba);
    assert!(session.undo());
    assert!(session.annotations().is_empty());
    assert_eq!(
        session.compose().unwrap(),
        base,
        "撤销到空标注逐像素恢复底图"
    );
    assert!(session.redo() && session.redo());
    assert_eq!(session.annotations().len(), 2);
    assert_eq!(session.compose().unwrap().rgba, both_frame.rgba);
}

#[test]
fn light_tap_or_wrong_tool_writes_no_history_or_pixels() {
    let base = solid_frame(120, 100, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base.clone());
    let valid = [
        point(10.0, 20.0),
        point(20.0, 20.0),
        point(30.0, 20.0),
        point(40.0, 20.0),
    ];
    assert!(!session.add_freehand(&valid), "当前工具不是画笔时不提交");
    session.set_tool(ToolKind::Freehand);
    assert!(!session.add_freehand(&[]));
    assert!(!session.add_freehand(&[point(10.0, 10.0)]));
    assert!(!session.add_freehand(&[point(10.0, 10.0), point(10.8, 10.2), point(11.1, 10.0)]));
    assert!(session.annotations().is_empty());
    assert!(!session.can_undo(), "轻点不写历史");
    assert_eq!(session.compose().unwrap(), base);
    assert!(session.add_freehand(&valid));
    assert_eq!(session.annotations().len(), 1);
}

#[test]
fn select_hit_test_delete_and_undo_cover_whole_freehand_stroke() {
    let first_raw = [
        point(20.0, 20.0),
        point(40.0, 20.0),
        point(60.0, 20.0),
        point(80.0, 20.0),
    ];
    let second_raw = [
        point(20.0, 80.0),
        point(40.0, 80.0),
        point(60.0, 80.0),
        point(80.0, 80.0),
    ];
    let first = Annotation::freehand_from_points(&first_raw).unwrap();
    let second = Annotation::freehand_from_points(&second_raw).unwrap();
    assert_eq!(
        annotate::tools::hit_test_any(std::slice::from_ref(&first), point(30.0, 22.0)),
        Some(0),
        "笔画中段容差内可命中"
    );
    assert_eq!(
        annotate::tools::hit_test_any(std::slice::from_ref(&first), point(30.0, 40.0)),
        None,
        "远离笔画不命中"
    );
    assert!(
        ToolKind::Freehand.hit_test(&first, point(60.0, 20.0)),
        "整条笔画任意一段都可选中"
    );
    assert!(
        !ToolKind::Rect.hit_test(&first, point(30.0, 20.0)),
        "其他工具的命中测试不匹配画笔"
    );
    let base = solid_frame(120, 100, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base.clone());
    session.set_tool(ToolKind::Freehand);
    assert!(session.add_freehand(&first_raw));
    assert!(session.add_freehand(&second_raw));
    session.set_tool(ToolKind::Select);
    assert_eq!(
        session.select_at(point(50.0, 80.0)),
        Some(1),
        "应命中第二条笔画"
    );
    assert_eq!(session.selected_bounds(), Some(second.bounds()));
    assert!(session.delete_selected());
    assert_eq!(session.annotations(), std::slice::from_ref(&first));
    assert_eq!(
        session.compose().unwrap().rgba,
        annotate::render(&base, &[first]).unwrap().rgba,
        "删除只移除目标笔画"
    );
    assert!(session.undo());
    assert_eq!(session.annotations().len(), 2);
    assert!(session.can_redo());
}

#[test]
fn freehand_pointer_mapping_scales_with_dpi_before_simplification() {
    let cases = [
        (
            1.0f32,
            (1000.0f32, 800.0f32),
            (800u32, 600u32),
            (500.0f32, 400.0f32),
        ),
        (1.75, (960.0, 540.0), (1920, 1080), (480.0, 270.0)),
    ];
    let offsets = [
        (-60.0, 0.0),
        (-40.0, 8.0),
        (-20.0, -8.0),
        (0.0, 8.0),
        (20.0, -8.0),
        (40.0, 0.0),
        (60.0, 0.0),
    ];
    for (scale, view_size, image_size, center) in cases {
        let raw: Vec<Point> = offsets
            .iter()
            .map(|(dx, dy)| {
                annotate::view_to_image(
                    (center.0 + dx, center.1 + dy),
                    view_size,
                    scale,
                    image_size,
                )
                .expect("画布中心附近的采样应映射到底图")
            })
            .collect();
        let simplified = simplify_stroke(&raw).expect("映射后的轨迹应有效");
        assert!(simplified.len() >= 2 && simplified.len() <= raw.len());
        assert_eq!(simplified.first().copied(), Some(raw[0]));
        assert_eq!(simplified.last().copied(), Some(*raw.last().unwrap()));
        for p in &simplified {
            assert!(
                p.x >= 0.0
                    && p.x <= image_size.0 as f32
                    && p.y >= 0.0
                    && p.y <= image_size.1 as f32
            );
        }
        let annotation = Annotation::freehand_from_points_with_style(
            &raw,
            AnnotationStyle {
                color: annotate::Color::rgb(52, 199, 89),
                size: SizeLevel::Medium,
                ..AnnotationStyle::default()
            },
        )
        .unwrap();
        let mid = point(
            (simplified[0].x + simplified[simplified.len() - 1].x) / 2.0,
            simplified[0].y,
        );
        assert!(
            ToolKind::Freehand.hit_test(&annotation, mid),
            "DPI {scale} 下物理轨迹应可被命中"
        );
    }
}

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
        scale_factor: 1.0,
    }
}

#[test]
fn freehand_stays_screen_anchored_across_region_move_and_resize() {
    let frozen = gradient_frame(40, 30);
    let selection = Selection {
        x: 5.0,
        y: 5.0,
        width: 30.0,
        height: 20.0,
    };
    let mut draft = RegionDraft::from_frozen(&frozen, selection, 1.0).expect("有效选区");
    draft.set_tool(ToolKind::Freehand);
    let raw: Vec<Point> = (0..=24)
        .map(|i| {
            let t = i as f32 / 12.0;
            if t <= 1.0 {
                point(4.0 + 4.0 * t, 12.0 - 6.0 * t)
            } else {
                point(8.0 + 8.0 * (t - 1.0), 6.0 + 8.0 * (t - 1.0))
            }
        })
        .collect();
    assert!(draft.add_freehand(&raw));
    assert_eq!(draft.annotations().len(), 1);
    assert!(matches!(
        draft.annotations()[0],
        Annotation::Freehand { .. }
    ));
    let original_annotations = draft.annotations().to_vec();
    let original = draft.compose().expect("初始草稿可合成");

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
    for y in 3..20u32 {
        for x in 4..30u32 {
            assert_eq!(
                pixel(&preview, x - 4, y - 3),
                pixel(&original, x, y),
                "画笔笔画应随屏幕内容保持原位"
            );
        }
    }
    assert!(draft.commit_move());
    assert_eq!(
        draft.annotations()[0],
        original_annotations[0].translated(-4, -3)
    );
    assert!(draft.undo());
    assert_eq!(draft.annotations(), original_annotations.as_slice());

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
    assert_eq!(
        draft.annotations()[0],
        original_annotations[0].translated(3, 0),
        "扩大选区后全部轨迹点按物理像素平移"
    );
    let after = draft.compose().expect("调整后可合成");
    assert_eq!((after.width, after.height), (33, 20));
    for y in 0..20u32 {
        for x in 0..30u32 {
            assert_eq!(
                pixel(&after, x + 3, y),
                pixel(&original, x, y),
                "扩大选区不应让手绘笔画漂移"
            );
        }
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
}
