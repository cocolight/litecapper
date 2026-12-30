// 箭头样式测试：模型隔离、几何渲染、命中、包围盒、选区锚定与 PNG 输出。

use image::GenericImageView;
use litecapper::annotate::{
    self, Annotation, AnnotationStyle, ArrowStyle, Color, Point, SizeLevel, ToolKind,
    render_in_region,
};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::capture_workspace::RegionDraft;
use litecapper::capture::Frame;
use litecapper::export::{self, ExportTarget};
use litecapper::region::{Region, ResizeHandle, Selection};
use tiny_skia::{
    Color as SkColor, FillRule, IntSize, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

const RED: [u8; 4] = [255, 59, 48, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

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
    let i = ((y * frame.width + x) * 4) as usize;
    frame.rgba[i..i + 4].try_into().unwrap()
}

fn style(arrow_style: ArrowStyle, size: SizeLevel) -> AnnotationStyle {
    AnnotationStyle {
        color: Color::rgb(RED[0], RED[1], RED[2]),
        size,
        arrow_style,
        ..AnnotationStyle::default()
    }
}

fn arrow(from: Point, to: Point, arrow_style: ArrowStyle, size: SizeLevel) -> Annotation {
    Annotation::arrow_from_drag_with_style(from, to, style(arrow_style, size)).unwrap()
}

fn arrow_style_of(annotation: &Annotation) -> ArrowStyle {
    match annotation {
        Annotation::Arrow { arrow_style, .. } => *arrow_style,
        other => panic!("应为箭头，实际为 {other:?}"),
    }
}

#[test]
fn style_selection_only_affects_later_arrows_and_never_writes_history() {
    let base = solid_frame(140, 140, WHITE);
    let mut session = AnnotationSession::open(base);
    assert_eq!(
        session.style().arrow_style,
        ArrowStyle::SingleSolid,
        "新会话默认单实"
    );
    session.set_tool(ToolKind::Arrow);

    session.set_arrow_style(ArrowStyle::DoubleOpen);
    assert_eq!(session.style().arrow_style, ArrowStyle::DoubleOpen);
    assert!(session.annotations().is_empty());
    assert!(
        !session.can_undo() && !session.can_redo(),
        "只选样式不记历史"
    );

    assert!(session.add_drag(Point { x: 15.0, y: 30.0 }, Point { x: 120.0, y: 30.0 }));
    let first = session.annotations().to_vec();
    assert_eq!(arrow_style_of(&first[0]), ArrowStyle::DoubleOpen);
    session.set_arrow_style(ArrowStyle::SingleOpen);
    assert_eq!(
        session.annotations(),
        first.as_slice(),
        "改样式不得改写已有箭头"
    );
    assert_eq!(
        arrow_style_of(&session.annotations()[0]),
        ArrowStyle::DoubleOpen
    );
    assert!(session.can_undo() && !session.can_redo());

    assert!(session.add_drag(Point { x: 15.0, y: 90.0 }, Point { x: 120.0, y: 90.0 }));
    assert_eq!(
        arrow_style_of(&session.annotations()[1]),
        ArrowStyle::SingleOpen
    );
    assert_eq!(
        arrow_style_of(&session.annotations()[0]),
        ArrowStyle::DoubleOpen
    );

    assert!(session.undo());
    assert_eq!(session.annotations(), first.as_slice());
    assert_eq!(
        session.style().arrow_style,
        ArrowStyle::SingleOpen,
        "撤销不改当前样式"
    );
    assert!(session.can_redo());
    session.set_arrow_style(ArrowStyle::DoubleSolid);
    assert!(session.can_redo(), "撤销后选样式不得清空重做栈");
    assert!(session.redo());
    assert_eq!(session.annotations().len(), 2);
    assert_eq!(
        arrow_style_of(&session.annotations()[1]),
        ArrowStyle::SingleOpen,
        "重做恢复原样式"
    );
    assert_eq!(session.style().arrow_style, ArrowStyle::DoubleSolid);

    assert_eq!(session.select_at(Point { x: 60.0, y: 90.0 }), Some(1));
    assert!(session.delete_selected());
    assert_eq!(session.annotations().len(), 1);
    assert_eq!(
        arrow_style_of(&session.annotations()[0]),
        ArrowStyle::DoubleOpen
    );
    assert!(session.undo());
    assert_eq!(session.annotations().len(), 2);
    assert_eq!(
        arrow_style_of(&session.annotations()[1]),
        ArrowStyle::SingleOpen
    );
    assert_eq!(session.style().arrow_style, ArrowStyle::DoubleSolid);

    let reopened = AnnotationSession::open(solid_frame(20, 20, WHITE));
    assert_eq!(reopened.style().arrow_style, ArrowStyle::SingleSolid);
}

#[test]
fn every_style_survives_translation_with_endpoints_and_width() {
    for arrow_style in ArrowStyle::ALL {
        let original = arrow(
            Point { x: 10.0, y: 20.0 },
            Point { x: 110.0, y: 70.0 },
            arrow_style,
            SizeLevel::Large,
        );
        let moved = original.translated(7, -5);
        match (&original, &moved) {
            (
                Annotation::Arrow {
                    from: f0,
                    to: t0,
                    color: c0,
                    stroke_width: w0,
                    arrow_style: s0,
                },
                Annotation::Arrow {
                    from: f1,
                    to: t1,
                    color: c1,
                    stroke_width: w1,
                    arrow_style: s1,
                },
            ) => {
                assert_eq!(*s0, arrow_style);
                assert_eq!(s0, s1);
                assert_eq!(c0, c1);
                assert_eq!(w0, w1);
                assert_eq!(
                    (f1.x, f1.y, t1.x, t1.y),
                    (f0.x + 7.0, f0.y - 5.0, t0.x + 7.0, t0.y - 5.0)
                );
            }
            other => panic!("平移后仍应为箭头：{other:?}"),
        }
    }
}

#[test]
fn draft_style_changes_are_not_history_and_move_keeps_each_style() {
    let frozen = solid_frame(220, 180, WHITE);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 5.0,
            y: 5.0,
            width: 150.0,
            height: 120.0,
        },
        1.0,
    )
    .unwrap();
    draft.set_tool(ToolKind::Arrow);
    draft.set_arrow_style(ArrowStyle::DoubleSolid);
    assert_eq!(draft.undo_depth(), 0);
    assert_eq!(draft.style().arrow_style, ArrowStyle::DoubleSolid);
    assert!(draft.add_drag(Point { x: 10.0, y: 20.0 }, Point { x: 90.0, y: 20.0 }));
    draft.set_arrow_style(ArrowStyle::DoubleOpen);
    assert!(draft.add_drag(Point { x: 10.0, y: 70.0 }, Point { x: 100.0, y: 80.0 }));
    let before = draft.snapshot();
    assert_eq!(draft.undo_depth(), 2);
    for next in [
        ArrowStyle::SingleSolid,
        ArrowStyle::SingleOpen,
        ArrowStyle::DoubleSolid,
    ] {
        draft.set_arrow_style(next);
        assert_eq!(draft.snapshot(), before, "选样式不改快照");
        assert_eq!(draft.undo_depth(), 2, "选样式不记历史");
    }
    assert_eq!(
        arrow_style_of(&before.annotations[0]),
        ArrowStyle::DoubleSolid
    );
    assert_eq!(
        arrow_style_of(&before.annotations[1]),
        ArrowStyle::DoubleOpen
    );

    assert!(draft.begin_move((20.0, 20.0)));
    assert!(draft.update_move((25.0, 23.0), (220, 180)).is_some());
    assert!(draft.commit_move());
    let after = draft.snapshot();
    assert_eq!(after.region.x, before.region.x + 5);
    assert_eq!(after.region.y, before.region.y + 3);
    assert_eq!(
        arrow_style_of(&after.annotations[0]),
        ArrowStyle::DoubleSolid
    );
    assert_eq!(
        arrow_style_of(&after.annotations[1]),
        ArrowStyle::DoubleOpen
    );
    match (&before.annotations[0], &after.annotations[0]) {
        (Annotation::Arrow { from: a, .. }, Annotation::Arrow { from: b, .. }) => {
            assert_eq!((b.x, b.y), (a.x - 5.0, a.y - 3.0));
        }
        _ => unreachable!(),
    }
    assert_eq!(draft.undo_depth(), 3, "移动提交记一步，样式选择仍未记步");
    assert_eq!(
        draft.style().arrow_style,
        ArrowStyle::DoubleSolid,
        "几何调整不改当前样式"
    );
    assert!(draft.undo());
    assert_eq!(draft.snapshot(), before);

    // 从西侧把手向内收 10 物理像素：标注坐标随选区平移，样式保持不变。
    assert!(draft.begin_resize(ResizeHandle::West));
    let resized = draft
        .update_resize((15.0, 0.0), (220, 180), (1, 1))
        .unwrap();
    assert_eq!((resized.x, resized.width), (15, 140));
    assert!(draft.commit_resize());
    let narrowed = draft.snapshot();
    assert_eq!(
        arrow_style_of(&narrowed.annotations[0]),
        ArrowStyle::DoubleSolid
    );
    assert_eq!(
        arrow_style_of(&narrowed.annotations[1]),
        ArrowStyle::DoubleOpen
    );
    match (&before.annotations[1], &narrowed.annotations[1]) {
        (Annotation::Arrow { from: a, to: b, .. }, Annotation::Arrow { from: c, to: d, .. }) => {
            assert_eq!((c.x, c.y, d.x, d.y), (a.x - 10.0, a.y, b.x - 10.0, b.y));
        }
        _ => unreachable!(),
    }
    assert_eq!(draft.undo_depth(), 3, "调整选区记一步，选样式仍未记步");
    assert_eq!(draft.style().arrow_style, ArrowStyle::DoubleSolid);
    assert!(draft.undo());
    assert_eq!(draft.snapshot(), before);
}

