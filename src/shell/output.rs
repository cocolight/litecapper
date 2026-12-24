//! 输出任务的壳层协调：统一忙碌认领、后台执行、事件循环回传与 UI 提交时序。
//! 各宿主只提供快照、具体渲染/导出工作和窗口收尾；纯门控状态仍在 app::capture_flow。

use std::sync::Arc;
use std::thread;

use litecapper::app::capture_flow::{OutputFinish, OutputGate, OutputTicket};
use litecapper::capture::Frame;
use litecapper::export::ExportOptions;

use crate::shell::pin_window::open_pin_window;

/// 标注输出的三种目标；复制与保存已完成后端工作，贴图等待 UI 线程建窗。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum AnnotationOutput {
    Copy,
    Save,
    Pin,
}

impl AnnotationOutput {
    pub(in crate::shell) fn pending_message(self) -> &'static str {
        match self {
            Self::Copy => "复制中…",
            Self::Save => "保存中…",
            Self::Pin => "贴图中…",
        }
    }
}

/// 后台已得到的一帧及下一阶段的动作。
pub(in crate::shell) enum OutputDelivery {
    /// 复制或保存已完成，携带状态文案与原帧供宿主收尾。
    Done { frame: Arc<Frame>, message: String },
    /// 渲染已完成；只允许在 UI 线程创建贴图窗口。
    Pin {
        frame: Arc<Frame>,
        success_message: &'static str,
    },
}

fn copy_frame(frame: &Frame) -> Result<String, String> {
    match litecapper::export::copy_only(frame) {
        Ok(outcome) => Ok(format!("已复制到剪贴板：{}", outcome.detail)),
        Err(err) => Err(format!("复制失败：{err}")),
    }
}

fn save_frame(frame: &Frame, save_options: &ExportOptions) -> Result<String, String> {
    match litecapper::export::save_png_only(frame, save_options) {
        Ok(outcome) => Ok(format!("已保存 PNG：{}", outcome.detail)),
        Err(err) => Err(format!("保存失败：{err}")),
    }
}

/// 工作线程的标注输出阶段：复制/保存在这里完成 I/O，贴图只把完成的渲染帧交给 UI。
pub(in crate::shell) fn deliver_annotation(
    output: AnnotationOutput,
    frame: Arc<Frame>,
    save_options: Option<&ExportOptions>,
    pin_success_message: &'static str,
) -> Result<OutputDelivery, String> {
    match output {
        AnnotationOutput::Copy => {
            copy_frame(&frame).map(|message| OutputDelivery::Done { frame, message })
        }
        AnnotationOutput::Save => {
            let options = save_options.cloned().unwrap_or_default();
            save_frame(&frame, &options).map(|message| OutputDelivery::Done { frame, message })
        }
        AnnotationOutput::Pin => Ok(OutputDelivery::Pin {
            frame,
            success_message: pin_success_message,
        }),
    }
}

/// UI 线程的贴图提交：创建窗口可能失败，失败文案交回宿主保留现场。
pub(in crate::shell) fn commit_pin(
    frame: Arc<Frame>,
    success_message: &'static str,
) -> Result<(Arc<Frame>, String), String> {
    match open_pin_window(Arc::clone(&frame)) {
        Ok(_) => Ok((frame, success_message.to_string())),
        Err(err) => Err(format!("贴图失败：{err}")),
    }
}

/// 已独占忙碌槽的输出任务；认领与快照在 UI 线程完成，结果只在 finish 后由 UI 提交。
pub(in crate::shell) struct OutputTask<S> {
    gate: Arc<OutputGate>,
    ticket: OutputTicket,
    snapshot: S,
}

impl<S> OutputTask<S> {
    /// 使用已取得的票与快照创建任务，主窗口需要将取帧错误直接反馈给用户时使用。
    pub(in crate::shell) fn new(gate: Arc<OutputGate>, ticket: OutputTicket, snapshot: S) -> Self {
        Self {
            gate,
            ticket,
            snapshot,
        }
    }

