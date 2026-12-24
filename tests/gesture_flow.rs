// 应用层手势编排的双宿主一致性：同一流程直接作用于独立会话与遮罩草稿。
use litecapper::annotate::{Annotation, ArrowStyle, Color, Point, SizeLevel, ToolKind};
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::annotation_controls::StrokeBuffer;
use litecapper::app::capture_workspace::RegionDraft;
use litecapper::app::gesture_flow::{
    self, DragOutcome, FreehandOutcome, GestureTarget, TextAnchorOutcome, TextOutcome,
};
use litecapper::capture::Frame;
use litecapper::region::{ResizeHandle, Selection};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 400;
const SCALE: f32 = 1.75;

fn view_size() -> (f32, f32) {
    (WIDTH as f32 / SCALE, HEIGHT as f32 / SCALE)
}

fn frame() -> Frame {
    let mut rgba = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            rgba.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255]);
        }
    }
    Frame {
        width: WIDTH,
        height: HEIGHT,
        rgba,
        origin_x: 0,
        origin_y: 0,
        scale_factor: SCALE,
    }
}

fn session() -> AnnotationSession {
    AnnotationSession::open(frame())
}

fn draft() -> RegionDraft {
    RegionDraft::from_frozen(
        &frame(),
        Selection {
            x: 0.0,
            y: 0.0,
            width: WIDTH as f32 / SCALE,
            height: HEIGHT as f32 / SCALE,
        },
        SCALE,
    )
    .expect("完整选区应建立草稿")
}

fn near(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01
}

fn arrow_lifecycle<T: GestureTarget>(target: &mut T) {
    let style = target.gesture_session_mut();
    style.set_tool(ToolKind::Arrow);
    style.set_size(SizeLevel::Large);
    style.set_arrow_style(ArrowStyle::DoubleOpen);
    let updated =
        gesture_flow::update_drag(target, (60.0, 40.0), (260.0, 220.0), view_size(), SCALE);
    assert!(updated.geometry.is_some(), "拖画中的箭头几何应来自共享映射");
    assert!(!updated.changed, "箭头只发布几何预览，不生成栅格候选");
    assert!(
        target.gesture_session().annotations().is_empty(),
        "移动不提交"
    );
    let finished =
        gesture_flow::finish_drag(target, (60.0, 40.0), (260.0, 220.0), view_size(), SCALE);
    assert_eq!(finished.outcome, DragOutcome::Added);
    assert_eq!(
        finished.geometry, updated.geometry,
        "松手沿用同一组映射几何"
    );
    assert_eq!(target.gesture_session().annotations().len(), 1);
    match &target.gesture_session().annotations()[0] {
        Annotation::Arrow {
            from,
            to,
            arrow_style,
            stroke_width,
            ..
        } => {
            assert!(near(*from, Point { x: 105.0, y: 70.0 }));
            assert!(near(*to, Point { x: 455.0, y: 385.0 }));
            assert_eq!(*arrow_style, ArrowStyle::DoubleOpen);
            assert_eq!(*stroke_width, SizeLevel::Large.stroke_width());
        }
        other => panic!("应提交箭头，实际 {other:?}"),
    }
    // 越界终点先裁剪，提交与预览端点相同且不超出底图。
    let clipped =
        gesture_flow::finish_drag(target, (100.0, 100.0), (900.0, 900.0), view_size(), SCALE);
    assert_eq!(clipped.outcome, DragOutcome::Added);
    if let Some(Annotation::Arrow { to, .. }) = target.gesture_session().annotations().last() {
        assert!(to.x <= WIDTH as f32 && to.y <= HEIGHT as f32);
    } else {
        panic!("第二条应为箭头");
    }
    let before = target.gesture_session().annotations().len();
    let tiny =
        gesture_flow::finish_drag(target, (100.0, 100.0), (100.2, 100.2), view_size(), SCALE);
    assert_eq!(tiny.outcome, DragOutcome::TooSmall, "物理尺寸不足不提交");
    assert_eq!(target.gesture_session().annotations().len(), before);
    let invalid =
        gesture_flow::finish_drag(target, (-80.0, -80.0), (100.0, 100.0), view_size(), SCALE);
    assert_eq!(invalid.outcome, DragOutcome::InvalidStart);
    assert!(invalid.geometry.is_none());
    assert_eq!(target.gesture_session().annotations().len(), before);
}