#[test]
fn all_styles_render_distinct_filled_open_and_tapered_heads() {
    let base = solid_frame(240, 120, WHITE);
    let from = Point { x: 20.0, y: 60.0 };
    let to = Point { x: 220.0, y: 60.0 };
    let mut frames = Vec::new();
    for arrow_style in ArrowStyle::ALL {
        let annotation = arrow(from, to, arrow_style, SizeLevel::Small);
        let rendered = annotate::render(&base, std::slice::from_ref(&annotation)).unwrap();
        // 轴段中点五种都必须着色。
        assert_eq!(
            pixel(&rendered, 120, 60),
            RED,
            "{arrow_style:?} 轴段中点应为纯红"
        );
        // 小号宽 2px、头长 14：终点三角形内部 (210,58) 不在轴段或翼线上。
        let end_interior = pixel(&rendered, 210, 58);
        // 起点三角形内部 (29,58) 只有双向实心会填充。
        let start_interior = pixel(&rendered, 29, 58);
        // 起点上翼 (26,57) 只有带起点线头的样式着色。
        let start_wing = pixel(&rendered, 26, 57);
        match arrow_style {
            ArrowStyle::SingleSolid => {
                assert_eq!(end_interior, RED, "单向实心终点三角形应填充");
                assert_eq!(start_interior, WHITE, "单向实心起点无填充头");
                assert_eq!(start_wing, WHITE, "单向实心起点无翼线");
            }
            ArrowStyle::DoubleSolid => {
                assert_eq!(end_interior, RED);
                assert_eq!(start_interior, RED, "双向实心起点三角形应填充");
                assert_ne!(start_wing, WHITE, "双向实心起点翼线区域应着色");
            }
            ArrowStyle::SingleOpen => {
                assert_eq!(end_interior, WHITE, "单向开口终点头内部不填充");
                assert_eq!(start_interior, WHITE);
                assert_eq!(start_wing, WHITE, "单向开口起点无翼线");
            }
            ArrowStyle::DoubleOpen => {
                assert_eq!(end_interior, WHITE, "双向开口终点头内部不填充");
                assert_eq!(start_interior, WHITE, "双向开口起点头内部不填充");
                assert_ne!(start_wing, WHITE, "双向开口起点应有翼线");
            }
            ArrowStyle::TaperedSolid => {
                assert_eq!(end_interior, RED, "渐粗实心终点仍为填充三角形");
                assert_eq!(
                    start_interior, WHITE,
                    "渐粗尾端只有极细楔形，不是起点实心头"
                );
                assert_eq!(start_wing, WHITE, "渐粗尾端无起点线头");
            }
        }
        // 开口翼线在终点处真实着色：取上翼中心线上的像素。
        if arrow_style.is_open() {
            assert_ne!(
                pixel(&rendered, 213, 57),
                WHITE,
                "{arrow_style:?} 终点上翼应着色"
            );
        }
        assert_eq!(pixel(&rendered, 120, 100), WHITE, "远处背景不变");
        frames.push(rendered.rgba);
    }
    for i in 0..frames.len() {
        for j in i + 1..frames.len() {
            assert_ne!(
                frames[i],
                frames[j],
                "{:?} 与 {:?} 渲染应不同",
                ArrowStyle::ALL[i],
                ArrowStyle::ALL[j]
            );
        }
    }
}

