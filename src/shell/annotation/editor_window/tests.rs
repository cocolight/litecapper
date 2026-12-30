//! 通过 Slint 实际生成的回调入口驱动标注窗口，验证接线后的状态与预览发布。
use std::sync::{Arc, Mutex};

use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

use litecapper::annotate::{Annotation, ArrowStyle, Point};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::annotation_controls::{select_arrow_style, select_tool};
use litecapper::capture::Frame;
use litecapper::settings::Settings;

use super::EditorHost;

fn frame(width: u32, height: u32) -> Frame {
    Frame {
        width,
        height,
        rgba: vec![255; (width * height * 4) as usize],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

fn ready_host(width: u32, height: u32, tool: i32) -> EditorHost {
    let host = EditorHost::new(Arc::new(Mutex::new(Settings::default())));
    let mut guard = host.session.lock().unwrap();
    let mut session = AnnotationSession::open(frame(width, height));
    select_tool(&mut session, tool).expect("测试工具索引有效");
    *guard = Some(session);
    drop(guard);
    host.view.set_image_physical_width(width as f32);
    host.view.set_image_physical_height(height as f32);
    host.wire_gestures();
    host
}

fn points(model: &slint::ModelRc<crate::FreehandPoint>) -> Vec<Point> {
    model.iter().map(|p| Point { x: p.x, y: p.y }).collect()
}

fn floats(model: &slint::ModelRc<f32>) -> Vec<f32> {
    model.iter().collect()
}

fn pointer_moved(view: &crate::AnnotationEditor, x: f32, y: f32) {
    view.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
}

fn pointer_pressed(view: &crate::AnnotationEditor, x: f32, y: f32) {
    pointer_moved(view, x, y);
    view.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
}

fn pointer_released(view: &crate::AnnotationEditor, x: f32, y: f32) {
    view.window().dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
}

fn arrow_style(annotation: &Annotation) -> (litecapper::annotate::Color, f32, ArrowStyle) {
    match annotation {
        Annotation::Arrow {
            color,
            stroke_width,
            arrow_style,
            ..
        } => (*color, *stroke_width, *arrow_style),
        other => panic!("应为箭头，实际 {other:?}"),
    }
}

fn editor_real_pointer_drag_previews_arrows_without_restyling_previous_annotation() {
    let host = ready_host(800, 630, 1);
    host.wire_tools();
    host.view.show().expect("无窗口后端可展示编辑器");
    host.view.window().set_size(LogicalSize::new(800.0, 720.0));
    host.view.set_active_tool(1);
    host.view.invoke_color_changed(0);
    host.view.invoke_size_changed(1);
    host.view.invoke_arrow_style_changed(0);
    let first_style = {
        let guard = host.session.lock().unwrap();
        let style = guard.as_ref().unwrap().style();
        (style.color, style.size.stroke_width(), style.arrow_style)
    };

    // 真实指针按下只建立拖动；移动中即发布几何，松手前不提交任何标注。
    pointer_pressed(&host.view, 120.0, 200.0);
    assert!(
        host.view.get_arrow_geometry().row_count() == 0,
        "按下时不应显示上一条或零长度箭头"
    );
    pointer_moved(&host.view, 220.0, 240.0);
    let half = floats(&host.view.get_arrow_geometry());
    assert_eq!(half.len(), 23, "左键移动中应实时显示箭头");
    assert!(
        half[6] > half[0] && half[7] > half[1],
        "预览应跟随当前拖动方向"
    );
    pointer_moved(&host.view, 320.0, 290.0);
    let live = floats(&host.view.get_arrow_geometry());
    assert_eq!(live.len(), 23);
    assert!(
        live[6] > half[6] && live[7] > half[7],
        "继续移动应更新箭头端点"
    );
    assert!(
        host.session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .annotations()
            .is_empty(),
        "松手前不提交"
    );
    pointer_released(&host.view, 320.0, 290.0);
    let first = {
        let guard = host.session.lock().unwrap();
        let session = guard.as_ref().unwrap();
        assert_eq!(session.annotations().len(), 1, "松手只提交一条箭头");
        let first = session.annotations()[0].clone();
        assert_eq!(arrow_style(&first), first_style);
        first
    };
    let first_geometry = floats(&host.view.get_arrow_geometry());
    assert_eq!(first_geometry.len(), 23, "松手后保留最终几何直到位图交付");

    // 样式切换只影响下一条。旧标注已提交内容不变，按下新箭头时旧矢量几何被清掉，
    // 不再把上一条箭头用新颜色/粗细重画。
    host.view.invoke_color_changed(3);
    host.view.invoke_size_changed(2);
    let new_style = {
        let guard = host.session.lock().unwrap();
        let session = guard.as_ref().unwrap();
        let style = session.style();
        assert_ne!(style.color, first_style.0);
        assert_ne!(style.size.stroke_width(), first_style.1);
        assert_eq!(session.annotations(), std::slice::from_ref(&first));
        (style.color, style.size.stroke_width())
    };
    pointer_pressed(&host.view, 460.0, 360.0);
    assert!(
        host.view.get_arrow_geometry().row_count() == 0,
        "新拖动按下必须清除上一条箭头几何"
    );
    {
        let guard = host.session.lock().unwrap();
        let session = guard.as_ref().unwrap();
        assert_eq!(
            session.annotations(),
            std::slice::from_ref(&first),
            "开始新拖动不改旧箭头"
        );
        assert_eq!(arrow_style(&session.annotations()[0]), first_style);
    }
    pointer_moved(&host.view, 600.0, 300.0);
    let second_geometry = floats(&host.view.get_arrow_geometry());
    assert_eq!(second_geometry.len(), 23, "新箭头移动中应显示自己的几何");
    assert_ne!(
        &second_geometry[4..8],
        &first_geometry[4..8],
        "不能复用上一条箭头的几何"
    );
    {
        let guard = host.session.lock().unwrap();
        let session = guard.as_ref().unwrap();
        assert_eq!(session.annotations(), std::slice::from_ref(&first));
        assert_eq!(
            arrow_style(&session.annotations()[0]),
            first_style,
            "预览期间旧箭头保持原样式"
        );
    }
    pointer_released(&host.view, 600.0, 300.0);
    {
        let mut guard = host.session.lock().unwrap();
        let session = guard.as_mut().unwrap();
        assert_eq!(session.annotations().len(), 2);
        assert_eq!(
            session.annotations()[0],
            first,
            "提交新箭头后旧箭头仍为原样式"
        );
        assert_eq!(
            arrow_style(&session.annotations()[1]),
            (new_style.0, new_style.1, first_style.2)
        );
        assert!(session.undo(), "新箭头单独占一步历史");
        assert_eq!(session.annotations(), std::slice::from_ref(&first));
    }
}

#[test]
fn editor_real_callbacks_cover_arrow_freehand_cancel_and_poison_boundaries() {
    // 使用 Slint 官方无窗口后端；共享 Once 避免与遮罩测试争用全局平台。
    crate::shell::test_support::init_backend();

    // 1. 箭头：拖动中发布 23 槽位几何，松手提交一次；越界终点先裁剪再生成预览和最终标注。
    let host = ready_host(200, 120, 1);
    {
        let mut guard = host.session.lock().unwrap();
        let session = guard.as_mut().unwrap();
        select_arrow_style(session, 3).unwrap();
        host.view
            .set_annotation_stroke_width(session.style().size.stroke_width());
        host.view.set_arrow_style_index(3);
    }
    host.view
        .invoke_drag_updated(20.0, 20.0, 120.0, 60.0, 200.0, 120.0);
    let live = floats(&host.view.get_arrow_geometry());
    assert_eq!(live.len(), 23, "拖动中必须发布完整几何");
    assert!((live[6] - 120.0).abs() < 0.01 && (live[7] - 60.0).abs() < 0.01);
    assert_eq!(live[20], 1.0, "双开样式标记来自 Rust");
    assert_eq!(live[21], 1.0);
    {
        let guard = host.session.lock().unwrap();
        assert!(
            guard.as_ref().unwrap().drag_preview().is_none(),
            "箭头只发布几何预览，不生成栅格候选"
        );
        assert!(
            guard.as_ref().unwrap().annotations().is_empty(),
            "移动不提交"
        );
    }
    host.view
        .invoke_drag_updated(20.0, 20.0, 400.0, 119.0, 200.0, 120.0);
    let clipped = floats(&host.view.get_arrow_geometry());
    assert!(
        clipped[6] <= 200.0 && clipped[6] > 120.0,
        "预览终点先映射裁剪再发布: {clipped:?}"
    );
    host.view
        .invoke_drag_finished(20.0, 20.0, 400.0, 119.0, 200.0, 120.0);
    {
        let guard = host.session.lock().unwrap();
        let session = guard.as_ref().unwrap();
        assert!(session.drag_preview().is_none());
        assert_eq!(session.annotations().len(), 1);
        match &session.annotations()[0] {
            Annotation::Arrow {
                from,
                to,
                arrow_style,
                ..
            } => {
                assert_eq!(*from, Point { x: 20.0, y: 20.0 });
                assert!(to.x <= 200.0 && to.x > 120.0, "提交终点已裁剪");
                assert_eq!(*arrow_style, ArrowStyle::DoubleOpen);
            }
            other => panic!("应为箭头，实际 {other:?}"),
        }
        assert!(session.can_undo());
    }

    // 2. 画笔：实际 started/moved/finished 回调；模型只发布 Rust 缓冲的预览，提交是一条可逆历史。
    {
        let mut guard = host.session.lock().unwrap();
        select_tool(guard.as_mut().unwrap(), 10).unwrap();
    }
    host.view.invoke_freehand_started(20.0, 20.0, 200.0, 120.0);
    assert_eq!(
        points(&host.view.get_freehand_points()),
        vec![Point { x: 20.0, y: 20.0 }]
    );
    host.view.invoke_freehand_moved(32.0, 26.0, 200.0, 120.0);
    host.view.invoke_freehand_moved(48.0, 35.0, 200.0, 120.0);
    assert_eq!(host.view.get_freehand_points().row_count(), 3);
    host.view.invoke_freehand_finished(70.0, 42.0, 200.0, 120.0);
    assert_eq!(
        points(&host.view.get_freehand_points()),
        vec![
            Point { x: 20.0, y: 20.0 },
            Point { x: 32.0, y: 26.0 },
            Point { x: 48.0, y: 35.0 },
            Point { x: 70.0, y: 42.0 },
        ],
        "完成后保留最终预览"
    );
    {
        let mut guard = host.session.lock().unwrap();
        let session = guard.as_mut().unwrap();
        assert_eq!(session.annotations().len(), 2);
        assert!(
            matches!(&session.annotations()[1], Annotation::Freehand { points, .. } if points.len() >= 2)
        );
        let arrow_before = session.annotations()[0].clone();
        assert!(session.undo());
        assert_eq!(session.annotations().len(), 1);
        assert_eq!(session.annotations()[0], arrow_before, "撤销只移除画笔");
        assert!(session.redo());
        assert_eq!(session.annotations().len(), 2);
    }
    // 没有开始的 finished 或结束后再 moved 都不能重复提交。
    host.view.invoke_freehand_finished(30.0, 30.0, 200.0, 120.0);
    host.view.invoke_freehand_moved(35.0, 35.0, 200.0, 120.0);
    assert_eq!(
        host.session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .annotations()
            .len(),
        2
    );

    // 3. 起点在截图外：可显示指针预览，但绝不进入物理轨迹、不新增标注。
    host.view.invoke_freehand_started(220.0, 20.0, 200.0, 120.0);
    host.view.invoke_freehand_moved(50.0, 30.0, 200.0, 120.0);
    host.view.invoke_freehand_finished(60.0, 40.0, 200.0, 120.0);
    assert_eq!(
        host.session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .annotations()
            .len(),
        2
    );

    // 4. 一笔进行中会话被关闭：缓冲和界面预览一起清空，不提交半笔。
    host.view.invoke_freehand_started(20.0, 20.0, 200.0, 120.0);
    host.view.invoke_freehand_moved(35.0, 25.0, 200.0, 120.0);
    *host.session.lock().unwrap() = None;
    host.view.invoke_freehand_moved(45.0, 30.0, 200.0, 120.0);
    assert_eq!(
        host.view.get_freehand_points().row_count(),
        0,
        "会话丢失即清除可见预览"
    );
    assert_eq!(
        points(&host.view.get_freehand_points()),
        Vec::<Point>::new()
    );
    host.view.invoke_freehand_finished(50.0, 32.0, 200.0, 120.0);
    assert_eq!(host.view.get_freehand_points().row_count(), 0);
    assert!(!host.freehand_points.borrow().is_active());

    // 5. 锁中毒：记录由诊断模块负责，这里验证所有回调都安全清空且不恢复损坏状态。
    let poisoned = ready_host(200, 120, 10);
    poisoned
        .view
        .invoke_freehand_started(10.0, 10.0, 200.0, 120.0);
    let session = Arc::clone(&poisoned.session);
    let _ = std::panic::catch_unwind(move || {
        let _held = session.lock().unwrap();
        panic!("test-only poison");
    });
    poisoned
        .view
        .invoke_freehand_moved(20.0, 15.0, 200.0, 120.0);
    assert_eq!(poisoned.view.get_freehand_points().row_count(), 0);
    assert!(!poisoned.freehand_points.borrow().is_active());
    poisoned
        .view
        .invoke_freehand_finished(30.0, 20.0, 200.0, 120.0);
    assert_eq!(poisoned.view.get_freehand_points().row_count(), 0);
    assert!(
        poisoned.session.lock().is_err(),
        "不得以 into_inner 私自恢复中毒状态"
    );

    editor_real_pointer_drag_previews_arrows_without_restyling_previous_annotation();

    // 同一线程内继续运行遮罩真实回调，Slint 无窗口平台每线程只能初始化一次。
    crate::shell::overlay::runtime::tests::overlay_real_callbacks_cover_arrow_freehand_cancel_and_poison_boundaries();
}

#[test]
fn real_stroke_width_callback_updates_session_and_ui_without_touching_existing_annotations() {
    crate::shell::test_support::init_backend();
    let host = ready_host(200, 120, 0);
    host.wire_tools();
    host.view.invoke_stroke_width_changed(12);
    assert_eq!(host.view.get_stroke_width_value(), 12);
    assert_eq!(host.view.get_annotation_stroke_width(), 12.0);
    {
        let guard = host.session.lock().unwrap();
        let session = guard.as_ref().unwrap();
        assert_eq!(session.stroke_width(), 12.0);
        assert!(session.annotations().is_empty(), "调宽度不产生标注或历史");
    }
    host.view.invoke_stroke_width_changed(99);
    assert_eq!(host.view.get_stroke_width_value(), 24);
    assert_eq!(host.view.get_annotation_stroke_width(), 24.0);
    host.view.invoke_size_changed(0);
    assert_eq!(host.view.get_stroke_width_value(), 2, "点细档回到 2px 预设");
    assert_eq!(host.view.get_annotation_stroke_width(), 2.0);
}
fn _unused_placeholder() {}
