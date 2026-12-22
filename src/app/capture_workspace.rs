// 区域截图编辑态：一份冻结帧、一个草稿历史、物理选区与悬浮布局，全部为纯逻辑。

use std::sync::Arc;

use crate::annotate::{
    AnnotateError, Annotation, AnnotationStyle, Color, Point, SizeLevel, ToolKind, render_in_region,
};
use crate::app::annotate_flow::AnnotationSession;
use crate::capture::Frame;
use crate::region::{
    Region, RegionError, ResizeHandle, Selection, logical_to_physical, move_region, resize_region,
};

/// 进入历史的最小完整编辑状态；标注坐标相对该快照自己的选区左上角。
#[derive(Clone, Debug, PartialEq)]
pub struct DraftSnapshot {
    pub region: Region,
    pub annotations: Vec<Annotation>,
}

#[derive(Clone, Copy, Debug)]
enum GestureKind {
    Resize { handle: ResizeHandle },
    Move { origin_pointer: (f32, f32) },
}

#[derive(Clone, Debug)]
struct ResizeGesture {
    before: DraftSnapshot,
    current: DraftSnapshot,
    kind: GestureKind,
}

/// 将原快照的标注相对新选区平移；绝对屏幕坐标保持不变。
fn translated_snapshot(before: &DraftSnapshot, next: Region) -> DraftSnapshot {
    if next == before.region {
        return before.clone();
    }
    let dx = before.region.x - next.x;
    let dy = before.region.y - next.y;
    DraftSnapshot {
        region: next,
        annotations: before
            .annotations
            .iter()
            .map(|a| a.translated(dx, dy))
            .collect(),
    }
}

/// 区域截图编辑草稿。选区与标注共用一条历史，冻结帧只保存一份。
#[derive(Debug)]
pub struct RegionDraft {
    frozen: Arc<Frame>,
    region: Region,
    session: AnnotationSession,
    undo_stack: Vec<DraftSnapshot>,
    redo_stack: Vec<DraftSnapshot>,
    resize: Option<ResizeGesture>,
    scale_factor: f32,
}

impl RegionDraft {
    /// 用逻辑选区从冻结帧裁剪底图并打开标注会话；零面积或越界不生成草稿。
    pub fn from_frozen(
        frozen: &Frame,
        selection: Selection,
        scale_factor: f32,
    ) -> Result<Self, RegionError> {
        Self::from_owned_frozen(frozen.clone(), selection, scale_factor)
    }

    /// 接管调用方已经拥有的冻结帧，避免为了长期持有再复制一份整帧。
    pub fn from_owned_frozen(
        frozen: Frame,
        selection: Selection,
        scale_factor: f32,
    ) -> Result<Self, RegionError> {
        let region = selection.to_region(scale_factor, (frozen.width, frozen.height))?;
        let base = frozen.crop(&region)?;
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        Ok(Self {
            frozen: Arc::new(frozen),
            region,
            session: AnnotationSession::open(base),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            resize: None,
            scale_factor: scale,
        })
    }

    /// 主屏物理像素选区。
    pub fn region(&self) -> Region {
        self.region
    }

    /// 整屏原始冻结帧；预览、导出和取色只读这一份。
    pub fn frozen(&self) -> &Frame {
        self.frozen.as_ref()
    }

    /// 工作线程渲染时共享整帧只读所有权，不复制像素缓冲。
    pub fn frozen_arc(&self) -> Arc<Frame> {
        Arc::clone(&self.frozen)
    }

    /// 当前生效的缩放因子。
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// 只读标注会话；用于读取标注、当前工具与样式。
    pub fn session(&self) -> &AnnotationSession {
        &self.session
    }

    /// 兼容旧调用方的只读访问。
    pub fn annotations(&self) -> &[Annotation] {
        self.session.annotations()
    }

    /// 当前已提交快照。
    pub fn snapshot(&self) -> DraftSnapshot {
        DraftSnapshot {
            region: self.region,
            annotations: self.session.annotations().to_vec(),
        }
    }