#[test]
fn open_heads_leave_visible_gaps_at_every_stroke_size() {
    let base = solid_frame(240, 120, WHITE);
    let from = Point { x: 20.0, y: 60.0 };
    let to = Point { x: 220.0, y: 60.0 };
    // 探针位于倒钩与轴段之间：实心三角形填满这里，放大的开口头在这里留出背景。
    for (size, probe) in [
        (SizeLevel::Small, (210u32, 58u32)),
        (SizeLevel::Medium, (209, 57)),
        (SizeLevel::Large, (202, 55)),
    ] {
        let solid =
            annotate::render(&base, &[arrow(from, to, ArrowStyle::SingleSolid, size)]).unwrap();
        assert_eq!(
            pixel(&solid, probe.0, probe.1),
            RED,
            "{size:?} 实心三角形应填满探针"
        );
        let open =
            annotate::render(&base, &[arrow(from, to, ArrowStyle::SingleOpen, size)]).unwrap();
        assert_eq!(
            pixel(&open, probe.0, probe.1),
            WHITE,
            "{size:?} 开口头探针应露出背景，不能看似实心"
        );
        let double_open =
            annotate::render(&base, &[arrow(from, to, ArrowStyle::DoubleOpen, size)]).unwrap();
        let mirrored = (base.width - 1 - probe.0, probe.1);
        assert_eq!(
            pixel(&double_open, mirrored.0, mirrored.1),
            WHITE,
            "{size:?} 起点开口头同样应留空"
        );
    }
}

