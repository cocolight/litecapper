// 窗口选择模式：悬停高亮候选窗口，点击按窗口边界裁剪冻结帧并进入同一编辑工作区。
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;

use litecapper::capture::{WindowInfo, hit_test_logical, window_region};

use crate::RegionOverlay;

use super::runtime::OverlayRuntime;
use super::workspace::enter_editor_workspace;

pub(super) fn wire(
    overlay: &Rc<RegionOverlay>,
    rt: &Rc<OverlayRuntime>,
    frame_origin: (i32, i32),
    frame_size: (u32, u32),
    window_candidates: Rc<Vec<WindowInfo>>,
) {
    let weak_app = rt.weak_app.clone();
    let draft = Arc::clone(&rt.draft);
    let draft_preview_queue = Arc::clone(&rt.preview_queue);
    let frozen = Arc::clone(&rt.frozen_source);
    let weak_overlay = overlay.as_weak();
    let candidates = Rc::clone(&window_candidates);
    overlay.on_pointer_moved(move |x, y| {
        let Some(overlay) = weak_overlay.upgrade() else {
            return;
        };
        let scale = overlay.window().scale_factor();
        let hit = hit_test_logical(&candidates, frame_origin, (x, y), scale).and_then(|idx| {
            window_region(frame_origin, frame_size, &candidates[idx]).map(|region| (idx, region))
        });
        match hit {
            Some((idx, region)) => {
                let selection = region.to_selection(scale);
                overlay.set_has_highlight(true);
                overlay.set_highlight_x(selection.x);
                overlay.set_highlight_y(selection.y);
                overlay.set_highlight_w(selection.width);
                overlay.set_highlight_h(selection.height);
                overlay.set_highlight_title(candidates[idx].display_name().into());
            }
            None => {
                overlay.set_has_highlight(false);
                overlay.set_highlight_title("".into());
            }
        }
    });

    let weak_app_cb = weak_app.clone();
    let weak_overlay = overlay.as_weak();
    let draft_cb = Arc::clone(&draft);
    let preview_epoch_cb = Arc::clone(&draft_preview_queue);
    let frozen_cb = Arc::clone(&frozen);
    let candidates = Rc::clone(&window_candidates);
    overlay.on_window_clicked(move |x, y| {
        let (Some(app), Some(overlay)) = (weak_app_cb.upgrade(), weak_overlay.upgrade()) else {
            return;
        };
        if overlay.get_editing() || overlay.get_delivering() {
            return;
        }
        let scale = overlay.window().scale_factor();
        let Some(idx) = hit_test_logical(&candidates, frame_origin, (x, y), scale) else {
            // 未命中窗口：保持遮罩与冻结帧，等待重新点击或 Esc 取消。
            return;
        };
        let Some(region) = window_region(frame_origin, frame_size, &candidates[idx]) else {
            return;
        };
        let title = candidates[idx].display_name().to_string();
        let frozen_frame = match frozen_cb.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => {
                overlay.hide().expect("隐藏选区遮罩失败");
                app.set_status("截图状态异常，请重试".into());
                return;
            }
        };
        let Some(frozen_frame) = frozen_frame else {
            overlay.hide().expect("隐藏选区遮罩失败");
            app.set_status("窗口截图已失效，请重新点击截图".into());
            return;
        };

        // 撤去高亮层，切换成与区域截图相同的悬浮编辑画面；点击窗口只落定草稿。
        overlay.set_window_mode(false);
        overlay.set_has_highlight(false);
        overlay.set_highlight_title("".into());
        if let Err(err) = enter_editor_workspace(
            &overlay,
            &frozen_cb,
            &draft_cb,
            &preview_epoch_cb,
            frozen_frame,
            region.to_selection(scale),
            scale,
            "窗口截图已就绪：可直接标注；拖动可移动选区",
        ) {
            overlay.set_window_mode(true);
            app.set_status(format!("窗口截图无法进入标注：{err}").into());
            return;
        }
        app.set_status(
            format!(
                "窗口截图就绪：{}×{} 物理像素（{title}），可直接标注",
                region.width, region.height
            )
            .into(),
        );
    });
}
