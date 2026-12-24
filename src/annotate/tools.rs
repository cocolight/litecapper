// 标注工具注册表（ADR-0003 决策 5）：登记 id、名称、拖动构造与命中测试。

use super::arrow::{self, ArrowStyle};
use super::model::{Annotation, AnnotationStyle, Point};

/// 已注册的标注工具。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolKind {
    /// 矩形框。
    #[default]
    Rect,
    /// 椭圆描边。
    Ellipse,
    /// 直线段。
    Line,
    /// 自由画笔连续笔画。
    Freehand,
    /// 箭头。
    Arrow,
    /// 文字。
    Text,
    /// 马赛克。
    Mosaic,
    /// 模糊。
    Blur,
    /// 矩形聚光灯。
    Spotlight,
    /// 序号。
    Number,
    /// 选中已有标注。
    Select,
}

impl ToolKind {
    /// 稳定工具 id。
    pub fn id(self) -> &'static str {
        match self {
            ToolKind::Rect => "rect",
            ToolKind::Ellipse => "ellipse",
            ToolKind::Line => "line",
            ToolKind::Freehand => "freehand",
            ToolKind::Arrow => "arrow",
            ToolKind::Text => "text",
            ToolKind::Mosaic => "mosaic",
            ToolKind::Blur => "blur",
            ToolKind::Spotlight => "spotlight",
            ToolKind::Number => "number",
            ToolKind::Select => "select",
        }
    }

    /// 界面显示名称。
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Rect => "矩形",
            ToolKind::Ellipse => "椭圆",
            ToolKind::Line => "直线",
            ToolKind::Freehand => "画笔",
            ToolKind::Arrow => "箭头",
            ToolKind::Text => "文字",
            ToolKind::Mosaic => "马赛克",
            ToolKind::Blur => "模糊",
            ToolKind::Spotlight => "聚光灯",
            ToolKind::Number => "序号",
            ToolKind::Select => "选择",
        }
    }

    /// 界面工具索引（0 矩形、1 箭头、2 文字、3 马赛克、4 模糊、5 序号、6 选择、
    /// 8 椭圆、9 直线、10 自由画笔、11 聚光灯；7 是悬浮工作台专用的移动选区）转工具。
    pub fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(ToolKind::Rect),
            1 => Some(ToolKind::Arrow),
            2 => Some(ToolKind::Text),
            3 => Some(ToolKind::Mosaic),
            4 => Some(ToolKind::Blur),
            5 => Some(ToolKind::Number),
            6 => Some(ToolKind::Select),
            8 => Some(ToolKind::Ellipse),
            9 => Some(ToolKind::Line),
            10 => Some(ToolKind::Freehand),
            11 => Some(ToolKind::Spotlight),
            _ => None,
        }
    }

    /// 由拖动起止点构造标注；文字、序号靠点击定位，选择工具不构造标注。
    pub fn build_from_drag(self, start: Point, end: Point) -> Option<Annotation> {
        self.build_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按当前会话样式由拖动构造标注；文字、序号、选择不构造。
    pub fn build_from_drag_with_style(
        self,
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Annotation> {
        match self {
            ToolKind::Rect => Annotation::rect_from_drag_with_style(start, end, style),
            ToolKind::Ellipse => Annotation::ellipse_from_drag_with_style(start, end, style),
            ToolKind::Line => Annotation::line_from_drag_with_style(start, end, style),
            ToolKind::Arrow => Annotation::arrow_from_drag_with_style(start, end, style),
            ToolKind::Mosaic => Annotation::mosaic_from_drag_with_style(start, end, style),
            ToolKind::Blur => Annotation::blur_from_drag_with_style(start, end, style),
            ToolKind::Spotlight => Annotation::spotlight_from_drag_with_style(start, end, style),
            ToolKind::Text | ToolKind::Number | ToolKind::Select | ToolKind::Freehand => None,
        }
    }

    /// 命中测试：点是否落在该工具对应标注附近。
    pub fn hit_test(self, annotation: &Annotation, point: Point) -> bool {
        let matches_tool = matches!(
            (self, annotation),
            (ToolKind::Rect, Annotation::Rect { .. })
                | (ToolKind::Ellipse, Annotation::Ellipse { .. })
                | (ToolKind::Line, Annotation::Line { .. })
                | (ToolKind::Freehand, Annotation::Freehand { .. })
                | (ToolKind::Arrow, Annotation::Arrow { .. })
                | (ToolKind::Text, Annotation::Text { .. })
                | (ToolKind::Mosaic, Annotation::Mosaic { .. })
                | (ToolKind::Blur, Annotation::Blur { .. })
                | (ToolKind::Spotlight, Annotation::Spotlight { .. })
                | (ToolKind::Number, Annotation::Number { .. })
        );
        matches_tool && hit_test_annotation(annotation, point)
    }
}

/// 注册表：当前支持的全部工具。
pub fn all_tools() -> [ToolKind; 11] {
    [
        ToolKind::Rect,
        ToolKind::Ellipse,
        ToolKind::Line,
        ToolKind::Freehand,
        ToolKind::Arrow,
        ToolKind::Text,
        ToolKind::Mosaic,
        ToolKind::Blur,
        ToolKind::Spotlight,
        ToolKind::Number,
        ToolKind::Select,
    ]
}

/// 在标注列表中自顶向下命中测试，返回最后绘制（最上层）那条的索引。
pub fn hit_test_any(annotations: &[Annotation], point: Point) -> Option<usize> {
    annotations
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, annotation)| hit_test_annotation(annotation, point).then_some(index))
}

