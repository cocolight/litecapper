//! 跨宿主共用的标注手势编排：只处理会话/草稿状态、坐标映射、提交与结果，不依赖 Slint。
//! 编辑器与遮罩各自保留窗口属性发布、预览调度与宿主适配。

use crate::annotate::arrow::ArrowPreviewGeometry;
use crate::annotate::{self, Point};
use crate::app::annotate_flow::AnnotationSession;
use crate::app::annotation_controls::StrokeBuffer;
use crate::app::capture_workspace::RegionDraft;

/// 手势的真实目标：独立会话直接提交，草稿在提交时记录自己的可逆历史。
pub trait GestureTarget {
    fn gesture_session(&self) -> &AnnotationSession;
    fn gesture_session_mut(&mut self) -> &mut AnnotationSession;
    /// 选区正在调整几何时，遮罩拒绝提交；编辑器始终可提交。
    fn allows_gesture(&self) -> bool {
        true
    }
    fn commit_drag(&mut self, start: Point, end: Point) -> bool {
        self.gesture_session_mut().add_drag(start, end)
    }
    fn commit_freehand(&mut self, points: &[Point]) -> bool {
        self.gesture_session_mut().add_freehand(points)
    }
    fn commit_text(&mut self, content: &str) -> bool {
        self.gesture_session_mut().add_text(content)
    }
}

impl GestureTarget for AnnotationSession {
    fn gesture_session(&self) -> &AnnotationSession {
        self
    }
    fn gesture_session_mut(&mut self) -> &mut AnnotationSession {
        self
    }
}

impl GestureTarget for RegionDraft {
    fn gesture_session(&self) -> &AnnotationSession {
        self.session()
    }
    fn gesture_session_mut(&mut self) -> &mut AnnotationSession {
        self.session_mut()
    }
    fn allows_gesture(&self) -> bool {
        !self.is_adjusting_geometry()
    }
    fn commit_drag(&mut self, start: Point, end: Point) -> bool {
        RegionDraft::add_drag(self, start, end)
    }
    fn commit_freehand(&mut self, points: &[Point]) -> bool {
        RegionDraft::add_freehand(self, points)
    }
    fn commit_text(&mut self, content: &str) -> bool {
        RegionDraft::add_text(self, content)
    }
}

/// 用与提交相同的物理端点计算箭头实时几何；套用视图比例与物理裁剪，避免边缘松手跳变。
pub fn arrow_preview_for(
    session: &AnnotationSession,
    mapped: Option<(Point, Point)>,
    view_start: (f32, f32),
    view_size: (f32, f32),
) -> Option<ArrowPreviewGeometry> {
    if session.tool() != annotate::ToolKind::Arrow {
        return None;
    }
    let (start, end) = mapped?;
    let style = session.style();
    let view_scale = (view_size.0 / session.base_size().0 as f32)
        .min(view_size.1 / session.base_size().1 as f32);
    let view_end = Point {
        x: view_start.0 + (end.x - start.x) * view_scale,
        y: view_start.1 + (end.y - start.y) * view_scale,
    };
    annotate::arrow::preview_geometry(
        Point {
            x: view_start.0,
            y: view_start.1,
        },
        view_end,
        style.size.stroke_width(),
        view_scale,
        style.arrow_style,
    )
}

/// 拖动中一次更新的结果；几何为 None 表示当前工具不是箭头或端点无效。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragUpdate {
    pub geometry: Option<ArrowPreviewGeometry>,
    /// 是否会改变需要重绘的候选；实时手势只在这类移动后请求预览。
    pub changed: bool,
}

/// 把逻辑视图端点映射到当前会话底图的物理坐标；起点无效则只清候选。
fn map_drag<T: GestureTarget + ?Sized>(
    target: &T,
    start: (f32, f32),
    end: (f32, f32),
    view_size: (f32, f32),
    scale: f32,
) -> Option<(Point, Point)> {
    let image_size = target.gesture_session().base_size();
    annotate::view_to_image(start, view_size, scale, image_size).map(|mapped_start| {
        let mapped_end = annotate::view_to_image_clamped(end, view_size, scale, image_size)
            .unwrap_or(mapped_start);
        (mapped_start, mapped_end)
    })
}

/// 拖动中：更新聚光候选与箭头预览几何；不提交、不写历史。
pub fn update_drag<T: GestureTarget + ?Sized>(
    target: &mut T,
    start: (f32, f32),
    end: (f32, f32),
    view_size: (f32, f32),
    scale: f32,
) -> DragUpdate {
    if !target.allows_gesture() {
        target.gesture_session_mut().clear_drag_preview();
        return DragUpdate {
            geometry: None,
            changed: false,
        };
    }
    let mapped = map_drag(target, start, end, view_size, scale);
    let geometry = arrow_preview_for(target.gesture_session(), mapped, start, view_size);
    let session = target.gesture_session_mut();
    let changed = match mapped {
        Some((start, end)) => session.set_drag_preview(start, end),
        None => {
            let had_preview = session.drag_preview().is_some();
            session.clear_drag_preview();
            had_preview
        }
    };
    DragUpdate { geometry, changed }
}

/// 松手后的拖画结果；宿主据此选择状态文案、清选择和是否刷新画面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragOutcome {
    Added,
    TooSmall,
    InvalidStart,
    /// 选区正在调整几何，不接收这次提交。
    NotAllowed,
}

