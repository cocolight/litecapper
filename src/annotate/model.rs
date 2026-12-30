// 标注数据模型：纯 Rust 结构，坐标一律为底图物理像素；撤销/重做作用在模型层（ADR-0005）。

use super::arrow::{self, ArrowStyle};

/// 底图物理像素坐标点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// 标注颜色（RGBA8，直通 alpha）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    /// 不透明颜色。
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

/// 标注默认描边颜色（红色）。
pub const DEFAULT_COLOR: Color = Color::rgb(255, 59, 48);
/// 标注默认描边宽度（底图像素）。
pub const DEFAULT_STROKE_WIDTH: f32 = 4.0;
/// 描边可调宽度的下限（底图像素）。
pub const MIN_STROKE_WIDTH: f32 = 1.0;
/// 描边可调宽度的上限（底图像素）。
pub const MAX_STROKE_WIDTH: f32 = 24.0;
/// 描边可调宽度的步进（底图像素）。
pub const STROKE_WIDTH_STEP: f32 = 1.0;
/// 文字标注默认字号（底图像素）。
pub const DEFAULT_FONT_SIZE: f32 = 32.0;
/// 马赛克块边长（底图像素）。
pub const DEFAULT_MOSAIC_BLOCK: u32 = 12;
/// 模糊盒式半径（底图像素）。
pub const DEFAULT_BLUR_RADIUS: u32 = 8;
/// 序号徽章半径（底图像素）。
pub const NUMBER_RADIUS: f32 = 18.0;
/// 序号徽章字号（底图像素）。
pub const NUMBER_FONT_SIZE: f32 = 24.0;

/// 工具栏提供的前景色，顺序即界面色板顺序。
pub const COLOR_PALETTE: [Color; 12] = [
    Color::rgb(255, 59, 48),
    Color::rgb(255, 204, 0),
    Color::rgb(52, 199, 89),
    Color::rgb(10, 132, 255),
    Color::rgb(255, 255, 255),
    Color::rgb(17, 24, 39),
    Color::rgb(255, 138, 0),
    Color::rgb(255, 92, 159),
    Color::rgb(180, 120, 250),
    Color::rgb(0, 194, 209),
    Color::rgb(166, 94, 46),
    Color::rgb(142, 142, 147),
];

/// 色板的界面名称，与 [`COLOR_PALETTE`] 同索引。
pub const COLOR_NAMES: [&str; 12] = [
    "红色", "黄色", "绿色", "蓝色", "白色", "近黑", "橙色", "粉色", "紫色", "青色", "棕色", "灰色",
];

/// 工具栏色板索引转颜色；越界返回 `None`。
pub fn palette_color(index: i32) -> Option<Color> {
    usize::try_from(index)
        .ok()
        .and_then(|index| COLOR_PALETTE.get(index))
        .copied()
}

/// 工具栏色板索引转界面名称；越界返回 `None`。
pub fn palette_name(index: i32) -> Option<&'static str> {
    usize::try_from(index)
        .ok()
        .and_then(|index| COLOR_NAMES.get(index))
        .copied()
}

/// 新标注的尺寸档位。具体物理值由标注域决定，界面只传档位。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeLevel {
    Small,
    #[default]
    Medium,
    Large,
}

impl SizeLevel {
    /// 工具栏档位索引（0 小、1 中、2 大）转尺寸档；越界返回 `None`。
    pub fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::Small),
            1 => Some(Self::Medium),
            2 => Some(Self::Large),
            _ => None,
        }
    }

    /// 描边宽度（底图像素）。
    pub fn stroke_width(self) -> f32 {
        match self {
            Self::Small => 2.0,
            Self::Medium => DEFAULT_STROKE_WIDTH,
            Self::Large => 7.0,
        }
    }

    /// 文字字号（底图像素）。
    pub fn font_size(self) -> f32 {
        match self {
            Self::Small => 24.0,
            Self::Medium => DEFAULT_FONT_SIZE,
            Self::Large => 44.0,
        }
    }

    /// 马赛克块边长（底图像素）。
    pub fn mosaic_block(self) -> u32 {
        match self {
            Self::Small => 8,
            Self::Medium => DEFAULT_MOSAIC_BLOCK,
            Self::Large => 20,
        }
    }

    /// 模糊盒式半径（底图像素）。
    pub fn blur_radius(self) -> u32 {
        match self {
            Self::Small => 5,
            Self::Medium => DEFAULT_BLUR_RADIUS,
            Self::Large => 14,
        }
    }

    /// 聚光灯压暗的黑色等效不透明度（0～255）：弱 80、中 128、强 192。
    pub fn spotlight_dim(self) -> u8 {
        match self {
            Self::Small => 80,
            Self::Medium => 128,
            Self::Large => 192,
        }
    }

    /// 序号徽章半径（底图像素）。
    pub fn number_radius(self) -> f32 {
        match self {
            Self::Small => 14.0,
            Self::Medium => NUMBER_RADIUS,
            Self::Large => 24.0,
        }
    }

    /// 序号徽章字号（底图像素）。
    pub fn number_font_size(self) -> f32 {
        match self {
            Self::Small => 18.0,
            Self::Medium => NUMBER_FONT_SIZE,
            Self::Large => 30.0,
        }
    }
}

