// 标注：独立数据模型、工具注册表与 CPU 光栅化渲染（ADR-0005/0006）。
// 不依赖 Slint 类型，预览与导出共用 render()。

pub mod arrow;
pub mod effects;
pub mod freehand;
pub mod geometry;
pub mod model;
pub mod render;
pub mod text;
pub mod tools;

pub use arrow::ArrowStyle;
pub use geometry::{clamp_point, normalize_drag, view_to_image, view_to_image_clamped};
pub use model::{
    Annotation, AnnotationModel, AnnotationStyle, COLOR_NAMES, COLOR_PALETTE, Color,
    MAX_STROKE_WIDTH, MIN_STROKE_WIDTH, Point, STROKE_WIDTH_STEP, SizeLevel, clamp_stroke_width,
    palette_color, palette_name,
};
pub use model::{
    DEFAULT_BLUR_RADIUS, DEFAULT_FONT_SIZE, DEFAULT_MOSAIC_BLOCK, DEFAULT_STROKE_WIDTH,
    NUMBER_FONT_SIZE, NUMBER_RADIUS,
};
pub use render::{render, render_in_region};
pub use text::warm_up_font_system;
pub use tools::ToolKind;

use std::fmt;

/// 标注失败的分类错误，带面向用户的文案。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnnotateError {
    /// 底图缓冲与宽高不一致。
    InvalidFrame,
    /// 光栅化失败。
    RenderFailed(String),
    /// 文字排版或字形光栅化失败。
    TextFailed(String),
}

impl fmt::Display for AnnotateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnnotateError::InvalidFrame => write!(f, "截图数据不完整，无法标注"),
            AnnotateError::RenderFailed(msg) => write!(f, "标注渲染失败：{msg}"),
            AnnotateError::TextFailed(msg) => write!(f, "文字标注失败：{msg}"),
        }
    }
}

impl std::error::Error for AnnotateError {}