    /// 空闲时认领任务并同步取得快照；取消、锁不可用或无快照会立即归还忙碌槽且不启动线程。
    pub(in crate::shell) fn begin(
        gate: &Arc<OutputGate>,
        snapshot: impl FnOnce() -> Option<S>,
    ) -> Option<Self> {
        let ticket = gate.try_begin()?;
        let Some(snapshot) = snapshot() else {
            gate.finish(ticket);
            return None;
        };
        Some(Self::new(Arc::clone(gate), ticket, snapshot))
    }

    /// 后台先确认票仍有效再执行 work；结果回传事件循环，由 UI 线程 finish 后交给 complete。
    pub(in crate::shell) fn spawn<R>(
        self,
        operation: &'static str,
        work: impl FnOnce(&OutputGate, OutputTicket, S) -> Option<R> + Send + 'static,
        complete: impl FnOnce(OutputFinish, Option<R>) + Send + 'static,
    ) where
        S: Send + 'static,
        R: Send + 'static,
    {
        let Self {
            gate,
            ticket,
            snapshot,
        } = self;
        let gate_worker = Arc::clone(&gate);
        thread::spawn(move || {
            let result = run_if_current(&gate_worker, ticket, snapshot, work);
            let gate_ui = Arc::clone(&gate_worker);
            litecapper::diagnostics::report_delivery(
                slint::invoke_from_event_loop(move || {
                    let finish = gate_ui.finish(ticket);
                    complete(finish, result);
                }),
                operation,
            );
        });
    }
}

/// 工作线程入口的共用前置检查：过期任务连快照都不会传入具体渲染或 I/O。
fn run_if_current<S, R>(
    gate: &OutputGate,
    ticket: OutputTicket,
    snapshot: S,
    work: impl FnOnce(&OutputGate, OutputTicket, S) -> Option<R>,
) -> Option<R> {
    if gate.is_current(ticket) {
        work(gate, ticket, snapshot)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{AnnotationOutput, OutputTask, run_if_current};
    use litecapper::app::capture_flow::{Epoch, OutputGate};
    use std::sync::Arc;

    #[test]
    fn expired_output_never_enters_expensive_work_and_current_runs_once() {
        let gate = Arc::new(OutputGate::new(Arc::new(Epoch::default())));
        let ticket = gate.try_begin().unwrap();
        let mut calls = 0;
        let expired = run_if_current(&gate, ticket, (), |_, _, _| {
            calls += 1;
            Some(())
        });
        assert!(expired.is_some());
        gate.cancel();
        let skipped = run_if_current(&gate, ticket, (), |_, _, _| {
            calls += 1;
            Some(())
        });
        assert!(skipped.is_none());
        assert_eq!(calls, 1, "取消后不得在着色或 I/O 前重复执行");
        assert!(gate.is_idle());
    }

    #[test]
    fn begin_rejects_duplicate_and_empty_snapshot_without_leaking_busy_slot() {
        let gate = Arc::new(OutputGate::new(Arc::new(Epoch::default())));
        assert!(OutputTask::begin(&gate, || Option::<u32>::None).is_none());
        assert!(gate.is_idle(), "无快照必须立即归还忙碌槽");
        let task = OutputTask::begin(&gate, || Some(7_u32)).unwrap();
        assert!(!gate.is_idle());
        assert!(OutputTask::begin(&gate, || Some(8_u32)).is_none());
        assert_eq!(task.snapshot, 7);
        assert!(gate.finish(task.ticket).released);
        assert!(gate.is_idle());
    }

    #[test]
    fn pending_labels_are_static_and_distinct_per_target() {
        assert_eq!(AnnotationOutput::Copy.pending_message(), "复制中…");
        assert_eq!(AnnotationOutput::Save.pending_message(), "保存中…");
        assert_eq!(AnnotationOutput::Pin.pending_message(), "贴图中…");
    }
}
