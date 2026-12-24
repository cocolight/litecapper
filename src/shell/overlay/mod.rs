// 选区遮罩：窗口生命周期、模式与交付；具体工作区/取色/标注适配在子模块。
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

use slint::ComponentHandle;

use litecapper::app::capture_flow;
use litecapper::app::capture_workspace::RegionDraft;
use litecapper::app::scroll_flow::ScrollDriver;
use litecapper::capture::CaptureBackend;
use litecapper::capture::{Frame, WindowInfo};
use litecapper::export::LatestFrame;
use litecapper::platform;
use litecapper::settings::Settings;

use crate::{MainWindow, RegionOverlay};

use super::annotation::palette_model;
use runtime::OverlayRuntime;
use workspace::clear_draft_selection;

mod annotation;
pub(super) mod picker;
mod presentation;
mod region_selection;
pub(super) mod runtime;
mod selection;
mod window_mode;
pub(super) mod workspace;

#[cfg(not(windows))]
use litecapper::capture::UnsupportedBackend;
#[cfg(windows)]
use litecapper::capture::XcapBackend;

/// 选区确认后的用途：普通区域截图、窗口截图或长截图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OverlayMode {
    Region,
    Full,
    Window,
    Long,
}

/// 把平台窗口目标适配成长截图编排的 `ScrollDriver`。
struct PlatformScrollDriver {
    target: platform::WheelTarget,
}

impl ScrollDriver for PlatformScrollDriver {
    fn scroll_down(&self, notches: i32) -> Result<(), platform::PlatformError> {
        self.target.scroll_down(notches)
    }
}

thread_local! {
    /// 当前活动的选区遮罩。每次选区新建 Slint 窗口，首次映射前预渲染首帧，避免复用隐藏窗口先闪黑再重绘。
    static ACTIVE_OVERLAY: RefCell<Option<Rc<RegionOverlay>>> = const { RefCell::new(None) };
}

/// 触发一次区域截图或长截图：抓整屏作为冻结底图后显示遮罩（主窗口按钮与全局快捷键共用）。
#[allow(clippy::too_many_arguments)] // 入口只转发主窗口、遮罩与标注的既有共享句柄。
pub(super) fn start_region_capture(
    weak_app: &slint::Weak<MainWindow>,
    epoch: &Arc<capture_flow::Epoch>,
    latest: &LatestFrame,
    frozen: &Arc<Mutex<Option<Arc<Frame>>>>,
    overlay_mode: &Arc<Mutex<OverlayMode>>,
    settings: &Arc<Mutex<Settings>>,
    mode: OverlayMode,
) {
    if let Ok(mut slot) = overlay_mode.lock() {
        *slot = mode;
    }
    let preparing = match mode {
        OverlayMode::Region => "区域截图：准备中…",
        OverlayMode::Full => "全屏截图：准备中…",
        OverlayMode::Window => "窗口截图：准备中…",
        OverlayMode::Long => "长截图：准备中…",
    };
    if let Some(app) = weak_app.upgrade() {
        app.set_status(preparing.into());
    }

    let request = epoch.begin();
    let weak_app_thread = weak_app.clone();
    let epoch_thread = Arc::clone(epoch);
    let latest_thread = latest.clone();
    let frozen_thread = Arc::clone(frozen);
    let settings_thread = Arc::clone(settings);

    thread::spawn(move || {
        let backend = make_backend();
        let result = capture_flow::capture(&backend, request);
        // 窗口截图需要与冻结帧同一时刻的窗口边界：抓屏成功后在工作线程枚举窗口。
        let windows = if mode == OverlayMode::Window && result.outcome.is_ok() {
            Some(backend.list_windows())
        } else {
            None
        };
        litecapper::diagnostics::report_delivery(
            slint::invoke_from_event_loop(move || {
                // 过期结果直接丢弃（ADR-0003）：只响应最新一次触发。
                if !epoch_thread.is_current(result.request) {
                    return;
                }
                let Some(app) = weak_app_thread.upgrade() else {
                    return;
                };
                match result.outcome {
                    Ok(frame) => {
                        if !frame.has_consistent_buffer() {
                            let status = match mode {
                                OverlayMode::Region => "截图数据不完整，无法进入区域截图",
                                OverlayMode::Full => "截图数据不完整，无法进入全屏截图",
                                OverlayMode::Window => "截图数据不完整，无法进入窗口截图",
                                OverlayMode::Long => "截图数据不完整，无法进入长截图",
                            };
                            app.set_status(status.into());
                            return;
                        }
                        let windows = match mode {
                            OverlayMode::Window => match windows {
                                Some(Ok(windows)) => windows,
                                Some(Err(err)) => {
                                    app.set_status(format!("{err}").into());
                                    return;
                                }
                                None => Vec::new(),
                            },
                            _ => Vec::new(),
                        };
                        open_region_overlay(
                            weak_app_thread,
                            epoch_thread,
                            latest_thread,
                            OverlayShared {
                                frozen: frozen_thread,
                                settings: settings_thread,
                            },
                            mode,
                            frame,
                            windows,
                        );
                    }
                    Err(err) => {
                        app.set_status(format!("{err}").into());
                    }
                }
            }),
            "ui.overlay.capture_delivery",
        );
    });
}