    /// 调整预览时的有效快照；不在拖动中就是已提交快照。
    pub fn effective_snapshot(&self) -> DraftSnapshot {
        self.resize
            .as_ref()
            .map(|g| g.current.clone())
            .unwrap_or_else(|| self.snapshot())
    }

    /// 以冻结帧为绝对坐标渲染任意快照，只返回该快照区域。
    pub fn render_snapshot(&self, snapshot: &DraftSnapshot) -> Result<Frame, AnnotateError> {
        render_in_region(self.frozen.as_ref(), snapshot.region, &snapshot.annotations)
    }

    /// 当前已提交状态合成；不改变草稿。
    pub fn compose(&self) -> Result<Frame, AnnotateError> {
        self.render_snapshot(&self.snapshot())
    }

    /// 调整中的临时合成；不在调整中时与已提交合成一致。
    pub fn preview_compose(&self) -> Result<Frame, AnnotateError> {
        match &self.resize {
            Some(g) => self.render_snapshot(&g.current),
            None => self.compose(),
        }
    }

    fn record(&mut self, before: DraftSnapshot) {
        self.undo_stack.push(before);
        self.redo_stack.clear();
    }

    fn apply_snapshot(&mut self, snapshot: &DraftSnapshot) -> Result<(), RegionError> {
        let base = self.frozen.crop(&snapshot.region)?;
        self.region = snapshot.region;
        self.session
            .restore_document(base, snapshot.annotations.clone());
        Ok(())
    }

