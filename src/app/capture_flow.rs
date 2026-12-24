// 截图、输出与预览流程编排：工作线程回传结果，主线程按世代丢弃过期结果（ADR-0003）。
// 本模块提供抓屏请求编号、输出忙碌门与预览队列，只放可单测的纯逻辑。

use std::sync::Arc;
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

/// 一次已获准执行的后台输出令牌；令牌号同时用于输出失效判断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputTicket {
    request: u64,
}

/// 后台输出完成时对忙碌状态的处置结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputFinish {
    /// 本次完成确实清理了当前忙碌槽；被取消后已有新任务时旧完成不会清掉新槽。
    pub released: bool,
    /// 清理时请求仍有效，UI 才可提交结果。
    pub current: bool,
}

/// 同一宿主同时只允许一个输出任务的纯状态门。渲染与 I/O 不持锁，只在申请、查询、完成时访问原子量。
#[derive(Debug)]
pub struct OutputGate {
    epoch: Arc<Epoch>,
    active: AtomicU64,
}

impl OutputGate {
    const CLAIMING: u64 = u64::MAX;

    /// 用指定世代源创建门；主窗口可与截图共用同一世代，使新截图使旧导出结果过期。
    pub fn new(epoch: Arc<Epoch>) -> Self {
        Self {
            epoch,
            active: AtomicU64::new(0),
        }
    }

    /// 空闲时申请唯一任务；已有任务时返回 `None`，且不递增世代、不影响正在执行的任务。
    pub fn try_begin(&self) -> Option<OutputTicket> {
        self.active
            .compare_exchange(0, Self::CLAIMING, Ordering::SeqCst, Ordering::SeqCst)
            .ok()?;
        let request = self.epoch.begin();
        self.active.store(request, Ordering::SeqCst);
        Some(OutputTicket { request })
    }

    /// 使当前任务过期并释放忙碌槽；之后可立即开始新任务，旧任务完成不得清理新槽。
    pub fn cancel(&self) {
        self.epoch.begin();
        self.active.store(0, Ordering::SeqCst);
    }

    /// 任务是否仍有效且仍拥有忙碌槽；工作线程在渲染后和昂贵 I/O 前调用。
    pub fn is_current(&self, ticket: OutputTicket) -> bool {
        self.active.load(Ordering::SeqCst) == ticket.request
            && self.epoch.is_current(ticket.request)
    }

    /// 任务完成：仅当仍拥有忙碌槽时清理；返回是否应提交 UI 结果。
    pub fn finish(&self, ticket: OutputTicket) -> OutputFinish {
        let released = self
            .active
            .compare_exchange(ticket.request, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        OutputFinish {
            released,
            current: released && self.epoch.is_current(ticket.request),
        }
    }

    /// 当前是否没有输出任务。
    pub fn is_idle(&self) -> bool {
        self.active.load(Ordering::SeqCst) == 0
    }
}

/// 一次已启动的预览任务：`generation` 是所属世代，`payload` 是渲染所需的快照。
#[derive(Debug, PartialEq, Eq)]
pub struct PreviewJob<T> {
    pub generation: u64,
    pub payload: T,
}

/// 标注预览调度（纯逻辑）：同一世代的实时帧完成即发布，离散更新开启新世代独占显示。
///
/// 队列至多一个在途任务和一个待处理任务；实时请求只把待处理替换为最新快照，
/// 不让连续拖动时完成的帧因「已有更新请求」而全部作废。独占请求先递增世代，
/// 使旧的运行中任务和待处理任务都无法发布，从而保证撤销、提交等最终画面不被旧预览覆盖。
#[derive(Debug)]
pub struct PreviewQueue<T> {
    generation: u64,
    in_flight: Option<u64>,
    pending: Option<PreviewJob<T>>,
}

impl<T> Default for PreviewQueue<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> PreviewQueue<T> {
    pub const fn new() -> Self {
        Self {
            generation: 0,
            in_flight: None,
            pending: None,
        }
    }

    /// 当前预览世代；只读查询，不创建新请求。
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// 文档切换或取消时使旧结果失效并丢弃待处理任务；在途任务仍会运行完，但不得发布。
    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.pending = None;
    }

    /// 连续手势的实时预览：沿用当前世代。空闲则返回待启动任务；在途时仅保留最新待处理。
    pub fn request_live(&mut self, payload: T) -> Option<PreviewJob<T>> {
        self.enqueue(payload, self.generation)
    }

    /// 离散更新的独占预览：先开启新世代，使所有旧请求失效，再按空闲或在途排入。
    pub fn request_exclusive(&mut self, payload: T) -> Option<PreviewJob<T>> {
        self.invalidate();
        self.enqueue(payload, self.generation)
    }

    fn enqueue(&mut self, payload: T, generation: u64) -> Option<PreviewJob<T>> {
        let job = PreviewJob {
            generation,
            payload,
        };
        if self.in_flight.is_none() {
            self.in_flight = Some(generation);
            Some(job)
        } else {
            self.pending = Some(job);
            None
        }
    }

