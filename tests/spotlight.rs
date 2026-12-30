// 聚光灯测试：三档强度、硬边像素效果、绘制顺序、叠加、历史、选区锚定与输出。

use image::GenericImageView;
use litecapper::annotate::{
    self, Annotation, AnnotationStyle, Color, Point, SizeLevel, ToolKind, render_in_region,
};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::capture_workspace::RegionDraft;
use litecapper::capture::Frame;
use litecapper::export::{self, ExportTarget};
use litecapper::region::{Region, ResizeHandle, Selection};

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 59, 48, 255];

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

fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn style(size: SizeLevel, color: Color) -> AnnotationStyle {
    AnnotationStyle {
        color,
        size,
        arrow_style: annotate::ArrowStyle::SingleSolid,
        ..AnnotationStyle::default()
    }
}

fn spotlight(x: f32, y: f32, width: f32, height: f32, dim: u8) -> Annotation {
    Annotation::Spotlight {
        x,
        y,
        width,
        height,
        dim,
    }
}

fn spotlight_fields(annotation: &Annotation) -> (f32, f32, f32, f32, u8) {
    match annotation {
        Annotation::Spotlight {
            x,
            y,
            width,
            height,
            dim,
        } => (*x, *y, *width, *height, *dim),
        other => panic!("应为聚光灯，实际为 {other:?}"),
    }
}

fn render_spotlights(base: &Frame, annotations: &[Annotation]) -> Frame {
    annotate::render(base, annotations).expect("聚光灯渲染应成功")
}

#[test]
fn strengths_and_drag_construction_are_deterministic() {
    assert_eq!(SizeLevel::Small.spotlight_dim(), 80);
    assert_eq!(SizeLevel::Medium.spotlight_dim(), 128);
    assert_eq!(SizeLevel::Large.spotlight_dim(), 192);

    let default = Annotation::spotlight_from_drag(point(80.0, 60.0), point(20.0, 10.0)).unwrap();
    assert_eq!(
        spotlight_fields(&default),
        (20.0, 10.0, 60.0, 50.0, 128),
        "反向拖动归一化且默认中档"
    );

    let blue = Color::rgb(10, 132, 255);
    for (size, expected) in [
        (SizeLevel::Small, 80),
        (SizeLevel::Medium, 128),
        (SizeLevel::Large, 192),
    ] {
        let a = Annotation::spotlight_from_drag_with_style(
            point(10.0, 20.0),
            point(70.0, 55.0),
            style(size, blue),
        )
        .unwrap();
        let b = Annotation::spotlight_from_drag_with_style(
            point(10.0, 20.0),
            point(70.0, 55.0),
            style(size, RED.into_color()),
        )
        .unwrap();
        assert_eq!(spotlight_fields(&a), (10.0, 20.0, 60.0, 35.0, expected));
        assert_eq!(a, b, "聚光灯不读取颜色");
    }
    assert!(Annotation::spotlight_from_drag(point(10.0, 10.0), point(10.0, 50.0)).is_none());
    assert!(Annotation::spotlight_from_drag(point(10.0, 10.0), point(50.0, 10.0)).is_none());
    assert!(Annotation::spotlight_from_drag(point(10.0, 10.0), point(10.0, 10.0)).is_none());
}

trait RgbColor {
    fn into_color(self) -> Color;
}
impl RgbColor for [u8; 4] {
    fn into_color(self) -> Color {
        Color::rgb(self[0], self[1], self[2])
    }
}