    /// 当前工具只影响之后的操作，不进入历史。
    pub fn set_tool(&mut self, tool: ToolKind) {
        self.session.set_tool(tool);
    }
    /// 当前颜色只影响新标注，不进入历史。
    pub fn set_color(&mut self, color: Color) {
        self.session.set_color(color);
    }
    /// 当前字号档只影响新标注，不进入历史。
    pub fn set_size(&mut self, size: SizeLevel) {
        self.session.set_size(size);
    }
    pub fn style(&self) -> AnnotationStyle {
        self.session.style()
    }
    pub fn tool(&self) -> ToolKind {
        self.session.tool()
    }
    pub fn set_text_anchor(&mut self, anchor: Option<Point>) {
        if self.resize.is_none() {
            self.session.set_text_anchor(anchor);
        }
    }
    pub fn text_anchor(&self) -> Option<Point> {
        self.session.text_anchor()
    }
    pub fn clear_selection(&mut self) {
        self.session.clear_selection();
    }
    pub fn select_at(&mut self, point: Point) -> Option<usize> {
        if self.resize.is_some() {
            None
        } else {
            self.session.select_at(point)
        }
    }
    pub fn selected_index(&self) -> Option<usize> {
        self.session.selected_index()
    }
    pub fn selected_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        self.session.selected_bounds()
    }

    /// 新增矩形/箭头/马赛克/模糊/拖出的文字标注；成功才记一条历史。
    pub fn add_drag(&mut self, start: Point, end: Point) -> bool {
        if self.resize.is_some() {
            return false;
        }
        let before = self.snapshot();
        if self.session.add_drag_untracked(start, end) {
            self.record(before);
            true
        } else {
            false
        }
    }

    /// 提交当前文字输入；空白或无锚点不记历史。
    pub fn add_text(&mut self, content: &str) -> bool {
        if self.resize.is_some() {
            return false;
        }
        let before = self.snapshot();
        if self.session.add_text_untracked(content) {
            self.record(before);
            true
        } else {
            false
        }
    }

    pub fn add_number(&mut self, point: Point) -> bool {
        if self.resize.is_some() {
            return false;
        }
        let before = self.snapshot();
        if self.session.add_number_untracked(point) {
            self.record(before);
            true
        } else {
            false
        }
    }

    pub fn delete_selected(&mut self) -> bool {
        if self.resize.is_some() {
            return false;
        }
        let before = self.snapshot();
        if self.session.delete_selected_untracked() {
            self.record(before);
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        self.resize.is_none() && !self.undo_stack.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        self.resize.is_none() && !self.redo_stack.is_empty()
    }
    /// 只读查看撤销栈深度；用于验证预览和取消不写入历史。
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }
    pub fn undo(&mut self) -> bool {
        if self.resize.is_some() {
            return false;
        }
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        if self.apply_snapshot(&previous).is_ok() {
            self.redo_stack.push(current);
            true
        } else {
            self.undo_stack.push(previous);
            false
        }
    }
    pub fn redo(&mut self) -> bool {
        if self.resize.is_some() {
            return false;
        }
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        if self.apply_snapshot(&next).is_ok() {
            self.undo_stack.push(current);
            true
        } else {
            self.redo_stack.push(next);
            false
        }
    }

    /// 开始一次调整；只锁定起始快照，不写历史。
    pub fn begin_resize(&mut self, handle: ResizeHandle) -> bool {
        if self.resize.is_some() {
            return false;
        }
        let before = self.snapshot();
        self.resize = Some(ResizeGesture {
            current: before.clone(),
            before,
            kind: GestureKind::Resize { handle },
        });
        true
    }

    pub fn resize_handle(&self) -> Option<ResizeHandle> {
        self.resize.as_ref().and_then(|g| match g.kind {
            GestureKind::Resize { handle } => Some(handle),
            GestureKind::Move { .. } => None,
        })
    }
    pub fn is_resizing(&self) -> bool {
        matches!(
            self.resize.as_ref().map(|g| g.kind),
            Some(GestureKind::Resize { .. })
        )
    }
    pub fn is_moving(&self) -> bool {
        matches!(
            self.resize.as_ref().map(|g| g.kind),
            Some(GestureKind::Move { .. })
        )
    }
    /// 手柄缩放或整区移动都只是临时几何预览，尚未进入历史。
    pub fn is_adjusting_geometry(&self) -> bool {
        self.resize.is_some()
    }

    /// 从起始快照计算候选，平移标注并只更新临时预览；不修改已提交状态或历史。
    pub fn update_resize(
        &mut self,
        pointer_logical: (f32, f32),
        viewport_physical: (u32, u32),
        min_size: (u32, u32),
    ) -> Option<Region> {
        let before = self.resize.as_ref()?.before.clone();
        let GestureKind::Resize { handle } = self.resize.as_ref()?.kind else {
            return None;
        };
        let next = resize_region(
            before.region,
            handle,
            pointer_logical,
            self.scale_factor,
            viewport_physical,
            min_size,
        );
        let current = translated_snapshot(&before, next);
        self.resize.as_mut()?.current = current;
        Some(next)
    }

    /// 开始整区移动；记录按下时的全局逻辑坐标，不写历史。
    pub fn begin_move(&mut self, origin_pointer: (f32, f32)) -> bool {
        if self.resize.is_some() || !origin_pointer.0.is_finite() || !origin_pointer.1.is_finite() {
            return false;
        }
        let before = self.snapshot();
        self.resize = Some(ResizeGesture {
            current: before.clone(),
            before,
            kind: GestureKind::Move { origin_pointer },
        });
        true
    }

    /// 按指针相对按下点的累计位移更新临时区域与标注，不提交历史。
    pub fn update_move(
        &mut self,
        pointer_logical: (f32, f32),
        viewport_physical: (u32, u32),
    ) -> Option<Region> {
        let gesture = self.resize.as_ref()?;
        let GestureKind::Move { origin_pointer } = gesture.kind else {
            return None;
        };
        let before = gesture.before.clone();
        let next = move_region(
            before.region,
            (
                pointer_logical.0 - origin_pointer.0,
                pointer_logical.1 - origin_pointer.1,
            ),
            self.scale_factor,
            viewport_physical,
        );
        let current = translated_snapshot(&before, next);
        self.resize.as_mut()?.current = current;
        Some(next)
    }

    /// 松开提交：未改变不记历史；改变时起始快照入撤销栈并清空重做。
    fn commit_geometry(&mut self) -> bool {
        let Some(gesture) = self.resize.take() else {
            return false;
        };
        if gesture.current.region == gesture.before.region {
            return false;
        }
        if self.apply_snapshot(&gesture.current).is_ok() {
            self.record(gesture.before);
            true
        } else {
            self.resize = Some(gesture);
            false
        }
    }

    pub fn commit_resize(&mut self) -> bool {
        if !self.is_resizing() {
            return false;
        }
        self.commit_geometry()
    }

    pub fn commit_move(&mut self) -> bool {
        if !self.is_moving() {
            return false;
        }
        self.commit_geometry()
    }

    /// 取消本次调整；已提交选区、标注、历史和冻结帧均不变。
    pub fn cancel_resize(&mut self) -> bool {
        if !self.is_resizing() {
            return false;
        }
        self.resize.take().is_some()
    }

    pub fn cancel_move(&mut self) -> bool {
        if !self.is_moving() {
            return false;
        }
        self.resize.take().is_some()
    }
}