/// 把宽度夹取到可调范围并按 1px 步进取整；非有限值回退默认宽度。
pub fn clamp_stroke_width(width: f32) -> f32 {
    if !width.is_finite() {
        return DEFAULT_STROKE_WIDTH;
    }
    let stepped = (width / STROKE_WIDTH_STEP).round() * STROKE_WIDTH_STEP;
    stepped.clamp(MIN_STROKE_WIDTH, MAX_STROKE_WIDTH)
}

/// 当前会话为新标注采用的样式。已有标注保留构造时写入的样式。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnnotationStyle {
    pub color: Color,
    pub size: SizeLevel,
    pub arrow_style: ArrowStyle,
    /// 自定义描边宽度（底图像素）；`None` 时沿用 `size` 档位的预设宽度。
    pub custom_stroke_width: Option<f32>,
}

impl AnnotationStyle {
    /// 当前新标注实际使用的描边宽度：显式宽度优先，否则取档位预设。
    pub fn stroke_width(&self) -> f32 {
        match self.custom_stroke_width {
            Some(width) => clamp_stroke_width(width),
            None => self.size.stroke_width(),
        }
    }
}

impl Default for AnnotationStyle {
    fn default() -> Self {
        Self {
            color: DEFAULT_COLOR,
            size: SizeLevel::Medium,
            arrow_style: ArrowStyle::SingleSolid,
            custom_stroke_width: None,
        }
    }
}

/// 一条标注。坐标与尺寸均为底图物理像素，矩形宽高非负；序号坐标为徽章圆心。
#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: Color,
        stroke_width: f32,
    },
    Ellipse {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: Color,
        stroke_width: f32,
    },
    Line {
        from: Point,
        to: Point,
        color: Color,
        stroke_width: f32,
    },
    Freehand {
        points: Vec<Point>,
        color: Color,
        stroke_width: f32,
    },
    Arrow {
        from: Point,
        to: Point,
        color: Color,
        stroke_width: f32,
        arrow_style: ArrowStyle,
    },
    Text {
        x: f32,
        y: f32,
        content: String,
        font_size: f32,
        color: Color,
    },
    Mosaic {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        block_size: u32,
    },
    Blur {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: u32,
    },
    /// 矩形聚光灯：高亮区外按 dim 压暗，区域内保持原样。
    Spotlight {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        dim: u8,
    },
    Number {
        x: f32,
        y: f32,
        number: u32,
        color: Color,
        radius: f32,
        font_size: f32,
    },
}

