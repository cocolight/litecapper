use std::rc::Rc;
use std::sync::{Arc, Mutex};

use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

use litecapper::annotate::{Annotation, ArrowStyle, Point, ToolKind};
use litecapper::app::capture_flow::{Epoch, OutputGate, PreviewQueue};
use litecapper::app::capture_workspace::RegionDraft;
use litecapper::capture::Frame;
use litecapper::export::LatestFrame;
use litecapper::region::Selection;
use litecapper::settings::Settings;

use crate::{MainWindow, RegionOverlay};

use super::OverlayRuntime;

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

fn overlay(tool: ToolKind, style: ArrowStyle) -> (Rc<RegionOverlay>, Rc<OverlayRuntime>) {
    let mut draft = RegionDraft::from_frozen(
        &frame(200, 120),
        Selection {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 120.0,
        },
        1.0,
    )
    .expect("测试选区有效");
    draft.set_tool(tool);
    draft.set_arrow_style(style);
    draft.set_size(litecapper::annotate::SizeLevel::Large);
    let draft = Arc::new(Mutex::new(Some(draft)));
    let settings = Arc::new(Mutex::new(Settings::default()));
    let app = MainWindow::new().expect("无窗口后端可创建主窗口");
    let view = Rc::new(RegionOverlay::new().expect("无窗口后端可创建遮罩"));
    let rt = OverlayRuntime::new(
        app.as_weak(),
        LatestFrame::default(),
        Arc::clone(&draft),
        Arc::new(Mutex::new(PreviewQueue::new())),
        Arc::new(OutputGate::new(Arc::new(Epoch::default()))),
        settings,
        Arc::new(Mutex::new(None)),
        false,
    );
    rt.bind(&view);
    (view, rt)
}

fn points(model: &slint::ModelRc<crate::FreehandPoint>) -> Vec<Point> {
    model.iter().map(|p| Point { x: p.x, y: p.y }).collect()
}

fn pointer_moved(view: &RegionOverlay, x: f32, y: f32) {
    view.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
}

fn pointer_pressed(view: &RegionOverlay, x: f32, y: f32) {
    pointer_moved(view, x, y);
    view.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
}

