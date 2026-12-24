//! 长时重复与资源生命周期回归：高频切换/提交/撤销不泄漏历史或预览，字体初始化并发安全。
use litecapper::annotate::{self, Annotation, Color, Point, ToolKind};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::annotation_controls::{
    StrokeBuffer, select_arrow_style, select_color, select_size, select_tool,
};
use litecapper::capture::Frame;

fn frame() -> Frame {
    Frame {
        width: 64,
        height: 48,
        rgba: vec![255; 64 * 48 * 4],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

#[test]
fn rapid_controls_and_strokes_keep_history_bounded_and_release_preview() {
    let mut session = AnnotationSession::open(frame());
    let mut buffer = StrokeBuffer::default();
    let mut applied = 0usize;
    for i in 0..12_000 {
        // 有效与越界交替，检查索引拒绝不留下部分修改。
        let tool = i % 11;
        let before = session.tool();
        if select_tool(&mut session, tool).is_none() {
            assert_eq!(session.tool(), before);
        }
        assert!(select_tool(&mut session, 10).is_some());
        assert!(select_color(&mut session, i % 8).is_some());
        assert!(select_color(&mut session, -1).is_none());
        assert!(select_size(&mut session, i % 3).is_some());
        assert!(select_size(&mut session, 99).is_none());
        assert!(select_arrow_style(&mut session, i % 5).is_some());
        assert!(select_arrow_style(&mut session, 99).is_none());
        buffer.begin(Some(Point { x: 2.0, y: 2.0 }), Point { x: 2.0, y: 2.0 });
        for step in 1..=16 {
            let p = Point {
                x: 2.0 + step as f32,
                y: 2.0 + (i % 5) as f32 + step as f32 * 0.25,
            };
            if i % 7 == 0 && step == 8 {
                buffer.push(None, p);
            } else {
                assert!(buffer.push(Some(p), p));
            }
        }
        let points = buffer.finish(Some(Point { x: 24.0, y: 15.0 }), Point { x: 24.0, y: 15.0 });
        assert_eq!(
            points.len(),
            if i % 7 == 0 { 17 } else { 18 },
            "无效物理采样只留在预览"
        );
        assert_eq!(buffer.preview().len(), 18, "结束保留最终预览至下一笔");
        assert!(!buffer.is_active());
        if i % 3 == 0 {
            assert!(session.add_freehand(&points));
            applied += 1;
        }
        if i % 2 == 0 && session.can_undo() {
            assert!(session.undo());
            applied -= 1;
        }
    }
    // 撤销与重做严格成对，无任何历史泄漏。
    while session.can_undo() {
        assert!(session.undo());
        applied -= 1;
    }
    assert_eq!(applied, 0);
    assert!(session.annotations().is_empty());
    while session.can_redo() {
        assert!(session.redo());
        applied += 1;
    }
    assert!(applied > 0);
    while session.undo() {}
    buffer.clear();
    assert!(buffer.preview().is_empty());
    assert!(
        buffer
            .finish(Some(Point { x: 1.0, y: 1.0 }), Point { x: 1.0, y: 1.0 })
            .is_empty()
    );
}

#[test]
fn concurrent_font_warmup_finishes_and_text_remains_renderable() {
    let workers: Vec<_> = (0..8)
        .map(|_| std::thread::spawn(annotate::warm_up_font_system))
        .collect();
    for worker in workers {
        worker.join().expect("并发字体预热不得 panic");
    }
    // 预热后真实排版与栅格化仍成功，确保 OnceLock 初始化未留下半成品。
    annotate::warm_up_font_system();
    let mut session = AnnotationSession::open(frame());
    session.set_tool(ToolKind::Text);
    session.set_color(Color::rgb(255, 255, 255));
    session.set_text_anchor(Some(Point { x: 8.0, y: 8.0 }));
    assert!(session.add_text("并发预热后文字"));
    let annotations = session.annotations();
    if !annotations.is_empty() {
        assert!(matches!(annotations[0], Annotation::Text { .. }));
        let rendered = annotate::render(session.base(), annotations).expect("文字渲染应成功");
        assert_eq!((rendered.width, rendered.height), (64, 48));
    }
}