fn freehand_lifecycle<T: GestureTarget>(target: &mut T) {
    target.gesture_session_mut().set_tool(ToolKind::Freehand);
    target.gesture_session_mut().set_size(SizeLevel::Medium);
    let mut buffer = StrokeBuffer::default();
    gesture_flow::begin_freehand(target, &mut buffer, (40.0, 60.0), view_size(), SCALE);
    assert!(buffer.is_active());
    assert_eq!(buffer.preview(), &[Point { x: 40.0, y: 60.0 }]);
    assert!(gesture_flow::move_freehand(
        target,
        &mut buffer,
        (80.0, 90.0),
        view_size(),
        SCALE
    ));
    assert!(gesture_flow::move_freehand(
        target,
        &mut buffer,
        (-30.0, 200.0),
        view_size(),
        SCALE
    ));
    assert_eq!(buffer.preview().len(), 3, "越界点仍可见但物理坐标被裁剪");
    let outcome =
        gesture_flow::finish_freehand(target, &mut buffer, (180.0, 140.0), view_size(), SCALE);
    assert_eq!(outcome, FreehandOutcome::Added);
    assert!(!buffer.is_active());
    assert_eq!(buffer.preview().len(), 4, "结束后保留最终预览");
    assert_eq!(target.gesture_session().annotations().len(), 1);
    match &target.gesture_session().annotations()[0] {
        Annotation::Freehand {
            points,
            stroke_width,
            ..
        } => {
            // 提交前会平滑/简化，中间点不保证等于原始采样；端点保留且全部裁剪在物理底图内。
            assert!(points.len() >= 2);
            assert!(near(points[0], Point { x: 70.0, y: 105.0 }));
            assert!(near(*points.last().unwrap(), Point { x: 315.0, y: 245.0 }));
            assert!(
                points.iter().all(|p| p.x >= 0.0
                    && p.x <= WIDTH as f32
                    && p.y >= 0.0
                    && p.y <= HEIGHT as f32)
            );
            assert_eq!(*stroke_width, SizeLevel::Medium.stroke_width());
        }
        other => panic!("应提交自由画笔，实际 {other:?}"),
    }
    // 完成后移动与再次松手不追加；无效起点只显示视图轨迹，仍不可提交。
    assert!(!gesture_flow::move_freehand(
        target,
        &mut buffer,
        (100.0, 100.0),
        view_size(),
        SCALE
    ));
    assert_eq!(
        gesture_flow::finish_freehand(target, &mut buffer, (200.0, 100.0), view_size(), SCALE),
        FreehandOutcome::NoPoints
    );
    let mut invalid = StrokeBuffer::default();
    gesture_flow::begin_freehand(target, &mut invalid, (-20.0, 50.0), view_size(), SCALE);
    assert!(gesture_flow::move_freehand(
        target,
        &mut invalid,
        (50.0, 50.0),
        view_size(),
        SCALE
    ));
    assert_eq!(
        gesture_flow::finish_freehand(target, &mut invalid, (60.0, 60.0), view_size(), SCALE),
        FreehandOutcome::NoPoints
    );
    assert_eq!(target.gesture_session().annotations().len(), 1);
    assert_eq!(invalid.preview().len(), 3);
    invalid.clear();
    assert!(invalid.preview().is_empty());
    assert!(!invalid.is_active());
}

fn text_lifecycle<T: GestureTarget>(target: &mut T) {
    target.gesture_session_mut().set_tool(ToolKind::Text);
    target
        .gesture_session_mut()
        .set_color(Color::rgb(255, 255, 255));
    assert_eq!(
        gesture_flow::choose_text_anchor(target, (80.0, 70.0), view_size(), SCALE),
        TextAnchorOutcome::Placed
    );
    assert!(near(
        target.gesture_session().text_anchor().unwrap(),
        Point { x: 140.0, y: 122.5 }
    ));
    assert_eq!(gesture_flow::submit_text(target, "   "), TextOutcome::Empty);
    assert!(target.gesture_session().annotations().is_empty());
    assert!(
        target.gesture_session().text_anchor().is_some(),
        "空白提交不清除有效锚点"
    );
    assert_eq!(
        gesture_flow::submit_text(target, "共享手势"),
        TextOutcome::Added
    );
    assert_eq!(target.gesture_session().annotations().len(), 1);
    assert!(matches!(
        target.gesture_session().annotations()[0],
        Annotation::Text { .. }
    ));
    assert_eq!(
        target.gesture_session().text_anchor(),
        None,
        "成功提交消费锚点"
    );
    assert_eq!(
        gesture_flow::submit_text(target, "再次提交"),
        TextOutcome::MissingAnchor
    );
    assert_eq!(target.gesture_session().annotations().len(), 1);
    assert_eq!(
        gesture_flow::choose_text_anchor(target, (-10.0, 20.0), view_size(), SCALE),
        TextAnchorOutcome::Invalid
    );
    assert_eq!(target.gesture_session().text_anchor(), None);
    assert_eq!(
        gesture_flow::choose_text_anchor(target, (20.0, 20.0), view_size(), SCALE),
        TextAnchorOutcome::Placed
    );
    gesture_flow::cancel_text(target);
    assert_eq!(target.gesture_session().text_anchor(), None);
}