fn pointer_released(view: &RegionOverlay, x: f32, y: f32) {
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

fn overlay_real_pointer_drag_previews_arrows_without_restyling_previous_annotation() {
    const WIDTH: u32 = 800;
    const HEIGHT: u32 = 630;
    let mut draft = RegionDraft::from_frozen(
        &frame(WIDTH, HEIGHT),
        Selection {
            x: 0.0,
            y: 0.0,
            width: WIDTH as f32,
            height: HEIGHT as f32,
        },
        1.0,
    )
    .expect("测试选区有效");
    draft.set_tool(ToolKind::Arrow);
    let draft = Arc::new(Mutex::new(Some(draft)));
    let settings = Arc::new(Mutex::new(Settings::default()));
    let app = MainWindow::new().expect("无窗口后端可创建主窗口");
    let view = Rc::new(RegionOverlay::new().expect("无窗口后端可创建遮罩"));
    let rt = OverlayRuntime::new(
        app.as_weak(),
        LatestFrame::default(),
        Arc::clone(&draft),
        Arc::new(Mutex::new(PreviewQueue::new())),
        Arc::new(OutputGate::new(Arc::new(Epoch::default()))),
        settings,
        Arc::new(Mutex::new(None)),
        false,
    );
    rt.bind(&view);
    view.window().set_size(LogicalSize::new(1000.0, 900.0));
    view.show().expect("无窗口后端可展示遮罩");
    {
        let guard = draft.lock().unwrap();
        crate::shell::overlay::workspace::publish_draft_geometry(&view, guard.as_ref().unwrap());
    }
    view.set_editing(true);
    view.set_delivering(false);
    view.invoke_annotation_tool_changed(1);
    view.invoke_annotation_color_changed(0);
    view.invoke_annotation_size_changed(1);
    view.invoke_annotation_arrow_style_changed(0);
    let first_style = {
        let guard = draft.lock().unwrap();
        let style = guard.as_ref().unwrap().session().style();
        (style.color, style.size.stroke_width(), style.arrow_style)
    };

    pointer_pressed(&view, 120.0, 200.0);
    assert!(
        view.get_arrow_geometry().row_count() == 0,
        "遮罩按下时不应显示上一条或零长度箭头"
    );
    pointer_moved(&view, 220.0, 240.0);
    let half: Vec<f32> = view.get_arrow_geometry().iter().collect();
    assert_eq!(half.len(), 23, "遮罩左键移动中应实时显示箭头");
    assert!(
        half[6] > half[0] && half[7] > half[1],
        "预览应跟随当前拖动方向"
    );
    pointer_moved(&view, 320.0, 290.0);
    let live: Vec<f32> = view.get_arrow_geometry().iter().collect();
    assert_eq!(live.len(), 23);
    assert!(
        live[6] > half[6] && live[7] > half[7],
        "继续移动应更新箭头端点"
    );
    assert!(
        draft
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .annotations()
            .is_empty(),
        "松手前不提交"
    );
    pointer_released(&view, 320.0, 290.0);
    let first = {
        let guard = draft.lock().unwrap();
        let annotations = guard.as_ref().unwrap().annotations();
        assert_eq!(annotations.len(), 1, "松手只提交一条箭头");
        let first = annotations[0].clone();
        assert_eq!(arrow_style(&first), first_style);
        first
    };
    let first_geometry: Vec<f32> = view.get_arrow_geometry().iter().collect();
    assert_eq!(first_geometry.len(), 23, "松手后保留最终几何直到位图交付");

    view.invoke_annotation_color_changed(3);
    view.invoke_annotation_size_changed(2);
    let new_style = {
        let guard = draft.lock().unwrap();
        let draft = guard.as_ref().unwrap();
        let style = draft.session().style();
        assert_ne!(style.color, first_style.0);
        assert_ne!(style.size.stroke_width(), first_style.1);
        assert_eq!(draft.annotations(), std::slice::from_ref(&first));
        (style.color, style.size.stroke_width())
    };
    pointer_pressed(&view, 460.0, 360.0);
    assert!(
        view.get_arrow_geometry().row_count() == 0,
        "新拖动按下必须清除上一条箭头几何"
    );
    {
        let guard = draft.lock().unwrap();
        let draft = guard.as_ref().unwrap();
        assert_eq!(
            draft.annotations(),
            std::slice::from_ref(&first),
            "开始新拖动不改旧箭头"
        );
        assert_eq!(arrow_style(&draft.annotations()[0]), first_style);
    }
    pointer_moved(&view, 600.0, 300.0);
    let second_geometry: Vec<f32> = view.get_arrow_geometry().iter().collect();
    assert_eq!(second_geometry.len(), 23, "新箭头移动中应显示自己的几何");
    assert_ne!(
        &second_geometry[4..8],
        &first_geometry[4..8],
        "不能复用上一条箭头的几何"
    );
    {
        let guard = draft.lock().unwrap();
        let draft = guard.as_ref().unwrap();
        assert_eq!(draft.annotations(), std::slice::from_ref(&first));
        assert_eq!(
            arrow_style(&draft.annotations()[0]),
            first_style,
            "预览期间旧箭头保持原样式"
        );
    }
    pointer_released(&view, 600.0, 300.0);
    {
        let mut guard = draft.lock().unwrap();
        let draft = guard.as_mut().unwrap();
        assert_eq!(draft.annotations().len(), 2);
        assert_eq!(
            draft.annotations()[0],
            first,
            "提交新箭头后旧箭头仍为原样式"
        );
        assert_eq!(
            arrow_style(&draft.annotations()[1]),
            (new_style.0, new_style.1, first_style.2)
        );
        assert_eq!(draft.undo_depth(), 2, "两条箭头各占一步草稿历史");
        assert!(draft.undo());
        assert_eq!(draft.annotations(), std::slice::from_ref(&first));
    }
}

pub(crate) fn overlay_real_callbacks_cover_arrow_freehand_cancel_and_poison_boundaries() {
    // 1. 箭头实时几何来自共享 helper，越界终点按裁剪后的端点显示，松手才写草稿。
    let (view, rt) = overlay(ToolKind::Arrow, ArrowStyle::TaperedSolid);
    view.invoke_annotation_drag_updated(20.0, 20.0, 130.0, 70.0, 200.0, 120.0);
    let live: Vec<f32> = view.get_arrow_geometry().iter().collect();
    assert_eq!(live.len(), 23);
    assert!((live[6] - 130.0).abs() < 0.01 && (live[7] - 70.0).abs() < 0.01);
    assert_eq!(&live[20..23], &[0.0, 0.0, 1.0], "渐粗标记由 Rust 发布");
    assert!(
        rt.draft
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .annotations()
            .is_empty()
    );
    view.invoke_annotation_drag_updated(20.0, 20.0, 450.0, 119.0, 200.0, 120.0);
    let clipped: Vec<f32> = view.get_arrow_geometry().iter().collect();
    assert!(clipped[6] <= 200.0 && clipped[6] > 130.0);
    view.invoke_annotation_drag_finished(20.0, 20.0, 450.0, 119.0, 200.0, 120.0);
    view.invoke_annotation_drag_finished(20.0, 20.0, 180.0, 80.0, 200.0, 120.0);
    {
        let guard = rt.draft.lock().unwrap();
        let draft = guard.as_ref().unwrap();
        assert_eq!(draft.annotations().len(), 2, "两次松开各提交一条箭头");
        assert!(
            matches!(&draft.annotations()[0], Annotation::Arrow { to, arrow_style: ArrowStyle::TaperedSolid, .. } if to.x <= 200.0 && to.x > 130.0)
        );
        assert_eq!(draft.undo_depth(), 2);
        assert!(view.get_can_undo());
    }

    // 2. 画笔经遮罩真实回调提交，Rust 缓冲发布四个预览点；轻点/重复结束不写历史。
    rt.draft
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .set_tool(ToolKind::Freehand);
    view.invoke_annotation_freehand_started(20.0, 20.0, 200.0, 120.0);
    view.invoke_annotation_freehand_moved(30.0, 25.0, 200.0, 120.0);
    view.invoke_annotation_freehand_moved(45.0, 32.0, 200.0, 120.0);
    assert_eq!(view.get_freehand_points().row_count(), 3);
    view.invoke_annotation_freehand_finished(60.0, 38.0, 200.0, 120.0);
    assert_eq!(
        points(&view.get_freehand_points()),
        vec![
            Point { x: 20.0, y: 20.0 },
            Point { x: 30.0, y: 25.0 },
            Point { x: 45.0, y: 32.0 },
            Point { x: 60.0, y: 38.0 },
        ]
    );
    {
        let mut guard = rt.draft.lock().unwrap();
        let draft = guard.as_mut().unwrap();
        assert_eq!(draft.annotations().len(), 3);
        assert!(
            matches!(&draft.annotations()[2], Annotation::Freehand { points, .. } if points.len() >= 2)
        );
        let arrow = draft.annotations()[0].clone();
        assert!(draft.undo());
        assert_eq!(draft.annotations().len(), 2, "撤销只移除最后一条画笔");
        assert_eq!(draft.annotations()[0], arrow);
        assert!(draft.redo());
        assert_eq!(draft.undo_depth(), 3);
    }
    view.invoke_annotation_freehand_finished(70.0, 40.0, 200.0, 120.0);
    view.invoke_annotation_freehand_moved(75.0, 42.0, 200.0, 120.0);
    assert_eq!(
        rt.draft
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .annotations()
            .len(),
        3
    );

    // 3. 起点在图像外：只显示指针轨迹，不产生可提交的物理样本。
    view.invoke_annotation_freehand_started(240.0, 20.0, 200.0, 120.0);
    view.invoke_annotation_freehand_moved(50.0, 30.0, 200.0, 120.0);
    view.invoke_annotation_freehand_finished(60.0, 40.0, 200.0, 120.0);
    assert_eq!(
        rt.draft
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .annotations()
            .len(),
        3
    );

    // 4. 拖动中草稿被清空：显示与缓冲立即撤销，松手不提交半笔。
    view.invoke_annotation_freehand_started(10.0, 10.0, 200.0, 120.0);
    view.invoke_annotation_freehand_moved(25.0, 15.0, 200.0, 120.0);
    *rt.draft.lock().unwrap() = None;
    view.invoke_annotation_freehand_moved(35.0, 20.0, 200.0, 120.0);
    assert_eq!(view.get_freehand_points().row_count(), 0);
    view.invoke_annotation_freehand_finished(40.0, 22.0, 200.0, 120.0);
    assert_eq!(view.get_freehand_points().row_count(), 0);
    assert!(!rt.freehand_points.borrow().is_active());

    // 5. 锁中毒不恢复旧草稿，清空可见预览且不放行提交。
    let (poisoned, bad_rt) = overlay(ToolKind::Freehand, ArrowStyle::SingleSolid);
    poisoned.invoke_annotation_freehand_started(10.0, 10.0, 200.0, 120.0);
    let slot = Arc::clone(&bad_rt.draft);
    let _ = std::panic::catch_unwind(move || {
        let _held = slot.lock().unwrap();
        panic!("test-only poison");
    });
    poisoned.invoke_annotation_freehand_moved(20.0, 15.0, 200.0, 120.0);
    assert_eq!(poisoned.get_freehand_points().row_count(), 0);
    assert!(!bad_rt.freehand_points.borrow().is_active());
    poisoned.invoke_annotation_freehand_finished(30.0, 20.0, 200.0, 120.0);
    assert_eq!(poisoned.get_freehand_points().row_count(), 0);
    assert!(bad_rt.draft.lock().is_err());

    overlay_real_pointer_drag_previews_arrows_without_restyling_previous_annotation();
}

#[test]
fn overlay_stroke_width_callback_clamps_and_keeps_preview_in_sync() {
    // 遮罩回调需要 Slint 平台；与编辑器测试共用同一后端初始化。
    crate::shell::test_support::init_backend();
    let (view, rt) = overlay(ToolKind::Rect, ArrowStyle::SingleSolid);
    view.invoke_annotation_stroke_width_changed(12);
    assert_eq!(view.get_stroke_width_value(), 12);
    assert_eq!(view.get_annotation_stroke_width(), 12.0);
    {
        let guard = rt.draft.lock().unwrap();
        let draft = guard.as_ref().unwrap();
        assert_eq!(draft.stroke_width(), 12.0);
        assert!(draft.annotations().is_empty(), "调宽度不产生标注或历史");
    }
    view.invoke_annotation_stroke_width_changed(99);
    assert_eq!(view.get_stroke_width_value(), 24);
    assert_eq!(view.get_annotation_stroke_width(), 24.0);
    view.invoke_annotation_size_changed(0);
    assert_eq!(view.get_stroke_width_value(), 2);
    assert_eq!(view.get_annotation_stroke_width(), 2.0);
}