#[test]
fn tool_registry_builds_and_hits_only_inside_bright_rectangle() {
    assert_eq!(ToolKind::from_index(11), Some(ToolKind::Spotlight));
    assert_eq!(ToolKind::from_index(12), None);
    assert_eq!(ToolKind::Spotlight.id(), "spotlight");
    assert_eq!(ToolKind::Spotlight.name(), "聚光灯");
    let tools = annotate::tools::all_tools();
    assert_eq!(tools.len(), 11);
    assert!(tools.contains(&ToolKind::Spotlight));

    let built = ToolKind::Spotlight
        .build_from_drag_with_style(
            point(20.0, 15.0),
            point(90.0, 65.0),
            style(SizeLevel::Large, RED.into_color()),
        )
        .unwrap();
    assert_eq!(spotlight_fields(&built), (20.0, 15.0, 70.0, 50.0, 192));
    assert!(
        ToolKind::Spotlight
            .build_from_drag(point(20.0, 15.0), point(20.0, 65.0))
            .is_none()
    );
    assert!(ToolKind::Spotlight.hit_test(&built, point(20.0, 15.0)));
    assert!(ToolKind::Spotlight.hit_test(&built, point(89.0, 64.0)));
    assert!(
        !ToolKind::Spotlight.hit_test(&built, point(10.0, 30.0)),
        "压暗区不属于高亮命中矩形"
    );
    assert!(!ToolKind::Spotlight.hit_test(&built, point(95.0, 30.0)));
    assert!(
        !ToolKind::Rect.hit_test(&built, point(50.0, 30.0)),
        "其他工具不能命中聚光灯"
    );
    assert_eq!(
        annotate::tools::hit_test_any(&[built], point(50.0, 30.0)),
        Some(0)
    );
}

#[test]
fn outside_is_dimmed_by_exact_strength_and_inside_is_unchanged() {
    let base = solid_frame(120, 80, WHITE);
    for (size, expected) in [
        (SizeLevel::Small, 175u8),
        (SizeLevel::Medium, 127),
        (SizeLevel::Large, 63),
    ] {
        let a = Annotation::spotlight_from_drag_with_style(
            point(20.0, 15.0),
            point(70.0, 55.0),
            style(size, RED.into_color()),
        )
        .unwrap();
        let rendered = render_spotlights(&base, &[a]);
        for (x, y) in [(20, 15), (69, 15), (20, 54), (69, 54), (45, 35)] {
            assert_eq!(
                pixel(&rendered, x, y),
                WHITE,
                "{size:?} 亮区 ({x},{y}) 必须逐字节不变"
            );
        }
        for (x, y) in [(0, 0), (19, 15), (70, 15), (20, 14), (20, 55), (119, 79)] {
            assert_eq!(
                pixel(&rendered, x, y),
                [expected, expected, expected, 255],
                "{size:?} 暗区 ({x},{y})"
            );
        }
    }
}

#[test]
fn hard_edge_snaps_outward_and_handles_invalid_or_outside_regions() {
    let base = solid_frame(120, 80, WHITE);
    let fractional = render_spotlights(&base, &[spotlight(20.4, 15.6, 30.2, 20.1, 128)]);
    // 高亮像素为 x=20..50、y=15..35（向外取整）。
    for (x, y) in [(20, 15), (50, 15), (20, 35), (50, 35)] {
        assert_eq!(
            pixel(&fractional, x, y),
            WHITE,
            "({x},{y}) 在向外取整的亮区"
        );
    }
    for (x, y) in [(19, 15), (51, 15), (20, 14), (20, 36)] {
        assert_eq!(
            pixel(&fractional, x, y),
            [127, 127, 127, 255],
            "({x},{y}) 紧邻硬边外应压暗"
        );
    }

    for invalid in [
        spotlight(20.0, 15.0, 40.0, 30.0, 0),
        spotlight(20.0, 15.0, 0.0, 30.0, 128),
        spotlight(20.0, 15.0, 40.0, -1.0, 128),
        spotlight(f32::NAN, 15.0, 40.0, 30.0, 128),
        spotlight(20.0, 15.0, f32::INFINITY, 30.0, 128),
    ] {
        let rendered = render_spotlights(&base, std::slice::from_ref(&invalid));
        assert_eq!(rendered.rgba, base.rgba, "无效聚光灯 {invalid:?} 应无操作");
    }

    let outside = render_spotlights(&base, &[spotlight(200.0, 15.0, 40.0, 30.0, 128)]);
    assert_eq!(pixel(&outside, 0, 0), [127, 127, 127, 255]);
    assert_eq!(
        pixel(&outside, 119, 79),
        [127, 127, 127, 255],
        "合法矩形完全在画布外时整幅压暗"
    );

    let cover = render_spotlights(&base, &[spotlight(-10.0, -5.0, 200.0, 200.0, 192)]);
    assert_eq!(cover.rgba, base.rgba, "覆盖整幅时没有像素需要压暗");

    let clipped = render_spotlights(&base, &[spotlight(-10.0, -10.0, 30.0, 30.0, 128)]);
    assert_eq!(pixel(&clipped, 0, 0), WHITE);
    assert_eq!(pixel(&clipped, 19, 19), WHITE);
    assert_eq!(pixel(&clipped, 20, 0), [127, 127, 127, 255]);
    assert_eq!(pixel(&clipped, 0, 20), [127, 127, 127, 255]);
}