#[test]
fn arrow_drag_lifecycle_is_identical_for_session_and_draft_targets() {
    let mut direct = session();
    arrow_lifecycle(&mut direct);
    let mut region = draft();
    arrow_lifecycle(&mut region);
    assert_eq!(direct.annotations(), region.annotations());
}

#[test]
fn freehand_lifecycle_is_identical_for_session_and_draft_targets() {
    let mut direct = session();
    freehand_lifecycle(&mut direct);
    let mut region = draft();
    freehand_lifecycle(&mut region);
    assert_eq!(direct.annotations(), region.annotations());
}

#[test]
fn text_lifecycle_is_identical_for_session_and_draft_targets() {
    let mut direct = session();
    text_lifecycle(&mut direct);
    let mut region = draft();
    text_lifecycle(&mut region);
    assert_eq!(direct.annotations(), region.annotations());
}

#[test]
fn geometry_adjustment_blocks_draft_commits_and_clears_drag_candidate() {
    let mut region = draft();
    region.set_tool(ToolKind::Arrow);
    region.set_arrow_style(ArrowStyle::SingleSolid);
    let started = gesture_flow::update_drag(
        &mut region,
        (40.0, 40.0),
        (200.0, 160.0),
        view_size(),
        SCALE,
    );
    assert!(started.geometry.is_some());
    assert!(region.begin_resize(ResizeHandle::East));
    assert!(region.is_adjusting_geometry());
    let blocked_drag = gesture_flow::finish_drag(
        &mut region,
        (40.0, 40.0),
        (200.0, 160.0),
        view_size(),
        SCALE,
    );
    assert_eq!(blocked_drag.outcome, DragOutcome::NotAllowed);
    assert!(blocked_drag.geometry.is_none());
    assert!(region.annotations().is_empty());
    let update = gesture_flow::update_drag(
        &mut region,
        (40.0, 40.0),
        (200.0, 160.0),
        view_size(),
        SCALE,
    );
    assert!(update.geometry.is_none() && !update.changed);

    // 调整几何期间已开始的画笔松开不提交，但保留最终预览供取消后清理。
    let mut adjusting = draft();
    adjusting.set_tool(ToolKind::Freehand);
    adjusting.session_mut().set_size(SizeLevel::Medium);
    let mut buffer = StrokeBuffer::default();
    gesture_flow::begin_freehand(&adjusting, &mut buffer, (40.0, 60.0), view_size(), SCALE);
    assert!(gesture_flow::move_freehand(
        &adjusting,
        &mut buffer,
        (80.0, 90.0),
        view_size(),
        SCALE
    ));
    assert!(adjusting.begin_resize(ResizeHandle::SouthEast));
    let outcome = gesture_flow::finish_freehand(
        &mut adjusting,
        &mut buffer,
        (100.0, 100.0),
        view_size(),
        SCALE,
    );
    assert_eq!(outcome, FreehandOutcome::NotAllowed);
    assert!(adjusting.annotations().is_empty());
    assert!(!buffer.is_active());
    assert_eq!(buffer.preview().len(), 3, "结束轨迹并保留最终预览");
    assert_eq!(adjusting.undo_depth(), 0, "未提交不产生草稿历史");
}

#[test]
fn draft_freehand_success_records_exactly_one_reversible_draft_step() {
    let mut region = draft();
    region.set_tool(ToolKind::Freehand);
    let mut buffer = StrokeBuffer::default();
    gesture_flow::begin_freehand(&region, &mut buffer, (40.0, 60.0), view_size(), SCALE);
    assert!(gesture_flow::move_freehand(
        &region,
        &mut buffer,
        (90.0, 90.0),
        view_size(),
        SCALE
    ));
    assert_eq!(
        gesture_flow::finish_freehand(&mut region, &mut buffer, (150.0, 110.0), view_size(), SCALE),
        FreehandOutcome::Added
    );
    assert_eq!(region.annotations().len(), 1);
    assert_eq!(region.undo_depth(), 1);
    assert!(region.undo());
    assert!(region.annotations().is_empty());
    assert!(region.redo());
    assert_eq!(region.annotations().len(), 1);
}
