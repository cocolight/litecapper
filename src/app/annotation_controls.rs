// 标注工具与样式共享命令、自由画笔唯一轨迹缓冲；不依赖 Slint。

use crate::annotate::{self, ArrowStyle, Color, Point, SizeLevel, ToolKind};
use crate::app::annotate_flow::AnnotationSession;

/// 校验并应用工具索引；无效索引不改变会话。
pub fn select_tool(session: &mut AnnotationSession, index: i32) -> Option<ToolKind> {
    let tool = ToolKind::from_index(index)?;
    session.set_tool(tool);
    Some(tool)
}

/// 校验并应用调色板索引，返回供界面发布的索引与颜色。
pub fn select_color(session: &mut AnnotationSession, index: i32) -> Option<(i32, Color)> {
    let color = annotate::palette_color(index)?;
    session.set_color(color);
    Some((index, color))
}

/// 校验并应用粗细/字号档，返回供界面发布的档位。
pub fn select_size(session: &mut AnnotationSession, index: i32) -> Option<SizeLevel> {
    let size = SizeLevel::from_index(index)?;
    session.set_size(size);
    Some(size)
}

/// 校验并应用描边宽度（物理像素，1～24，步进 1px）；非有限值回退默认宽度，返回实际生效值。
pub fn select_stroke_width(session: &mut AnnotationSession, width: f32) -> f32 {
    session.set_stroke_width(width)
}

/// 校验并应用箭头样式索引。
pub fn select_arrow_style(session: &mut AnnotationSession, index: i32) -> Option<ArrowStyle> {
    let arrow_style = ArrowStyle::from_index(index)?;
    session.set_arrow_style(arrow_style);
    Some(arrow_style)
}

/// 一笔自由画笔的私有状态：物理轨迹用于提交，视图轨迹只用于即时显示。
/// 两个窗口的手势只写入这里，预览属性由本缓冲发布；Slint 只读取轨迹，不自行累积采样。
#[derive(Debug, Default)]
pub struct StrokeBuffer {
    physical: Vec<Point>,
    preview: Vec<Point>,
    active: bool,
    accepting_samples: bool,
}

impl StrokeBuffer {
    /// 开始新笔画：丢弃上一笔物理与显示状态，再记录首点。
    pub fn begin(&mut self, image: Option<Point>, view: Point) {
        self.physical.clear();
        self.preview.clear();
        self.active = true;
        self.accepting_samples = image.is_some();
        self.preview.push(view);
        if self.accepting_samples
            && let Some(point) = image
        {
            self.physical.push(point);
        }
    }

    /// 追加移动采样；未开始或已结束时忽略。无效物理点仍显示指针轨迹但不进入提交。
    pub fn push(&mut self, image: Option<Point>, view: Point) -> bool {
        if !self.active {
            return false;
        }
        self.preview.push(view);
        if self.accepting_samples
            && let Some(point) = image
        {
            self.physical.push(point);
        }
        true
    }

    /// 结束当前笔画并取走物理轨迹；保留最终预览，直到下一笔开始或显式清空。
    pub fn finish(&mut self, image: Option<Point>, view: Point) -> Vec<Point> {
        if !self.active {
            return Vec::new();
        }
        self.preview.push(view);
        if self.accepting_samples
            && let Some(point) = image
        {
            self.physical.push(point);
        }
        self.active = false;
        self.accepting_samples = false;
        std::mem::take(&mut self.physical)
    }

    /// 取消、失效或关闭：物理与预览同时丢弃。
    pub fn clear(&mut self) {
        self.active = false;
        self.accepting_samples = false;
        self.physical.clear();
        self.preview.clear();
    }

    /// 当前是否有从按下到松开的笔画。
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Rust 发布的视图坐标轨迹；Slint 仅读取它绘制预览。
    pub fn preview(&self) -> &[Point] {
        &self.preview
    }
}
