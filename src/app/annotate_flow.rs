// 标注会话编排：底图 + 标注模型 + 当前工具 + 文字锚点，纯逻辑可单测。

use crate::annotate::{self, AnnotateError, Annotation, AnnotationModel, Point, ToolKind};
use crate::capture::Frame;

/// 一次标注编辑会话。坐标均为底图物理像素。
#[derive(Clone, Debug)]
pub struct AnnotationSession {
    base: Frame,
    model: AnnotationModel,
    tool: ToolKind,
    text_anchor: Option<Point>,
}

impl AnnotationSession {
    /// 以一张底图开启会话，标注为空、工具默认矩形。
    pub fn open(base: Frame) -> Self {
        Self {
            base,
            model: AnnotationModel::new(),
            tool: ToolKind::default(),
            text_anchor: None,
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

    /// 切换工具；离开文字工具时清空待定文字锚点。
    pub fn set_tool(&mut self, tool: ToolKind) {
        self.tool = tool;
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
        let Some(annotation) = self.tool.build_from_drag(start, end) else {
            return false;
        };
        self.model.add(annotation);
        true
    }

    /// 在当前文字锚点处添加文字标注；无锚点或空白内容返回 `false`。
    pub fn add_text(&mut self, content: &str) -> bool {
        let Some(anchor) = self.text_anchor else {
            return false;
        };
        let Some(annotation) = Annotation::text_at(anchor, content) else {
            return false;
        };
        self.model.add(annotation);
        self.text_anchor = None;
        true
    }

    /// 撤销一步。
    pub fn undo(&mut self) -> bool {
        self.model.undo()
    }

    /// 重做一步。
    pub fn redo(&mut self) -> bool {
        self.model.redo()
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
}
