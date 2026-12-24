// 后台输出门控：单任务忙闲、过期失效与旧完成不覆盖新任务。
use litecapper::app::capture_flow::{Epoch, OutputGate};
use std::sync::Arc;

fn gate() -> OutputGate {
    OutputGate::new(Arc::new(Epoch::default()))
}

#[test]
fn only_one_output_can_hold_the_gate_and_duplicate_request_does_not_invalidate_it() {
    let gate = gate();
    let first = gate.try_begin().expect("空闲可申请");
    assert!(!gate.is_idle());
    assert!(gate.is_current(first));
    assert!(gate.try_begin().is_none(), "忙碌时拒绝重复输出");
    assert!(gate.is_current(first), "被拒绝的请求不得使首任务过期");
    let finish = gate.finish(first);
    assert!(finish.released && finish.current);
    assert!(gate.is_idle());
    let next = gate.try_begin().expect("完成后可再次申请");
    assert!(next != first && gate.is_current(next));
}

#[test]
fn cancel_allows_new_output_and_old_completion_cannot_release_or_publish() {
    let gate = gate();
    let old = gate.try_begin().unwrap();
    gate.cancel();
    assert!(gate.is_idle() && !gate.is_current(old));
    let new = gate.try_begin().expect("取消后可立即申请");
    assert!(gate.is_current(new));
    let stale = gate.finish(old);
    assert!(!stale.released && !stale.current, "旧任务不得清理新忙碌槽");
    assert!(gate.is_current(new));
    let done = gate.finish(new);
    assert!(done.released && done.current);
    assert!(gate.is_idle());
}

#[test]
fn external_epoch_advance_invalidates_but_still_lets_owner_release_busy_slot() {
    let epoch = Arc::new(Epoch::default());
    let gate = OutputGate::new(Arc::clone(&epoch));
    let ticket = gate.try_begin().unwrap();
    epoch.begin(); // 例如新截图开始，旧导出结果不得覆盖状态。
    assert!(!gate.is_current(ticket));
    let finish = gate.finish(ticket);
    assert!(finish.released && !finish.current);
    assert!(gate.is_idle());
    let next = gate.try_begin().expect("陈旧完成释放后可再导出");
    assert!(gate.is_current(next));
}