fn hit_test_annotation(annotation: &Annotation, point: Point) -> bool {
    match annotation {
        Annotation::Rect {
            x,
            y,
            width,
            height,
            ..
        }
        | Annotation::Mosaic {
            x,
            y,
            width,
            height,
            ..
        }
        | Annotation::Blur {
            x,
            y,
            width,
            height,
            ..
        }
        | Annotation::Spotlight {
            x,
            y,
            width,
            height,
            ..
        } => point_in_rect(point, *x, *y, *width, *height),
        Annotation::Ellipse {
            x,
            y,
            width,
            height,
            ..
        } => point_in_ellipse(point, *x, *y, *width, *height),
        Annotation::Line {
            from,
            to,
            stroke_width,
            ..
        } => distance_to_segment(point, *from, *to) <= stroke_width.max(4.0),
        Annotation::Freehand {
            points,
            stroke_width,
            ..
        } => {
            let tolerance = stroke_width.max(4.0);
            points
                .windows(2)
                .any(|pair| distance_to_segment(point, pair[0], pair[1]) <= tolerance)
                || points
                    .first()
                    .is_some_and(|first| distance_to_segment(point, *first, *first) <= tolerance)
        }
        Annotation::Arrow {
            from,
            to,
            stroke_width,
            arrow_style,
            ..
        } => hit_test_arrow(point, *from, *to, *stroke_width, *arrow_style),
        Annotation::Text {
            x, y, font_size, ..
        } => (point.x - x).abs() <= *font_size && (point.y - y).abs() <= *font_size,
        Annotation::Number { x, y, radius, .. } => {
            ((point.x - x).powi(2) + (point.y - y).powi(2)).sqrt() <= *radius
        }
    }
}

fn point_in_rect(point: Point, x: f32, y: f32, width: f32, height: f32) -> bool {
    point.x >= x && point.x <= x + width && point.y >= y && point.y <= y + height
}

/// 点是否在椭圆内部或边界上；外接框中心为圆心，宽高为两轴全长。
fn point_in_ellipse(point: Point, x: f32, y: f32, width: f32, height: f32) -> bool {
    let rx = width / 2.0;
    let ry = height / 2.0;
    if rx <= 0.0 || ry <= 0.0 {
        return false;
    }
    let nx = (point.x - (x + rx)) / rx;
    let ny = (point.y - (y + ry)) / ry;
    nx * nx + ny * ny <= 1.0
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

// 箭头命中：轴心线保持原容差；实心样式认三角形内部，开口样式认两条翼线。
fn hit_test_arrow(
    point: Point,
    from: Point,
    to: Point,
    stroke_width: f32,
    arrow_style: ArrowStyle,
) -> bool {
    let tolerance = stroke_width.max(4.0);
    if distance_to_segment(point, from, to) <= tolerance {
        return true;
    }
    let Some(geometry) = arrow::geometry(from, to, stroke_width, arrow_style) else {
        return false;
    };
    let mut heads = vec![geometry.end_head];
    if let Some(start) = geometry.start_head {
        heads.push(start);
    }
    if arrow_style.is_open() {
        heads.iter().any(|head| {
            distance_to_segment(point, head.left, head.tip) <= tolerance
                || distance_to_segment(point, head.tip, head.right) <= tolerance
        })
    } else {
        heads
            .iter()
            .any(|head| point_in_triangle(point, head.tip, head.left, head.right))
    }
}

fn point_in_triangle(point: Point, a: Point, b: Point, c: Point) -> bool {
    let cross = |p: Point, q: Point| (q.x - p.x) * (point.y - p.y) - (q.y - p.y) * (point.x - p.x);
    let (d1, d2, d3) = (cross(a, b), cross(b, c), cross(c, a));
    let has_negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_negative && has_positive)
}