impl Annotation {
    /// 连同端点、矩形和文字锚点平移整数个底图像素，样式与内容不变。
    pub fn translated(&self, dx: i32, dy: i32) -> Self {
        let dx = dx as f32;
        let dy = dy as f32;
        match self {
            Self::Rect {
                x,
                y,
                width,
                height,
                color,
                stroke_width,
            } => Self::Rect {
                x: x + dx,
                y: y + dy,
                width: *width,
                height: *height,
                color: *color,
                stroke_width: *stroke_width,
            },
            Self::Ellipse {
                x,
                y,
                width,
                height,
                color,
                stroke_width,
            } => Self::Ellipse {
                x: x + dx,
                y: y + dy,
                width: *width,
                height: *height,
                color: *color,
                stroke_width: *stroke_width,
            },
            Self::Line {
                from,
                to,
                color,
                stroke_width,
            } => Self::Line {
                from: Point {
                    x: from.x + dx,
                    y: from.y + dy,
                },
                to: Point {
                    x: to.x + dx,
                    y: to.y + dy,
                },
                color: *color,
                stroke_width: *stroke_width,
            },
            Self::Freehand {
                points,
                color,
                stroke_width,
            } => Self::Freehand {
                points: points
                    .iter()
                    .map(|point| Point {
                        x: point.x + dx,
                        y: point.y + dy,
                    })
                    .collect(),
                color: *color,
                stroke_width: *stroke_width,
            },
            Self::Arrow {
                from,
                to,
                color,
                stroke_width,
                arrow_style,
            } => Self::Arrow {
                from: Point {
                    x: from.x + dx,
                    y: from.y + dy,
                },
                to: Point {
                    x: to.x + dx,
                    y: to.y + dy,
                },
                color: *color,
                stroke_width: *stroke_width,
                arrow_style: *arrow_style,
            },
            Self::Text {
                x,
                y,
                content,
                font_size,
                color,
            } => Self::Text {
                x: x + dx,
                y: y + dy,
                content: content.clone(),
                font_size: *font_size,
                color: *color,
            },
            Self::Mosaic {
                x,
                y,
                width,
                height,
                block_size,
            } => Self::Mosaic {
                x: x + dx,
                y: y + dy,
                width: *width,
                height: *height,
                block_size: *block_size,
            },
            Self::Blur {
                x,
                y,
                width,
                height,
                radius,
            } => Self::Blur {
                x: x + dx,
                y: y + dy,
                width: *width,
                height: *height,
                radius: *radius,
            },
            Self::Spotlight {
                x,
                y,
                width,
                height,
                dim,
            } => Self::Spotlight {
                x: x + dx,
                y: y + dy,
                width: *width,
                height: *height,
                dim: *dim,
            },
            Self::Number {
                x,
                y,
                number,
                color,
                radius,
                font_size,
            } => Self::Number {
                x: x + dx,
                y: y + dy,
                number: *number,
                color: *color,
                radius: *radius,
                font_size: *font_size,
            },
        }
    }

    /// 由拖动起止点构造矩形；面积为 0 时返回 `None`。
    pub fn rect_from_drag(start: Point, end: Point) -> Option<Self> {
        Self::rect_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按指定样式构造矩形；面积为 0 时返回 `None`。
    pub fn rect_from_drag_with_style(
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Rect {
            x,
            y,
            width,
            height,
            color: style.color,
            stroke_width: style.stroke_width(),
        })
    }

