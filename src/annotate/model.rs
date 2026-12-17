// 标注数据模型：纯 Rust 结构，坐标一律为底图物理像素；撤销/重做作用在模型层（ADR-0005）。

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

/// 一条标注。坐标与尺寸均为底图物理像素，矩形宽高非负；序号坐标为徽章圆心。
#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    Arrow {
        from: Point,
        to: Point,
    },
    Text {
        x: f32,
        y: f32,
        content: String,
        font_size: f32,
    },
    Mosaic {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    Blur {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    Number {
        x: f32,
        y: f32,
        number: u32,
    },
}

impl Annotation {
    /// 由拖动起止点构造矩形；面积为 0 时返回 `None`。
    pub fn rect_from_drag(start: Point, end: Point) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Rect {
            x,
            y,
            width,
            height,
        })
    }

    /// 由拖动起止点构造箭头；起止点重合时返回 `None`。
    pub fn arrow_from_drag(start: Point, end: Point) -> Option<Self> {
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        if (dx * dx + dy * dy).sqrt() < 1.0 {
            return None;
        }
        Some(Annotation::Arrow {
            from: start,
            to: end,
        })
    }

    /// 在锚点处构造文字标注；空白内容返回 `None`。
    pub fn text_at(point: Point, content: &str) -> Option<Self> {
        if content.trim().is_empty() {
            return None;
        }
        Some(Annotation::Text {
            x: point.x,
            y: point.y,
            content: content.to_string(),
            font_size: DEFAULT_FONT_SIZE,
        })
    }

    /// 由拖动起止点构造马赛克标注；面积为 0 时返回 `None`。
    pub fn mosaic_from_drag(start: Point, end: Point) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Mosaic {
            x,
            y,
            width,
            height,
        })
    }

    /// 由拖动起止点构造模糊标注；面积为 0 时返回 `None`。
    pub fn blur_from_drag(start: Point, end: Point) -> Option<Self> {
        let (x, y, width, height) = drag_rect(start, end)?;
        Some(Annotation::Blur {
            x,
            y,
            width,
            height,
        })
    }

    /// 在圆心处构造序号标注。
    pub fn number_at(point: Point, number: u32) -> Self {
        Annotation::Number {
            x: point.x,
            y: point.y,
            number,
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
            }
            | Annotation::Mosaic {
                x,
                y,
                width,
                height,
            }
            | Annotation::Blur {
                x,
                y,
                width,
                height,
            } => (*x, *y, *width, *height),
            Annotation::Arrow { from, to } => {
                let pad = DEFAULT_STROKE_WIDTH * 2.0;
                let x = from.x.min(to.x) - pad;
                let y = from.y.min(to.y) - pad;
                (
                    x,
                    y,
                    (from.x - to.x).abs() + pad * 2.0,
                    (from.y - to.y).abs() + pad * 2.0,
                )
            }
            Annotation::Text {
                x,
                y,
                content,
                font_size,
            } => {
                let width: f32 = content
                    .chars()
                    .map(|ch| if ch.is_ascii() { 0.6 } else { 1.0 })
                    .sum::<f32>()
                    * font_size;
                (*x, *y, width.max(*font_size), font_size * 1.25)
            }
            Annotation::Number { x, y, .. } => (
                x - NUMBER_RADIUS,
                y - NUMBER_RADIUS,
                NUMBER_RADIUS * 2.0,
                NUMBER_RADIUS * 2.0,
            ),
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

/// 标注列表与撤销/重做栈（快照式）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnnotationModel {
    annotations: Vec<Annotation>,
    undo_stack: Vec<Vec<Annotation>>,
    redo_stack: Vec<Vec<Annotation>>,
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

    /// 是否没有任何标注。
    pub fn is_empty(&self) -> bool {
        self.annotations.is_empty()
    }

    /// 添加一条标注，清空重做栈。
    pub fn add(&mut self, annotation: Annotation) {
        self.undo_stack.push(self.annotations.clone());
        self.redo_stack.clear();
        self.annotations.push(annotation);
    }

    /// 删除指定索引的标注，只移除该条并清空重做栈；索引越界返回 `false`。
    pub fn remove_at(&mut self, index: usize) -> bool {
        if index >= self.annotations.len() {
            return false;
        }
        self.undo_stack.push(self.annotations.clone());
        self.redo_stack.clear();
        self.annotations.remove(index);
        true
    }

    /// 撤销一步；没有可撤销的操作时返回 `false`。
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.annotations, previous);
        self.redo_stack.push(current);
        true
    }

    /// 重做一步；没有可重做的操作时返回 `false`。
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.annotations, next);
        self.undo_stack.push(current);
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