    /// 工作线程的结果回到 UI 线程时登记完成：返回该帧是否可发布，以及在途结束后应启动的下一任务。
    ///
    /// 实时帧即使旁边已有更新的待处理任务也允许发布，作为刚完成的中间画面；
    /// 只有世代已过期时才丢弃。新任务启动前先登记为新的在途任务，保证状态连续。
    pub fn finish(&mut self, generation: u64) -> (bool, Option<PreviewJob<T>>) {
        if self.in_flight != Some(generation) {
            return (false, None);
        }
        self.in_flight = None;
        let publish = generation == self.generation;
        let next = self
            .pending
            .take()
            .filter(|job| job.generation == self.generation);
        if let Some(job) = &next {
            self.in_flight = Some(job.generation);
        }
        (publish, next)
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

#[cfg(test)]
mod preview_queue_tests {
    use super::PreviewQueue;

    #[test]
    fn exclusive_requests_only_publish_the_latest_generation() {
        let mut queue = PreviewQueue::new();
        let first = queue.request_exclusive("undo-1").expect("空闲立即启动");
        assert!(queue.request_exclusive("undo-2").is_none());
        assert!(queue.request_exclusive("undo-3").is_none());
        assert_eq!(queue.generation(), 3);
        let (publish, next) = queue.finish(first.generation);
        assert!(!publish, "被新独占请求取代的旧结果不可发布");
        let latest = next.expect("应启动最新待处理任务");
        assert_eq!((latest.generation, latest.payload), (3, "undo-3"));
        assert_eq!(queue.finish(latest.generation), (true, None));
        // 完成后可再次启动，新独占世代继续递增。
        let again = queue.request_exclusive("redo-1").unwrap();
        assert_eq!(again.generation, 4);
        assert_eq!(queue.finish(4), (true, None));
    }

    #[test]
    fn continuous_live_frames_publish_even_while_newer_work_is_pending() {
        let mut queue = PreviewQueue::new();
        let first = queue.request_live((1, 10.0)).expect("首帧立即启动");
        assert!(queue.request_live((2, 20.0)).is_none());
        assert!(
            queue.request_live((3, 30.0)).is_none(),
            "待处理只保留最新，替换更早的排队帧"
        );
        let (publish, next) = queue.finish(first.generation);
        assert!(
            publish,
            "首帧虽已有更新请求，仍是同世代有效中间画面，必须及时显示"
        );
        let second = next.expect("首帧完成后立即开始最新待处理");
        assert_eq!(second.payload, (3, 30.0));
        assert!(
            queue.request_live((4, 40.0)).is_none(),
            "渲染期间继续移动只更新待处理"
        );
        assert!(queue.request_live((5, 50.0)).is_none());
        let (publish, next) = queue.finish(second.generation);
        assert!(publish, "连续移动不会使每帧都作废");
        let third = next.expect("继续追赶最新手势");
        assert_eq!(third.payload, (5, 50.0));
        assert_eq!(queue.finish(third.generation), (true, None));
        assert_eq!(queue.generation(), 0, "实时请求本身不切世代");
    }

    #[test]
    fn exclusive_commit_cuts_off_old_live_frames_and_discards_pending_live() {
        let mut queue = PreviewQueue::new();
        let early = queue.request_live("drag-small").unwrap();
        assert!(queue.request_live("drag-large-pending").is_none());
        assert!(
            queue.request_exclusive("released-final").is_none(),
            "旧任务在途，提交排为待处理"
        );
        assert_eq!(queue.generation(), 1, "独占提交立即开启新世代");
        let (publish, next) = queue.finish(early.generation);
        assert!(!publish, "松手前的旧实时帧不可覆盖正式提交");
        let final_job = next.expect("应切换到独占提交任务");
        assert_eq!(
            (final_job.generation, final_job.payload),
            (1, "released-final")
        );
        let (publish, after_final) = queue.finish(final_job.generation);
        assert!(publish);
        assert!(
            after_final.is_none(),
            "待处理的旧实时移动已被丢弃，不会在正式帧后重放"
        );
    }

    #[test]
    fn hard_invalidation_discards_old_generation_and_allows_new_live_preview() {
        let mut queue = PreviewQueue::new();
        let old = queue.request_live("old-shot-frame").unwrap();
        assert!(queue.request_live("old-shot-pending").is_none());
        queue.invalidate();
        assert_eq!(queue.generation(), 1);
        assert!(
            queue.request_live("new-shot-first-move").is_none(),
            "旧任务仍在途，新截图的首帧排为最新待处理"
        );
        assert!(queue.request_live("new-shot-latest-move").is_none());
        let (publish, next) = queue.finish(old.generation);
        assert!(!publish, "上一个文档的帧即使刚完成也不可显示在新截图上");
        let fresh = next.expect("旧任务让出在途位后立即启动新文档预览");
        assert_eq!(
            (fresh.generation, fresh.payload),
            (1, "new-shot-latest-move")
        );
        assert_eq!(queue.finish(fresh.generation), (true, None));

        // 无新请求的取消只让旧任务失效，不留下待处理任务。
        let cancelled = queue.request_exclusive("before-cancel").unwrap();
        queue.invalidate();
        assert_eq!(queue.finish(cancelled.generation), (false, None));
        assert_eq!(
            queue.finish(999),
            (false, None),
            "未知或重复完成通知不改变队列"
        );
    }
}