impl DragOutcome {
    pub fn should_refresh(self) -> bool {
        matches!(self, Self::Added | Self::TooSmall | Self::InvalidStart)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragFinished {
    pub outcome: DragOutcome,
    pub geometry: Option<ArrowPreviewGeometry>,
}

/// 松手：按最终物理端点发布几何，并只提交一次标注或清除候选。
pub fn finish_drag<T: GestureTarget + ?Sized>(
    target: &mut T,
    start: (f32, f32),
    end: (f32, f32),
    view_size: (f32, f32),
    scale: f32,
) -> DragFinished {
    if !target.allows_gesture() {
        target.gesture_session_mut().clear_drag_preview();
        return DragFinished {
            outcome: DragOutcome::NotAllowed,
            geometry: None,
        };
    }
    let mapped = map_drag(target, start, end, view_size, scale);
    let geometry = arrow_preview_for(target.gesture_session(), mapped, start, view_size);
    let Some((mapped_start, mapped_end)) = mapped else {
        target.gesture_session_mut().clear_drag_preview();
        return DragFinished {
            outcome: DragOutcome::InvalidStart,
            geometry,
        };
    };
    let added = target.commit_drag(mapped_start, mapped_end);
    DragFinished {
        outcome: if added {
            DragOutcome::Added
        } else {
            DragOutcome::TooSmall
        },
        geometry,
    }
}

/// 自由画笔结束结果；非 Added 时保留缓冲里最后预览，由下一笔或取消清理。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreehandOutcome {
    Added,
    TooSmall,
    NoPoints,
    /// 选区几何调整中，已结束当前轨迹但不提交。
    NotAllowed,
}

/// 开始一笔：由会话底图尺寸决定首点是否在图像内；无效起点仍开始视图预览但不可提交。
pub fn begin_freehand<T: GestureTarget + ?Sized>(
    target: &T,
    buffer: &mut StrokeBuffer,
    point: (f32, f32),
    view_size: (f32, f32),
    scale: f32,
) {
    let image = annotate::view_to_image(
        point,
        view_size,
        scale,
        target.gesture_session().base_size(),
    );
    buffer.begin(
        image,
        Point {
            x: point.0,
            y: point.1,
        },
    );
}

/// 移动中：未激活时不接收采样；越界物理点被裁剪，无效坐标只保留视图预览。
pub fn move_freehand<T: GestureTarget + ?Sized>(
    target: &T,
    buffer: &mut StrokeBuffer,
    point: (f32, f32),
    view_size: (f32, f32),
    scale: f32,
) -> bool {
    if !buffer.is_active() {
        return false;
    }
    let image = annotate::view_to_image_clamped(
        point,
        view_size,
        scale,
        target.gesture_session().base_size(),
    );
    buffer.push(
        image,
        Point {
            x: point.0,
            y: point.1,
        },
    )
}

/// 松手：先结束轨迹以保留最终预览，再由宿主目标提交，成功只记一步历史。
pub fn finish_freehand<T: GestureTarget + ?Sized>(
    target: &mut T,
    buffer: &mut StrokeBuffer,
    point: (f32, f32),
    view_size: (f32, f32),
    scale: f32,
) -> FreehandOutcome {
    let image = annotate::view_to_image_clamped(
        point,
        view_size,
        scale,
        target.gesture_session().base_size(),
    );
    let points = buffer.finish(
        image,
        Point {
            x: point.0,
            y: point.1,
        },
    );
    if points.is_empty() {
        return FreehandOutcome::NoPoints;
    }
    if !target.allows_gesture() {
        return FreehandOutcome::NotAllowed;
    }
    if target.commit_freehand(&points) {
        FreehandOutcome::Added
    } else {
        FreehandOutcome::TooSmall
    }
}

/// 文字锚点选择结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAnchorOutcome {
    Placed,
    Invalid,
}

pub fn choose_text_anchor<T: GestureTarget + ?Sized>(
    target: &mut T,
    point: (f32, f32),
    view_size: (f32, f32),
    scale: f32,
) -> TextAnchorOutcome {
    let image_size = target.gesture_session().base_size();
    match annotate::view_to_image(point, view_size, scale, image_size) {
        Some(mapped) => {
            target.gesture_session_mut().set_text_anchor(Some(mapped));
            TextAnchorOutcome::Placed
        }
        None => {
            target.gesture_session_mut().set_text_anchor(None);
            TextAnchorOutcome::Invalid
        }
    }
}

/// 文字提交结果；空白与缺锚点不进入历史。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOutcome {
    Added,
    Empty,
    MissingAnchor,
    Rejected,
}

pub fn submit_text<T: GestureTarget + ?Sized>(target: &mut T, content: &str) -> TextOutcome {
    if content.trim().is_empty() {
        return TextOutcome::Empty;
    }
    if target.gesture_session().text_anchor().is_none() {
        return TextOutcome::MissingAnchor;
    }
    if target.commit_text(content) {
        TextOutcome::Added
    } else {
        TextOutcome::Rejected
    }
}

pub fn cancel_text<T: GestureTarget + ?Sized>(target: &mut T) {
    target.gesture_session_mut().set_text_anchor(None);
}