/// 选区遮罩共享的底图槽与当前设置；确认选区时分别取冻结帧与导出选项快照。
pub(super) struct OverlayShared {
    frozen: Arc<Mutex<Option<Arc<Frame>>>>,
    settings: Arc<Mutex<Settings>>,
}

/// 新建并显示选区遮罩，绑定本次选区的确认/取消回调。
#[allow(clippy::too_many_arguments)] // 遮罩需要整屏冻结帧、窗口快照与确认后的编辑句柄。
pub(super) fn open_region_overlay(
    weak_app: slint::Weak<MainWindow>,
    epoch: Arc<capture_flow::Epoch>,
    latest: LatestFrame,
    shared: OverlayShared,
    mode: OverlayMode,
    frame: Frame,
    windows: Vec<WindowInfo>,
) {
    let OverlayShared { frozen, settings } = shared;
    let Some(app) = weak_app.upgrade() else {
        return;
    };
    // 仅替换旧的遮罩窗口；旧窗口已隐藏时，新建窗口可避免复用隐藏表面产生黑帧。
    ACTIVE_OVERLAY.with(|slot| {
        if let Some(previous) = slot.borrow_mut().take() {
            let _ = previous.hide();
        }
    });
    let overlay = match RegionOverlay::new() {
        Ok(overlay) => Rc::new(overlay),
        Err(err) => {
            app.set_status(format!("创建选区遮罩失败：{err}").into());
            return;
        }
    };
    overlay.set_palette(palette_model());

    // 整帧从入槽、首帧展示到草稿/取色/预览只共享这一份只读像素。
    let frame = Arc::new(frame);
    let frame_origin = (frame.origin_x, frame.origin_y);
    let frame_size = (frame.width, frame.height);
    let draft: Arc<Mutex<Option<RegionDraft>>> = Arc::new(Mutex::new(None));
    let draft_preview_queue = Arc::new(Mutex::new(capture_flow::PreviewQueue::new()));
    let draft_output_gate = Arc::new(capture_flow::OutputGate::new(Arc::new(
        capture_flow::Epoch::default(),
    )));
    let runtime = OverlayRuntime::new(
        weak_app.clone(),
        latest.clone(),
        Arc::clone(&draft),
        Arc::clone(&draft_preview_queue),
        Arc::clone(&draft_output_gate),
        Arc::clone(&settings),
        Arc::clone(&frozen),
        mode != OverlayMode::Long,
    );
    runtime.bind(&overlay);
    let is_window_mode = mode == OverlayMode::Window;
    overlay.set_window_mode(is_window_mode);
    if is_window_mode {
        overlay.set_hint("点击选择窗口，Esc 取消".into());
        window_mode::wire(
            &overlay,
            &runtime,
            frame_origin,
            frame_size,
            Rc::new(windows),
        );
    }

    region_selection::wire_selection(&overlay, &runtime, &epoch, mode);
    region_selection::wire_cancel(&overlay, &runtime, mode);
    if !presentation::present_frozen_frame(&overlay, &app, &runtime, mode, frame) {
        return;
    }
    crate::shell::first_frame::install_cloak_until_painted(overlay.as_weak());
    let _ = presentation::show_and_prompt(&overlay, &app, mode, frame_size);
}

pub(super) fn finish_region_delivery(
    app: &MainWindow,
    overlay: &RegionOverlay,
    latest: &LatestFrame,
    draft: &Arc<Mutex<Option<RegionDraft>>>,
    frame: std::sync::Arc<Frame>,
    message: String,
) {
    latest.set_shared(frame);
    app.set_has_capture(true);
    // 先把仍带有旧画面的遮罩撤下，再清空预览属性；否则可见遮罩可能先提交一帧空白。
    let _ = overlay.hide();
    overlay.set_editing(false);
    overlay.set_draft_preview(slint::Image::default());
    overlay.set_frozen(slint::Image::default());
    overlay.set_has_text_anchor(false);
    overlay.set_size_label_visible(false);
    overlay.set_hovered_handle(-1);
    overlay.set_resizing(false);
    overlay.set_moving_region(false);
    overlay.set_toolbar_manual(false);
    overlay.set_picker_visible(false);
    clear_draft_selection(overlay);
    if let Ok(mut slot) = draft.lock() {
        *slot = None;
    }
    app.set_status(message.into());
}

#[cfg(windows)]
fn make_backend() -> XcapBackend {
    XcapBackend
}

#[cfg(not(windows))]
fn make_backend() -> UnsupportedBackend {
    UnsupportedBackend
}
