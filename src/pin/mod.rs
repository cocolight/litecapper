// 贴图窗口的缩放与窗口尺寸计算（ROADMAP #11）。
// 纯逻辑：1.0 倍率表示 1 图像物理像素对应 1 屏幕物理像素。

/// 最小缩放倍率。
pub const MIN_ZOOM: f32 = 0.1;
/// 最大缩放倍率。
pub const MAX_ZOOM: f32 = 8.0;
/// 滚轮每格缩放的倍率。
pub const ZOOM_PER_NOTCH: f32 = 1.05;
/// Slint 上报的滚轮单格滚动量（逻辑像素）。
pub const WHEEL_NOTCH_DELTA: f32 = 60.0;
/// 贴图窗口最小边长（物理像素），避免缩到不可见。
pub const MIN_SIDE: f32 = 32.0;
/// 多张贴图依次创建时的错位步长（物理像素）。
pub const CASCADE_STEP: i32 = 24;
/// 多张贴图循环错位的槽位数。
pub const CASCADE_SLOTS: usize = 6;

/// 计算新贴图的物理左上角位置。
/// `work_area` 为主屏工作区 `(x, y, width, height)`，`anchor` 为来源帧在屏幕上的物理原点
/// （全屏截图为显示器原点，区域截图为选区原点）。窗口默认贴近来源位置，多张按槽位错位，
/// 并钳制在工作区内；窗口等于或大于工作区时贴齐工作区左上角，保证关闭按钮始终在屏幕内。
pub fn initial_window_position(
    work_area: (i32, i32, u32, u32),
    window_size: (u32, u32),
    cascade_index: usize,
    anchor: (i32, i32),
) -> (i32, i32) {
    let (work_x, work_y, work_width, work_height) = work_area;
    let offset = (cascade_index % CASCADE_SLOTS) as i32 * CASCADE_STEP;
    let max_x = work_x + work_width.saturating_sub(window_size.0) as i32;
    let max_y = work_y + work_height.saturating_sub(window_size.1) as i32;
    (
        (anchor.0 + offset).clamp(work_x, max_x),
        (anchor.1 + offset).clamp(work_y, max_y),
    )
}

/// 单张贴图的缩放状态：由来源帧尺寸与当前倍率推导窗口物理尺寸。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinView {
    frame_width: u32,
    frame_height: u32,
    zoom: f32,
}

impl PinView {
    /// 以来源帧宽高初始化，初始倍率 1.0（1:1 物理像素）。
    pub fn new(frame_width: u32, frame_height: u32) -> Self {
        Self {
            frame_width: frame_width.max(1),
            frame_height: frame_height.max(1),
            zoom: 1.0,
        }
    }

    /// 来源帧尺寸（物理像素）。
    pub fn frame_size(&self) -> (u32, u32) {
        (self.frame_width, self.frame_height)
    }

    /// 当前缩放倍率。
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// 当前窗口物理尺寸；宽高同乘倍率，比例始终等于来源帧宽高比。
    pub fn window_size(&self) -> (f32, f32) {
        (
            self.frame_width as f32 * self.zoom,
            self.frame_height as f32 * self.zoom,
        )
    }

    /// 当前宽高比（与来源帧一致）。
    pub fn aspect_ratio(&self) -> f32 {
        self.frame_width as f32 / self.frame_height as f32
    }

    /// 处理滚轮事件 `delta_y`（逻辑像素）：向上滚（正值）放大，向下滚（负值）缩小。
    /// 缩放倍率随滚动量连续变化（高分辨率滚轮/触控板小幅滚动只产生细小缩放）。
    /// 返回缩放倍率是否发生变化。
    pub fn apply_wheel(&mut self, delta_y: f32) -> bool {
        if !delta_y.is_finite() || delta_y == 0.0 {
            return false;
        }
        self.zoom_by_notches(delta_y / WHEEL_NOTCH_DELTA)
    }

    /// 放大一格。
    pub fn zoom_in(&mut self) -> bool {
        self.zoom_by_notches(1.0)
    }

    /// 缩小一格。
    pub fn zoom_out(&mut self) -> bool {
        self.zoom_by_notches(-1.0)
    }

    fn zoom_by_notches(&mut self, notches: f32) -> bool {
        if !notches.is_finite() || notches == 0.0 {
            return false;
        }
        let factor = ZOOM_PER_NOTCH.powf(notches);
        let next = (self.zoom * factor).clamp(self.min_zoom(), MAX_ZOOM);
        self.set_zoom(next)
    }

    /// 保证较短边不小于 `MIN_SIDE` 的最小倍率；初始 1:1 不高于此下限。
    fn min_zoom(&self) -> f32 {
        let min_dim = self.frame_width.min(self.frame_height) as f32;
        (MIN_SIDE / min_dim).clamp(MIN_ZOOM, 1.0)
    }

    fn set_zoom(&mut self, zoom: f32) -> bool {
        if (self.zoom - zoom).abs() <= f32::EPSILON {
            return false;
        }
        self.zoom = zoom;
        true
    }
}
