// 标注测试：数据模型、渲染像素、撤销恢复、坐标换算与导出验收（跨平台，CI 任意平台可跑）。

use image::GenericImageView;
use litecapper::annotate::{self, Annotation, AnnotationModel, Point, ToolKind};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::capture::Frame;
use litecapper::export;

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
    [
        frame.rgba[i],
        frame.rgba[i + 1],
        frame.rgba[i + 2],
        frame.rgba[i + 3],
    ]
}

#[test]
fn model_add_undo_redo_restores_annotation_list() {
    let mut model = AnnotationModel::new();
    assert!(model.is_empty());
    assert!(!model.can_undo());
    assert!(!model.can_redo());

    let rect = Annotation::rect_from_drag(Point { x: 1.0, y: 2.0 }, Point { x: 11.0, y: 12.0 })
        .expect("有效拖动应产生矩形");
    let arrow = Annotation::arrow_from_drag(Point { x: 0.0, y: 0.0 }, Point { x: 20.0, y: 20.0 })
        .expect("有效拖动应产生箭头");
    model.add(rect.clone());
    model.add(arrow.clone());
    assert_eq!(model.annotations(), &[rect.clone(), arrow.clone()]);
    assert!(model.can_undo());

    assert!(model.undo());
    assert_eq!(model.annotations(), std::slice::from_ref(&rect));
    assert!(model.can_redo());
    assert!(model.undo());
    assert!(model.annotations().is_empty());
    assert!(!model.undo());

    assert!(model.redo());
    assert_eq!(model.annotations(), std::slice::from_ref(&rect));
    assert!(model.redo());
    assert_eq!(model.annotations(), &[rect.clone(), arrow]);

    // 撤销后添加新标注应清空重做栈。
    assert!(model.undo());
    model.add(rect.clone());
    assert!(!model.can_redo());
}

#[test]
fn session_text_requires_anchor_and_clears_it_after_add() {
    let mut session = AnnotationSession::open(solid_frame(32, 32, [255, 255, 255, 255]));
    session.set_tool(ToolKind::Text);
    assert!(!session.add_text("Hi"), "无锚点时不应添加文字");

    session.set_text_anchor(Some(Point { x: 4.0, y: 6.0 }));
    assert!(session.add_text("Hi"));
    assert_eq!(session.annotations().len(), 1);
    assert!(session.text_anchor().is_none(), "添加后应清空锚点");
    assert!(!session.add_text("again"), "锚点已清空，不应再次添加");

    // 切回非文字工具也会清空锚点。
    session.set_tool(ToolKind::Rect);
    session.set_text_anchor(Some(Point { x: 1.0, y: 1.0 }));
    session.set_tool(ToolKind::Arrow);
    assert!(session.text_anchor().is_none());
}

#[test]
fn render_with_empty_annotations_returns_original_pixels_exactly() {
    let base = solid_frame(16, 12, [10, 20, 30, 255]);
    let rendered = annotate::render(&base, &[]).expect("空标注应直接返回底图");
    assert_eq!(rendered, base);
}

#[test]
fn render_rect_changes_pixels_on_border_only() {
    let base = solid_frame(64, 64, [255, 255, 255, 255]);
    let rect = Annotation::Rect {
        x: 10.0,
        y: 10.0,
        width: 30.0,
        height: 20.0,
    };
    let rendered = annotate::render(&base, &[rect]).expect("矩形渲染应成功");
    assert_eq!(rendered.rgba.len(), base.rgba.len());

    assert_ne!(
        pixel(&rendered, 25, 10),
        pixel(&base, 25, 10),
        "矩形上边框像素应改变"
    );
    assert_ne!(
        pixel(&rendered, 10, 20),
        pixel(&base, 10, 20),
        "矩形左边框像素应改变"
    );
    assert_eq!(
        pixel(&rendered, 25, 20),
        pixel(&base, 25, 20),
        "矩形内部不应被填充"
    );
    assert_eq!(
        pixel(&rendered, 0, 0),
        pixel(&base, 0, 0),
        "远处像素不应改变"
    );
}

#[test]
fn render_arrow_changes_pixels_near_shaft_and_head() {
    let base = solid_frame(80, 80, [255, 255, 255, 255]);
    let arrow = Annotation::arrow_from_drag(Point { x: 10.0, y: 10.0 }, Point { x: 70.0, y: 70.0 })
        .expect("有效拖动应产生箭头");
    let rendered = annotate::render(&base, &[arrow]).expect("箭头渲染应成功");

    assert_ne!(
        pixel(&rendered, 40, 40),
        pixel(&base, 40, 40),
        "箭头线段经过处像素应改变"
    );
    assert_ne!(
        pixel(&rendered, 66, 66),
        pixel(&base, 66, 66),
        "箭头头部附近像素应改变"
    );
    assert_eq!(
        pixel(&rendered, 75, 5),
        pixel(&base, 75, 5),
        "远处像素不应改变"
    );
}

