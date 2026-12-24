// 遮罩展示：冻结底图、全屏直接进入编辑态、Windows DWM cloak notifier 与最终显示提示。
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::capture::Frame;
use litecapper::region::Selection;

use crate::MainWindow;
use crate::RegionOverlay;
use crate::shell::annotation::frame_to_image;

use super::runtime::OverlayRuntime;
use super::workspace::enter_editor_workspace;
use super::{ACTIVE_OVERLAY, OverlayMode};

pub(super) fn present_frozen_frame(
    overlay: &Rc<RegionOverlay>,
    app: &MainWindow,
    rt: &Rc<OverlayRuntime>,
    mode: OverlayMode,
    frame: Arc<Frame>,
) -> bool {
    let frozen = Arc::clone(&rt.frozen_source);
    let draft = Arc::clone(&rt.draft);
    let draft_preview_queue = Arc::clone(&rt.preview_queue);
    // 遮罩不用全屏状态，改为在显示前按冻结帧物理尺寸铺满主屏，避免 Windows 全屏切换闪动。
    overlay
        .window()
        .set_position(slint::PhysicalPosition::new(0, 0));
    overlay
        .window()
        .set_size(slint::PhysicalSize::new(frame.width, frame.height));
    // 先设好底图再显示，首帧就是冻结画面而不是黑屏。
    overlay.set_frozen(frame_to_image(&frame));
    match frozen.lock() {
        Ok(mut slot) => *slot = Some(frame),
        Err(_) => {
            app.set_status("截图状态异常，请重试".into());
            return false;
        }
    }
    // 全屏不需要拖选：抓屏结果直接作为整屏草稿，首帧显示时工具栏和选区已在编辑态。
    if mode == OverlayMode::Full {
        let full_frame = match frozen.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => {
                app.set_status("截图状态异常，请重试".into());
                return false;
            }
        };
        let Some(full_frame) = full_frame else {
            app.set_status("全屏截图已失效，请重新截图".into());
            return false;
        };
        let reported_scale = full_frame.scale_factor;
        let scale = if reported_scale.is_finite() && reported_scale > 0.0 {
            reported_scale
        } else {
            overlay.window().scale_factor()
        };
        let selection = Selection {
            x: 0.0,
            y: 0.0,
            width: full_frame.width as f32 / scale,
            height: full_frame.height as f32 / scale,
        };
        if let Err(err) = enter_editor_workspace(
            overlay,
            &frozen,
            &draft,
            &draft_preview_queue,
            full_frame,
            selection,
            scale,
            "全屏截图已就绪：点标注工具或按快捷键开始绘制",
        ) {
            app.set_status(format!("全屏截图无法进入标注：{err}").into());
            return false;
        }
    }
    true
}

pub(super) fn show_and_prompt(
    overlay: &Rc<RegionOverlay>,
    app: &MainWindow,
    mode: OverlayMode,
    frame_size: (u32, u32),
) -> bool {
    if let Err(err) = overlay.show() {
        app.set_status(format!("显示选区遮罩失败：{err}").into());
        return false;
    }
    // 显式请求一次重绘，确保映射后的新帧提交后再解除遮蔽。
    overlay.window().request_redraw();
    ACTIVE_OVERLAY.with(|slot| {
        *slot.borrow_mut() = Some(Rc::clone(overlay));
    });
    let prompt = match mode {
        OverlayMode::Region => "区域截图：拖动选择范围，Esc 取消",
        OverlayMode::Full => "全屏截图：可直接标注，Esc 取消",
        OverlayMode::Window => "窗口截图：移动鼠标选择窗口，点击确认，Esc 取消",
        OverlayMode::Long => "长截图：拖动选择滚动区域，Esc 取消",
    };
    if mode == OverlayMode::Full {
        app.set_status(
            format!(
                "全屏截图已就绪：{}×{} 物理像素，可直接标注",
                frame_size.0, frame_size.1
            )
            .into(),
        );
    } else {
        app.set_status(prompt.into());
    }
    true
}
