// 标注会话编排：底图 + 标注模型 + 当前工具 + 文字锚点，纯逻辑可单测。

use crate::annotate::{
    self, AnnotateError, Annotation, AnnotationModel, AnnotationStyle, ArrowStyle, Color, Point,
    SizeLevel, ToolKind,
};
use crate::capture::Frame;

/// 一次标注编辑会话。坐标均为底图物理像素。
#[derive(Clone, Debug)]
pub struct AnnotationSession {
    base: Frame,
    model: AnnotationModel,
    tool: ToolKind,
    style: AnnotationStyle,
    text_anchor: Option<Point>,
    selected: Option<usize>,
    /// 拖动中的聚光灯候选，只参与预览合成，不属于文档、历史或输出。
    drag_preview: Option<Annotation>,
}

impl AnnotationSession {
    /// 以一张底图开启会话，标注为空、工具默认矩形。
    pub fn open(base: Frame) -> Self {
        Self {
            base,
            model: AnnotationModel::new(),
            tool: ToolKind::default(),
            style: AnnotationStyle::default(),
            text_anchor: None,
            selected: None,
            drag_preview: None,
        }
    }

    /// 底图尺寸（物理像素）。
    pub fn base_size(&self) -> (u32, u32) {
        (self.base.width, self.base.height)
    }

    /// 底图引用。
    pub fn base(&self) -> &Frame {
        &self.base
    }

    /// 当前工具。
    pub fn tool(&self) -> ToolKind {
        self.tool
    }

    /// 新标注使用的颜色与尺寸档位。
    pub fn style(&self) -> AnnotationStyle {
        self.style
    }

    /// 修改后续新标注的颜色；已有标注保持各自的颜色。
    pub fn set_color(&mut self, color: Color) {
        self.style.color = color;
    }

    /// 修改后续新标注的尺寸档位；已有标注保持各自的大小。
    pub fn set_size(&mut self, size: SizeLevel) {
        self.style.size = size;
    }

    /// 修改后续新箭头的线头样式；已有箭头各自保留构造时的样式。
    pub fn set_arrow_style(&mut self, arrow_style: ArrowStyle) {
        self.style.arrow_style = arrow_style;
    }

    /// 切换工具；离开文字工具时清空待定文字锚点，并清空选中态。
    pub fn set_tool(&mut self, tool: ToolKind) {
        self.tool = tool;
        self.selected = None;
        self.drag_preview = None;
        if tool != ToolKind::Text {
            self.text_anchor = None;
        }
    }

    /// 记录文字锚点（物理像素）。
    pub fn set_text_anchor(&mut self, anchor: Option<Point>) {
        self.text_anchor = anchor;
    }

    /// 待定文字锚点。
    pub fn text_anchor(&self) -> Option<Point> {
        self.text_anchor
    }

    /// 用当前工具由拖动起止点构造标注并加入模型；未产生有效标注时返回 `false`。
    pub fn add_drag(&mut self, start: Point, end: Point) -> bool {
        self.drag_preview = None;
        let Some(annotation) = self.tool.build_from_drag_with_style(start, end, self.style) else {
            return false;
        };
        self.model.add(annotation);
        self.selected = None;
        true
    }

    /// 由外层场景记录历史时使用的无栈拖动新增。
    pub(crate) fn add_drag_untracked(&mut self, start: Point, end: Point) -> bool {
        self.drag_preview = None;
        let Some(annotation) = self.tool.build_from_drag_with_style(start, end, self.style) else {
            return false;
        };
        self.model.add_untracked(annotation);
        self.selected = None;
        true
    }

    /// 更新拖动中的聚光灯临时预览，返回预览状态是否改变。
    ///
    /// 仅当前工具为聚光灯时生效；尺寸随手势和当前强度档更新，颜色不参与。
    /// 候选不写入标注列表、选中态、历史或正式输出，切换工具、提交、撤销、重做或清空时丢弃。
    pub fn set_drag_preview(&mut self, start: Point, end: Point) -> bool {
        let candidate = (self.tool == ToolKind::Spotlight)
            .then(|| Annotation::spotlight_from_drag_with_style(start, end, self.style))
            .flatten();
        let changed = candidate != self.drag_preview;
        self.drag_preview = candidate;
        changed
    }

    /// 丢弃拖动中的临时预览，不改变已提交标注或历史。
    pub fn clear_drag_preview(&mut self) {
        self.drag_preview = None;
    }

    /// 当前拖动中的聚光灯候选；尚未松手提交时为 `Some`。
    pub fn drag_preview(&self) -> Option<&Annotation> {
        self.drag_preview.as_ref()
    }

    /// 预览用的标注序列：已提交标注后追加临时候选，正式标注列表保持不变。
    pub fn preview_annotations(&self) -> Vec<Annotation> {
        let mut annotations = self.model.annotations().to_vec();
        if let Some(preview) = &self.drag_preview {
            annotations.push(preview.clone());
        }
        annotations
    }

    /// 用当前自由画笔样式提交一次按下到松开的轨迹；轻点或无效轨迹返回 `false`，成功只记一步。
    pub fn add_freehand(&mut self, points: &[Point]) -> bool {
        self.drag_preview = None;
        if self.tool != ToolKind::Freehand {
            return false;
        }
        let Some(annotation) = Annotation::freehand_from_points_with_style(points, self.style)
        else {
            return false;
        };
        self.model.add(annotation);
        self.selected = None;
        true
    }