/// 悬浮工具栏相对选区的首选位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarPlacement {
    Below,
    Above,
    InsideBottom,
}

/// 工具栏在遮罩逻辑坐标系中的矩形。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub placement: ToolbarPlacement,
}

/// 把工具栏放在选区外首选位置：下、上，均放不下时置于选区底部内侧。
pub fn place_toolbar(
    selection: Selection,
    viewport: (f32, f32),
    toolbar: (f32, f32),
    gap: f32,
    margin: f32,
) -> ToolbarRect {
    let (vw, vh) = (viewport.0.max(0.0), viewport.1.max(0.0));
    let (tw, th) = (toolbar.0.max(0.0), toolbar.1.max(0.0));
    let gap = gap.max(0.0);
    let margin = margin.max(0.0);
    let below_y = selection.y + selection.height + gap;
    let above_y = selection.y - gap - th;
    let inside_y = selection.y + selection.height - th - gap;
    let (raw_y, placement) = if below_y + th <= vh - margin {
        (below_y, ToolbarPlacement::Below)
    } else if above_y >= margin {
        (above_y, ToolbarPlacement::Above)
    } else {
        (inside_y, ToolbarPlacement::InsideBottom)
    };
    let y = clamp_axis(raw_y, th, vh, margin);
    let centered_x = selection.x + selection.width / 2.0 - tw / 2.0;
    let x = clamp_axis(centered_x, tw, vw, margin);
    ToolbarRect {
        x,
        y,
        width: tw,
        height: th,
        placement,
    }
}

fn clamp_axis(value: f32, size: f32, extent: f32, margin: f32) -> f32 {
    let low = margin.min((extent - size).max(0.0));
    let high = (extent - size - margin).max(low);
    value.clamp(low, high)
}

/// 尺寸提示的逻辑外框；固定等宽盒避免用平台字体宽度反复改布局。
pub const SIZE_LABEL_WIDTH: f32 = 168.0;
pub const SIZE_LABEL_HEIGHT: f32 = 28.0;

/// 仅由最终物理选区生成提示文字；乘号、空格与单位属于界面契约。
pub fn format_physical_size(region: Region) -> String {
    format!("{} × {} px", region.width, region.height)
}

/// 尺寸提示在遮罩逻辑坐标中的位置。
///
/// 依次尝试选区上方、下方、内侧顶部、内侧底部；拒绝越出安全区或压住工具栏的位置。
/// 只有在确实无路可走时才允许与工具栏重叠（由 UI 把标签画在其上），组件大于视口则返回 None。
pub fn place_size_label(
    selection: Selection,
    viewport: (f32, f32),
    label_size: (f32, f32),
    toolbar: Option<ToolbarRect>,
    gap: f32,
    margin: f32,
) -> Option<(f32, f32)> {
    let (vw, vh) = (viewport.0.max(0.0), viewport.1.max(0.0));
    let (lw, lh) = (label_size.0.max(0.0), label_size.1.max(0.0));
    if lw <= 0.0 || lh <= 0.0 || lw + margin * 2.0 > vw || lh + margin * 2.0 > vh {
        return None;
    }
    let gap = gap.max(0.0);
    let margin = margin.max(0.0);
    let x = clamp_axis(
        selection.x + selection.width / 2.0 - lw / 2.0,
        lw,
        vw,
        margin,
    );
    let raw_ys = [
        selection.y - gap - lh,
        selection.y + selection.height + gap,
        selection.y + gap,
        selection.y + selection.height - gap - lh,
    ];
    let mut fallback = None;
    for raw_y in raw_ys {
        if raw_y < margin || raw_y + lh > vh - margin {
            continue;
        }
        let candidate = ToolbarRect {
            x,
            y: raw_y,
            width: lw,
            height: lh,
            placement: ToolbarPlacement::Below,
        };
        let collides = toolbar.is_some_and(|bar| rects_overlap(candidate, bar));
        if !collides {
            return Some((x, raw_y));
        }
        if fallback.is_none() {
            fallback = Some((x, raw_y));
        }
    }
    fallback
}

