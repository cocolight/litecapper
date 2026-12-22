// 区域选区：选区几何、多屏与逻辑/物理像素换算、遮罩交互策略（ADR-0003/0004）。
// 这里只放不依赖 Slint 的纯逻辑，供 UI 接线层调用与单测。

pub mod geometry;

pub use geometry::{
    Region, RegionError, ResizeHandle, Selection, logical_to_physical, logical_to_pixel_index,
    move_region, resize_region,
};