    /// 由拖动起止点构造箭头；起止点重合时返回 `None`。
    pub fn arrow_from_drag(start: Point, end: Point) -> Option<Self> {
        Self::arrow_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按指定样式构造箭头；起止点重合时返回 `None`。
    pub fn arrow_from_drag_with_style(
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Self> {
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        if (dx * dx + dy * dy).sqrt() < 1.0 {
            return None;
        }
        Some(Annotation::Arrow {
            from: start,
            to: end,
            color: style.color,
            stroke_width: style.stroke_width(),
            arrow_style: style.arrow_style,
        })
    }

    /// 由拖动起止点构造椭圆；外接框宽或高为 0 时返回 `None`。
    pub fn ellipse_from_drag(start: Point, end: Point) -> Option<Self> {
        Self::ellipse_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按指定样式构造椭圆；`x/y/width/height` 为归一化外接框，也是描边外沿。
    pub fn ellipse_from_drag_with_style(
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Ellipse {
            x,
            y,
            width,
            height,
            color: style.color,
            stroke_width: style.stroke_width(),
        })
    }

    /// 由拖动起止点构造直线；起止距离小于 1 物理像素时返回 `None`。
    pub fn line_from_drag(start: Point, end: Point) -> Option<Self> {
        Self::line_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按指定样式构造直线，保留拖动方向与原始端点，不做角度吸附。
    pub fn line_from_drag_with_style(
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Self> {
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        if (dx * dx + dy * dy).sqrt() < 1.0 {
            return None;
        }
        Some(Annotation::Line {
            from: start,
            to: end,
            color: style.color,
            stroke_width: style.stroke_width(),
        })
    }

    /// 由原始指针轨迹构造自由画笔笔画；轻点或无效轨迹返回 `None`。
    pub fn freehand_from_points(points: &[Point]) -> Option<Self> {
        Self::freehand_from_points_with_style(points, AnnotationStyle::default())
    }

    /// 按指定样式构造自由画笔；轨迹经采样、平滑与折线简化，点数有上限。
    pub fn freehand_from_points_with_style(
        points: &[Point],
        style: AnnotationStyle,
    ) -> Option<Self> {
        let points = crate::annotate::freehand::simplify_stroke(points)?;
        Some(Annotation::Freehand {
            points,
            color: style.color,
            stroke_width: style.stroke_width(),
        })
    }

    /// 在锚点处构造文字标注；空白内容返回 `None`。
    pub fn text_at(point: Point, content: &str) -> Option<Self> {
        Self::text_at_with_style(point, content, AnnotationStyle::default())
    }

    /// 按指定样式在锚点构造文字；空白内容返回 `None`。
    pub fn text_at_with_style(point: Point, content: &str, style: AnnotationStyle) -> Option<Self> {
        if content.trim().is_empty() {
            return None;
        }
        Some(Annotation::Text {
            x: point.x,
            y: point.y,
            content: content.to_string(),
            font_size: style.size.font_size(),
            color: style.color,
        })
    }

    /// 由拖动起止点构造马赛克标注；面积为 0 时返回 `None`。
    pub fn mosaic_from_drag(start: Point, end: Point) -> Option<Self> {
        Self::mosaic_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按指定样式构造马赛克标注；面积为 0 时返回 `None`。
    pub fn mosaic_from_drag_with_style(
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Mosaic {
            x,
            y,
            width,
            height,
            block_size: style.size.mosaic_block(),
        })
    }

    /// 由拖动起止点构造模糊标注；面积为 0 时返回 `None`。
    pub fn blur_from_drag(start: Point, end: Point) -> Option<Self> {
        Self::blur_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按指定样式构造模糊标注；面积为 0 时返回 `None`。
    pub fn blur_from_drag_with_style(
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Blur {
            x,
            y,
            width,
            height,
            radius: style.size.blur_radius(),
        })
    }

    /// 由拖动起止点构造中档矩形聚光灯；面积为 0 时返回 None。
    pub fn spotlight_from_drag(start: Point, end: Point) -> Option<Self> {
        Self::spotlight_from_drag_with_style(start, end, AnnotationStyle::default())
    }

    /// 按当前尺寸档位选择压暗强度并构造矩形聚光灯；面积为 0 时返回 None。
    pub fn spotlight_from_drag_with_style(
        start: Point,
        end: Point,
        style: AnnotationStyle,
    ) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Spotlight {
            x,
            y,
            width,
            height,
            dim: style.size.spotlight_dim(),
        })
    }

    /// 在圆心处构造序号标注。
    pub fn number_at(point: Point, number: u32) -> Self {
        Self::number_at_with_style(point, number, AnnotationStyle::default())
    }

    /// 按指定样式在圆心构造序号标注。
    pub fn number_at_with_style(point: Point, number: u32, style: AnnotationStyle) -> Self {
        Annotation::Number {
            x: point.x,
            y: point.y,
            number,
            color: style.color,
            radius: style.size.number_radius(),
            font_size: style.size.number_font_size(),
        }
    }

    /// 标注包围盒 (x, y, width, height)，供预览层选中高亮定位；不参与导出。
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        match self {
            Annotation::Rect {
                x,
                y,
                width,
                height,
                ..
            }
            | Annotation::Ellipse {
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
            } => (*x, *y, *width, *height),
            Annotation::Line {
                from,
                to,
                stroke_width,
                ..
            } => {
                let pad = stroke_width / 2.0 + 1.0;
                (
                    from.x.min(to.x) - pad,
                    from.y.min(to.y) - pad,
                    (from.x - to.x).abs() + pad * 2.0,
                    (from.y - to.y).abs() + pad * 2.0,
                )
            }
            Annotation::Freehand {
                points,
                stroke_width,
                ..
            } => {
                let pad = stroke_width / 2.0 + 1.0;
                let Some(first) = points.first() else {
                    return (0.0, 0.0, 0.0, 0.0);
                };
                let (mut min_x, mut max_x, mut min_y, mut max_y) =
                    (first.x, first.x, first.y, first.y);
                for point in points {
                    min_x = min_x.min(point.x);
                    max_x = max_x.max(point.x);
                    min_y = min_y.min(point.y);
                    max_y = max_y.max(point.y);
                }
                (
                    min_x - pad,
                    min_y - pad,
                    max_x - min_x + pad * 2.0,
                    max_y - min_y + pad * 2.0,
                )
            }
            Annotation::Arrow {
                from,
                to,
                stroke_width,
                arrow_style,
                ..
            } => {
                if let Some(geometry) = arrow::geometry(*from, *to, *stroke_width, *arrow_style) {
                    geometry.bounds()
                } else {
                    let pad = stroke_width * 2.0;
                    (
                        from.x.min(to.x) - pad,
                        from.y.min(to.y) - pad,
                        (from.x - to.x).abs() + pad * 2.0,
                        (from.y - to.y).abs() + pad * 2.0,
                    )
                }
            }
            Annotation::Text {
                x,
                y,
                content,
                font_size,
                ..
            } => {
                let width: f32 = content
                    .chars()
                    .map(|ch| if ch.is_ascii() { 0.6 } else { 1.0 })
                    .sum::<f32>()
                    * font_size;
                (*x, *y, width.max(*font_size), font_size * 1.25)
            }
            Annotation::Number { x, y, radius, .. } => {
                (x - radius, y - radius, radius * 2.0, radius * 2.0)
            }
        }
    }
}

/// 拖动起止点归一化为非负矩形；零面积返回 `None`。
fn drag_rect(start: Point, end: Point) -> Option<(f32, f32, f32, f32)> {
    let (x, y, width, height) = crate::annotate::geometry::normalize_drag(start, end);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some((x, y, width, height))
}

/// 可逆的单步删除：恢复被移除项的原索引与值。
#[derive(Clone, Debug, PartialEq)]
enum UndoStep {
    /// 反向执行新增：移除最后压入的项，并把该项交给重做栈。
    RemoveAdded,
    /// 反向执行删除：把原先移出的标注原位插回。
    RestoreRemoved {
        index: usize,
        annotation: Annotation,
    },
}

/// 可逆的单步恢复：重做时移动拥有的标注值，不复制标注载荷。
#[derive(Clone, Debug, PartialEq)]
enum RedoStep {
    /// 重做新增：把撤销时移出的标注压回末尾。
    Add(Annotation),
    /// 重做删除：移除由撤销恢复的那一项，并把它交回撤销栈。
    RemoveRestored { index: usize },
}

/// 标注列表与可逆操作历史；每步只移动被操作的标注，不克隆整个列表。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationModel {
    annotations: Vec<Annotation>,
    undo_stack: Vec<UndoStep>,
    redo_stack: Vec<RedoStep>,
}