fn rects_overlap(a: ToolbarRect, b: ToolbarRect) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

/// 按当前选区物理边界命中最近的手柄；极小选区重叠时角优先于边。
pub fn hit_test_resize_handle(
    region: Region,
    pointer_logical: (f32, f32),
    scale_factor: f32,
    radius: f32,
) -> Option<ResizeHandle> {
    if !pointer_logical.0.is_finite() || !pointer_logical.1.is_finite() {
        return None;
    }
    let sel = region.to_selection(scale_factor);
    let xs = [sel.x, sel.x + sel.width / 2.0, sel.x + sel.width];
    let ys = [sel.y, sel.y + sel.height / 2.0, sel.y + sel.height];
    let candidates = [
        (ResizeHandle::NorthWest, xs[0], ys[0]),
        (ResizeHandle::NorthEast, xs[2], ys[0]),
        (ResizeHandle::SouthEast, xs[2], ys[2]),
        (ResizeHandle::SouthWest, xs[0], ys[2]),
        (ResizeHandle::North, xs[1], ys[0]),
        (ResizeHandle::East, xs[2], ys[1]),
        (ResizeHandle::South, xs[1], ys[2]),
        (ResizeHandle::West, xs[0], ys[1]),
    ];
    let limit = radius.max(0.0);
    let mut best: Option<(ResizeHandle, f32)> = None;
    for (handle, cx, cy) in candidates {
        let d = ((pointer_logical.0 - cx).powi(2) + (pointer_logical.1 - cy).powi(2)).sqrt();
        if d <= limit && best.is_none_or(|(_, best_d)| d < best_d - 0.001) {
            best = Some((handle, d));
        }
    }
    best.map(|(h, _)| h)
}

/// 界面方向索引转枚举；与 Slint 的八向顺序共用。
pub fn resize_handle_from_index(index: i32) -> Option<ResizeHandle> {
    match index {
        0 => Some(ResizeHandle::NorthWest),
        1 => Some(ResizeHandle::North),
        2 => Some(ResizeHandle::NorthEast),
        3 => Some(ResizeHandle::East),
        4 => Some(ResizeHandle::SouthEast),
        5 => Some(ResizeHandle::South),
        6 => Some(ResizeHandle::SouthWest),
        7 => Some(ResizeHandle::West),
        _ => None,
    }
}

/// 与 `resize_handle_from_index` 互逆。
pub fn resize_handle_to_index(handle: ResizeHandle) -> i32 {
    match handle {
        ResizeHandle::NorthWest => 0,
        ResizeHandle::North => 1,
        ResizeHandle::NorthEast => 2,
        ResizeHandle::East => 3,
        ResizeHandle::SouthEast => 4,
        ResizeHandle::South => 5,
        ResizeHandle::SouthWest => 6,
        ResizeHandle::West => 7,
    }
}
/// 供 UI 保留物理坐标到逻辑长度的唯一换算调用。
pub fn physical_to_logical(value: i32, scale_factor: f32) -> f32 {
    value as f32
        / if scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        }
}
/// 显式使用共享换算，防止取色和测试绕过 region 模块。
pub fn pointer_physical(value: f32, scale_factor: f32) -> i32 {
    logical_to_physical(value, scale_factor)
}
