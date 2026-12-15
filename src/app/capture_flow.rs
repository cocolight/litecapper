// 全屏截图流程编排：抓屏在工作线程执行，结果携带 epoch 回传，
// 主线程据此丢弃过期结果（ADR-0003 线程模型）。这里只放可单测的纯逻辑。

use std::sync::atomic::{AtomicU64, Ordering};

use crate::capture::{CaptureBackend, CaptureError, Frame};
use crate::region::Region;

/// 请求编号生成器。每次抓屏请求取一个新号，结果回传时比对是否仍为最新。
#[derive(Debug, Default)]
pub struct Epoch {
    last: AtomicU64,
}

impl Epoch {
    /// 发起一次请求，返回本次请求的编号（从 1 起递增）。
    pub fn begin(&self) -> u64 {
        self.last.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// 结果是否对应当前最新请求；过期结果由 UI 层丢弃。
    pub fn is_current(&self, request: u64) -> bool {
        self.last.load(Ordering::SeqCst) == request
    }
}

/// 一次抓屏请求的结果，携带发起时的编号。
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureResult {
    pub request: u64,
    pub outcome: Result<Frame, CaptureError>,
}

/// 在工作线程执行一次抓屏，把结果与请求编号绑定。
pub fn capture<B: CaptureBackend>(backend: &B, request: u64) -> CaptureResult {
    CaptureResult {
        request,
        outcome: backend.capture_primary(),
    }
}

/// 区域截图的最终结果。取消时不产生图像（ROADMAP #3 验收）。
#[derive(Clone, Debug, PartialEq)]
pub enum RegionOutcome {
    /// 用户取消，无图像产生。
    Cancelled,
    /// 抓到图像，携带主屏局部物理像素选区与帧。
    Captured {
        region: Region,
        result: CaptureResult,
    },
}

/// 区域截图的内部状态：用户拖选完成或取消。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionAction {
    /// 用户按 Esc 取消。
    Cancel,
    /// 用户确认选区。
    Confirm,
}

/// 根据动作与选区决定结果：取消时直接返回 Cancelled，不产生图像；
/// 确认时从冻结帧裁剪选区，不再重新抓屏（避免遮罩隐藏与抓屏之间的竞态）。
///
/// 这是「按 Esc 取消时不产生图像」的可单测判定点。
pub fn capture_region(
    frame: &Frame,
    request: u64,
    action: RegionAction,
    region: Region,
) -> RegionOutcome {
    match action {
        RegionAction::Cancel => RegionOutcome::Cancelled,
        RegionAction::Confirm => RegionOutcome::Captured {
            region,
            result: CaptureResult {
                request,
                outcome: frame
                    .crop(&region)
                    .map_err(|err| CaptureError::CaptureFailed(format!("裁剪选区失败：{err}"))),
            },
        },
    }
}