#[test]
fn color_channels_scale_and_transparency_alpha_is_preserved() {
    let colored = solid_frame(60, 50, [200, 100, 50, 255]);
    let rendered = render_spotlights(&colored, &[spotlight(15.0, 10.0, 30.0, 30.0, 80)]);
    assert_eq!(
        pixel(&rendered, 20, 15),
        [200, 100, 50, 255],
        "亮区颜色不变"
    );
    assert_eq!(
        pixel(&rendered, 2, 2),
        [137, 69, 34, 255],
        "弱档按 175/255 缩放 RGB"
    );

    let translucent = solid_frame(60, 50, [200, 100, 50, 128]);
    let baseline = render_spotlights(&translucent, &[spotlight(0.0, 0.0, 1.0, 1.0, 0)]);
    let dimmed = render_spotlights(&translucent, &[spotlight(15.0, 10.0, 30.0, 30.0, 128)]);
    assert_eq!(
        pixel(&dimmed, 20, 15),
        pixel(&baseline, 20, 15),
        "亮区与未压暗基线一致"
    );
    let before = pixel(&baseline, 2, 2);
    let after = pixel(&dimmed, 2, 2);
    assert_eq!(after[3], before[3], "压暗不改变 alpha");
    assert_eq!(after[3], 128);
    for channel in 0..3 {
        assert!(
            after[channel] < before[channel],
            "暗区第 {channel} 通道应变暗"
        );
    }
}

#[test]
fn spotlight_dims_only_previously_drawn_annotations_and_later_ones_stay_bright() {
    let base = solid_frame(220, 100, WHITE);
    let red = RED.into_color();
    let early = Annotation::rect_from_drag_with_style(
        point(10.0, 20.0),
        point(50.0, 60.0),
        style(SizeLevel::Medium, red),
    )
    .unwrap();
    let spot = spotlight(80.0, 20.0, 40.0, 60.0, 128);
    let late = Annotation::rect_from_drag_with_style(
        point(140.0, 20.0),
        point(180.0, 60.0),
        style(SizeLevel::Medium, red),
    )
    .unwrap();
    let rendered = render_spotlights(&base, &[early.clone(), spot.clone(), late.clone()]);
    assert_eq!(
        pixel(&rendered, 30, 22),
        [127, 29, 24, 255],
        "先画的红色矩形在暗区被压暗"
    );
    assert_eq!(
        pixel(&rendered, 160, 22),
        RED,
        "后画的红色矩形在暗区保持原色"
    );
    assert_eq!(pixel(&rendered, 100, 30), WHITE, "聚光灯高亮区底图保持白色");

    let reversed = render_spotlights(&base, &[late, spot, early]);
    assert_eq!(
        pixel(&reversed, 30, 22),
        RED,
        "交换顺序后先画的矩形不再被压暗"
    );
    assert_eq!(
        pixel(&reversed, 160, 22),
        [127, 29, 24, 255],
        "后画的矩形改由聚光灯压暗"
    );
    assert_ne!(rendered.rgba, reversed.rgba);
}

#[test]
fn multiple_spotlights_stack_outside_and_overlap_stays_bright() {
    let base = solid_frame(180, 80, WHITE);
    let first = spotlight(20.0, 10.0, 50.0, 60.0, 80);
    let second = spotlight(60.0, 10.0, 50.0, 60.0, 80);
    let rendered = render_spotlights(&base, &[first, second]);
    assert_eq!(pixel(&rendered, 65, 30), WHITE, "两个亮区重叠处保持原图");
    assert_eq!(
        pixel(&rendered, 50, 30),
        [175, 175, 175, 255],
        "只在第一个亮区，被第二个压暗一次"
    );
    assert_eq!(
        pixel(&rendered, 90, 30),
        [175, 175, 175, 255],
        "只在第二个亮区，被第一个压暗一次"
    );
    assert_eq!(
        pixel(&rendered, 75, 30),
        [175, 175, 175, 255],
        "只在第二个亮区内，被第一个压暗一次"
    );
    assert_eq!(
        pixel(&rendered, 10, 30),
        [120, 120, 120, 255],
        "两个亮区之外叠加压暗两次"
    );

    let stronger = render_spotlights(
        &base,
        &[
            spotlight(20.0, 10.0, 50.0, 60.0, 192),
            spotlight(60.0, 10.0, 50.0, 60.0, 192),
        ],
    );
    assert_eq!(pixel(&stronger, 65, 30), WHITE);
    assert_eq!(pixel(&stronger, 50, 30), [63, 63, 63, 255]);
    assert_eq!(
        pixel(&stronger, 10, 30),
        [16, 16, 16, 255],
        "强档叠加两次后仍非纯黑"
    );
}

