//! 顶层窗口首帧闸门：Windows 下在真正绘制完成前用 DWM cloak 隐藏新窗口，避免映射时闪黑或露出桌面。
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::ComponentHandle;

use super::main_window::window_hwnd;

/// 纯状态机：只知道是否由本闸门成功遮蔽、是否已有可见帧，以及哪次渲染仍是最新。
#[derive(Debug, Default)]
pub(super) struct FirstFrameGate {
    cloaked: bool,
    released: bool,
    generation: u64,
}

impl FirstFrameGate {
    /// RenderingSetup 时报告 cloak 是否成功；失败时后续不会伪装成已遮蔽。
    pub(super) fn setup(&mut self, cloaked: bool) {
        self.cloaked = cloaked && !self.released;
    }

    /// AfterRendering 时报告窗口是否已映射；不可见或未由本闸门遮蔽时返回 None。
    pub(super) fn painted(&mut self, visible: bool) -> Option<u64> {
        if !self.cloaked || self.released || !visible {
            return None;
        }
        self.generation = self.generation.wrapping_add(1);
        Some(self.generation)
    }

    /// 仅最新且尚未解除的帧可以解除遮蔽；重复或过期定时器不能误操作。
    pub(super) fn release(&mut self, token: u64) -> bool {
        if !self.cloaked || self.released || self.generation != token {
            return false;
        }
        self.cloaked = false;
        self.released = true;
        true
    }
}

/// 给刚创建的窗口安装一次性遮蔽；非 Windows、取不到 HWND 或 cloak 失败时保持原显示路径。
pub(super) fn install_cloak_until_painted<C>(weak: slint::Weak<C>) -> bool
where
    C: ComponentHandle + 'static,
{
    let Some(view) = weak.upgrade() else {
        return false;
    };
    let setup_view = weak.clone();
    let render_view = weak.clone();
    let gate = Rc::new(RefCell::new(FirstFrameGate::default()));
    let setup_gate = Rc::clone(&gate);
    let render_gate = Rc::clone(&gate);
    let installed = view
        .window()
        .set_rendering_notifier(move |state, _| match state {
            slint::RenderingState::RenderingSetup => {
                // HWND 在 show 的映射阶段才可靠；不能要求安装时窗口已经可见。
                let Some(view) = setup_view.upgrade() else {
                    return;
                };
                let Some(hwnd) = window_hwnd(view.window()) else {
                    return;
                };
                let Ok(mut state) = setup_gate.try_borrow_mut() else {
                    return;
                };
                state.setup(litecapper::platform::set_window_cloaked(hwnd, true));
            }
            slint::RenderingState::AfterRendering => {
                let Some(view) = render_view.upgrade() else {
                    return;
                };
                let Some(hwnd) = window_hwnd(view.window()) else {
                    return;
                };
                let token = render_gate.try_borrow_mut().ok().and_then(|mut state| {
                    state.painted(litecapper::platform::is_window_visible(hwnd))
                });
                let Some(token) = token else {
                    return;
                };
                let timer_gate = Rc::clone(&render_gate);
                let timer_view = weak.clone();
                slint::Timer::single_shot(Duration::from_millis(16), move || {
                    if timer_gate.borrow().generation != token {
                        return;
                    }
                    let Some(view) = timer_view.upgrade() else {
                        return;
                    };
                    let Some(hwnd) = window_hwnd(view.window()) else {
                        return;
                    };
                    // 先从状态机取走凭据，再调用系统 API；过期回调无法解除后续帧或已完成的遮蔽。
                    if timer_gate.borrow_mut().release(token)
                        && !litecapper::platform::set_window_cloaked(hwnd, false)
                    {
                        litecapper::diagnostics::warn("ui.window_first_frame", "uncloak_failed");
                    }
                });
            }
            slint::RenderingState::BeforeRendering => {}
            _ => {}
        });
    if installed.is_err() {
        // 后端不支持渲染通知时从未设置 cloak，窗口保持原显示行为。
        litecapper::diagnostics::warn("ui.window_first_frame", "notifier_unavailable");
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::FirstFrameGate;

    #[test]
    fn failed_cloak_never_blocks_or_releases() {
        let mut gate = FirstFrameGate::default();
        gate.setup(false);
        assert_eq!(gate.painted(true), None);
        assert!(!gate.release(0));
    }

    #[test]
    fn only_first_visible_render_after_cloak_can_release() {
        let mut gate = FirstFrameGate::default();
        gate.setup(true);
        assert_eq!(gate.painted(false), None, "映射前的预渲染不能提前解除");
        let first = gate.painted(true).expect("首个可见渲染生成凭据");
        assert!(!gate.release(first + 1), "错误凭据无效");
        assert!(gate.release(first));
        assert!(!gate.release(first), "解除只能成功一次");
        assert_eq!(gate.painted(true), None, "解除后不再操作窗口");
    }

    #[test]
    fn newer_render_invalidates_older_timer() {
        let mut gate = FirstFrameGate::default();
        gate.setup(true);
        let old = gate.painted(true).unwrap();
        let latest = gate.painted(true).unwrap();
        assert_ne!(old, latest);
        assert!(!gate.release(old), "较早定时器不得解除最新帧的遮蔽");
        assert!(gate.release(latest));
    }

    #[test]
    fn failed_setup_after_previous_frame_does_not_rearm() {
        let mut gate = FirstFrameGate::default();
        gate.setup(true);
        let token = gate.painted(true).unwrap();
        assert!(gate.release(token));
        gate.setup(true);
        assert_eq!(gate.painted(true), None);
    }
}
