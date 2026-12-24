// 贴图会话编排：多张贴图的来源帧、缩放状态与关闭（ROADMAP #11）。
// 纯逻辑，不依赖 Slint；UI 层按 id 维护无边框置顶窗口。

use std::fmt;
use std::sync::Arc;

use crate::capture::Frame;
use crate::pin::PinView;

/// 贴图唯一 id（从 1 起递增）。
pub type PinId = u64;

/// 单张贴图的纯数据状态：来源帧（共享只读）与缩放视图。
#[derive(Clone, Debug)]
pub struct PinRecord {
    id: PinId,
    frame: Arc<Frame>,
    view: PinView,
}

impl PinRecord {
    /// 贴图 id。
    pub fn id(&self) -> PinId {
        self.id
    }

    /// 来源帧引用（像素与来源帧一致）。
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    /// 共享来源帧句柄。
    pub fn frame_arc(&self) -> Arc<Frame> {
        Arc::clone(&self.frame)
    }

    /// 当前缩放视图。
    pub fn view(&self) -> PinView {
        self.view
    }
}

/// 贴图创建失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PinError {
    /// 来源帧缓冲与宽高不一致或尺寸为零。
    InvalidFrame,
}

impl fmt::Display for PinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PinError::InvalidFrame => write!(f, "来源帧数据不完整，无法生成贴图"),
        }
    }
}

impl std::error::Error for PinError {}

/// 多贴图管理器：新增、滚轮缩放与关闭均按 id 操作，各贴图状态互不影响。
#[derive(Debug, Default)]
pub struct PinManager {
    next_id: PinId,
    pins: Vec<PinRecord>,
}

impl PinManager {
    /// 空管理器，id 从 1 开始分配。
    pub fn new() -> Self {
        Self {
            next_id: 1,
            pins: Vec::new(),
        }
    }

    /// 用来源帧新增一张贴图；帧无效时返回错误且不改变现有贴图。
    pub fn add(&mut self, frame: Frame) -> Result<PinRecord, PinError> {
        self.add_shared(Arc::new(frame))
    }

    /// 用共享只读帧新增贴图；最近截图或已渲染结果不必再复制一份像素。
    pub fn add_shared(&mut self, frame: Arc<Frame>) -> Result<PinRecord, PinError> {
        if !frame.has_consistent_buffer() || frame.width == 0 || frame.height == 0 {
            return Err(PinError::InvalidFrame);
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let view = PinView::new(frame.width, frame.height);
        let record = PinRecord { id, frame, view };
        self.pins.push(record.clone());
        Ok(record)
    }

    /// 对指定贴图应用滚轮缩放，返回缩放后的窗口物理尺寸；id 不存在或尺寸未变返回 `None`。
    pub fn apply_wheel(&mut self, id: PinId, delta_y: f32) -> Option<(f32, f32)> {
        let record = self.pins.iter_mut().find(|pin| pin.id == id)?;
        if record.view.apply_wheel(delta_y) {
            Some(record.view.window_size())
        } else {
            None
        }
    }

    /// 关闭并移除指定贴图；返回该 id 是否存在。
    pub fn remove(&mut self, id: PinId) -> bool {
        let before = self.pins.len();
        self.pins.retain(|pin| pin.id != id);
        self.pins.len() != before
    }

    /// 按 id 查询贴图。
    pub fn get(&self, id: PinId) -> Option<&PinRecord> {
        self.pins.iter().find(|pin| pin.id == id)
    }

    /// 当前贴图数量。
    pub fn len(&self) -> usize {
        self.pins.len()
    }

    /// 是否没有贴图。
    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }

    /// 所有贴图（按创建顺序）。
    pub fn iter(&self) -> std::slice::Iter<'_, PinRecord> {
        self.pins.iter()
    }
}
