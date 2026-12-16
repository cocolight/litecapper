// 标注工具注册表（ADR-0003 决策 5）：登记 id、名称、拖动构造与命中测试。

use super::model::{Annotation, Point};

/// 已注册的标注工具。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolKind {
    /// 矩形框。
    #[default]
    Rect,
    /// 箭头。
    Arrow,
    /// 文字。
    Text,
}

impl ToolKind {
    /// 稳定工具 id。
    pub fn id(self) -> &'static str {
        match self {
            ToolKind::Rect => "rect",
            ToolKind::Arrow => "arrow",
            ToolKind::Text => "text",
        }
    }

    /// 界面显示名称。
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Rect => "矩形",
            ToolKind::Arrow => "箭头",
            ToolKind::Text => "文字",
        }
    }

    /// 界面工具索引（0 矩形、1 箭头、2 文字）转工具。
    pub fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(ToolKind::Rect),
            1 => Some(ToolKind::Arrow),
            2 => Some(ToolKind::Text),
            _ => None,
        }
    }

    /// 由拖动起止点构造标注；文字工具靠点击定位，不走拖动。
    pub fn build_from_drag(self, start: Point, end: Point) -> Option<Annotation> {
        match self {
            ToolKind::Rect => Annotation::rect_from_drag(start, end),
            ToolKind::Arrow => Annotation::arrow_from_drag(start, end),
            ToolKind::Text => None,
        }
    }

    /// 命中测试：点是否落在该工具对应标注附近。
    pub fn hit_test(self, annotation: &Annotation, point: Point) -> bool {
        match (self, annotation) {
            (
                ToolKind::Rect,
                Annotation::Rect {
                    x,
                    y,
                    width,
                    height,
                },
            ) => point.x >= *x && point.x <= x + width && point.y >= *y && point.y <= y + height,
            (ToolKind::Arrow, Annotation::Arrow { from, to }) => {
                distance_to_segment(point, *from, *to) <= super::DEFAULT_STROKE_WIDTH
            }
            (ToolKind::Text, Annotation::Text { x, y, .. }) => {
                (point.x - x).abs() <= super::DEFAULT_FONT_SIZE
                    && (point.y - y).abs() <= super::DEFAULT_FONT_SIZE
            }
            _ => false,
        }
    }
}

/// 注册表：当前支持的全部工具。
pub fn all_tools() -> [ToolKind; 3] {
    [ToolKind::Rect, ToolKind::Arrow, ToolKind::Text]
}

fn distance_to_segment(point: Point, from: Point, to: Point) -> f32 {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f32::EPSILON {
        return ((point.x - from.x).powi(2) + (point.y - from.y).powi(2)).sqrt();
    }
    let t = (((point.x - from.x) * dx + (point.y - from.y) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = from.x + t * dx;
    let proj_y = from.y + t * dy;
    ((point.x - proj_x).powi(2) + (point.y - proj_y).powi(2)).sqrt()
}
