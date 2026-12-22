// 区域截图编辑态：冻结帧 + 物理选区 + 标注会话与悬浮工具栏定位，全部为纯逻辑。

use crate::annotate::AnnotateError;
use crate::annotate::render;
use crate::app::annotate_flow::AnnotationSession;
use crate::capture::Frame;
use crate::region::{Region, RegionError, Selection};

/// 区域拖选后生成的编辑草稿。只有 `compose` 会生成最终图像，打开草稿本身不交付截图。
#[derive(Clone, Debug)]
pub struct RegionDraft {
    region: Region,
    session: AnnotationSession,
}

impl RegionDraft {
    /// 用逻辑选区从冻结帧裁剪底图并打开标注会话；零面积或越界不生成草稿。
    pub fn from_frozen(
        frozen: &Frame,
        selection: Selection,
        scale_factor: f32,
    ) -> Result<Self, RegionError> {
        let region = selection.to_region(scale_factor, (frozen.width, frozen.height))?;
        let cropped = frozen.crop(&region)?;
        Ok(Self {
            region,
            session: AnnotationSession::open(cropped),
        })
    }

    /// 主屏物理像素选区。
    pub fn region(&self) -> Region {
        self.region
    }

    /// 只读标注会话；用于读取标注、历史与合成尺寸。
    pub fn session(&self) -> &AnnotationSession {
        &self.session
    }

    /// 可编辑标注会话；工具、样式、删除和撤销重做全部复用它的方法。
    pub fn session_mut(&mut self) -> &mut AnnotationSession {
        &mut self.session
    }

    /// 底图 + 当前标注的合成帧；调用不改变草稿状态。
    pub fn compose(&self) -> Result<Frame, AnnotateError> {
        render(self.session.base(), self.session.annotations())
    }
}

/// 悬浮工具栏相对选区的首选位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarPlacement {
    Below,
    Above,
    InsideBottom,
}

/// 工具栏在遮罩逻辑坐标系中的矩形。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub placement: ToolbarPlacement,
}

/// 把工具栏放在选区外首选位置：下、上，均放不下时置于选区底部内侧。
///
/// 所有参数均为 Slint 逻辑像素；水平方向按屏幕安全区夹紧，结果不越出视口。
pub fn place_toolbar(
    selection: Selection,
    viewport: (f32, f32),
    toolbar: (f32, f32),
    gap: f32,
    margin: f32,
) -> ToolbarRect {
    let (vw, vh) = (viewport.0.max(0.0), viewport.1.max(0.0));
    let (tw, th) = (toolbar.0.max(0.0), toolbar.1.max(0.0));
    let gap = gap.max(0.0);
    let margin = margin.max(0.0);

    let below_y = selection.y + selection.height + gap;
    let above_y = selection.y - gap - th;
    let inside_y = selection.y + selection.height - th - gap;
    let (raw_y, placement) = if below_y + th <= vh - margin {
        (below_y, ToolbarPlacement::Below)
    } else if above_y >= margin {
        (above_y, ToolbarPlacement::Above)
    } else {
        (inside_y, ToolbarPlacement::InsideBottom)
    };

    let y = clamp_axis(raw_y, th, vh, margin);
    let centered_x = selection.x + selection.width / 2.0 - tw / 2.0;
    let x = clamp_axis(centered_x, tw, vw, margin);
    ToolbarRect {
        x,
        y,
        width: tw,
        height: th,
        placement,
    }
}

fn clamp_axis(value: f32, size: f32, extent: f32, margin: f32) -> f32 {
    let low = margin.min((extent - size).max(0.0));
    let high = (extent - size - margin).max(low);
    value.clamp(low, high)
}