#[test]
fn render_text_changes_pixels_in_anchor_area() {
    let base = solid_frame(240, 100, [255, 255, 255, 255]);
    let text = Annotation::text_at(Point { x: 10.0, y: 10.0 }, "Hi").expect("非空文字应可构造");
    let rendered = annotate::render(&base, &[text]).expect("文字渲染应成功");

    let mut changed = 0usize;
    for y in 0..80 {
        for x in 0..200 {
            if pixel(&rendered, x, y) != pixel(&base, x, y) {
                changed += 1;
            }
        }
    }
    assert!(changed > 10, "文字区域应有明显像素变化，实际 {changed}");
    assert_eq!(
        pixel(&rendered, 235, 95),
        pixel(&base, 235, 95),
        "文字远处像素不应改变"
    );
}

#[test]
fn annotate_export_differs_from_original_and_undo_restores_image() {
    let base = solid_frame(64, 48, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base.clone());
    assert!(session.add_drag(Point { x: 8.0, y: 8.0 }, Point { x: 40.0, y: 32.0 }));

    let dir = std::env::temp_dir().join("litecapper-annotate-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("应能创建测试临时目录");

    // 添加标注并导出：导出图在矩形边框坐标与底图不同。
    let annotated = session.compose().expect("标注合成应成功");
    let target = export::png::PngTarget::with_dir(dir.clone());
    let outcome = export::ExportTarget::export(&target, &annotated).expect("标注图应可导出");
    let annotated_path = std::path::PathBuf::from(&outcome.detail);
    let decoded = image::open(&annotated_path).expect("导出的 PNG 应可解码");
    assert_eq!(decoded.dimensions(), (64, 48));
    let decoded_rgba = decoded.to_rgba8();
    let idx = (8usize * 64 + 8usize) * 4;
    assert_ne!(
        &decoded_rgba.as_raw()[idx..idx + 4],
        &base.rgba[idx..idx + 4],
        "导出图在标注坐标应与底图不同"
    );

    // 撤销一步后合成结果与未标注底图逐像素一致。
    assert!(session.undo());
    let restored = session.compose().expect("撤销后合成应成功");
    assert_eq!(restored.rgba, base.rgba, "撤销一步后应恢复原图像");

    let outcome = export::ExportTarget::export(&target, &restored).expect("原图应可导出");
    let restored_path = std::path::PathBuf::from(&outcome.detail);
    let decoded = image::open(&restored_path).expect("原图 PNG 应可解码");
    assert_eq!(decoded.to_rgba8().as_raw(), &base.rgba);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn view_mapping_handles_letterbox_and_dpi() {
    // 100%：1000×800 画布显示 800×600 底图，上下各留 25px 黑边。
    let center = annotate::view_to_image((500.0, 400.0), (1000.0, 800.0), 1.0, (800, 600))
        .expect("画布中心应映射成功");
    assert!((center.x - 400.0).abs() < 0.01);
    assert!((center.y - 300.0).abs() < 0.01);
    assert!(
        annotate::view_to_image((500.0, 5.0), (1000.0, 800.0), 1.0, (800, 600)).is_none(),
        "黑边区域应返回 None"
    );

    // 175%：逻辑 960×540 → 物理 1680×945，底图 1920×1080。
    let p = annotate::view_to_image((480.0, 270.0), (960.0, 540.0), 1.75, (1920, 1080))
        .expect("高 DPI 画布中心应映射成功");
    assert!((p.x - 960.0).abs() < 0.5);
    assert!((p.y - 540.0).abs() < 0.5);

    // 150% 且留黑边：画布逻辑 800×600 → 物理 1200×900，底图 2000×1000 显示为 1200×600。
    let p = annotate::view_to_image((400.0, 300.0), (800.0, 600.0), 1.5, (2000, 1000))
        .expect("高 DPI 含黑边中心应映射成功");
    assert!((p.x - 1000.0).abs() < 0.5);
    assert!((p.y - 500.0).abs() < 0.5);
    assert!(
        annotate::view_to_image((400.0, 50.0), (800.0, 600.0), 1.5, (2000, 1000)).is_none(),
        "高 DPI 下黑边区域应返回 None"
    );

    // 拖动终点落在图像外时裁剪到边缘。
    let clamped =
        annotate::view_to_image_clamped((400.0, 590.0), (800.0, 600.0), 1.5, (2000, 1000))
            .expect("裁剪映射应成功");
    assert!((clamped.y - 1000.0).abs() < 0.5);
}