impl AnnotationModel {
    /// 空模型。
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前生效的标注列表（按添加顺序）。
    pub fn annotations(&self) -> &[Annotation] {
        &self.annotations
    }

    /// 选区几何变化时平移当前标注；标注步骤历史保持不变，供撤销回到对应几何状态。
    pub(crate) fn translate_all(&mut self, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        self.annotations = self
            .annotations
            .iter()
            .map(|annotation| annotation.translated(dx, dy))
            .collect();
    }

    /// 是否没有任何标注。
    pub fn is_empty(&self) -> bool {
        self.annotations.is_empty()
    }

    /// 添加一条标注，清空重做栈。
    pub fn add(&mut self, annotation: Annotation) {
        self.undo_stack.push(UndoStep::RemoveAdded);
        self.redo_stack.clear();
        self.annotations.push(annotation);
    }

    /// 删除指定索引的标注，只移除该条并清空重做栈；索引越界返回 `false`。
    pub fn remove_at(&mut self, index: usize) -> bool {
        if index >= self.annotations.len() {
            return false;
        }
        let annotation = self.annotations.remove(index);
        self.undo_stack
            .push(UndoStep::RestoreRemoved { index, annotation });
        self.redo_stack.clear();
        true
    }

    /// 撤销一步；没有可撤销的操作时返回 `false`。
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo_stack.pop() else {
            return false;
        };
        match step {
            UndoStep::RemoveAdded => {
                let Some(annotation) = self.annotations.pop() else {
                    debug_assert!(false, "新增历史与标注列表不一致");
                    return false;
                };
                self.redo_stack.push(RedoStep::Add(annotation));
            }
            UndoStep::RestoreRemoved { index, annotation } => {
                if index > self.annotations.len() {
                    debug_assert!(false, "删除历史记录了越界索引");
                    return false;
                }
                self.annotations.insert(index, annotation);
                self.redo_stack.push(RedoStep::RemoveRestored { index });
            }
        }
        true
    }

    /// 重做一步；没有可重做的操作时返回 `false`。
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo_stack.pop() else {
            return false;
        };
        match step {
            RedoStep::Add(annotation) => {
                self.annotations.push(annotation);
                self.undo_stack.push(UndoStep::RemoveAdded);
            }
            RedoStep::RemoveRestored { index } => {
                if index >= self.annotations.len() {
                    debug_assert!(false, "重做删除指向不存在的标注");
                    return false;
                }
                let annotation = self.annotations.remove(index);
                self.undo_stack
                    .push(UndoStep::RestoreRemoved { index, annotation });
            }
        }
        true
    }

    /// 是否可撤销。
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// 是否可重做。
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}
