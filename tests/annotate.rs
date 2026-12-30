// 标注测试：数据模型、渲染像素、撤销恢复、坐标换算与导出验收（跨平台，CI 任意平台可跑）。

use std::sync::Arc;

use image::GenericImageView;
use litecapper::annotate::{
    self, Annotation, AnnotationModel, AnnotationStyle, Point, SizeLevel, ToolKind,
};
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

fn annotation_color(annotation: &Annotation) -> Option<annotate::Color> {
    match annotation {
        Annotation::Rect { color, .. }
        | Annotation::Ellipse { color, .. }
        | Annotation::Line { color, .. }
        | Annotation::Freehand { color, .. }
        | Annotation::Arrow { color, .. }
        | Annotation::Text { color, .. }
        | Annotation::Number { color, .. } => Some(*color),
        Annotation::Mosaic { .. } | Annotation::Blur { .. } | Annotation::Spotlight { .. } => None,
    }
}

#[test]
fn shared_session_base_stays_same_frame_while_editing_and_composing() {
    let base = Arc::new(solid_frame(24, 16, [255, 255, 255, 255]));
    let mut session = AnnotationSession::open_shared(Arc::clone(&base));
    assert!(Arc::ptr_eq(&session.base_arc(), &base));
    assert!(session.add_drag(Point { x: 2.0, y: 2.0 }, Point { x: 12.0, y: 10.0 }));

    let composed = session.compose().expect("应可合成");
    assert!(Arc::ptr_eq(&session.base_arc(), &base));
    assert!(
        base.rgba.iter().all(|channel| *channel == 255),
        "合成不得改写共享底图"
    );
    assert_ne!(composed.rgba, base.rgba, "标注应只写入新帧");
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
    let rect = Annotation::rect_from_drag(Point { x: 10.0, y: 10.0 }, Point { x: 40.0, y: 30.0 })
        .expect("矩形构造应成功");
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
fn render_rect_outer_edge_matches_drag_bounds() {
    let base = solid_frame(80, 60, [255, 255, 255, 255]);
    let rect = Annotation::rect_from_drag(Point { x: 10.0, y: 10.0 }, Point { x: 40.0, y: 30.0 })
        .expect("有效拖动应产生矩形");
    let rendered = annotate::render(&base, &[rect]).expect("矩形渲染应成功");

    // 描边外沿贴合拖动范围 [10, 40) × [10, 30)，紧邻框外的像素不变。
    assert_ne!(pixel(&rendered, 10, 20), pixel(&base, 10, 20));
    assert_eq!(pixel(&rendered, 9, 20), pixel(&base, 9, 20));
    assert_ne!(pixel(&rendered, 39, 20), pixel(&base, 39, 20));
    assert_eq!(pixel(&rendered, 40, 20), pixel(&base, 40, 20));
    assert_ne!(pixel(&rendered, 25, 10), pixel(&base, 25, 10));
    assert_eq!(pixel(&rendered, 25, 9), pixel(&base, 25, 9));
    assert_ne!(pixel(&rendered, 25, 29), pixel(&base, 25, 29));
    assert_eq!(pixel(&rendered, 25, 30), pixel(&base, 25, 30));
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

fn pattern_frame(width: u32, height: u32) -> Frame {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = ((x * 13 + y * 7) % 256) as u8;
            let g = ((x * 5 + y * 29 + 40) % 256) as u8;
            let b = ((x * 17 + y * 3 + 80) % 256) as u8;
            data.extend_from_slice(&[r, g, b, 255]);
        }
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

fn changed_pixels_in_rect(
    rendered: &Frame,
    base: &Frame,
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
) -> usize {
    let mut changed = 0;
    for y in top..bottom {
        for x in left..right {
            if pixel(rendered, x, y) != pixel(base, x, y) {
                changed += 1;
            }
        }
    }
    changed
}

fn assert_pixels_outside_rect_unchanged(
    rendered: &Frame,
    base: &Frame,
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
) {
    for y in 0..base.height {
        for x in 0..base.width {
            if x >= left && x < right && y >= top && y < bottom {
                continue;
            }
            assert_eq!(
                pixel(rendered, x, y),
                pixel(base, x, y),
                "框外像素 ({x}, {y}) 不应改变"
            );
        }
    }
}

#[test]
fn model_remove_at_removes_only_target_and_undo_restores_list() {
    let mut model = AnnotationModel::new();
    let rect =
        Annotation::rect_from_drag(Point { x: 0.0, y: 0.0 }, Point { x: 10.0, y: 10.0 }).unwrap();
    let arrow =
        Annotation::arrow_from_drag(Point { x: 0.0, y: 0.0 }, Point { x: 20.0, y: 20.0 }).unwrap();
    let text = Annotation::text_at(Point { x: 1.0, y: 1.0 }, "hi").unwrap();
    model.add(rect.clone());
    model.add(arrow.clone());
    model.add(text);

    // 先撤销一步制造可重做状态，验证删除会清空重做栈。
    assert!(model.undo());
    assert_eq!(model.annotations(), &[rect.clone(), arrow.clone()]);
    assert!(model.can_redo());

    assert!(!model.remove_at(9), "越界删除应返回 false");
    assert_eq!(model.annotations(), &[rect.clone(), arrow.clone()]);

    assert!(model.remove_at(1));
    assert_eq!(model.annotations(), std::slice::from_ref(&rect));
    assert!(!model.can_redo(), "删除后应清空重做栈");

    // 撤销删除恢复到删除前的列表（不含已被撤销掉的文本）。
    assert!(model.undo());
    assert_eq!(model.annotations(), &[rect, arrow]);
}

#[test]
fn reversible_model_steps_restore_middle_removals_and_round_trip_additions() {
    let mut model = AnnotationModel::new();
    let rect =
        Annotation::rect_from_drag(Point { x: 0.0, y: 0.0 }, Point { x: 10.0, y: 10.0 }).unwrap();
    let arrow =
        Annotation::arrow_from_drag(Point { x: 0.0, y: 0.0 }, Point { x: 20.0, y: 20.0 }).unwrap();
    let text = Annotation::text_at(Point { x: 3.0, y: 4.0 }, "原位恢复").unwrap();
    model.add(rect.clone());
    model.add(arrow.clone());
    model.add(text.clone());

    assert!(model.remove_at(1));
    assert_eq!(model.annotations(), &[rect.clone(), text.clone()]);
    assert!(model.undo(), "撤销删除应把中间项插回原索引");
    assert_eq!(
        model.annotations(),
        &[rect.clone(), arrow.clone(), text.clone()]
    );
    assert!(model.redo(), "重做删除仍移除同一索引");
    assert_eq!(model.annotations(), &[rect.clone(), text.clone()]);
    assert!(model.undo());

    // 逐步撤销三个新增，再逐步重做；文字和几何内容原样往返。
    assert!(model.undo());
    assert!(model.undo());
    assert!(model.undo());
    assert!(model.annotations().is_empty());
    assert!(!model.undo(), "空列表上没有可撤销操作");
    assert!(model.redo());
    assert!(model.redo());
    assert!(model.redo());
    assert_eq!(
        model.annotations(),
        &[rect.clone(), arrow.clone(), text.clone()]
    );
    // 三笔新增之后仍需沿原时间线重做此前撤销过的中间删除。
    assert!(model.can_redo());
    assert!(model.redo());
    assert_eq!(model.annotations(), &[rect.clone(), text.clone()]);
    assert!(!model.redo(), "重做栈耗尽后返回 false");

    // 有重做记录时执行新删除必须清空重做分支；随后 undo/redo 仍往返一致。
    let mut branched = AnnotationModel::new();
    branched.add(rect.clone());
    branched.add(arrow.clone());
    branched.add(text);
    assert!(branched.undo());
    assert!(branched.can_redo());
    assert!(branched.remove_at(0));
    assert!(!branched.can_redo(), "新操作应清空重做栈");
    assert_eq!(branched.annotations(), std::slice::from_ref(&arrow));
    assert!(branched.undo());
    assert_eq!(branched.annotations(), &[rect, arrow.clone()]);
    assert!(branched.redo());
    assert_eq!(branched.annotations(), std::slice::from_ref(&arrow));
    assert!(!branched.redo());
}

#[test]
fn render_mosaic_changes_pixels_inside_rect_only() {
    let base = pattern_frame(64, 48);
    let mosaic =
        Annotation::mosaic_from_drag(Point { x: 12.0, y: 10.0 }, Point { x: 44.0, y: 34.0 })
            .expect("有效拖动应产生马赛克");
    let rendered = annotate::render(&base, &[mosaic]).expect("马赛克渲染应成功");

    let changed = changed_pixels_in_rect(&rendered, &base, 12, 10, 44, 34);
    assert!(changed > 50, "马赛克框内应有像素变化，实际 {changed}");
    assert_pixels_outside_rect_unchanged(&rendered, &base, 12, 10, 44, 34);
}

#[test]
fn render_blur_changes_pixels_inside_rect_only() {
    let base = pattern_frame(64, 48);
    let blur = Annotation::blur_from_drag(Point { x: 12.0, y: 10.0 }, Point { x: 44.0, y: 34.0 })
        .expect("有效拖动应产生模糊");
    let rendered = annotate::render(&base, &[blur]).expect("模糊渲染应成功");

    let changed = changed_pixels_in_rect(&rendered, &base, 12, 10, 44, 34);
    assert!(changed > 50, "模糊框内应有像素变化，实际 {changed}");
    assert_pixels_outside_rect_unchanged(&rendered, &base, 12, 10, 44, 34);
}

#[test]
fn render_effects_clip_at_image_edges() {
    let base = pattern_frame(40, 30);
    let mosaic =
        Annotation::mosaic_from_drag(Point { x: 30.0, y: 20.0 }, Point { x: 60.0, y: 50.0 })
            .expect("马赛克构造应成功");
    let rendered = annotate::render(&base, &[mosaic]).expect("越界马赛克应裁剪后渲染");
    assert!(
        changed_pixels_in_rect(&rendered, &base, 30, 20, 40, 30) > 0,
        "贴边区域应有像素变化"
    );
    assert_pixels_outside_rect_unchanged(&rendered, &base, 30, 20, 40, 30);

    let blur = Annotation::blur_from_drag(Point { x: -10.0, y: -5.0 }, Point { x: 15.0, y: 15.0 })
        .expect("模糊构造应成功");
    let rendered = annotate::render(&base, &[blur]).expect("越界模糊应裁剪后渲染");
    assert!(
        changed_pixels_in_rect(&rendered, &base, 0, 0, 15, 15) > 0,
        "裁入图像内的区域应有像素变化"
    );
    assert_pixels_outside_rect_unchanged(&rendered, &base, 0, 0, 15, 15);
}

#[test]
fn number_annotations_auto_increment_and_export_visible_badges() {
    let base = solid_frame(200, 120, [240, 240, 240, 255]);
    let mut session = AnnotationSession::open(base.clone());
    assert!(session.add_number(Point { x: 40.0, y: 40.0 }));
    assert!(session.add_number(Point { x: 140.0, y: 80.0 }));

    let numbers: Vec<u32> = session
        .annotations()
        .iter()
        .filter_map(|annotation| match annotation {
            Annotation::Number { number, .. } => Some(*number),
            _ => None,
        })
        .collect();
    assert_eq!(numbers, vec![1, 2], "两条序号应依次为 1、2");

    let composed = session.compose().expect("序号合成应成功");
    let first = changed_pixels_in_rect(&composed, &base, 22, 22, 58, 58);
    let second = changed_pixels_in_rect(&composed, &base, 122, 62, 158, 98);
    assert!(first > 10, "第一条序号徽章区域应有像素变化，实际 {first}");
    assert!(second > 10, "第二条序号徽章区域应有像素变化，实际 {second}");
    assert_eq!(
        pixel(&composed, 5, 5),
        pixel(&base, 5, 5),
        "序号远处像素不应改变"
    );

    // 数字 1 与 2 的徽章像素应不同，证明数字本身被绘制。
    let one = annotate::render(
        &base,
        &[Annotation::number_at(Point { x: 40.0, y: 40.0 }, 1)],
    )
    .expect("数字 1 渲染应成功");
    let two = annotate::render(
        &base,
        &[Annotation::number_at(Point { x: 40.0, y: 40.0 }, 2)],
    )
    .expect("数字 2 渲染应成功");
    assert_ne!(one.rgba, two.rgba, "数字 1 与 2 的徽章像素应不同");

    // 导出 PNG 往返：导出图两处徽章区域与底图不同。
    let dir = std::env::temp_dir().join("litecapper-number-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("应能创建测试临时目录");
    let target = export::png::PngTarget::with_dir(dir.clone());
    let outcome = export::ExportTarget::export(&target, &composed).expect("序号图应可导出");
    let decoded = image::open(std::path::PathBuf::from(&outcome.detail)).expect("PNG 应可解码");
    assert_eq!(decoded.dimensions(), (200, 120));
    let exported = decoded.to_rgba8();
    let first_center = ((40 * 200 + 40) * 4) as usize;
    assert_ne!(
        &exported.as_raw()[first_center..first_center + 4],
        &base.rgba[first_center..first_center + 4],
        "导出图第一条序号区域应与底图不同"
    );
    let second_center = ((80 * 200 + 140) * 4) as usize;
    assert_ne!(
        &exported.as_raw()[second_center..second_center + 4],
        &base.rgba[second_center..second_center + 4],
        "导出图第二条序号区域应与底图不同"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // 序号也参与选择命中测试。
    session.set_tool(ToolKind::Select);
    assert_eq!(session.select_at(Point { x: 40.0, y: 40.0 }), Some(0));
    assert_eq!(session.select_at(Point { x: 60.0, y: 40.0 }), None);
}

#[test]
fn select_and_delete_removes_only_target_and_undo_restores_pixels() {
    let base = solid_frame(120, 80, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base.clone());
    session.set_tool(ToolKind::Rect);
    assert!(session.add_drag(Point { x: 8.0, y: 8.0 }, Point { x: 40.0, y: 32.0 }));
    session.set_tool(ToolKind::Arrow);
    assert!(session.add_drag(Point { x: 60.0, y: 60.0 }, Point { x: 100.0, y: 60.0 }));
    let before_delete = session.compose().expect("删除前合成应成功");

    session.set_tool(ToolKind::Select);
    assert_eq!(
        session.select_at(Point { x: 80.0, y: 60.0 }),
        Some(1),
        "点击箭头线段应命中箭头"
    );
    assert_eq!(session.selected_index(), Some(1));
    assert!(session.delete_selected());
    assert_eq!(session.annotations().len(), 1, "只应移除选中的箭头");
    assert_eq!(session.selected_index(), None, "删除后应清空选中态");

    let after_delete = session.compose().expect("删除后合成应成功");
    assert_ne!(
        pixel(&after_delete, 8, 20),
        pixel(&base, 8, 20),
        "未选中的矩形应保留"
    );
    assert_eq!(
        pixel(&after_delete, 80, 60),
        pixel(&base, 80, 60),
        "被删除的箭头原位置应恢复为底图"
    );

    assert!(session.undo());
    let restored = session.compose().expect("撤销后合成应成功");
    assert_eq!(
        restored.rgba, before_delete.rgba,
        "撤销删除后应逐像素恢复删除前图像"
    );

    // 删除唯一一条标注后恢复底图，再撤销回到标注状态。
    let mut single = AnnotationSession::open(base.clone());
    single.set_tool(ToolKind::Rect);
    assert!(single.add_drag(Point { x: 8.0, y: 8.0 }, Point { x: 40.0, y: 32.0 }));
    let annotated = single.compose().expect("单标注合成应成功");
    single.set_tool(ToolKind::Select);
    assert_eq!(single.select_at(Point { x: 20.0, y: 20.0 }), Some(0));
    assert!(single.delete_selected());
    assert_eq!(
        single.compose().expect("空标注合成应成功"),
        base,
        "删除唯一标注后应与底图逐像素一致"
    );
    assert!(single.undo());
    assert_eq!(
        single.compose().expect("撤销后合成应成功").rgba,
        annotated.rgba
    );
}

#[test]
fn select_at_picks_topmost_annotation_and_misses_return_none() {
    let base = solid_frame(120, 80, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base);
    session.set_tool(ToolKind::Rect);
    assert!(session.add_drag(Point { x: 10.0, y: 10.0 }, Point { x: 50.0, y: 50.0 }));
    session.set_tool(ToolKind::Mosaic);
    assert!(session.add_drag(Point { x: 20.0, y: 20.0 }, Point { x: 40.0, y: 40.0 }));

    session.set_tool(ToolKind::Select);
    assert_eq!(
        session.select_at(Point { x: 30.0, y: 30.0 }),
        Some(1),
        "重叠区域应选中最后绘制的标注"
    );
    assert_eq!(session.selected_index(), Some(1));
    assert_eq!(session.selected_bounds(), Some((20.0, 20.0, 20.0, 20.0)));
    assert_eq!(session.select_at(Point { x: 100.0, y: 10.0 }), None);
    assert_eq!(session.selected_index(), None);

    // 撤销/重做与切换工具都会清空选中态。
    assert_eq!(session.select_at(Point { x: 30.0, y: 30.0 }), Some(1));
    assert!(session.undo());
    assert_eq!(session.selected_index(), None, "撤销应清空选中态");
    assert!(session.redo());
    assert!(session.select_at(Point { x: 30.0, y: 30.0 }).is_some());
    session.set_tool(ToolKind::Rect);
    assert_eq!(session.selected_index(), None, "切换工具应清空选中态");
}

#[test]
fn style_presets_expose_documented_physical_values() {
    assert_eq!(
        annotate::palette_color(0),
        Some(annotate::Color::rgb(255, 59, 48))
    );
    assert_eq!(
        annotate::palette_color(3),
        Some(annotate::Color::rgb(10, 132, 255))
    );
    assert_eq!(annotate::palette_color(-1), None);
    assert_eq!(annotate::palette_color(12), None);

    let medium = SizeLevel::default();
    assert_eq!(medium, SizeLevel::Medium);
    assert_eq!(SizeLevel::from_index(0), Some(SizeLevel::Small));
    assert_eq!(SizeLevel::from_index(2), Some(SizeLevel::Large));
    assert_eq!(SizeLevel::from_index(3), None);
    assert_eq!(SizeLevel::Small.stroke_width(), 2.0);
    assert_eq!(medium.stroke_width(), annotate::DEFAULT_STROKE_WIDTH);
    assert_eq!(SizeLevel::Large.stroke_width(), 7.0);
    assert_eq!(SizeLevel::Small.font_size(), 24.0);
    assert_eq!(medium.font_size(), annotate::DEFAULT_FONT_SIZE);
    assert_eq!(SizeLevel::Large.font_size(), 44.0);
    assert_eq!(SizeLevel::Small.mosaic_block(), 8);
    assert_eq!(medium.mosaic_block(), annotate::DEFAULT_MOSAIC_BLOCK);
    assert_eq!(SizeLevel::Large.mosaic_block(), 20);
    assert_eq!(SizeLevel::Small.blur_radius(), 5);
    assert_eq!(medium.blur_radius(), annotate::DEFAULT_BLUR_RADIUS);
    assert_eq!(SizeLevel::Large.blur_radius(), 14);
    assert_eq!(SizeLevel::Small.number_radius(), 14.0);
    assert_eq!(SizeLevel::Large.number_font_size(), 30.0);
}

#[test]
fn palette_exposes_twelve_ordered_colors_and_names() {
    let expected = [
        annotate::Color::rgb(255, 59, 48),
        annotate::Color::rgb(255, 204, 0),
        annotate::Color::rgb(52, 199, 89),
        annotate::Color::rgb(10, 132, 255),
        annotate::Color::rgb(255, 255, 255),
        annotate::Color::rgb(17, 24, 39),
        annotate::Color::rgb(255, 138, 0),
        annotate::Color::rgb(255, 92, 159),
        annotate::Color::rgb(180, 120, 250),
        annotate::Color::rgb(0, 194, 209),
        annotate::Color::rgb(166, 94, 46),
        annotate::Color::rgb(142, 142, 147),
    ];
    let names = [
        "红色", "黄色", "绿色", "蓝色", "白色", "近黑", "橙色", "粉色", "紫色", "青色", "棕色",
        "灰色",
    ];
    assert_eq!(
        annotate::COLOR_PALETTE,
        expected,
        "原六色顺序与色值必须保留"
    );
    assert_eq!(annotate::COLOR_NAMES, names);
    for (index, (color, name)) in expected.iter().zip(names).enumerate() {
        assert_eq!(color.a, 255, "色板索引 {index} 应为不透明色");
        assert_eq!(annotate::palette_color(index as i32), Some(*color));
        assert_eq!(annotate::palette_name(index as i32), Some(name));
    }
    for invalid in [-1, 12, 13, i32::MIN, i32::MAX] {
        assert_eq!(annotate::palette_color(invalid), None);
        assert_eq!(annotate::palette_name(invalid), None);
    }
    for (index, color) in expected.iter().enumerate() {
        for (other_index, other) in expected.iter().enumerate().skip(index + 1) {
            assert_ne!(color, other, "色板索引 {index} 与 {other_index} 不应重复");
        }
    }
}

#[test]
fn all_color_tools_take_each_appended_palette_color_from_style() {
    for (index, color) in annotate::COLOR_PALETTE.iter().enumerate().skip(6) {
        let style = AnnotationStyle {
            color: *color,
            size: SizeLevel::Large,
            ..AnnotationStyle::default()
        };
        for tool in [
            ToolKind::Rect,
            ToolKind::Ellipse,
            ToolKind::Line,
            ToolKind::Arrow,
        ] {
            let annotation = tool
                .build_from_drag_with_style(
                    Point { x: 4.0, y: 4.0 },
                    Point { x: 40.0, y: 24.0 },
                    style,
                )
                .expect("描边工具应接受新色样式");
            assert_eq!(
                annotation_color(&annotation),
                Some(*color),
                "色板索引 {index} 应传给 {}",
                tool.name()
            );
        }
        let raw = [
            Point { x: 4.0, y: 4.0 },
            Point { x: 14.0, y: 4.0 },
            Point { x: 24.0, y: 4.0 },
        ];
        let freehand = Annotation::freehand_from_points_with_style(&raw, style)
            .expect("有效轨迹应构造自由画笔");
        let text = Annotation::text_at_with_style(Point { x: 4.0, y: 4.0 }, "Style", style)
            .expect("非空文字应可构造");
        let number = Annotation::number_at_with_style(Point { x: 40.0, y: 30.0 }, 9, style);
        for (tool, annotation) in [("自由画笔", freehand), ("文字", text), ("序号", number)]
        {
            assert_eq!(
                annotation_color(&annotation),
                Some(*color),
                "色板索引 {index} 应传给{tool}"
            );
        }
    }
}

#[test]
fn appended_palette_colors_render_exact_rgba_for_every_color_tool() {
    let base = solid_frame(160, 120, [245, 245, 245, 255]);
    for (index, color) in annotate::COLOR_PALETTE.iter().enumerate().skip(6) {
        let expected = [color.r, color.g, color.b, color.a];
        let style = AnnotationStyle {
            color: *color,
            size: SizeLevel::Large,
            ..AnnotationStyle::default()
        };
        let raw = [
            Point { x: 10.0, y: 100.0 },
            Point { x: 25.0, y: 100.0 },
            Point { x: 40.0, y: 100.0 },
            Point { x: 55.0, y: 100.0 },
        ];
        let shapes = [
            (
                "矩形",
                Annotation::rect_from_drag_with_style(
                    Point { x: 8.0, y: 8.0 },
                    Point { x: 70.0, y: 50.0 },
                    style,
                )
                .expect("矩形应可构造"),
            ),
            (
                "椭圆",
                Annotation::ellipse_from_drag_with_style(
                    Point { x: 8.0, y: 8.0 },
                    Point { x: 70.0, y: 50.0 },
                    style,
                )
                .expect("椭圆应可构造"),
            ),
            (
                "直线",
                Annotation::line_from_drag_with_style(
                    Point { x: 8.0, y: 80.0 },
                    Point { x: 70.0, y: 80.0 },
                    style,
                )
                .expect("直线应可构造"),
            ),
            (
                "箭头",
                Annotation::arrow_from_drag_with_style(
                    Point { x: 80.0, y: 80.0 },
                    Point { x: 140.0, y: 100.0 },
                    style,
                )
                .expect("箭头应可构造"),
            ),
            (
                "自由画笔",
                Annotation::freehand_from_points_with_style(&raw, style).expect("自由画笔应可构造"),
            ),
            (
                "文字",
                Annotation::text_at_with_style(Point { x: 80.0, y: 8.0 }, "W", style)
                    .expect("文字应可构造"),
            ),
            (
                "序号",
                Annotation::number_at_with_style(Point { x: 120.0, y: 45.0 }, 8, style),
            ),
        ];
        for (tool, annotation) in shapes {
            let rendered = annotate::render(&base, std::slice::from_ref(&annotation))
                .unwrap_or_else(|err| panic!("色板索引 {index} 的{tool}应可渲染：{err}"));
            assert!(
                rendered
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel == &expected),
                "色板索引 {index} 的{tool}应画出精确的所选 RGBA {expected:?}"
            );
            assert!(
                changed_pixel_count(&base, &rendered) > 0,
                "色板索引 {index} 的{tool}应改变底图"
            );
        }
    }
}

#[test]
fn appended_palette_colors_survive_png_export_with_exact_pixels() {
    let base = solid_frame(96, 64, [245, 245, 245, 255]);
    let dir = std::env::temp_dir().join("litecapper-palette-export-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("应能创建色板导出测试目录");
    for (index, color) in annotate::COLOR_PALETTE.iter().enumerate().skip(6) {
        let style = AnnotationStyle {
            color: *color,
            size: SizeLevel::Large,
            ..AnnotationStyle::default()
        };
        let rect = Annotation::rect_from_drag_with_style(
            Point { x: 8.0, y: 8.0 },
            Point { x: 80.0, y: 52.0 },
            style,
        )
        .expect("矩形应可构造");
        let rendered = annotate::render(&base, &[rect]).expect("矩形应可渲染");
        let expected = [color.r, color.g, color.b, color.a];
        assert!(
            rendered
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel == &expected),
            "合成帧应包含色板索引 {index} 的精确颜色"
        );
        let target = export::png::PngTarget::with_dir(dir.join(format!("color-{index}")));
        let outcome = export::ExportTarget::export(&target, &rendered).expect("标注图应可导出");
        let decoded = image::open(std::path::PathBuf::from(&outcome.detail))
            .expect("导出的 PNG 应可解码")
            .to_rgba8();
        assert_eq!(
            decoded.as_raw(),
            &rendered.rgba,
            "色板索引 {index} 的 PNG 解码像素应与合成帧逐字节一致"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn session_style_applies_to_new_annotations_and_survives_undo_redo() {
    let mut session = AnnotationSession::open(solid_frame(120, 80, [250, 250, 250, 255]));
    let blue = annotate::palette_color(3).expect("色板索引 3 应为蓝色");
    let yellow = annotate::palette_color(1).expect("色板索引 1 应为黄色");
    assert_eq!(session.style(), AnnotationStyle::default());

    session.set_color(blue);
    session.set_size(SizeLevel::Large);
    assert!(session.add_drag(Point { x: 8.0, y: 8.0 }, Point { x: 68.0, y: 48.0 }));
    let first = session.annotations()[0].clone();
    assert!(matches!(
        first,
        Annotation::Rect {
            color,
            stroke_width,
            ..
        } if color == blue && stroke_width == 7.0
    ));

    session.set_color(yellow);
    session.set_size(SizeLevel::Small);
    session.set_tool(ToolKind::Arrow);
    assert!(session.add_drag(Point { x: 20.0, y: 60.0 }, Point { x: 90.0, y: 60.0 }));
    assert!(matches!(
        session.annotations()[1],
        Annotation::Arrow {
            color,
            stroke_width,
            ..
        } if color == yellow && stroke_width == 2.0
    ));
    assert_eq!(
        session.annotations()[0],
        first,
        "切换当前样式不得改写第一条标注"
    );

    assert!(session.undo());
    assert_eq!(session.annotations(), std::slice::from_ref(&first));
    assert_eq!(session.style().color, yellow, "撤销标注不撤销当前样式");
    assert!(session.redo());
    assert_eq!(session.annotations().len(), 2);
    assert!(matches!(
        session.annotations()[1],
        Annotation::Arrow { color, .. } if color == yellow
    ));
}

#[test]
fn styled_text_number_and_effect_fields_reach_the_renderer() {
    let style = AnnotationStyle {
        color: annotate::Color::rgb(52, 199, 89),
        size: SizeLevel::Large,
        ..AnnotationStyle::default()
    };
    let text = Annotation::text_at_with_style(Point { x: 4.0, y: 4.0 }, "Style", style)
        .expect("样式文字应可构造");
    assert!(matches!(
        text,
        Annotation::Text {
            font_size,
            color,
            ..
        } if font_size == 44.0 && color == style.color
    ));
    let number = Annotation::number_at_with_style(Point { x: 80.0, y: 40.0 }, 7, style);
    assert!(matches!(
        number,
        Annotation::Number {
            color,
            radius,
            font_size,
            ..
        } if color == style.color && radius == 24.0 && font_size == 30.0
    ));

    let base = pattern_frame(120, 80);
    let mut small_style = style;
    small_style.size = SizeLevel::Small;
    let small_text = Annotation::text_at_with_style(Point { x: 4.0, y: 4.0 }, "Style", small_style)
        .expect("小号文字应可构造");
    let small_rendered = annotate::render(&base, &[small_text]).expect("小号文字应可渲染");
    let large_rendered = annotate::render(&base, &[text]).expect("大号文字应可渲染");
    assert_ne!(
        small_rendered.rgba, large_rendered.rgba,
        "字号档位应实际改变文字像素"
    );

    let mut mosaic_style = style;
    mosaic_style.size = SizeLevel::Small;
    let small_mosaic = Annotation::mosaic_from_drag_with_style(
        Point { x: 12.0, y: 12.0 },
        Point { x: 70.0, y: 60.0 },
        mosaic_style,
    )
    .expect("弱马赛克应可构造");
    let large_mosaic = Annotation::mosaic_from_drag_with_style(
        Point { x: 12.0, y: 12.0 },
        Point { x: 70.0, y: 60.0 },
        style,
    )
    .expect("强马赛克应可构造");
    assert_ne!(
        annotate::render(&base, &[small_mosaic])
            .expect("弱马赛克应可渲染")
            .rgba,
        annotate::render(&base, &[large_mosaic])
            .expect("强马赛克应可渲染")
            .rgba,
        "马赛克强度应实际改变输出像素"
    );

    let small_blur = Annotation::blur_from_drag_with_style(
        Point { x: 12.0, y: 12.0 },
        Point { x: 70.0, y: 60.0 },
        mosaic_style,
    )
    .expect("弱模糊应可构造");
    let large_blur = Annotation::blur_from_drag_with_style(
        Point { x: 12.0, y: 12.0 },
        Point { x: 70.0, y: 60.0 },
        style,
    )
    .expect("强模糊应可构造");
    assert_ne!(
        annotate::render(&base, &[small_blur])
            .expect("弱模糊应可渲染")
            .rgba,
        annotate::render(&base, &[large_blur])
            .expect("强模糊应可渲染")
            .rgba,
        "模糊强度应实际改变输出像素"
    );
}

#[test]
fn styled_rect_uses_selected_color_and_stroke_width() {
    let base = solid_frame(100, 80, [255, 255, 255, 255]);
    let style = AnnotationStyle {
        color: annotate::Color::rgb(10, 132, 255),
        size: SizeLevel::Large,
        ..AnnotationStyle::default()
    };
    let rect = Annotation::rect_from_drag_with_style(
        Point { x: 10.0, y: 10.0 },
        Point { x: 80.0, y: 60.0 },
        style,
    )
    .expect("蓝色粗矩形应可构造");
    let rendered = annotate::render(&base, &[rect]).expect("粗矩形应可渲染");
    let border = pixel(&rendered, 45, 10);
    assert!(
        border[2] > border[0] && border[2] > border[1],
        "边框应呈现所选蓝色，实际 {border:?}"
    );
    assert!(
        pixel(&rendered, 45, 14) != pixel(&base, 45, 14),
        "7 像素描边应覆盖比默认描边更靠内的像素"
    );
    assert_eq!(
        pixel(&rendered, 45, 30),
        pixel(&base, 45, 30),
        "矩形内部仍不被填充"
    );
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

#[test]
fn tool_registry_adds_ellipse_and_line_without_renumbering_existing_tools() {
    assert_eq!(ToolKind::from_index(0), Some(ToolKind::Rect));
    assert_eq!(ToolKind::from_index(1), Some(ToolKind::Arrow));
    assert_eq!(ToolKind::from_index(2), Some(ToolKind::Text));
    assert_eq!(ToolKind::from_index(3), Some(ToolKind::Mosaic));
    assert_eq!(ToolKind::from_index(4), Some(ToolKind::Blur));
    assert_eq!(ToolKind::from_index(5), Some(ToolKind::Number));
    assert_eq!(ToolKind::from_index(6), Some(ToolKind::Select));
    assert_eq!(
        ToolKind::from_index(7),
        None,
        "7 是悬浮工作台的移动选区，不是标注工具"
    );
    assert_eq!(ToolKind::from_index(8), Some(ToolKind::Ellipse));
    assert_eq!(ToolKind::from_index(9), Some(ToolKind::Line));
    assert_eq!(ToolKind::from_index(10), Some(ToolKind::Freehand));
    assert_eq!(ToolKind::from_index(11), Some(ToolKind::Spotlight));
    assert_eq!(ToolKind::from_index(12), None);

    assert_eq!(ToolKind::Ellipse.id(), "ellipse");
    assert_eq!(ToolKind::Ellipse.name(), "椭圆");
    assert_eq!(ToolKind::Line.id(), "line");
    assert_eq!(ToolKind::Line.name(), "直线");
    assert_eq!(ToolKind::Freehand.id(), "freehand");
    assert_eq!(ToolKind::Freehand.name(), "画笔");
    assert_eq!(ToolKind::Spotlight.id(), "spotlight");
    assert_eq!(ToolKind::Spotlight.name(), "聚光灯");
    let tools = annotate::tools::all_tools();
    assert_eq!(tools.len(), 11);
    assert!(tools.contains(&ToolKind::Spotlight));
    assert!(tools.contains(&ToolKind::Ellipse));
    assert!(tools.contains(&ToolKind::Line));
    assert!(tools.contains(&ToolKind::Freehand));
    assert!(
        ToolKind::Freehand
            .build_from_drag(Point { x: 0.0, y: 0.0 }, Point { x: 20.0, y: 20.0 })
            .is_none(),
        "画笔轨迹必须由逐点采样构造，不走起止点拖动"
    );
}

#[test]
fn ellipse_and_line_drag_construction_normalizes_and_rejects_degenerate_input() {
    let style = AnnotationStyle {
        color: annotate::Color::rgb(10, 132, 255),
        size: SizeLevel::Large,
        ..AnnotationStyle::default()
    };
    let ellipse = ToolKind::Ellipse
        .build_from_drag_with_style(
            Point { x: 90.0, y: 70.0 },
            Point { x: 10.0, y: 20.0 },
            style,
        )
        .expect("反向拖动应产生椭圆");
    assert_eq!(
        ellipse,
        Annotation::Ellipse {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 50.0,
            color: style.color,
            stroke_width: 7.0,
        }
    );
    assert!(
        Annotation::ellipse_from_drag(Point { x: 5.0, y: 5.0 }, Point { x: 5.0, y: 30.0 })
            .is_none()
    );
    assert!(
        Annotation::ellipse_from_drag(Point { x: 5.0, y: 5.0 }, Point { x: 30.0, y: 5.0 })
            .is_none()
    );

    for (start, end) in [
        (Point { x: 10.0, y: 50.0 }, Point { x: 70.0, y: 50.0 }),
        (Point { x: 30.0, y: 10.0 }, Point { x: 30.0, y: 60.0 }),
        (Point { x: 80.0, y: 60.0 }, Point { x: 10.0, y: 20.0 }),
    ] {
        let line = ToolKind::Line
            .build_from_drag_with_style(start, end, style)
            .expect("水平、垂直、斜线及反向拖动都应有效");
        assert_eq!(
            line,
            Annotation::Line {
                from: start,
                to: end,
                color: style.color,
                stroke_width: 7.0,
            },
            "直线保留原始端点与方向，不做角度吸附",
        );
    }
    assert!(
        Annotation::line_from_drag(Point { x: 5.0, y: 5.0 }, Point { x: 5.0, y: 5.0 }).is_none()
    );
    assert!(
        Annotation::line_from_drag(Point { x: 5.0, y: 5.0 }, Point { x: 5.4, y: 5.0 }).is_none()
    );
    assert!(
        ToolKind::Ellipse
            .build_from_drag(Point { x: 5.0, y: 5.0 }, Point { x: 5.0, y: 5.0 })
            .is_none()
    );
    assert!(
        ToolKind::Line
            .build_from_drag(Point { x: 5.0, y: 5.0 }, Point { x: 5.0, y: 5.0 })
            .is_none()
    );
}

#[test]
fn new_shape_tools_use_selected_color_and_three_stroke_widths() {
    let color = annotate::Color::rgb(52, 199, 89);
    for (size, expected) in [
        (SizeLevel::Small, 2.0),
        (SizeLevel::Medium, 4.0),
        (SizeLevel::Large, 7.0),
    ] {
        let style = AnnotationStyle {
            color,
            size,
            ..AnnotationStyle::default()
        };
        match ToolKind::Ellipse.build_from_drag_with_style(
            Point { x: 0.0, y: 0.0 },
            Point { x: 40.0, y: 20.0 },
            style,
        ) {
            Some(Annotation::Ellipse {
                color: c,
                stroke_width,
                ..
            }) => {
                assert_eq!(c, color);
                assert_eq!(stroke_width, expected);
            }
            other => panic!("应构造椭圆，实际 {other:?}"),
        }
        match ToolKind::Line.build_from_drag_with_style(
            Point { x: 0.0, y: 0.0 },
            Point { x: 40.0, y: 20.0 },
            style,
        ) {
            Some(Annotation::Line {
                color: c,
                stroke_width,
                ..
            }) => {
                assert_eq!(c, color);
                assert_eq!(stroke_width, expected);
            }
            other => panic!("应构造直线，实际 {other:?}"),
        }
    }
}

#[test]
fn ellipse_and_line_translate_and_report_bounds_without_changing_style() {
    let style = AnnotationStyle {
        color: annotate::Color::rgb(255, 204, 0),
        size: SizeLevel::Large,
        ..AnnotationStyle::default()
    };
    let ellipse = Annotation::ellipse_from_drag_with_style(
        Point { x: 10.0, y: 20.0 },
        Point { x: 90.0, y: 70.0 },
        style,
    )
    .unwrap();
    let moved = ellipse.translated(5, -3);
    assert_eq!(moved.bounds(), (15.0, 17.0, 80.0, 50.0));
    match &moved {
        Annotation::Ellipse {
            color,
            stroke_width,
            ..
        } => {
            assert_eq!(*color, style.color);
            assert_eq!(*stroke_width, 7.0);
        }
        other => panic!("平移后仍是椭圆，实际 {other:?}"),
    }

    let line = Annotation::line_from_drag_with_style(
        Point { x: 10.0, y: 20.0 },
        Point { x: 90.0, y: 70.0 },
        style,
    )
    .unwrap();
    let moved_line = line.translated(5, -3);
    assert_eq!(
        moved_line,
        Annotation::Line {
            from: Point { x: 15.0, y: 17.0 },
            to: Point { x: 95.0, y: 67.0 },
            color: style.color,
            stroke_width: 7.0,
        }
    );
    let (bx, by, bw, bh) = moved_line.bounds();
    assert!((bx - 10.5).abs() < 1e-4, "直线包围盒含半个描边与抗锯齿余量");
    assert!((by - 12.5).abs() < 1e-4);
    assert!((bw - 89.0).abs() < 1e-4);
    assert!((bh - 59.0).abs() < 1e-4);
}

#[test]
fn render_ellipse_changes_only_stroke_band_and_outer_edge_matches_drag_bounds() {
    let base = solid_frame(80, 60, [255, 255, 255, 255]);
    let ellipse =
        Annotation::ellipse_from_drag(Point { x: 10.0, y: 10.0 }, Point { x: 60.0, y: 40.0 })
            .expect("有效拖动应产生椭圆");
    let rendered = annotate::render(&base, &[ellipse]).expect("椭圆渲染应成功");
    assert_eq!(rendered.rgba.len(), base.rgba.len());
    assert!(
        changed_pixel_count(&base, &rendered) > 0,
        "椭圆描边应实际改变像素"
    );

    assert_ne!(
        pixel(&rendered, 35, 10),
        pixel(&base, 35, 10),
        "上外沿应改变"
    );
    assert_ne!(
        pixel(&rendered, 35, 39),
        pixel(&base, 35, 39),
        "下外沿应改变"
    );
    assert_ne!(
        pixel(&rendered, 10, 25),
        pixel(&base, 10, 25),
        "左外沿应改变"
    );
    assert_ne!(
        pixel(&rendered, 59, 25),
        pixel(&base, 59, 25),
        "右外沿应改变"
    );
    assert_eq!(pixel(&rendered, 9, 25), pixel(&base, 9, 25), "左框外不变");
    assert_eq!(pixel(&rendered, 60, 25), pixel(&base, 60, 25), "右框外不变");
    assert_eq!(pixel(&rendered, 35, 9), pixel(&base, 35, 9), "上框外不变");
    assert_eq!(pixel(&rendered, 35, 40), pixel(&base, 35, 40), "下框外不变");
    assert_eq!(
        pixel(&rendered, 35, 25),
        pixel(&base, 35, 25),
        "椭圆内部不填充"
    );
    assert_eq!(
        pixel(&rendered, 11, 11),
        pixel(&base, 11, 11),
        "外接框空角不在描边上"
    );

    for y in 0..rendered.height {
        for x in 0..rendered.width {
            if pixel(&rendered, x, y) != pixel(&base, x, y) {
                assert!(
                    (10..60).contains(&x) && (10..40).contains(&y),
                    "框外像素 ({x},{y}) 不应改变"
                );
            }
        }
    }
}

#[test]
fn render_tiny_ellipse_uses_outer_bounds_fallback_without_panicking() {
    let base = solid_frame(40, 40, [255, 255, 255, 255]);
    let ellipse =
        Annotation::ellipse_from_drag(Point { x: 10.0, y: 10.0 }, Point { x: 13.0, y: 13.0 })
            .expect("3×3 椭圆仍应可构造");
    let rendered = annotate::render(&base, &[ellipse]).expect("小于描边宽的椭圆仍应可渲染");
    assert!(
        changed_pixel_count(&base, &rendered) > 0,
        "退化尺寸退回外接框中心线后仍应可见"
    );
    for y in 0..rendered.height {
        for x in 0..rendered.width {
            if pixel(&rendered, x, y) != pixel(&base, x, y) {
                assert!(
                    (7..17).contains(&x) && (7..17).contains(&y),
                    "外扩不超过半个描边宽，实际 ({x},{y})"
                );
            }
        }
    }
}

#[test]
fn render_line_changes_pixels_only_along_shaft_for_horizontal_vertical_and_diagonal() {
    let base = solid_frame(100, 90, [255, 255, 255, 255]);
    let cases = [
        (
            Point { x: 10.0, y: 20.0 },
            Point { x: 70.0, y: 20.0 },
            (30, 20),
            (30, 30),
        ),
        (
            Point { x: 30.0, y: 10.0 },
            Point { x: 30.0, y: 70.0 },
            (30, 40),
            (45, 40),
        ),
        (
            Point { x: 10.0, y: 70.0 },
            Point { x: 80.0, y: 20.0 },
            (45, 45),
            (45, 60),
        ),
    ];
    for (from, to, on_line, off_line) in cases {
        let line = Annotation::line_from_drag(from, to).expect("有效拖动应产生直线");
        let rendered = annotate::render(&base, &[line]).expect("直线渲染应成功");
        assert!(
            changed_pixel_count(&base, &rendered) > 0,
            "直线应实际改变像素"
        );
        assert_ne!(
            pixel(&rendered, on_line.0, on_line.1),
            pixel(&base, on_line.0, on_line.1),
            "线段经过处 {on_line:?} 应改变"
        );
        assert_eq!(
            pixel(&rendered, off_line.0, off_line.1),
            pixel(&base, off_line.0, off_line.1),
            "线段之外 {off_line:?} 不应改变"
        );
        let min_x = from.x.min(to.x) as u32;
        let max_x = from.x.max(to.x) as u32;
        let min_y = from.y.min(to.y) as u32;
        let max_y = from.y.max(to.y) as u32;
        for y in 0..rendered.height {
            for x in 0..rendered.width {
                if pixel(&rendered, x, y) != pixel(&base, x, y) {
                    assert!(
                        x + 3 >= min_x && x <= max_x + 3 && y + 3 >= min_y && y <= max_y + 3,
                        "默认 4px 描边加抗锯齿不应超出端点包围盒余量，实际 ({x},{y})",
                    );
                }
            }
        }
    }
}

#[test]
fn styled_ellipse_and_line_render_with_selected_color_and_wider_stroke() {
    let base = solid_frame(100, 80, [255, 255, 255, 255]);
    let blue_large = AnnotationStyle {
        color: annotate::Color::rgb(10, 132, 255),
        size: SizeLevel::Large,
        ..AnnotationStyle::default()
    };
    let red_small = AnnotationStyle {
        color: annotate::Color::rgb(255, 59, 48),
        size: SizeLevel::Small,
        ..AnnotationStyle::default()
    };
    let ellipse = Annotation::ellipse_from_drag_with_style(
        Point { x: 10.0, y: 10.0 },
        Point { x: 90.0, y: 70.0 },
        blue_large,
    )
    .unwrap();
    let small_ellipse = Annotation::ellipse_from_drag_with_style(
        Point { x: 10.0, y: 10.0 },
        Point { x: 90.0, y: 70.0 },
        red_small,
    )
    .unwrap();
    let rendered = annotate::render(&base, &[ellipse]).expect("粗椭圆应可渲染");
    let small_rendered = annotate::render(&base, &[small_ellipse]).expect("细椭圆应可渲染");
    let border = pixel(&rendered, 50, 12);
    assert!(
        border[2] > border[0] && border[2] > border[1],
        "椭圆描边应呈现所选蓝色，实际 {border:?}"
    );
    assert!(
        changed_pixel_count(&base, &rendered) > changed_pixel_count(&base, &small_rendered),
        "7px 描边覆盖应多于 2px"
    );

    let line = Annotation::line_from_drag_with_style(
        Point { x: 10.0, y: 40.0 },
        Point { x: 90.0, y: 40.0 },
        blue_large,
    )
    .unwrap();
    let small_line = Annotation::line_from_drag_with_style(
        Point { x: 10.0, y: 40.0 },
        Point { x: 90.0, y: 40.0 },
        red_small,
    )
    .unwrap();
    let rendered_line = annotate::render(&base, &[line]).expect("粗直线应可渲染");
    let small_line_rendered = annotate::render(&base, &[small_line]).expect("细直线应可渲染");
    let shaft = pixel(&rendered_line, 50, 40);
    assert!(
        shaft[2] > shaft[0] && shaft[2] > shaft[1],
        "直线应呈现所选蓝色，实际 {shaft:?}"
    );
    assert!(
        changed_pixel_count(&base, &rendered_line)
            > changed_pixel_count(&base, &small_line_rendered),
        "粗直线覆盖应多于细直线"
    );
}

#[test]
fn ellipse_and_line_share_undo_redo_and_pixel_exact_restore() {
    let base = solid_frame(100, 80, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base.clone());
    session.set_color(annotate::Color::rgb(52, 199, 89));
    session.set_size(SizeLevel::Large);
    session.set_tool(ToolKind::Ellipse);
    assert!(session.add_drag(Point { x: 10.0, y: 10.0 }, Point { x: 80.0, y: 50.0 }));
    session.set_tool(ToolKind::Line);
    assert!(session.add_drag(Point { x: 10.0, y: 70.0 }, Point { x: 90.0, y: 55.0 }));
    assert_eq!(session.annotations().len(), 2);
    let composed = session.compose().expect("椭圆与直线应可合成");
    assert!(changed_pixel_count(&base, &composed) > 0);

    assert!(session.undo(), "撤销直线");
    assert_eq!(session.annotations().len(), 1);
    assert!(matches!(
        session.annotations()[0],
        Annotation::Ellipse { .. }
    ));
    let only_ellipse = session.compose().expect("剩余椭圆应可合成");
    assert_eq!(
        only_ellipse,
        annotate::render(&base, session.annotations()).unwrap()
    );
    assert!(session.undo(), "撤销椭圆");
    assert!(session.annotations().is_empty());
    assert_eq!(session.compose().unwrap(), base, "全部撤销后逐像素恢复底图");
    assert!(session.redo() && session.redo(), "两步都可重做");
    assert_eq!(
        session.compose().unwrap(),
        composed,
        "重做后输出与撤销前一致"
    );
}

#[test]
fn select_hit_test_and_delete_cover_ellipse_and_line() {
    let ellipse =
        Annotation::ellipse_from_drag(Point { x: 10.0, y: 10.0 }, Point { x: 90.0, y: 70.0 })
            .unwrap();
    let line =
        Annotation::line_from_drag(Point { x: 10.0, y: 70.0 }, Point { x: 90.0, y: 10.0 }).unwrap();
    let annotations = vec![ellipse.clone(), line.clone()];
    assert_eq!(
        annotate::tools::hit_test_any(&annotations, Point { x: 50.0, y: 40.0 }),
        Some(1),
        "交叉点应命中更上层的直线"
    );
    assert_eq!(
        annotate::tools::hit_test_any(&annotations, Point { x: 50.0, y: 22.0 }),
        Some(0),
        "只落在椭圆内部时命中椭圆"
    );
    assert_eq!(
        annotate::tools::hit_test_any(&annotations, Point { x: 90.0, y: 10.0 }),
        Some(1),
        "直线端点应可命中"
    );
    assert_eq!(
        annotate::tools::hit_test_any(&annotations, Point { x: 11.0, y: 11.0 }),
        None,
        "椭圆外接框空角不命中"
    );
    assert_eq!(
        annotate::tools::hit_test_any(&annotations, Point { x: 2.0, y: 2.0 }),
        None
    );
    assert!(ToolKind::Ellipse.hit_test(&ellipse, Point { x: 50.0, y: 22.0 }));
    assert!(!ToolKind::Ellipse.hit_test(&ellipse, Point { x: 11.0, y: 11.0 }));
    assert!(
        ToolKind::Line.hit_test(&line, Point { x: 50.0, y: 42.0 }),
        "距线段 2px 在容差内"
    );
    assert!(!ToolKind::Line.hit_test(&line, Point { x: 50.0, y: 55.0 }));
    assert!(ToolKind::Line.hit_test(&line, Point { x: 90.0, y: 10.0 }));

    let base = solid_frame(100, 80, [255, 255, 255, 255]);
    let mut session = AnnotationSession::open(base.clone());
    session.set_tool(ToolKind::Ellipse);
    assert!(session.add_drag(Point { x: 10.0, y: 10.0 }, Point { x: 90.0, y: 70.0 }));
    session.set_tool(ToolKind::Line);
    assert!(session.add_drag(Point { x: 10.0, y: 70.0 }, Point { x: 90.0, y: 10.0 }));
    session.set_tool(ToolKind::Select);
    assert_eq!(session.select_at(Point { x: 50.0, y: 40.0 }), Some(1));
    assert_eq!(session.selected_bounds(), Some(line.bounds()));
    assert!(session.delete_selected(), "应删除选中的直线");
    assert_eq!(session.annotations().len(), 1);
    assert_eq!(session.annotations()[0], ellipse);
    assert_eq!(
        session.compose().unwrap(),
        annotate::render(&base, &[ellipse]).unwrap(),
        "删除只移除目标，椭圆输出不变"
    );
    assert!(session.undo(), "撤销删除应恢复两条");
    assert_eq!(session.annotations().len(), 2);
    assert!(session.can_redo());
}
#[test]
fn custom_width_boundaries_render_within_bounds_for_all_stroke_tools() {
    let base = solid_frame(120, 100, [255, 255, 255, 255]);
    for width in [1.0f32, 24.0] {
        for tool in [
            ToolKind::Rect,
            ToolKind::Ellipse,
            ToolKind::Line,
            ToolKind::Arrow,
            ToolKind::Freehand,
        ] {
            let style = AnnotationStyle {
                custom_stroke_width: Some(width),
                ..AnnotationStyle::default()
            };
            let annotation = match tool {
                ToolKind::Freehand => {
                    let points = [
                        Point { x: 10.0, y: 10.0 },
                        Point { x: 60.0, y: 50.0 },
                        Point { x: 100.0, y: 20.0 },
                    ];
                    Annotation::freehand_from_points_with_style(&points, style).unwrap()
                }
                _ => tool
                    .build_from_drag_with_style(
                        Point { x: 20.0, y: 20.0 },
                        Point { x: 90.0, y: 70.0 },
                        style,
                    )
                    .unwrap(),
            };
            let (bx, by, bw, bh) = annotation.bounds();
            let rendered = annotate::render(&base, std::slice::from_ref(&annotation))
                .expect("极值宽度应可渲染");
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
                        "{tool:?} 宽度 {width} 像素 ({x},{y}) 超出包围盒 ({bx},{by},{bw},{bh})"
                    );
                }
            }
            assert!(changed > 0, "{tool:?} 宽度 {width} 应有可见像素");
        }
    }
}