#[test]
fn session_stores_strength_per_spotlight_and_history_restores_it() {
    let base = solid_frame(160, 120, WHITE);
    let mut session = AnnotationSession::open(base);
    session.set_tool(ToolKind::Spotlight);
    assert_eq!(session.style().size, SizeLevel::Medium);
    assert!(session.add_drag(point(20.0, 20.0), point(80.0, 70.0)));
    assert_eq!(
        spotlight_fields(&session.annotations()[0]),
        (20.0, 20.0, 60.0, 50.0, 128)
    );
    session.set_size(SizeLevel::Large);
    session.set_color(Color::rgb(10, 132, 255));
    assert_eq!(
        spotlight_fields(&session.annotations()[0]).4,
        128,
        "改档位和颜色不改已有聚光灯"
    );
    assert!(session.add_drag(point(90.0, 30.0), point(140.0, 90.0)));
    assert_eq!(spotlight_fields(&session.annotations()[1]).4, 192);
    assert!(session.undo());
    assert_eq!(session.annotations().len(), 1);
    assert_eq!(spotlight_fields(&session.annotations()[0]).4, 128);
    assert_eq!(session.style().size, SizeLevel::Large, "撤销不改当前档位");
    assert!(session.redo());
    assert_eq!(
        spotlight_fields(&session.annotations()[1]),
        (90.0, 30.0, 50.0, 60.0, 192)
    );
    assert_eq!(session.select_at(point(40.0, 40.0)), Some(0));
    assert!(session.delete_selected());
    assert_eq!(session.annotations().len(), 1);
    assert_eq!(spotlight_fields(&session.annotations()[0]).4, 192);
    assert!(session.undo());
    assert_eq!(session.annotations().len(), 2);
    assert_eq!(spotlight_fields(&session.annotations()[0]).4, 128);
    session.set_size(SizeLevel::Small);
    assert!(session.add_drag(point(20.0, 90.0), point(60.0, 110.0)));
    assert_eq!(spotlight_fields(&session.annotations()[2]).4, 80);
    assert_eq!(session.style().size, SizeLevel::Small);
}

#[test]
fn draft_move_and_resize_keep_absolute_spotlight_regions_and_strengths() {
    let frozen = solid_frame(240, 180, WHITE);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 20.0,
            y: 20.0,
            width: 150.0,
            height: 110.0,
        },
        1.0,
    )
    .unwrap();
    draft.set_tool(ToolKind::Spotlight);
    assert!(draft.add_drag(point(30.0, 20.0), point(90.0, 60.0)));
    draft.set_size(SizeLevel::Small);
    assert!(draft.add_drag(point(100.0, 70.0), point(140.0, 100.0)));
    let before = draft.snapshot();
    assert_eq!(
        spotlight_fields(&before.annotations[0]),
        (30.0, 20.0, 60.0, 40.0, 128)
    );
    assert_eq!(
        spotlight_fields(&before.annotations[1]),
        (100.0, 70.0, 40.0, 30.0, 80)
    );
    let original = draft.compose().unwrap();

    assert!(draft.begin_move((20.0, 20.0)));
    assert!(draft.update_move((25.0, 23.0), (240, 180)).is_some());
    assert!(draft.commit_move());
    let moved = draft.snapshot();
    assert_eq!((moved.region.x, moved.region.y), (25, 23));
    assert_eq!(
        spotlight_fields(&moved.annotations[0]),
        (25.0, 17.0, 60.0, 40.0, 128)
    );
    assert_eq!(
        spotlight_fields(&moved.annotations[1]),
        (95.0, 67.0, 40.0, 30.0, 80)
    );
    let moved_frame = draft.compose().unwrap();
    // 选区整体平移只改变裁剪窗口，同一绝对坐标的像素值保持一致。
    for y in 0..100u32 {
        for x in 0..130u32 {
            assert_eq!(
                pixel(&moved_frame, x, y),
                pixel(&original, x + 5, y + 3),
                "平移后 ({x},{y}) 应对应原图 ({},{})",
                x + 5,
                y + 3
            );
        }
    }

    assert!(draft.begin_resize(ResizeHandle::West));
    let narrowed = draft
        .update_resize((35.0, 0.0), (240, 180), (1, 1))
        .unwrap();
    assert_eq!((narrowed.x, narrowed.width), (35, 140));
    assert!(draft.commit_resize());
    let resized = draft.snapshot();
    assert_eq!(
        spotlight_fields(&resized.annotations[0]),
        (15.0, 17.0, 60.0, 40.0, 128)
    );
    assert_eq!(
        spotlight_fields(&resized.annotations[1]),
        (85.0, 67.0, 40.0, 30.0, 80)
    );
    assert_eq!(
        draft.style().size,
        SizeLevel::Small,
        "几何调整不改当前强度档"
    );
    let resized_frame = draft.compose().unwrap();
    for y in 0..100u32 {
        for x in 0..120u32 {
            assert_eq!(
                pixel(&resized_frame, x, y),
                pixel(&moved_frame, x + 10, y),
                "收窄左边后仍锚定原屏幕像素"
            );
        }
    }
    assert!(draft.undo());
    assert_eq!(draft.snapshot(), moved);
    assert!(draft.undo());
    assert_eq!(draft.snapshot(), before);
}