#[test]
fn tapered_arrow_starts_hairline_and_grows_toward_solid_head() {
    let base = solid_frame(360, 140, WHITE);
    let annotation = arrow(
        Point { x: 40.0, y: 70.0 },
        Point { x: 320.0, y: 70.0 },
        ArrowStyle::TaperedSolid,
        SizeLevel::Medium,
    );
    let rendered = annotate::render(&base, std::slice::from_ref(&annotation)).unwrap();
    let column = |x: u32| -> (usize, usize) {
        let mut changed = 0;
        let mut pure_red = 0;
        for y in 0..base.height {
            let p = pixel(&rendered, x, y);
            if p != WHITE {
                changed += 1;
            }
            if p == RED {
                pure_red += 1;
            }
        }
        (changed, pure_red)
    };
    let samples: Vec<_> = [70u32, 140, 220, 280].into_iter().map(column).collect();
    let thickness: Vec<_> = samples.iter().map(|(changed, _)| *changed).collect();
    assert!(
        thickness.windows(2).all(|pair| pair[0] <= pair[1]),
        "从左到右楔形厚度应单调增加：{thickness:?}"
    );
    assert!(
        thickness[3] >= thickness[0] + 4,
        "靠近实心头处应明显比尾端粗：{thickness:?}"
    );
    assert_eq!(
        samples[0].1, 0,
        "尾端发丝只有抗锯齿部分覆盖，不应出现整像素纯红"
    );
    assert!(
        samples[3].1 >= 4,
        "楔形靠头一端应有成片的纯红实体像素：{:?}",
        samples[3]
    );
    assert_eq!(pixel(&rendered, 312, 70), RED, "终点仍是填满的实心三角头");
    assert_eq!(pixel(&rendered, 330, 70), WHITE, "箭头尖端之外保持背景");
}