    /// 由外层场景记录历史时使用的无栈自由画笔新增。
    pub(crate) fn add_freehand_untracked(&mut self, points: &[Point]) -> bool {
        self.drag_preview = None;
        if self.tool != ToolKind::Freehand {
            return false;
        }
        let Some(annotation) = Annotation::freehand_from_points_with_style(points, self.style)
        else {
            return false;
        };
        self.model.add_untracked(annotation);
        self.selected = None;
        true
    }

    /// 在当前文字锚点处添加文字标注；无锚点或空白内容返回 `false`。
    pub fn add_text(&mut self, content: &str) -> bool {
        self.drag_preview = None;
        let Some(anchor) = self.text_anchor else {
            return false;
        };
        let Some(annotation) = Annotation::text_at_with_style(anchor, content, self.style) else {
            return false;
        };
        self.model.add(annotation);
        self.selected = None;
        self.text_anchor = None;
        true
    }

    pub(crate) fn add_text_untracked(&mut self, content: &str) -> bool {
        self.drag_preview = None;
        let Some(anchor) = self.text_anchor else {
            return false;
        };
        let Some(annotation) = Annotation::text_at_with_style(anchor, content, self.style) else {
            return false;
        };
        self.model.add_untracked(annotation);
        self.selected = None;
        self.text_anchor = None;
        true
    }

    /// 在点击位置添加序号标注；编号取现有最大编号 + 1（从 1 开始，不重排已有编号）。
    pub fn add_number(&mut self, point: Point) -> bool {
        self.drag_preview = None;
        let number = self
            .model
            .annotations()
            .iter()
            .filter_map(|annotation| match annotation {
                Annotation::Number { number, .. } => Some(*number),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.model
            .add(Annotation::number_at_with_style(point, number, self.style));
        self.selected = None;
        true
    }

    pub(crate) fn add_number_untracked(&mut self, point: Point) -> bool {
        self.drag_preview = None;
        let number = self
            .model
            .annotations()
            .iter()
            .filter_map(|annotation| match annotation {
                Annotation::Number { number, .. } => Some(*number),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.model
            .add_untracked(Annotation::number_at_with_style(point, number, self.style));
        self.selected = None;
        true
    }

    /// 点击选择标注：命中则记录最上层标注索引并返回，未命中清空选中并返回 `None`。
    pub fn select_at(&mut self, point: Point) -> Option<usize> {
        self.drag_preview = None;
        let hit = crate::annotate::tools::hit_test_any(self.model.annotations(), point);
        self.selected = hit;
        hit
    }

    /// 当前选中的标注索引。
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// 当前选中标注的物理像素包围盒 (x, y, width, height)。
    pub fn selected_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        self.selected
            .and_then(|index| self.model.annotations().get(index))
            .map(Annotation::bounds)
    }

    /// 清空选中态。
    pub fn clear_selection(&mut self) {
        self.drag_preview = None;
        self.selected = None;
    }

    /// 删除当前选中的标注；没有选中或删除失败返回 `false`。
    pub fn delete_selected(&mut self) -> bool {
        self.drag_preview = None;
        let Some(index) = self.selected.take() else {
            return false;
        };
        self.model.remove_at(index)
    }

    pub(crate) fn delete_selected_untracked(&mut self) -> bool {
        self.drag_preview = None;
        let Some(index) = self.selected.take() else {
            return false;
        };
        self.model.remove_at_untracked(index)
    }

    /// 以冻结帧新裁剪出的底图和快照标注替换文档；工具与默认样式保留，仅作用于新标注。
    pub(crate) fn restore_document(&mut self, base: Frame, annotations: Vec<Annotation>) {
        self.base = base;
        self.drag_preview = None;
        self.model = AnnotationModel::new();
        self.model.replace_annotations(annotations);
        self.selected = None;
        self.text_anchor = None;
    }

    /// 撤销一步。
    pub fn undo(&mut self) -> bool {
        self.drag_preview = None;
        let changed = self.model.undo();
        if changed {
            self.selected = None;
        }
        changed
    }

    /// 重做一步。
    pub fn redo(&mut self) -> bool {
        self.drag_preview = None;
        let changed = self.model.redo();
        if changed {
            self.selected = None;
        }
        changed
    }

    /// 是否可撤销。
    pub fn can_undo(&self) -> bool {
        self.model.can_undo()
    }

    /// 是否可重做。
    pub fn can_redo(&self) -> bool {
        self.model.can_redo()
    }

    /// 当前标注列表。
    pub fn annotations(&self) -> &[Annotation] {
        self.model.annotations()
    }

    /// 底图 + 标注的合成帧；无标注时与底图逐像素一致。
    pub fn compose(&self) -> Result<Frame, AnnotateError> {
        annotate::render(&self.base, self.model.annotations())
    }

    /// 只供屏幕预览：已提交标注加拖动中的聚光灯候选，不污染正式 `compose` 或输出。
    pub fn compose_preview(&self) -> Result<Frame, AnnotateError> {
        annotate::render(&self.base, &self.preview_annotations())
    }
}