#[test]
fn region_render_session_compose_and_png_roundtrip_include_spotlight() {
    let frozen = solid_frame(240, 170, [245, 245, 245, 255]);
    let region = Region {
        x: 30,
        y: 20,
        width: 180,
        height: 110,
    };
    let base = frozen.crop(&region).unwrap();
    let dir = std::env::temp_dir().join("litecapper-spotlight-export-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("应能创建聚光灯导出测试目录");
    let target = export::png::PngTarget::with_dir(dir);
    for (size, expected_dim, outside_grey) in [
        (SizeLevel::Small, 80u8, 168u8),
        (SizeLevel::Medium, 128, 122),
        (SizeLevel::Large, 192, 61),
    ] {
        let a = Annotation::spotlight_from_drag_with_style(
            point(50.0, 30.0),
            point(110.0, 75.0),
            style(size, RED.into_color()),
        )
        .unwrap();
        assert_eq!(spotlight_fields(&a), (50.0, 30.0, 60.0, 45.0, expected_dim));
        let direct = render_spotlights(&base, std::slice::from_ref(&a));
        let in_region = render_in_region(&frozen, region, std::slice::from_ref(&a)).unwrap();
        assert_eq!(
            in_region.rgba, direct.rgba,
            "{size:?} 区域合成应等于裁剪底图上直接渲染"
        );

        let mut session = AnnotationSession::open(base.clone());
        session.set_tool(ToolKind::Spotlight);
        session.set_size(size);
        assert!(session.add_drag(point(50.0, 30.0), point(110.0, 75.0)));
        let composed = session.compose().unwrap();
        assert_eq!(composed.rgba, direct.rgba, "{size:?} 会话合成应与渲染一致");
        let outcome = target.export(&composed).expect("聚光灯合成帧应可导出 PNG");
        let decoded = image::open(std::path::PathBuf::from(&outcome.detail)).expect("PNG 应可解码");
        assert_eq!(decoded.dimensions(), (base.width, base.height));
        assert_eq!(
            decoded.to_rgba8().as_raw(),
            &composed.rgba,
            "{size:?} PNG 往返应逐字节一致"
        );
        assert_eq!(
            pixel(&composed, 20, 20),
            [outside_grey, outside_grey, outside_grey, 255],
            "聚光灯外但仍在选区内应被压暗"
        );
        assert_eq!(
            pixel(&composed, 80, 50),
            [245, 245, 245, 255],
            "聚光灯高亮区内保持底色"
        );
        assert!(session.undo());
        assert_eq!(session.compose().unwrap().rgba, base.rgba, "撤销后恢复底图");
    }
}

#[test]
fn session_live_preview_dims_three_strengths_without_committing_or_using_undo() {
    let base = solid_frame(160, 110, WHITE);
    for (size, expected_dim, outside_grey) in [
        (SizeLevel::Small, 80u8, 175u8),
        (SizeLevel::Medium, 128, 127),
        (SizeLevel::Large, 192, 63),
    ] {
        let mut session = AnnotationSession::open(base.clone());
        session.set_tool(ToolKind::Spotlight);
        session.set_size(size);
        assert_eq!(session.drag_preview(), None);
        assert_eq!(
            session.compose_preview().unwrap().rgba,
            base.rgba,
            "未拖动时预览就是底图"
        );

        assert!(
            session.set_drag_preview(point(20.0, 10.0), point(90.0, 65.0)),
            "{size:?} 首次候选改变预览"
        );
        assert!(
            !session.set_drag_preview(point(20.0, 10.0), point(90.0, 65.0)),
            "相同手势不重复触发渲染"
        );
        let candidate = session.drag_preview().cloned().expect("拖动中有候选");
        assert_eq!(
            spotlight_fields(&candidate),
            (20.0, 10.0, 70.0, 55.0, expected_dim)
        );
        assert!(
            session.annotations().is_empty(),
            "{size:?} 预览不进入已提交标注列表"
        );
        assert!(
            !session.can_undo() && !session.can_redo(),
            "{size:?} 预览不写历史"
        );

        let preview = session.compose_preview().unwrap();
        assert_eq!(
            pixel(&preview, 0, 0),
            [outside_grey, outside_grey, outside_grey, 255],
            "{size:?} 拖动时高亮区外立即压暗"
        );
        assert_eq!(
            pixel(&preview, 25, 20),
            WHITE,
            "{size:?} 拖动时高亮区内保持底色"
        );
        assert_eq!(
            pixel(&preview, 89, 64),
            WHITE,
            "{size:?} 高亮区右下内侧不变"
        );
        assert_eq!(
            pixel(&preview, 90, 64),
            [outside_grey, outside_grey, outside_grey, 255],
            "{size:?} 松手前的硬边与正式渲染一致"
        );
        assert_eq!(
            preview.rgba,
            render_spotlights(&base, std::slice::from_ref(&candidate)).rgba
        );
        assert_eq!(session.annotations().len(), 0);
        assert_eq!(
            session.compose().unwrap().rgba,
            base.rgba,
            "{size:?} 正式合成不包含未提交候选"
        );

        assert!(
            session.set_drag_preview(point(30.0, 20.0), point(100.0, 70.0)),
            "拉大并移动候选应触发更新"
        );
        let grown = session.drag_preview().cloned().unwrap();
        assert_eq!(
            spotlight_fields(&grown),
            (30.0, 20.0, 70.0, 50.0, expected_dim)
        );
        let moved_preview = session.compose_preview().unwrap();
        assert_eq!(
            pixel(&moved_preview, 25, 25),
            [outside_grey, outside_grey, outside_grey, 255],
            "{size:?} 旧亮区内离开新手势后应压暗"
        );
        assert_eq!(
            pixel(&moved_preview, 35, 25),
            WHITE,
            "{size:?} 候选移动到新位置后亮区跟随"
        );
        assert_eq!(
            pixel(&moved_preview, 90, 60),
            WHITE,
            "{size:?} 拉大的高亮区新增范围保持原图"
        );
        assert_eq!(
            moved_preview.rgba,
            render_spotlights(&base, std::slice::from_ref(&grown)).rgba
        );

        // 反向拖回起点、退化成零宽时丢弃候选，预览恢复底图，也不记历史。
        assert!(session.set_drag_preview(point(30.0, 20.0), point(30.0, 70.0)));
        assert_eq!(session.drag_preview(), None);
        assert_eq!(session.compose_preview().unwrap().rgba, base.rgba);
        assert!(
            !session.set_drag_preview(point(30.0, 20.0), point(30.0, 70.0)),
            "无效手势保持无候选"
        );
        assert!(!session.can_undo());
    }
}

#[test]
fn live_preview_obeys_draw_order_and_release_commits_one_history_step() {
    let base = solid_frame(220, 100, WHITE);
    let red = RED.into_color();
    let mut session = AnnotationSession::open(base.clone());
    session.set_color(red);
    session.set_size(SizeLevel::Medium);
    assert!(session.add_drag(point(10.0, 20.0), point(50.0, 60.0)));
    let early = session.annotations()[0].clone();
    session.set_tool(ToolKind::Spotlight);

    assert!(session.set_drag_preview(point(80.0, 20.0), point(120.0, 80.0)));
    let candidate = session.drag_preview().cloned().unwrap();
    assert_eq!(
        session.annotations(),
        std::slice::from_ref(&early),
        "预览期间正式列表仍只有先画的矩形"
    );
    assert_eq!(
        session.preview_annotations(),
        vec![early.clone(), candidate.clone()],
        "预览把候选追加在已提交内容之后"
    );
    let preview = session.compose_preview().unwrap();
    assert_eq!(
        pixel(&preview, 30, 22),
        [127, 29, 24, 255],
        "拖动时高亮区外先画的红色矩形已被压暗"
    );
    assert_eq!(
        pixel(&preview, 190, 90),
        [127, 127, 127, 255],
        "拖动时高亮区外底图已被压暗"
    );
    assert_eq!(pixel(&preview, 100, 30), WHITE, "拖动时亮区保持底色");
    let settled = session.compose().unwrap();
    assert_eq!(
        pixel(&settled, 30, 22),
        RED,
        "正式输出尚未包含未松手的聚光灯"
    );
    assert_eq!(pixel(&settled, 190, 90), WHITE);

    assert!(session.add_drag(point(80.0, 20.0), point(120.0, 80.0)));
    assert_eq!(session.drag_preview(), None, "松手提交后候选转为正式标注");
    assert_eq!(session.annotations().len(), 2);
    assert_eq!(session.annotations()[1], candidate);
    assert_eq!(
        session.compose().unwrap().rgba,
        preview.rgba,
        "提交后的正式合成与最后一帧拖动预览一致"
    );

    session.set_tool(ToolKind::Rect);
    session.set_color(red);
    assert!(session.add_drag(point(140.0, 20.0), point(180.0, 60.0)));
    let final_frame = session.compose().unwrap();
    assert_eq!(
        pixel(&final_frame, 160, 22),
        RED,
        "提交之后新画的红色矩形在暗区保持原色"
    );
    assert_eq!(
        pixel(&final_frame, 30, 22),
        [127, 29, 24, 255],
        "先画矩形仍被正式聚光灯压暗"
    );
    assert!(session.undo());
    assert_eq!(session.annotations().len(), 2, "撤销只去掉后画的矩形");
    assert!(session.undo());
    assert_eq!(
        session.annotations(),
        std::slice::from_ref(&early),
        "一次撤销即去掉聚光灯，拖动更新没有写历史"
    );
    assert_eq!(
        session.compose().unwrap().rgba,
        render_spotlights(&base, std::slice::from_ref(&early)).rgba,
        "撤销两步后只剩最早画的矩形且恢复原色"
    );
    assert!(session.redo());
    assert_eq!(session.annotations().len(), 2);
    assert_eq!(
        pixel(&session.compose().unwrap(), 30, 22),
        [127, 29, 24, 255]
    );
}

#[test]
fn draft_live_preview_follows_gesture_without_mutating_committed_draft_and_clears_cleanly() {
    let frozen = solid_frame(240, 170, WHITE);
    let mut draft = RegionDraft::from_frozen(
        &frozen,
        Selection {
            x: 30.0,
            y: 20.0,
            width: 180.0,
            height: 110.0,
        },
        1.0,
    )
    .unwrap();
    draft.set_tool(ToolKind::Spotlight);
    let before = draft.snapshot();
    let base = draft.compose().unwrap();

    // 第一次拖动：局部坐标换算与正式提交相同，候选只在屏幕预览。
    assert!(draft.set_drag_preview(point(40.0, 25.0), point(100.0, 70.0)));
    assert!(!draft.set_drag_preview(point(40.0, 25.0), point(100.0, 70.0)));
    let first_candidate = draft.session().drag_preview().cloned().unwrap();
    assert_eq!(
        spotlight_fields(&first_candidate),
        (40.0, 25.0, 60.0, 45.0, 128)
    );
    assert_eq!(draft.snapshot(), before, "已提交快照不含临时候选");
    assert!(draft.annotations().is_empty());
    assert_eq!(draft.undo_depth(), 0, "拖动预览不记撤销步");
    let effective = draft.effective_snapshot();
    assert_eq!(effective.region, before.region);
    assert_eq!(effective.annotations, vec![first_candidate]);
    let preview = draft.preview_compose().unwrap();
    assert_eq!(
        pixel(&preview, 10, 10),
        [127, 127, 127, 255],
        "选区底图上高亮区外已压暗"
    );
    assert_eq!(pixel(&preview, 50, 30), WHITE, "高亮区内保持原样");
    assert_eq!(
        draft.compose().unwrap().rgba,
        base.rgba,
        "已提交合成仍不含候选"
    );

    // 第二次移动并拉大：旧亮区离开的位置恢复压暗，新亮区立即提亮。
    assert!(draft.set_drag_preview(point(55.0, 32.0), point(115.0, 77.0)));
    let second_candidate = draft.session().drag_preview().cloned().unwrap();
    assert_eq!(
        spotlight_fields(&second_candidate),
        (55.0, 32.0, 60.0, 45.0, 128)
    );
    let moved_preview = draft.preview_compose().unwrap();
    assert_eq!(
        pixel(&moved_preview, 50, 30),
        [127, 127, 127, 255],
        "离开新手势的旧亮区变暗"
    );
    assert_eq!(pixel(&moved_preview, 60, 35), WHITE, "跟随手势的新亮区变亮");
    assert_eq!(
        moved_preview.rgba,
        render_spotlights(
            &draft.compose().unwrap(),
            std::slice::from_ref(&second_candidate)
        )
        .rgba
    );
    assert_eq!(draft.snapshot(), before);
    assert_eq!(draft.undo_depth(), 0);

    // 松手提交：候选成为正式标注，预览与正式合成相同，历史只增加一步。
    assert!(draft.add_drag(point(55.0, 32.0), point(115.0, 77.0)));
    assert_eq!(draft.session().drag_preview(), None);
    let committed = draft.snapshot();
    assert_eq!(committed.annotations.len(), 1);
    assert_eq!(committed.annotations[0], second_candidate);
    assert_eq!(draft.undo_depth(), 1);
    let committed_frame = draft.compose().unwrap();
    assert_eq!(
        committed_frame.rgba, moved_preview.rgba,
        "松手后正式合成与预览逐字节相同"
    );
    assert_eq!(draft.preview_compose().unwrap().rgba, committed_frame.rgba);
    assert_eq!(draft.annotations(), std::slice::from_ref(&second_candidate));

    assert!(draft.undo());
    assert_eq!(draft.snapshot(), before);
    assert_eq!(draft.preview_compose().unwrap().rgba, base.rgba);
    assert!(draft.redo());
    assert_eq!(draft.snapshot(), committed);
    assert_eq!(draft.session().drag_preview(), None);

    // 已有正式标注时再拖第二个：预览叠加压暗，丢弃候选则恢复正式画面。
    assert!(draft.set_drag_preview(point(130.0, 80.0), point(170.0, 110.0)));
    let stacked = draft.preview_compose().unwrap();
    assert_eq!(
        pixel(&stacked, 10, 10),
        [63, 63, 63, 255],
        "两个聚光灯之外预览叠加两档"
    );
    assert_eq!(
        pixel(&stacked, 80, 50),
        [127, 127, 127, 255],
        "在第一个亮区、候选暗区被候选压暗一次"
    );
    assert_eq!(
        pixel(&stacked, 140, 90),
        [127, 127, 127, 255],
        "在候选亮区仍被第一个正式聚光灯压暗"
    );
    assert_eq!(draft.snapshot(), committed, "第二个候选不进入已提交快照");
    assert_eq!(draft.undo_depth(), 1);
    draft.clear_drag_preview();
    assert_eq!(draft.session().drag_preview(), None);
    assert_eq!(
        draft.preview_compose().unwrap().rgba,
        committed_frame.rgba,
        "丢弃候选后恢复正式合成，无残留压暗"
    );

    // 预览存在时转入选区几何手势，应先丢弃候选，调整预览只包含已提交标注。
    assert!(draft.set_drag_preview(point(130.0, 80.0), point(170.0, 110.0)));
    assert!(draft.begin_move((30.0, 20.0)));
    assert_eq!(draft.session().drag_preview(), None);
    assert_eq!(draft.preview_compose().unwrap().rgba, committed_frame.rgba);
    assert!(draft.cancel_move());
    assert_eq!(draft.snapshot(), committed);
    assert_eq!(draft.undo_depth(), 1);
}
