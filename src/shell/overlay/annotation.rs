// 遮罩内标注交互协调：状态转移落在 RegionDraft/AnnotationSession，本模块只分发 Slint 接线。
use std::rc::Rc;

use crate::RegionOverlay;

use super::runtime::OverlayRuntime;

mod actions;
mod controls;
mod gestures;

/// 区域编辑专用的移动模式编号，不是标注模型里的 ToolKind。
pub(super) const REGION_MOVE_TOOL: i32 = 7;

pub(super) fn wire(overlay: &Rc<RegionOverlay>, rt: &Rc<OverlayRuntime>) {
    controls::wire(overlay, rt);
    gestures::wire(overlay, rt);
    actions::wire(overlay, rt);
}