// 改动前的单向实心绘制逻辑，作为逐像素回归参考。
fn legacy_single_solid_render(
    base: &Frame,
    from: Point,
    to: Point,
    rgba: [u8; 4],
    stroke_width: f32,
) -> Vec<u8> {
    let mut pixmap = Pixmap::from_vec(
        base.rgba.clone(),
        IntSize::from_wh(base.width, base.height).unwrap(),
    )
    .unwrap();
    let color = SkColor::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let length = (dx * dx + dy * dy).sqrt();
    if length < 1.0 {
        return pixmap.data().to_vec();
    }
    let dir = (dx / length, dy / length);
    let head_len = (stroke_width * 4.0).max(14.0).min(length * 0.6);
    let head_half = head_len * 0.5;
    let base_x = to.x - dir.0 * head_len;
    let base_y = to.y - dir.1 * head_len;
    let mut line = PathBuilder::new();
    line.move_to(from.x, from.y);
    line.line_to(base_x + dir.0 * 1.0, base_y + dir.1 * 1.0);
    if let Some(path) = line.finish() {
        pixmap.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: stroke_width,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    let perp = (-dir.1, dir.0);
    let left = (base_x + perp.0 * head_half, base_y + perp.1 * head_half);
    let right = (base_x - perp.0 * head_half, base_y - perp.1 * head_half);
    let mut head = PathBuilder::new();
    head.move_to(to.x, to.y);
    head.line_to(left.0, left.1);
    head.line_to(right.0, right.1);
    head.close();
    if let Some(path) = head.finish() {
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    pixmap.data().to_vec()
}

#[test]
fn single_solid_is_pixel_identical_to_pre_refactor_renderer() {
    let base = solid_frame(260, 180, WHITE);
    let cases = [
        (
            Point { x: 20.0, y: 60.0 },
            Point { x: 220.0, y: 60.0 },
            SizeLevel::Small,
        ),
        (
            Point { x: 30.0, y: 30.0 },
            Point { x: 210.0, y: 150.0 },
            SizeLevel::Medium,
        ),
        (
            Point { x: 230.0, y: 140.0 },
            Point { x: 40.0, y: 30.0 },
            SizeLevel::Large,
        ),
        (
            Point { x: 100.0, y: 90.0 },
            Point { x: 108.0, y: 94.0 },
            SizeLevel::Large,
        ),
    ];
    for (from, to, size) in cases {
        let annotation = arrow(from, to, ArrowStyle::SingleSolid, size);
        let rendered = annotate::render(&base, &[annotation]).unwrap();
        let legacy = legacy_single_solid_render(&base, from, to, RED, size.stroke_width());
        assert_eq!(
            rendered.rgba, legacy,
            "单实 {from:?}->{to:?} {size:?} 应与旧渲染逐像素一致"
        );
    }
}

#[test]
fn all_styles_handle_short_diagonal_and_reverse_arrows_within_bounds() {
    let base = solid_frame(220, 180, WHITE);
    let cases = [
        (Point { x: 60.0, y: 100.0 }, Point { x: 65.0, y: 102.0 }),
        (Point { x: 160.0, y: 120.0 }, Point { x: 50.0, y: 40.0 }),
        (Point { x: 200.0, y: 30.0 }, Point { x: 110.0, y: 30.0 }),
    ];
    for arrow_style in ArrowStyle::ALL {
        for size in [SizeLevel::Small, SizeLevel::Medium, SizeLevel::Large] {
            for (from, to) in cases {
                let annotation = arrow(from, to, arrow_style, size);
                let (bx, by, bw, bh) = annotation.bounds();
                let rendered = annotate::render(&base, std::slice::from_ref(&annotation)).unwrap();
                let mut changed = 0usize;
                for y in 0..base.height {
                    for x in 0..base.width {
                        if pixel(&rendered, x, y) == WHITE {
                            continue;
                        }
                        changed += 1;
                        let px = x as f32;
                        let py = y as f32;
                        assert!(
                            px >= bx - 1.0
                                && px <= bx + bw + 1.0
                                && py >= by - 1.0
                                && py <= by + bh + 1.0,
                            "{arrow_style:?} {size:?} 像素 ({x},{y}) 超出包围盒 ({bx},{by},{bw},{bh})"
                        );
                    }
                }
                assert!(
                    changed > 0,
                    "{arrow_style:?} {size:?} {from:?}->{to:?} 应有可见像素"
                );
            }
        }
    }
}

#[test]
fn hit_testing_covers_shaft_filled_heads_open_wings_and_both_ends() {
    let from = Point { x: 20.0, y: 60.0 };
    let to = Point { x: 220.0, y: 60.0 };
    for arrow_style in ArrowStyle::ALL {
        let annotation = arrow(from, to, arrow_style, SizeLevel::Medium);
        assert!(
            ToolKind::Arrow.hit_test(&annotation, Point { x: 120.0, y: 60.0 }),
            "{arrow_style:?} 轴段可命中"
        );
        assert!(
            ToolKind::Arrow.hit_test(&annotation, Point { x: 207.0, y: 54.0 }),
            "{arrow_style:?} 终点线头区域可命中"
        );
        assert!(
            !ToolKind::Arrow.hit_test(&annotation, Point { x: 120.0, y: 100.0 }),
            "{arrow_style:?} 远处不命中"
        );
        assert!(
            !ToolKind::Arrow.hit_test(&annotation, Point { x: 220.0, y: 95.0 }),
            "{arrow_style:?} 尖端外侧不命中"
        );
    }
    let single_solid = arrow(from, to, ArrowStyle::SingleSolid, SizeLevel::Medium);
    let double_solid = arrow(from, to, ArrowStyle::DoubleSolid, SizeLevel::Medium);
    let single_open = arrow(from, to, ArrowStyle::SingleOpen, SizeLevel::Medium);
    let double_open = arrow(from, to, ArrowStyle::DoubleOpen, SizeLevel::Medium);
    // 起点三角形内、离轴心线超过 4px 容差的点只有双向实心命中。
    assert!(ToolKind::Arrow.hit_test(&double_solid, Point { x: 34.0, y: 55.0 }));
    assert!(!ToolKind::Arrow.hit_test(&single_solid, Point { x: 34.0, y: 55.0 }));
    // 起点翼线外侧但不在轴心线容差内：只有双向开口带这条翼线。
    let start_wing = Point { x: 35.0, y: 52.5 };
    assert!(ToolKind::Arrow.hit_test(&double_open, start_wing));
    assert!(!ToolKind::Arrow.hit_test(&single_open, start_wing));
    // 终点翼线外侧点：单向开口靠翼线命中，而不是靠轴心线。
    let end_wing = Point { x: 205.0, y: 52.5 };
    assert!(ToolKind::Arrow.hit_test(&single_open, end_wing));
    assert!(ToolKind::Arrow.hit_test(&double_open, end_wing));
    // 非箭头工具与箭头互不命中。
    assert!(!ToolKind::Rect.hit_test(&double_open, Point { x: 120.0, y: 60.0 }));
}

#[test]
fn render_in_region_session_compose_and_png_roundtrip_agree_for_all_styles() {
    let frozen = solid_frame(240, 170, [245, 245, 245, 255]);
    let region = Region {
        x: 30,
        y: 20,
        width: 180,
        height: 110,
    };
    let base = frozen.crop(&region).unwrap();
    let dir = std::env::temp_dir().join("litecapper-arrow-export-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("应能创建箭头导出测试目录");
    let target = export::png::PngTarget::with_dir(dir);
    for arrow_style in ArrowStyle::ALL {
        let annotation = arrow(
            Point { x: 12.0, y: 25.0 },
            Point { x: 150.0, y: 80.0 },
            arrow_style,
            SizeLevel::Medium,
        );
        let direct = annotate::render(&base, std::slice::from_ref(&annotation)).unwrap();
        let in_region =
            render_in_region(&frozen, region, std::slice::from_ref(&annotation)).unwrap();
        assert_eq!(
            in_region.rgba, direct.rgba,
            "{arrow_style:?} 区域合成应等于裁剪底图上直接渲染"
        );
        let mut session = AnnotationSession::open(base.clone());
        session.set_tool(ToolKind::Arrow);
        session.set_arrow_style(arrow_style);
        assert!(session.add_drag(Point { x: 12.0, y: 25.0 }, Point { x: 150.0, y: 80.0 }));
        let composed = session.compose().unwrap();
        assert_eq!(
            composed.rgba, direct.rgba,
            "{arrow_style:?} 会话合成应与渲染一致"
        );
        let outcome = target.export(&composed).expect("箭头合成帧应可导出 PNG");
        let decoded = image::open(std::path::PathBuf::from(&outcome.detail)).expect("PNG 应可解码");
        assert_eq!(decoded.dimensions(), (base.width, base.height));
        let decoded = decoded.to_rgba8();
        assert_eq!(
            decoded.as_raw(),
            &composed.rgba,
            "{arrow_style:?} PNG 往返应逐字节一致"
        );
        // 撤销后合成恢复底图，当前样式仍保留供下一条箭头使用。
        assert!(session.undo());
        assert_eq!(session.compose().unwrap().rgba, base.rgba);
        assert_eq!(session.style().arrow_style, arrow_style);
    }
}

#[test]
fn custom_extreme_widths_keep_arrow_geometry_valid_and_inside_bounds() {
    let base = solid_frame(220, 160, [255, 255, 255, 255]);
    for width in [1.0f32, 24.0] {
        for arrow_style in ArrowStyle::ALL {
            for (from, to) in [
                (Point { x: 30.0, y: 80.0 }, Point { x: 190.0, y: 80.0 }),
                (Point { x: 60.0, y: 100.0 }, Point { x: 65.0, y: 102.0 }),
            ] {
                let annotation = Annotation::arrow_from_drag_with_style(
                    from,
                    to,
                    AnnotationStyle {
                        custom_stroke_width: Some(width),
                        arrow_style,
                        ..AnnotationStyle::default()
                    },
                )
                .unwrap();
                let (bx, by, bw, bh) = annotation.bounds();
                let rendered = annotate::render(&base, std::slice::from_ref(&annotation)).unwrap();
                let mut changed = 0usize;
                for y in 0..rendered.height {
                    for x in 0..rendered.width {
                        if pixel(&rendered, x, y) == pixel(&base, x, y) {
                            continue;
                        }
                        changed += 1;
                        let (px, py) = (x as f32, y as f32);
                        assert!(
                            px >= bx - 1.0
                                && px <= bx + bw + 1.0
                                && py >= by - 1.0
                                && py <= by + bh + 1.0,
                            "{arrow_style:?} 宽度 {width} 像素 ({x},{y}) 超出包围盒 ({bx},{by},{bw},{bh})"
                        );
                    }
                }
                assert!(changed > 0, "{arrow_style:?} 宽度 {width} 应有可见像素");
            }
        }
    }
}
