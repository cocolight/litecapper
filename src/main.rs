// litecapper 入口：只做窗口创建与 UI 回调接线，业务逻辑在 lib 暴露的模块里。
// 运行: cargo run
slint::include_modules!();

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, VecModel};

use litecapper::annotate;
use litecapper::app::about;
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::capture_flow;
use litecapper::app::capture_workspace::{
    DraftSnapshot, RegionDraft, SIZE_LABEL_HEIGHT, SIZE_LABEL_WIDTH, TOOLBAR_WIDE_SIZE,
    ToolbarDrag, ToolbarRect, drag_toolbar_position, format_physical_size, hit_test_resize_handle,
    place_size_label, place_toolbar, place_toolbar_status_y, preview_logical_selection,
    resize_handle_to_index, resolve_toolbar, toolbar_size_for_viewport,
};
use litecapper::app::pin_flow::{PinError, PinId, PinManager};
use litecapper::app::scroll_flow::{self, LongCaptureError, LongCaptureOptions, ScrollDriver};
use litecapper::capture::{CaptureBackend, Frame, WindowInfo};

use litecapper::capture::{hit_test_logical, window_region};
use litecapper::export::{ExportReport, LatestFrame};
use litecapper::picker::{self, ColorFormat, LogicalRect, PixelSample};
use litecapper::pin::initial_window_position;
use litecapper::platform::{self, HotkeySpec, KeyRecord, PlatformEvent, ScrollInput};
use litecapper::region::{Region, ResizeHandle, Selection, logical_to_pixel_index};
use litecapper::settings::{self, Settings};

#[cfg(not(windows))]
use litecapper::capture::UnsupportedBackend;
#[cfg(windows)]
use litecapper::capture::XcapBackend;

/// 区域编辑专用的移动模式编号，不是标注模型里的 ToolKind。
const REGION_MOVE_TOOL: i32 = 7;

/// 选区确认后的用途：普通区域截图、窗口截图或长截图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OverlayMode {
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

fn main() {
    let app = MainWindow::new().expect("创建窗口失败");
    let editor = AnnotationEditor::new().expect("创建标注窗口失败");
    editor.set_palette(palette_model());
    let about_window = AboutWindow::new().expect("创建关于窗口失败");
    about_window.set_app_version(about::project_version().into());
    about_window.set_license_text(about::PROJECT_LICENSE_TEXT.into());
    let settings_window = SettingsWindow::new().expect("创建设置窗口失败");

    // ---- 用户设置（ROADMAP #12）----
    let settings_path = settings::default_settings_path();
    let loaded_settings = match &settings_path {
        Some(path) => settings::load_from(path),
        None => settings::SettingsLoad {
            settings: Settings::default(),
            warning: Some("无法定位设置文件目录，本次修改不会保存".to_string()),
        },
    };
    let mut startup_warnings: Vec<String> = Vec::new();
    if let Some(warning) = loaded_settings.warning {
        startup_warnings.push(warning);
    }
    let current_settings: Arc<Mutex<Settings>> =
        Arc::new(Mutex::new(loaded_settings.settings.clone()));
    // 平台句柄在托盘与快捷键初始化后写入，供设置窗口切换快捷键使用（仅主线程访问）。
    let platform_handle: Rc<RefCell<Option<Rc<platform::Platform>>>> = Rc::new(RefCell::new(None));
    // 开机自启按设置值幂等同步一次，可修正程序路径变化；仅 Windows 支持。
    if cfg!(windows)
        && loaded_settings.settings.autostart
        && let Err(err) = platform::set_autostart(true)
    {
        startup_warnings.push(format!("{err}"));
    }

    let epoch = Arc::new(capture_flow::Epoch::default());
    let latest = LatestFrame::default();
    // 区域截图的冻结底图：抓整屏后存入，拖选确认时从这里裁剪，不覆盖 LatestFrame。
    let frozen: Arc<Mutex<Option<Frame>>> = Arc::new(Mutex::new(None));
    // 当前选区用途：主窗口「区域截图」「长截图」与全局快捷键共用同一遮罩流程。
    let overlay_mode = Arc::new(Mutex::new(OverlayMode::Region));
    // 标注会话与预览队列：渲染在工作线程执行；实时拖动及时发布完成帧，离散更新独占世代。
    let annotation_session: Arc<Mutex<Option<AnnotationSession>>> = Arc::new(Mutex::new(None));
    let annotation_preview_queue = Arc::new(Mutex::new(capture_flow::PreviewQueue::new()));
    let editor_export_epoch = Arc::new(capture_flow::Epoch::default());
    // 独立标注窗口当前这一次按下到松开的自由画笔原始轨迹（底图物理像素）。
    let editor_freehand_points: Rc<RefCell<Vec<annotate::Point>>> =
        Rc::new(RefCell::new(Vec::new()));

    // ---- 全屏截图也进入统一悬浮工作台（ROADMAP #18）----
    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_capture(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Full,
            );
        });
    }

    // ---- 区域截图 / 长截图选区（ROADMAP #3、#7）----
    // 先抓整屏作为冻结底图再显示遮罩（ADR-0004 §6「先捕获后显示」），
    // 遮罩显示冻结画面而非黑屏；确认后直接从冻结帧裁剪，避免隐藏遮罩后再抓屏的竞态。
    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_capture_region(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Region,
            );
        });
    }

    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_capture_window(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Window,
            );
        });
    }

    {
        let weak_app = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let frozen_ui = Arc::clone(&frozen);
        let mode_ui = Arc::clone(&overlay_mode);
        let settings_ui = Arc::clone(&current_settings);
        app.on_long_capture(move || {
            start_region_capture(
                &weak_app,
                &epoch_ui,
                &latest_ui,
                &frozen_ui,
                &mode_ui,
                &settings_ui,
                OverlayMode::Long,
            );
        });
    }

    // ---- 标注（ROADMAP #5）：独立标注窗口，预览与导出共用 annotate::render ----
    {
        let weak_app = app.as_weak();
        let weak_editor = editor.as_weak();
        let latest_ui = latest.clone();
        let session_ui = Arc::clone(&annotation_session);
        let preview_epoch = Arc::clone(&annotation_preview_queue);
        let output_epoch = Arc::clone(&editor_export_epoch);
        app.on_annotate(move || {
            let (Some(app), Some(editor)) = (weak_app.upgrade(), weak_editor.upgrade()) else {
                return;
            };
            let frame = match latest_ui.get() {
                Ok(frame) => frame,
                Err(err) => {
                    app.set_status(format!("{err}").into());
                    return;
                }
            };
            if !open_annotation_frame(&editor, &session_ui, &preview_epoch, &output_epoch, frame) {
                app.set_status("截图状态异常，请重试".into());
                return;
            }
            app.set_status("标注窗口已打开".into());
        });
    }

    // ---- 贴图（ROADMAP #11）：把最近截图置顶显示 ----
    {
        let weak = app.as_weak();
        let latest_ui = latest.clone();
        app.on_pin(move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            if latest_ui.is_empty() {
                app.set_status("尚无截图可贴图：请先截图或区域截图".into());
                return;
            }
            let frame = match latest_ui.get() {
                Ok(frame) => frame,
                Err(err) => {
                    app.set_status(format!("贴图失败：{err}").into());
                    return;
                }
            };
            match open_pin_window(frame) {
                Ok(_) => app.set_status("已生成贴图".into()),
                Err(err) => app.set_status(format!("贴图失败：{err}").into()),
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_tool_changed(move |index| {
            let Some(tool) = annotate::ToolKind::from_index(index) else {
                return;
            };
            let had_preview = {
                let mut guard = match session_ui.lock() {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let had_preview = session.drag_preview().is_some();
                session.set_tool(tool);
                had_preview
            };
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_active_tool(index);
                editor.set_preview_pending(false);
                clear_editor_selection(&editor);
                if tool != annotate::ToolKind::Text {
                    editor.set_has_text_anchor(false);
                }
                editor.set_status(format!("当前工具：{}", tool.name()).into());
            }
            if had_preview {
                // 拖动中途切换工具：丢掉未提交的压暗预览，立即重绘已提交内容。
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        editor.on_color_changed(move |index| {
            let Some(color) = annotate::palette_color(index) else {
                return;
            };
            let Ok(mut guard) = session_ui.lock() else {
                return;
            };
            let Some(session) = guard.as_mut() else {
                return;
            };
            session.set_color(color);
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_color_index(index);
                editor.set_annotation_color(slint_color(color));
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        editor.on_size_changed(move |index| {
            let Some(size) = annotate::SizeLevel::from_index(index) else {
                return;
            };
            let Ok(mut guard) = session_ui.lock() else {
                return;
            };
            let Some(session) = guard.as_mut() else {
                return;
            };
            session.set_size(size);
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_size_index(index);
                editor.set_annotation_stroke_width(size.stroke_width());
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        editor.on_arrow_style_changed(move |index| {
            let Some(arrow_style) = annotate::ArrowStyle::from_index(index) else {
                return;
            };
            let Ok(mut guard) = session_ui.lock() else {
                return;
            };
            let Some(session) = guard.as_mut() else {
                return;
            };
            session.set_arrow_style(arrow_style);
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_arrow_style_index(index);
            }
        });
    }

    // ---- 聚光灯拖动中预览：候选项只参与屏幕合成，松手才提交标注和历史 ----
    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_drag_updated(move |x1, y1, x2, y2, view_w, view_h| {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let scale = editor.window().scale_factor();
            let view_size = (view_w, view_h);
            let changed = {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let image_size = session.base_size();
                match annotate::view_to_image((x1, y1), view_size, scale, image_size) {
                    Some(start) => {
                        let end =
                            annotate::view_to_image_clamped((x2, y2), view_size, scale, image_size)
                                .unwrap_or(start);
                        session.set_drag_preview(start, end)
                    }
                    None => {
                        let had_preview = session.drag_preview().is_some();
                        session.clear_drag_preview();
                        had_preview
                    }
                }
            };
            if changed {
                // 实时拖动走非独占请求：先完成的有效中间帧立即显示，不让每个移动都把旧结果作废。
                request_live_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }
    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_drag_finished(move |x1, y1, x2, y2, view_w, view_h| {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let scale = editor.window().scale_factor();
            let view_size = (view_w, view_h);
            let added = {
                let Ok(mut guard) = session_ui.lock() else {
                    editor.set_preview_pending(false);
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    editor.set_preview_pending(false);
                    return;
                };
                let image_size = session.base_size();
                let Some(start) = annotate::view_to_image((x1, y1), view_size, scale, image_size)
                else {
                    session.clear_drag_preview();
                    drop(guard);
                    editor.set_status("请在截图范围内开始拖动".into());
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                    return;
                };
                let end = annotate::view_to_image_clamped((x2, y2), view_size, scale, image_size)
                    .unwrap_or(start);
                let added = session.add_drag(start, end);
                editor.set_can_undo(session.can_undo());
                editor.set_can_redo(session.can_redo());
                if !added {
                    drop(guard);
                    editor.set_status("拖动范围太小，未添加标注".into());
                    // 松手前可能已经压暗；丢弃候选后重绘已提交内容，避免残留。
                    request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
                    return;
                }
                true
            };
            if added {
                clear_editor_selection(&editor);
                editor.set_status("已添加标注".into());
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }

    // ---- 自由画笔（ROADMAP #22）：按下到松开累积一条轨迹，只提交一次标注与一步历史 ----
    {
        let weak_editor = editor.as_weak();
        let raw_points = Rc::clone(&editor_freehand_points);
        let session_ui = Arc::clone(&annotation_session);
        editor.on_freehand_started(move |x, y, view_w, view_h| {
            let mut buffer = raw_points.borrow_mut();
            buffer.clear();
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let scale = editor.window().scale_factor();
            let Ok(guard) = session_ui.lock() else {
                return;
            };
            let Some(session) = guard.as_ref() else {
                return;
            };
            if let Some(point) =
                annotate::view_to_image((x, y), (view_w, view_h), scale, session.base_size())
            {
                buffer.push(point);
            }
        });
    }
    {
        let weak_editor = editor.as_weak();
        let raw_points = Rc::clone(&editor_freehand_points);
        let session_ui = Arc::clone(&annotation_session);
        editor.on_freehand_moved(move |x, y, view_w, view_h| {
            let mut buffer = raw_points.borrow_mut();
            if buffer.is_empty() {
                return;
            }
            let Some(editor) = weak_editor.upgrade() else {
                buffer.clear();
                return;
            };
            let scale = editor.window().scale_factor();
            let Ok(guard) = session_ui.lock() else {
                buffer.clear();
                return;
            };
            let Some(session) = guard.as_ref() else {
                buffer.clear();
                return;
            };
            if let Some(point) = annotate::view_to_image_clamped(
                (x, y),
                (view_w, view_h),
                scale,
                session.base_size(),
            ) {
                buffer.push(point);
            }
        });
    }
    {
        let weak_editor = editor.as_weak();
        let raw_points = Rc::clone(&editor_freehand_points);
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_freehand_finished(move |x, y, view_w, view_h| {
            let Some(editor) = weak_editor.upgrade() else {
                raw_points.borrow_mut().clear();
                return;
            };
            let scale = editor.window().scale_factor();
            let view_size = (view_w, view_h);
            let added = {
                let Ok(mut guard) = session_ui.lock() else {
                    raw_points.borrow_mut().clear();
                    editor.set_preview_pending(false);
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    raw_points.borrow_mut().clear();
                    editor.set_preview_pending(false);
                    return;
                };
                let image_size = session.base_size();
                let mut buffer = raw_points.borrow_mut();
                if buffer.is_empty() {
                    drop(buffer);
                    editor.set_preview_pending(false);
                    editor.set_status("请在截图范围内开始拖动".into());
                    return;
                }
                if let Some(point) =
                    annotate::view_to_image_clamped((x, y), view_size, scale, image_size)
                {
                    buffer.push(point);
                }
                let points = std::mem::take(&mut *buffer);
                drop(buffer);
                if !session.add_freehand(&points) {
                    editor.set_preview_pending(false);
                    editor.set_status("笔画太短，未添加标注".into());
                    return;
                }
                editor.set_can_undo(session.can_undo());
                editor.set_can_redo(session.can_redo());
                true
            };
            if added {
                clear_editor_selection(&editor);
                editor.set_status("已添加标注".into());
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        editor.on_text_anchor_chosen(move |x, y, view_w, view_h| {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let scale = editor.window().scale_factor();
            let Ok(mut guard) = session_ui.lock() else {
                return;
            };
            let Some(session) = guard.as_mut() else {
                return;
            };
            let image_size = session.base_size();
            match annotate::view_to_image((x, y), (view_w, view_h), scale, image_size) {
                Some(point) => {
                    session.set_text_anchor(Some(point));
                    editor.set_status("文字输入：Enter 提交，Esc 取消".into());
                }
                None => {
                    session.set_text_anchor(None);
                    editor.set_has_text_anchor(false);
                    editor.set_status("请在截图范围内点击定位文字".into());
                }
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_text_submitted(move |text| {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let content = text.to_string();
            if content.trim().is_empty() {
                editor.set_status("请输入文字内容".into());
                return;
            }
            let added = {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                if session.text_anchor().is_none() {
                    editor.set_status("请先在画布上点击文字位置".into());
                    return;
                }
                let added = session.add_text(&content);
                editor.set_can_undo(session.can_undo());
                editor.set_can_redo(session.can_redo());
                added
            };
            if added {
                editor.set_has_text_anchor(false);
                editor.set_text_input("".into());
                clear_editor_selection(&editor);
                editor.set_status("已添加文字标注".into());
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            } else {
                editor.set_status("文字标注未添加".into());
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        editor.on_text_cancelled(move || {
            let Ok(mut guard) = session_ui.lock() else {
                return;
            };
            let Some(session) = guard.as_mut() else {
                return;
            };
            session.set_text_anchor(None);
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_has_text_anchor(false);
                editor.set_text_input("".into());
                editor.set_status("已取消文字输入".into());
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_undo(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let changed = session.undo();
                if changed {
                    editor.set_can_undo(session.can_undo());
                    editor.set_can_redo(session.can_redo());
                }
                changed
            };
            if changed {
                clear_editor_selection(&editor);
                editor.set_has_text_anchor(false);
                editor.set_status("已撤销一步".into());
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_redo(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let changed = session.redo();
                if changed {
                    editor.set_can_undo(session.can_undo());
                    editor.set_can_redo(session.can_redo());
                }
                changed
            };
            if changed {
                clear_editor_selection(&editor);
                editor.set_status("已重做一步".into());
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }

    // ---- 序号标注（ROADMAP #10）：点击画布放置，编号自动递增 ----
    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_number_chosen(move |x, y, view_w, view_h| {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let scale = editor.window().scale_factor();
            let added = {
                let Ok(mut guard) = session_ui.lock() else {
                    editor.set_status("标注状态异常，请重试".into());
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let image_size = session.base_size();
                let Some(point) =
                    annotate::view_to_image((x, y), (view_w, view_h), scale, image_size)
                else {
                    editor.set_status("请在截图范围内点击".into());
                    return;
                };
                let added = session.add_number(point);
                editor.set_can_undo(session.can_undo());
                editor.set_can_redo(session.can_redo());
                added
            };
            if added {
                clear_editor_selection(&editor);
                editor.set_status("已添加序号标注".into());
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }

    // ---- 选择与删除单个标注（ROADMAP #10）----
    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        editor.on_select_chosen(move |x, y, view_w, view_h| {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let scale = editor.window().scale_factor();
            let bounds = {
                let Ok(mut guard) = session_ui.lock() else {
                    editor.set_status("标注状态异常，请重试".into());
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let image_size = session.base_size();
                match annotate::view_to_image((x, y), (view_w, view_h), scale, image_size) {
                    Some(point) => session
                        .select_at(point)
                        .and_then(|_| session.selected_bounds()),
                    None => {
                        session.clear_selection();
                        None
                    }
                }
            };
            match bounds {
                Some((bx, by, bw, bh)) => {
                    editor.set_has_selection(true);
                    editor.set_selection_x(bx);
                    editor.set_selection_y(by);
                    editor.set_selection_w(bw);
                    editor.set_selection_h(bh);
                    editor.set_status("已选中标注：按 Delete 删除，按 Esc 取消选中".into());
                }
                None => {
                    clear_editor_selection(&editor);
                    editor.set_status("未选中标注".into());
                }
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        editor.on_delete_selected(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = session_ui.lock() else {
                    editor.set_status("标注状态异常，请重试".into());
                    return;
                };
                let Some(session) = guard.as_mut() else {
                    return;
                };
                let changed = session.delete_selected();
                if changed {
                    editor.set_can_undo(session.can_undo());
                    editor.set_can_redo(session.can_redo());
                }
                changed
            };
            if changed {
                clear_editor_selection(&editor);
                editor.set_status("已删除选中标注".into());
                request_preview(weak_editor.clone(), session_ui.clone(), epoch_ui.clone());
            }
        });
    }

    // ---- 贴图（ROADMAP #11）：把当前标注结果以贴图显示 ----
    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let output_epoch = Arc::clone(&editor_export_epoch);
        editor.on_pin_requested(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            if editor.get_output_busy() {
                return;
            }
            let snapshot = {
                let Ok(guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_ref() else {
                    return;
                };
                (session.base().clone(), session.annotations().to_vec())
            };
            editor.set_status("贴图中…".into());
            editor.set_output_busy(true);
            let request = output_epoch.begin();
            let weak_editor_thread = weak_editor.clone();
            let epoch_thread = Arc::clone(&output_epoch);
            thread::spawn(move || {
                let result = annotate::render(&snapshot.0, &snapshot.1);
                let _ = slint::invoke_from_event_loop(move || {
                    if !epoch_thread.is_current(request) {
                        return;
                    }
                    let Some(editor) = weak_editor_thread.upgrade() else {
                        return;
                    };
                    editor.set_output_busy(false);
                    match result {
                        Ok(frame) => match open_pin_window(frame) {
                            Ok(_) => editor.set_status("已贴图标注结果".into()),
                            Err(err) => editor.set_status(format!("贴图失败：{err}").into()),
                        },
                        Err(err) => editor.set_status(format!("{err}").into()),
                    }
                });
            });
        });
    }

    // ---- 标注结果输出：复制只写剪贴板，保存只写 PNG ----
    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let output_epoch = Arc::clone(&editor_export_epoch);
        editor.on_copy_requested(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            if editor.get_output_busy() {
                return;
            }
            let snapshot = {
                let Ok(guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_ref() else {
                    return;
                };
                (session.base().clone(), session.annotations().to_vec())
            };
            editor.set_status("复制中…".into());
            editor.set_output_busy(true);
            let request = output_epoch.begin();
            let weak_editor_thread = weak_editor.clone();
            let epoch_thread = Arc::clone(&output_epoch);
            thread::spawn(move || {
                let message = match annotate::render(&snapshot.0, &snapshot.1) {
                    Ok(frame) => match litecapper::export::copy_only(frame) {
                        Ok(outcome) => format!("已复制到剪贴板：{}", outcome.detail),
                        Err(err) => format!("复制失败：{err}"),
                    },
                    Err(err) => format!("{err}"),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if !epoch_thread.is_current(request) {
                        return;
                    }
                    if let Some(editor) = weak_editor_thread.upgrade() {
                        editor.set_status(message.into());
                        editor.set_output_busy(false);
                    }
                });
            });
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let output_epoch = Arc::clone(&editor_export_epoch);
        let settings_ui = Arc::clone(&current_settings);
        editor.on_save_requested(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            if editor.get_output_busy() {
                return;
            }
            let snapshot = {
                let Ok(guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_ref() else {
                    return;
                };
                (session.base().clone(), session.annotations().to_vec())
            };
            let save_options = settings_ui
                .lock()
                .map(|settings| settings.export_options())
                .unwrap_or_default();
            editor.set_status("保存中…".into());
            editor.set_output_busy(true);
            let request = output_epoch.begin();
            let weak_editor_thread = weak_editor.clone();
            let epoch_thread = Arc::clone(&output_epoch);
            thread::spawn(move || {
                let message = match annotate::render(&snapshot.0, &snapshot.1) {
                    Ok(frame) => match litecapper::export::save_png_only(frame, &save_options) {
                        Ok(outcome) => format!("已保存 PNG：{}", outcome.detail),
                        Err(err) => format!("保存失败：{err}"),
                    },
                    Err(err) => format!("{err}"),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if !epoch_thread.is_current(request) {
                        return;
                    }
                    if let Some(editor) = weak_editor_thread.upgrade() {
                        editor.set_status(message.into());
                        editor.set_output_busy(false);
                    }
                });
            });
        });
    }

    {
        let weak_editor = editor.as_weak();
        let weak_app = app.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_preview_queue);
        let output_epoch = Arc::clone(&editor_export_epoch);
        editor.on_close_requested(move || {
            if let Ok(mut scheduler) = epoch_ui.lock() {
                scheduler.invalidate();
            }
            output_epoch.begin();
            if let Some(editor) = weak_editor.upgrade() {
                editor.hide().expect("隐藏标注窗口失败");
                editor.set_preview(slint::Image::default());
                editor.set_preview_pending(false);
                editor.set_output_busy(false);
                clear_editor_selection(&editor);
            }
            if let Ok(mut guard) = session_ui.lock() {
                *guard = None;
            }
            if let Some(app) = weak_app.upgrade() {
                app.set_status("标注窗口已关闭".into());
            }
        });
    }

    // ---- 导出（ROADMAP #4、#12）：把最近一帧写 PNG，按设置决定是否复制到剪贴板 ----
    {
        let weak = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        let settings_ui = Arc::clone(&current_settings);
        app.on_export_image(move || {
            let frame = match latest_ui.get() {
                Ok(frame) => frame,
                Err(err) => {
                    if let Some(app) = weak.upgrade() {
                        app.set_status(format!("{err}").into());
                    }
                    return;
                }
            };
            let export_options = settings_ui
                .lock()
                .map(|settings| settings.export_options())
                .unwrap_or_default();
            if let Some(app) = weak.upgrade() {
                app.set_status("导出中…".into());
            }

            let request = epoch_ui.begin();
            let weak_thread = weak.clone();
            let epoch_thread = Arc::clone(&epoch_ui);

            thread::spawn(move || {
                // PNG 编码与剪贴板写入在工作线程执行，不阻塞 UI（ADR-0003/0005）。
                let report = litecapper::export::export_both(frame, &export_options);
                let _ = slint::invoke_from_event_loop(move || {
                    if !epoch_thread.is_current(request) {
                        return;
                    }
                    if let Some(app) = weak_thread.upgrade() {
                        app.set_status(format_status(report).into());
                    }
                });
            });
        });
    }

    // ---- 关于界面（ROADMAP #8）----
    {
        let weak_about = about_window.as_weak();
        app.on_show_about(move || {
            if let Some(about_window) = weak_about.upgrade() {
                show_about_window(&about_window);
            }
        });
    }

    {
        let weak_about = about_window.as_weak();
        about_window.on_close_requested(move || {
            if let Some(about_window) = weak_about.upgrade() {
                about_window.hide().expect("隐藏关于窗口失败");
            }
        });
    }

    // ---- 设置窗口（ROADMAP #12）----
    {
        let weak_settings = settings_window.as_weak();
        let settings_state = Arc::clone(&current_settings);
        app.on_show_settings(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            show_settings_window(&sw, &settings_state);
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_browse_dir(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            let owner = window_hwnd(sw.window());
            match platform::pick_folder(owner) {
                Ok(Some(path)) => {
                    sw.set_save_dir(path.display().to_string().into());
                    sw.set_status("已选择保存目录，点「保存」生效".into());
                }
                Ok(None) => {}
                Err(err) => sw.set_status(format!("{err}").into()),
            }
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_start_record(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            if !cfg!(windows) {
                sw.set_status("当前平台不支持全局快捷键".into());
                return;
            }
            sw.set_recording(true);
            sw.set_status("请按下新的快捷键组合（至少含 Ctrl/Alt/Win 之一），按 Esc 取消".into());
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_key_recorded(move |text, ctrl, alt, shift, win| {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            match HotkeySpec::from_key_event(text.as_str(), ctrl, alt, shift, win) {
                KeyRecord::Hotkey(spec) => {
                    sw.set_hotkey_display(spec.to_string().into());
                    sw.set_recording(false);
                    sw.set_status(format!("已录制 {spec}，点「保存」生效").into());
                }
                KeyRecord::Waiting => {
                    sw.set_status("请继续按下主键（A-Z、0-9、F1-F12）".into());
                }
                KeyRecord::Cancel => {
                    sw.set_recording(false);
                    sw.set_status("已取消录制".into());
                }
                KeyRecord::Rejected(message) => {
                    sw.set_status(message.into());
                }
            }
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        let weak_app = app.as_weak();
        let settings_state = Arc::clone(&current_settings);
        let platform_slot = Rc::clone(&platform_handle);
        let settings_path_ui = settings_path.clone();
        settings_window.on_save(move || {
            let Some(sw) = weak_settings.upgrade() else {
                return;
            };
            let save_dir_text = sw.get_save_dir().trim().to_string();
            let save_dir = if save_dir_text.is_empty() {
                None
            } else {
                Some(PathBuf::from(save_dir_text))
            };
            let hotkey = match HotkeySpec::parse(sw.get_hotkey_display().as_str()) {
                Ok(spec) => spec,
                Err(err) => {
                    sw.set_status(format!("{err}").into());
                    return;
                }
            };
            sw.set_recording(false);
            let autostart_requested = cfg!(windows) && sw.get_autostart();
            let Ok(mut current) = settings_state.lock() else {
                sw.set_status("设置状态异常，请重试".into());
                return;
            };
            if hotkey != current.hotkey {
                let handle = platform_slot.borrow().clone();
                let Some(platform) = handle else {
                    let message = if cfg!(windows) {
                        "全局快捷键不可用，无法保存新快捷键"
                    } else {
                        "当前平台不支持全局快捷键"
                    };
                    sw.set_status(message.into());
                    return;
                };
                if let Err(err) = platform.change_hotkey(&hotkey) {
                    sw.set_status(format!("{err}").into());
                    return;
                }
                current.hotkey = hotkey;
            }
            if autostart_requested != current.autostart {
                if let Err(err) = platform::set_autostart(autostart_requested) {
                    sw.set_status(format!("{err}").into());
                    return;
                }
                current.autostart = autostart_requested;
            }
            let next = Settings {
                save_dir,
                hotkey: current.hotkey,
                copy_to_clipboard: sw.get_copy_to_clipboard(),
                autostart: current.autostart,
            };
            if let Some(path) = &settings_path_ui
                && let Err(err) = settings::save_to(path, &next)
            {
                // 快捷键与自启已生效，保留内存新值避免界面与实际脱节。
                sw.set_status(format!("{err}").into());
                return;
            }
            *current = next;
            let saved_message = if settings_path_ui.is_some() {
                "设置已保存"
            } else {
                "设置已应用（未找到设置文件位置，重启后不会保留）"
            };
            sw.set_status(saved_message.into());
            if let Some(app) = weak_app.upgrade() {
                app.set_status(saved_message.into());
            }
        });
    }

    {
        let weak_settings = settings_window.as_weak();
        settings_window.on_close_requested(move || {
            if let Some(sw) = weak_settings.upgrade() {
                sw.set_recording(false);
                sw.hide().expect("隐藏设置窗口失败");
            }
        });
    }

    // ---- 托盘与全局快捷键（ROADMAP #6，仅 Windows）----
    let initial_hotkey = current_settings
        .lock()
        .map(|settings| settings.hotkey)
        .unwrap_or_default();
    let weak_app_platform = app.as_weak();
    let epoch_platform = Arc::clone(&epoch);
    let latest_platform = latest.clone();
    let frozen_platform = Arc::clone(&frozen);
    let mode_platform = Arc::clone(&overlay_mode);
    let settings_platform = Arc::clone(&current_settings);
    let weak_settings_window_platform = settings_window.as_weak();
    let weak_about_window_platform = about_window.as_weak();
    let platform_result = platform::Platform::start(
        move |event| {
            let weak_app = weak_app_platform.clone();
            let epoch = Arc::clone(&epoch_platform);
            let latest = latest_platform.clone();
            let frozen = Arc::clone(&frozen_platform);
            let mode = Arc::clone(&mode_platform);
            let settings = Arc::clone(&settings_platform);
            let weak_settings_window = weak_settings_window_platform.clone();
            let weak_about_window = weak_about_window_platform.clone();
            let _ = slint::invoke_from_event_loop(move || match event {
                PlatformEvent::ShowWindow => {
                    if let Some(app) = weak_app.upgrade() {
                        show_main_window_front(&app);
                    }
                }
                PlatformEvent::ShowSettings => {
                    if let Some(sw) = weak_settings_window.upgrade() {
                        show_settings_window(&sw, &settings);
                    }
                }
                PlatformEvent::ShowAbout => {
                    if let Some(about) = weak_about_window.upgrade() {
                        show_about_window(&about);
                    }
                }
                PlatformEvent::CaptureRegion => {
                    start_region_capture(
                        &weak_app,
                        &epoch,
                        &latest,
                        &frozen,
                        &mode,
                        &settings,
                        OverlayMode::Region,
                    );
                }
                PlatformEvent::Quit => {
                    let _ = slint::quit_event_loop();
                }
            });
        },
        &initial_hotkey,
    );

    // 字体预热放在平台初始化之后，避免额外线程早于托盘与快捷键创建。
    thread::spawn(annotate::warm_up_font_system);

    match platform_result {
        Ok(platform) => {
            if let Some(warning) = platform.warning() {
                startup_warnings.push(warning.to_string());
            }
            *platform_handle.borrow_mut() = Some(Rc::new(platform));
            apply_startup_warnings(&app, &startup_warnings);
            // 托盘常驻：主窗口关闭后事件循环继续运行，直到托盘「退出」。
            // 句柄在事件循环结束后随作用域释放。
            app.show().expect("显示主窗口失败");
            let _ = slint::run_event_loop_until_quit();
        }
        Err(err) => {
            eprintln!("{err}");
            startup_warnings.push(format!("{err}"));
            apply_startup_warnings(&app, &startup_warnings);
            app.run().expect("运行 GUI 失败");
        }
    }
}

/// 把启动期警告（配置损坏、平台初始化提示等）合并显示到主窗口状态栏。
fn apply_startup_warnings(app: &MainWindow, warnings: &[String]) {
    if !warnings.is_empty() {
        app.set_status(warnings.join("；").into());
    }
}

/// 触发一次区域截图或长截图：抓整屏作为冻结底图后显示遮罩（主窗口按钮与全局快捷键共用）。
#[allow(clippy::too_many_arguments)] // 入口只转发主窗口、遮罩与标注的既有共享句柄。
fn start_region_capture(
    weak_app: &slint::Weak<MainWindow>,
    epoch: &Arc<capture_flow::Epoch>,
    latest: &LatestFrame,
    frozen: &Arc<Mutex<Option<Frame>>>,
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
        let _ = slint::invoke_from_event_loop(move || {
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
        });
    });
}

thread_local! {
    /// 当前活动的选区遮罩。每次选区新建 Slint 窗口，首次映射前预渲染首帧，避免复用隐藏窗口先闪黑再重绘。
    static ACTIVE_OVERLAY: RefCell<Option<Rc<RegionOverlay>>> = const { RefCell::new(None) };
}

struct PinWindowEntry {
    id: PinId,
    _window: PinWindow,
}

#[derive(Default)]
struct PinRegistry {
    manager: PinManager,
    windows: Vec<PinWindowEntry>,
}

thread_local! {
    /// 当前所有贴图窗口与缩放状态（仅 UI 线程访问）；关闭后从列表移除并释放窗口。
    static PIN_REGISTRY: RefCell<PinRegistry> = RefCell::new(PinRegistry::default());
}

/// 在 UI 线程按来源帧创建一张贴图窗口并登记；多张贴图各自独立。
fn open_pin_window(frame: Frame) -> Result<PinId, String> {
    let (record, cascade_index) = PIN_REGISTRY
        .with(|registry| {
            let mut registry = registry.borrow_mut();
            let cascade_index = registry.windows.len();
            let record = registry.manager.add(frame)?;
            Ok::<_, PinError>((record, cascade_index))
        })
        .map_err(|err| err.to_string())?;
    let id = record.id();
    let initial_size = record.view().window_size();
    let pin = match PinWindow::new() {
        Ok(pin) => pin,
        Err(err) => {
            PIN_REGISTRY.with(|registry| {
                registry.borrow_mut().manager.remove(id);
            });
            return Err(format!("创建贴图窗口失败：{err}"));
        }
    };
    pin.set_pin_image(frame_to_image(record.frame()));
    let initial_width = (initial_size.0.round() as u32).max(1);
    let initial_height = (initial_size.1.round() as u32).max(1);
    pin.window()
        .set_size(slint::PhysicalSize::new(initial_width, initial_height));
    let work_area = platform::primary_work_area().unwrap_or((
        0,
        0,
        record.frame().width,
        record.frame().height,
    ));
    let anchor = (record.frame().origin_x, record.frame().origin_y);
    let (x, y) = initial_window_position(
        work_area,
        (initial_width, initial_height),
        cascade_index,
        anchor,
    );
    pin.window()
        .set_position(slint::PhysicalPosition::new(x, y));

    let weak_window = pin.as_weak();
    pin.on_close_requested(move || {
        let Some(window) = weak_window.upgrade() else {
            return;
        };
        let _ = window.hide();
        PIN_REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            registry.manager.remove(id);
            registry.windows.retain(|entry| entry.id != id);
        });
    });

    let weak_window = pin.as_weak();
    pin.on_zoom_requested(move |delta_y| {
        let Some(window) = weak_window.upgrade() else {
            return;
        };
        let size =
            PIN_REGISTRY.with(|registry| registry.borrow_mut().manager.apply_wheel(id, delta_y));
        if let Some((width, height)) = size {
            // 只调整窗口尺寸、保持左上角固定，避免同时移动窗口与改尺寸造成抖动。
            window.window().set_size(slint::PhysicalSize::new(
                width.round().max(1.0) as u32,
                height.round().max(1.0) as u32,
            ));
        }
    });

    if let Err(err) = pin.show() {
        PIN_REGISTRY.with(|registry| {
            registry.borrow_mut().manager.remove(id);
        });
        return Err(format!("显示贴图窗口失败：{err}"));
    }
    PIN_REGISTRY.with(|registry| {
        registry
            .borrow_mut()
            .windows
            .push(PinWindowEntry { id, _window: pin });
    });
    Ok(id)
}

/// 选区遮罩共享的底图槽与当前设置；确认选区时分别取冻结帧与导出选项快照。
struct OverlayShared {
    frozen: Arc<Mutex<Option<Frame>>>,
    settings: Arc<Mutex<Settings>>,
}

/// 浮层控件可用的逻辑视口：保持整屏坐标系，但从底部/右侧让出系统任务栏。
fn visible_controls_viewport(frozen_size: (u32, u32), raw_scale: f32) -> (f32, f32) {
    let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
        raw_scale
    } else {
        1.0
    };
    let full = (frozen_size.0 as f32 / scale, frozen_size.1 as f32 / scale);
    match platform::primary_work_area() {
        Some((origin_x, origin_y, width, height))
            if width > 0 && height > 0 && origin_x >= 0 && origin_y >= 0 =>
        {
            let right = (origin_x as u32).saturating_add(width) as f32 / scale;
            let bottom = (origin_y as u32).saturating_add(height) as f32 / scale;
            (full.0.min(right), full.1.min(bottom))
        }
        _ => full,
    }
}

/// 把全屏、窗口命中或区域拖选的选区落定为同一个悬浮草稿并进入编辑态。
///
/// 所有入口最终都通过 `publish_draft_geometry` 写入遮罩选区几何；新增入口不能只设工具栏。
/// 成功接管冻结帧；失败把冻结帧放回槽位，调用方保留遮罩让用户重试或取消。
#[allow(clippy::too_many_arguments)]
fn enter_editor_workspace(
    overlay: &RegionOverlay,
    frozen_slot: &Arc<Mutex<Option<Frame>>>,
    draft_slot: &Arc<Mutex<Option<RegionDraft>>>,
    preview_queue: &Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
    frozen_frame: Frame,
    selection: Selection,
    scale_factor: f32,
    initial_status: &str,
) -> Result<(), String> {
    let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let new_draft = match RegionDraft::from_frozen(&frozen_frame, selection, scale_factor) {
        Ok(new_draft) => new_draft,
        Err(err) => {
            if let Ok(mut slot) = frozen_slot.lock() {
                *slot = Some(frozen_frame);
            }
            return Err(err.to_string());
        }
    };
    let base = new_draft.session().base().clone();
    let style = new_draft.session().style();
    let physical = new_draft.region();
    let viewport =
        visible_controls_viewport((frozen_frame.width, frozen_frame.height), scale_factor);
    let toolbar = place_toolbar(
        selection,
        viewport,
        toolbar_size_for_viewport(viewport),
        8.0,
        8.0,
    );
    match draft_slot.lock() {
        Ok(mut slot) => *slot = Some(new_draft),
        Err(_) => {
            if let Ok(mut slot) = frozen_slot.lock() {
                *slot = Some(frozen_frame);
            }
            return Err("截图状态异常，请重试".into());
        }
    }
    if let Ok(mut scheduler) = preview_queue.lock() {
        scheduler.invalidate();
    }
    publish_draft_preview(overlay, &base, physical);
    overlay.set_draft_physical_width(physical.width as f32);
    overlay.set_draft_physical_height(physical.height as f32);
    overlay.set_annotation_color(slint_color(style.color));
    overlay.set_annotation_stroke_width(style.size.stroke_width());
    overlay.set_color_index(0);
    overlay.set_size_index(1);
    overlay.set_arrow_style_index(style.arrow_style.index());
    overlay.set_active_tool(REGION_MOVE_TOOL);
    overlay.set_can_undo(false);
    overlay.set_can_redo(false);
    clear_draft_selection(overlay);
    overlay.set_has_text_anchor(false);
    overlay.set_text_input("".into());
    overlay.set_dragging(false);
    overlay.set_preview_pending(false);
    overlay.set_delivering(false);
    overlay.set_toolbar_manual(false);
    publish_toolbar_layout(overlay, toolbar, selection, viewport);
    if let Some((label_x, label_y)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        Some(toolbar),
        8.0,
        8.0,
    ) {
        overlay.set_size_label_text(format_physical_size(physical).into());
        overlay.set_size_label_x(label_x);
        overlay.set_size_label_y(label_y);
    }
    overlay.set_size_label_width(SIZE_LABEL_WIDTH);
    overlay.set_size_label_height(SIZE_LABEL_HEIGHT);
    overlay.set_size_label_visible(true);
    overlay.set_resizing(false);
    overlay.set_moving_region(false);
    overlay.set_hovered_handle(-1);
    overlay.set_picker_visible(false);
    // 全屏与窗口入口没有 Slint 拖选过程替我们写 sel-*；必须从草稿发布真实逻辑选区，
    // 否则标注手势层保持零宽高、选区边框与取手也不可见。区域入口重复发布结果相同。
    if let Ok(slot) = draft_slot.lock()
        && let Some(draft) = slot.as_ref()
    {
        publish_draft_geometry(overlay, draft);
    }
    overlay.set_editing(true);
    overlay.set_draft_status(initial_status.into());
    Ok(())
}

/// 新建并显示选区遮罩，绑定本次选区的确认/取消回调。
#[allow(clippy::too_many_arguments)] // 遮罩需要整屏冻结帧、窗口快照与确认后的编辑句柄。
fn open_region_overlay(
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

    let frame_origin = (frame.origin_x, frame.origin_y);
    let frame_size = (frame.width, frame.height);
    let draft: Arc<Mutex<Option<RegionDraft>>> = Arc::new(Mutex::new(None));
    let draft_preview_queue = Arc::new(Mutex::new(capture_flow::PreviewQueue::new()));
    let draft_output_epoch = Arc::new(capture_flow::Epoch::default());
    bind_region_editor(
        &overlay,
        weak_app.clone(),
        latest.clone(),
        Arc::clone(&draft),
        Arc::clone(&draft_preview_queue),
        Arc::clone(&draft_output_epoch),
        Arc::clone(&settings),
        Arc::clone(&frozen),
        mode != OverlayMode::Long,
    );
    let is_window_mode = mode == OverlayMode::Window;
    let window_candidates = Rc::new(windows);
    overlay.set_window_mode(is_window_mode);
    if is_window_mode {
        overlay.set_hint("点击选择窗口，Esc 取消".into());
    }

    // 窗口选择模式：悬停高亮最上层窗口，点击按命中的窗口边界裁剪冻结帧。
    if is_window_mode {
        let weak_overlay = overlay.as_weak();
        let candidates = Rc::clone(&window_candidates);
        overlay.on_pointer_moved(move |x, y| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let hit = hit_test_logical(&candidates, frame_origin, (x, y), scale).and_then(|idx| {
                window_region(frame_origin, frame_size, &candidates[idx])
                    .map(|region| (idx, region))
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

    // 用户拖选完成：逻辑像素 → 物理像素选区（换算集中在 region/）。
    {
        let weak_app_cb = weak_app.clone();
        let weak_overlay = overlay.as_weak();
        let epoch_cb = Arc::clone(&epoch);
        let latest_cb = latest.clone();
        let frozen_cb = Arc::clone(&frozen);
        let settings_cb = Arc::clone(&settings);
        let draft_cb = Arc::clone(&draft);
        let preview_epoch_cb = Arc::clone(&draft_preview_queue);
        overlay.on_region_selected(move |x, y, width, height| {
            let (Some(app), Some(overlay)) = (weak_app_cb.upgrade(), weak_overlay.upgrade()) else {
                return;
            };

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
                app.set_status("区域截图已失效，请重新点击截图".into());
                return;
            };

            // 遮罩是覆盖主屏的窗口；用其 scale 与冻结帧物理尺寸把逻辑选区换算为物理像素。
            let scale_factor = overlay.window().scale_factor();
            let selection = Selection {
                x,
                y,
                width,
                height,
            };
            let region = match selection
                .to_region(scale_factor, (frozen_frame.width, frozen_frame.height))
            {
                Ok(region) => region,
                Err(err) => {
                    // 零面积或越界选区不关闭遮罩，保留冻结帧让用户重新拖选或按 Esc 取消。
                    if let Ok(mut slot) = frozen_cb.lock() {
                        *slot = Some(frozen_frame);
                    }
                    app.set_status(format!("{err}").into());
                    return;
                }
            };

            // 长截图期间隐藏主窗口，避免它遮挡选区、出现在后续抓帧里或挡住滚轮目标；
            // 先隐藏主窗口再隐藏遮罩，避免两者交替时屏幕闪一下。
            if mode == OverlayMode::Long {
                app.hide().expect("隐藏主窗口失败");
                overlay.hide().expect("隐藏选区遮罩失败");
            }

            if mode == OverlayMode::Long {
                let request = epoch_cb.begin();
                let first_frame = match frozen_frame.crop(&region) {
                    Ok(frame) => frame,
                    Err(err) => {
                        if let Some(app) = weak_app_cb.upgrade() {
                            show_main_window_front(&app);
                            app.set_status(format!("{err}").into());
                        }
                        return;
                    }
                };
                let center_x = frozen_frame.origin_x + region.x + (region.width / 2) as i32;
                let center_y = frozen_frame.origin_y + region.y + (region.height / 2) as i32;
                let export_options = settings_cb
                    .lock()
                    .map(|settings| settings.export_options())
                    .unwrap_or_default();

                let weak_app_thread = weak_app_cb.clone();
                let epoch_thread = Arc::clone(&epoch_cb);
                let latest_thread = latest_cb.clone();
                thread::spawn(move || {
                    // 等待遮罩与主窗口彻底隐藏、桌面恢复后再向选区中心窗口投递滚轮。
                    thread::sleep(Duration::from_millis(200));
                    let input = ScrollInput::new();
                    let outcome = match input.wheel_target_at(center_x, center_y) {
                        Ok(target) => {
                            let scroller = PlatformScrollDriver { target };
                            let backend = make_backend();
                            let options = LongCaptureOptions::default();
                            let epoch_check = Arc::clone(&epoch_thread);
                            scroll_flow::run_long_capture(
                                &backend,
                                &scroller,
                                &region,
                                first_frame,
                                &options,
                                thread::sleep,
                                move || epoch_check.is_current(request),
                            )
                        }
                        Err(err) => Err(LongCaptureError::Scroll(err)),
                    };

                    let (message, captured) = match outcome {
                        Ok(result) => {
                            let size = (result.frame.width, result.frame.height);
                            let suffix = if result.stopped_by_limit {
                                "（达到长度上限）"
                            } else {
                                ""
                            };
                            let report = litecapper::export::export_both(
                                result.frame.clone(),
                                &export_options,
                            );
                            latest_thread.set(result.frame);
                            (
                                Some(format!(
                                    "长截图完成：{}×{} 物理像素（{} 帧）{suffix} — {}",
                                    size.0,
                                    size.1,
                                    result.frame_count,
                                    format_status(report)
                                )),
                                true,
                            )
                        }
                        Err(LongCaptureError::Cancelled) => (None, false),
                        Err(err) => (Some(format!("{err}")), false),
                    };
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(app) = weak_app_thread.upgrade() {
                            // 无论成功、失败还是被新操作取代，都恢复并置前显示主窗口。
                            show_main_window_front(&app);
                            if let (true, Some(message)) =
                                (epoch_thread.is_current(request), message)
                            {
                                app.set_status(message.into());
                            }
                            if epoch_thread.is_current(request) && captured {
                                app.set_has_capture(true);
                            }
                        }
                    });
                });
                return;
            }

            // 松开只落定可编辑草稿，不裁最终输出也不更新最近截图；交付时才确认。
            if let Err(err) = enter_editor_workspace(
                &overlay,
                &frozen_cb,
                &draft_cb,
                &preview_epoch_cb,
                frozen_frame,
                selection,
                scale_factor,
                "拖动可移动整个选区；点标注工具或按快捷键开始标注",
            ) {
                overlay.set_draft_status(err.clone().into());
                app.set_status(format!("选区无效：{err}").into());
            }
        });
    }

    // 用户按 Esc 取消：隐藏遮罩、清空冻结帧，不产生图像。
    {
        let weak_app_cb = weak_app.clone();
        let weak_overlay = overlay.as_weak();
        let frozen_cb = Arc::clone(&frozen);
        let draft_cb = Arc::clone(&draft);
        let preview_epoch_cb = Arc::clone(&draft_preview_queue);
        let output_epoch_cb = Arc::clone(&draft_output_epoch);
        overlay.on_region_cancelled(move || {
            if let (Some(app), Some(overlay)) = (weak_app_cb.upgrade(), weak_overlay.upgrade()) {
                if let Ok(mut scheduler) = preview_epoch_cb.lock() {
                    scheduler.invalidate();
                }
                output_epoch_cb.begin();
                overlay.hide().expect("隐藏选区遮罩失败");
                overlay.set_editing(false);
                overlay.set_delivering(false);
                overlay.set_dragging(false);
                overlay.set_preview_pending(false);
                overlay.set_draft_preview(slint::Image::default());
                overlay.set_frozen(slint::Image::default());
                overlay.set_toolbar_manual(false);
                overlay.set_has_text_anchor(false);
                overlay.set_size_label_visible(false);
                overlay.set_hovered_handle(-1);
                overlay.set_resizing(false);
                overlay.set_moving_region(false);
                overlay.set_picker_visible(false);
                overlay.set_text_input("".into());
                clear_draft_selection(&overlay);
                if let Ok(mut slot) = frozen_cb.lock() {
                    *slot = None;
                }
                if let Ok(mut slot) = draft_cb.lock() {
                    *slot = None;
                }
                let status = if mode == OverlayMode::Long {
                    "已取消长截图，未产生图像"
                } else if mode == OverlayMode::Full {
                    "已取消全屏截图，未产生图像"
                } else if mode == OverlayMode::Window {
                    "已取消窗口截图，未产生图像"
                } else {
                    "已取消区域截图，未产生图像"
                };
                app.set_status(status.into());
            }
        });
    }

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
            return;
        }
    }
    // 全屏不需要拖选：抓屏结果直接作为整屏草稿，首帧显示时工具栏和选区已在编辑态。
    if mode == OverlayMode::Full {
        let full_frame = match frozen.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => {
                app.set_status("截图状态异常，请重试".into());
                return;
            }
        };
        let Some(full_frame) = full_frame else {
            app.set_status("全屏截图已失效，请重新截图".into());
            return;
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
            &overlay,
            &frozen,
            &draft,
            &draft_preview_queue,
            full_frame,
            selection,
            scale,
            "全屏截图已就绪：点标注工具或按快捷键开始绘制",
        ) {
            app.set_status(format!("全屏截图无法进入标注：{err}").into());
            return;
        }
    }
    // Windows 上窗口映射后会先露出黑底，再绘制首帧；显示前用 DWM cloak 遮蔽，首帧提交后再解除。
    let frame_generation = Rc::new(Cell::new(0u32));
    let notifier_overlay = overlay.as_weak();
    let notifier_generation = Rc::clone(&frame_generation);
    let _ = overlay
        .window()
        .set_rendering_notifier(move |state, _| match state {
            slint::RenderingState::RenderingSetup => {
                if let Some(hwnd) = overlay_hwnd(&notifier_overlay) {
                    platform::set_window_cloaked(hwnd, true);
                }
            }
            slint::RenderingState::AfterRendering => {
                let Some(hwnd) = overlay_hwnd(&notifier_overlay) else {
                    return;
                };
                // 只在本机窗口真正映射后的渲染帧上安排解除遮蔽，避免露出映射前的黑底帧。
                if !platform::is_window_visible(hwnd) {
                    return;
                }
                let generation = notifier_generation.get().wrapping_add(1);
                notifier_generation.set(generation);
                let weak = notifier_overlay.clone();
                let generation_check = Rc::clone(&notifier_generation);
                slint::Timer::single_shot(Duration::from_millis(16), move || {
                    if generation_check.get() != generation {
                        return;
                    }
                    if let Some(hwnd) = overlay_hwnd(&weak) {
                        platform::set_window_cloaked(hwnd, false);
                    }
                });
            }
            _ => {}
        });
    if let Err(err) = overlay.show() {
        app.set_status(format!("显示选区遮罩失败：{err}").into());
        return;
    }
    // 显式请求一次重绘，确保映射后的新帧提交后再解除遮蔽。
    overlay.window().request_redraw();
    ACTIVE_OVERLAY.with(|slot| {
        *slot.borrow_mut() = Some(Rc::clone(&overlay));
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
}

/// 恢复并置前显示主窗口；仅在需要时改变最小化/可见状态，避免多余的窗口状态切换引发布局闪动。
/// 显示并置前关于窗口；主窗口菜单与托盘菜单共用。
fn show_about_window(about: &AboutWindow) {
    let window = about.window();
    if window.is_minimized() {
        window.set_minimized(false);
    }
    if !window.is_visible() {
        about.show().expect("显示关于窗口失败");
    }
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        platform::bring_window_to_front(hwnd);
    }
}

/// 刷新设置值后显示并置前设置窗口；主窗口菜单与托盘菜单共用。
fn show_settings_window(sw: &SettingsWindow, settings_state: &Arc<Mutex<Settings>>) {
    let Ok(settings) = settings_state.lock() else {
        sw.set_status("设置状态异常，请重试".into());
        return;
    };
    let save_dir_text = settings
        .save_dir
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let hotkey_text = settings.hotkey.to_string();
    let copy_to_clipboard = settings.copy_to_clipboard;
    let autostart = settings.autostart;
    let supported = cfg!(windows);
    drop(settings);
    sw.set_save_dir(save_dir_text.into());
    sw.set_hotkey_display(hotkey_text.into());
    sw.set_copy_to_clipboard(copy_to_clipboard);
    sw.set_autostart_supported(supported);
    sw.set_autostart(supported && autostart);
    sw.set_hotkey_supported(supported);
    sw.set_recording(false);
    sw.set_status(
        if supported {
            "".to_string()
        } else {
            "当前平台不支持全局快捷键、开机自启与文件夹选择框，其余设置可正常保存".to_string()
        }
        .into(),
    );
    let window = sw.window();
    if window.is_minimized() {
        window.set_minimized(false);
    }
    if !window.is_visible() {
        sw.show().expect("显示设置窗口失败");
    }
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        platform::bring_window_to_front(hwnd);
    }
}

fn show_main_window_front(app: &MainWindow) {
    let window = app.window();
    if window.is_minimized() {
        window.set_minimized(false);
    }
    if !window.is_visible() {
        app.show().expect("显示主窗口失败");
    }
    #[cfg(windows)]
    if let Some(hwnd) = window_hwnd(window) {
        platform::bring_window_to_front(hwnd);
    }
}

/// 取 Slint 窗口的 Win32 HWND；非 Windows 或取不到时返回 None。
fn window_hwnd(window: &slint::Window) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let slint_handle = window.window_handle();
        let handle = slint_handle.window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// 取遮罩窗口 HWND；窗口尚未创建或非 Windows 返回 None。
fn overlay_hwnd(weak: &slint::Weak<RegionOverlay>) -> Option<isize> {
    #[cfg(windows)]
    {
        weak.upgrade()
            .and_then(|overlay| window_hwnd(overlay.window()))
    }
    #[cfg(not(windows))]
    {
        let _ = weak;
        None
    }
}

/// 把帧转成 Slint 图像（拷贝一份像素给 UI 线程）。
fn frame_to_image(frame: &Frame) -> slint::Image {
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &frame.rgba,
        frame.width,
        frame.height,
    );
    slint::Image::from_rgba8(buffer)
}

/// 独立标注窗口的预览快照；候选是否提交由会话状态决定，世代由 `PreviewQueue` 管理。
struct EditorPreviewJob {
    weak_editor: slint::Weak<AnnotationEditor>,
    base: Frame,
    annotations: Vec<annotate::Annotation>,
}

/// 独占刷新屏幕预览（提交、撤销、删除、切工具等）；正式输出仍用 `session.compose()`。
fn request_preview(
    weak_editor: slint::Weak<AnnotationEditor>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
) {
    enqueue_editor_preview(weak_editor, session, queue, false);
}

/// 聚光灯拖动中的实时预览：不切世代，完成的帧及时发布，在途期间只保留最新手势快照。
fn request_live_preview(
    weak_editor: slint::Weak<AnnotationEditor>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
) {
    enqueue_editor_preview(weak_editor, session, queue, true);
}

fn enqueue_editor_preview(
    weak_editor: slint::Weak<AnnotationEditor>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
    live: bool,
) {
    let snapshot = {
        let Ok(guard) = session.lock() else {
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_preview_pending(false);
            }
            return;
        };
        let Some(session) = guard.as_ref() else {
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_preview_pending(false);
            }
            return;
        };
        (session.base().clone(), session.preview_annotations())
    };
    let payload = EditorPreviewJob {
        weak_editor,
        base: snapshot.0,
        annotations: snapshot.1,
    };
    let started = match queue.lock() {
        Ok(mut scheduler) => {
            if live {
                scheduler.request_live(payload)
            } else {
                scheduler.request_exclusive(payload)
            }
        }
        Err(_) => None,
    };
    if let Some(job) = started {
        spawn_editor_preview(job, queue);
    }
}

fn spawn_editor_preview(
    job: capture_flow::PreviewJob<EditorPreviewJob>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
) {
    let generation = job.generation;
    let EditorPreviewJob {
        weak_editor,
        base,
        annotations,
    } = job.payload;
    thread::spawn(move || {
        let result = annotate::render(&base, &annotations);
        let _ = slint::invoke_from_event_loop(move || {
            let (publish, next) = queue
                .lock()
                .map(|mut scheduler| scheduler.finish(generation))
                .unwrap_or((false, None));
            if publish && let Some(editor) = weak_editor.upgrade() {
                match result {
                    Ok(frame) => editor.set_preview(frame_to_image(&frame)),
                    Err(err) => editor.set_status(format!("{err}").into()),
                }
                // 新预览与合成帧在同一 UI 回调内更新后再撤掉橡皮筋，避免矩形闪一下。
                editor.set_preview_pending(false);
            }
            if let Some(next) = next {
                spawn_editor_preview(next, Arc::clone(&queue));
            }
        });
    });
}

fn slint_color(color: annotate::Color) -> slint::Color {
    slint::Color::from_rgb_u8(color.r, color.g, color.b)
}

/// 把领域色板的颜色与名称原样交给界面，两个标注窗口共用这一来源。
fn palette_model() -> ModelRc<PaletteSwatch> {
    let entries: Vec<PaletteSwatch> = annotate::COLOR_PALETTE
        .iter()
        .enumerate()
        .map(|(index, color)| PaletteSwatch {
            value: slint_color(*color),
            label: annotate::palette_name(index as i32)
                .unwrap_or_default()
                .into(),
        })
        .collect();
    ModelRc::new(VecModel::from(entries))
}

/// 用新截图重置并展示标注工作台。只有成功写入会话才替换旧窗口内容。
fn open_annotation_frame(
    editor: &AnnotationEditor,
    session_ui: &Arc<Mutex<Option<AnnotationSession>>>,
    preview_queue: &Arc<Mutex<capture_flow::PreviewQueue<EditorPreviewJob>>>,
    output_epoch: &Arc<capture_flow::Epoch>,
    frame: Frame,
) -> bool {
    let session = AnnotationSession::open(frame);
    let base_preview = session.base().clone();
    let style = session.style();
    let Ok(mut slot) = session_ui.lock() else {
        return false;
    };
    *slot = Some(session);
    drop(slot);

    if let Ok(mut scheduler) = preview_queue.lock() {
        scheduler.invalidate();
    }
    output_epoch.begin();
    editor.set_preview(frame_to_image(&base_preview));
    editor.set_image_physical_width(base_preview.width as f32);
    editor.set_image_physical_height(base_preview.height as f32);
    editor.set_annotation_color(slint_color(style.color));
    editor.set_annotation_stroke_width(style.size.stroke_width());
    editor.set_color_index(0);
    editor.set_size_index(1);
    editor.set_arrow_style_index(style.arrow_style.index());
    editor.set_active_tool(0);
    editor.set_can_undo(false);
    editor.set_can_redo(false);
    clear_editor_selection(editor);
    editor.set_has_text_anchor(false);
    editor.set_text_input("".into());
    editor.set_dragging(false);
    editor.set_preview_pending(false);
    editor.set_output_busy(false);
    editor.set_status("标注：选择工具后在画布上拖动或点击".into());
    editor.show().expect("显示标注窗口失败");
    editor.set_display_scale(editor.window().scale_factor());
    true
}

/// 清空标注窗口的选中高亮显示（选中态由 AnnotationSession 维护）。
fn clear_editor_selection(editor: &AnnotationEditor) {
    editor.set_has_selection(false);
    editor.set_selection_x(0.0);
    editor.set_selection_y(0.0);
    editor.set_selection_w(0.0);
    editor.set_selection_h(0.0);
}

fn clear_draft_selection(overlay: &RegionOverlay) {
    overlay.set_has_draft_selection(false);
    overlay.set_draft_selection_x(0.0);
    overlay.set_draft_selection_y(0.0);
    overlay.set_draft_selection_w(0.0);
    overlay.set_draft_selection_h(0.0);
}

#[derive(Default)]
struct PickerUiState {
    hex: bool,
    side: Option<picker::MagnifierSide>,
    drawing: bool,
    visible: bool,
    sample: Option<PixelSample>,
    pre_draft: Option<Arc<Frame>>,
}

/// 草稿预览快照；世代与在途调度由 `PreviewQueue` 管理。
struct DraftPreviewJob {
    weak_overlay: slint::Weak<RegionOverlay>,
    frozen: Arc<Frame>,
    snapshot: DraftSnapshot,
}

fn hide_picker(overlay: &RegionOverlay, state: &Arc<Mutex<PickerUiState>>) {
    if let Ok(mut s) = state.lock() {
        s.visible = false;
        s.sample = None;
        s.side = None;
    }
    overlay.set_picker_visible(false);
}

fn bitmap_to_image(bitmap: &picker::MagnifierBitmap) -> slint::Image {
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &bitmap.rgba,
        bitmap.width,
        bitmap.height,
    );
    slint::Image::from_rgba8(buffer)
}

/// 初始拖选阶段直接由逻辑选区换算最终物理矩形，只发布 Rust 算好的尺寸和位置。
fn update_live_size_label(overlay: &RegionOverlay, scale: f32, frozen_size: (u32, u32)) {
    if overlay.get_editing() {
        return;
    }
    let selection = Selection {
        x: overlay.get_sel_x(),
        y: overlay.get_sel_y(),
        width: overlay.get_sel_w(),
        height: overlay.get_sel_h(),
    };
    let Some(region) = selection.to_region(scale, frozen_size).ok() else {
        overlay.set_size_label_visible(false);
        return;
    };
    if selection.width <= 0.0 || selection.height <= 0.0 {
        overlay.set_size_label_visible(false);
        return;
    }
    let viewport = (frozen_size.0 as f32 / scale, frozen_size.1 as f32 / scale);
    let Some((x, y)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        None,
        8.0,
        8.0,
    ) else {
        overlay.set_size_label_visible(false);
        return;
    };
    overlay.set_size_label_text(format_physical_size(region).into());
    overlay.set_size_label_x(x);
    overlay.set_size_label_y(y);
    overlay.set_size_label_width(SIZE_LABEL_WIDTH);
    overlay.set_size_label_height(SIZE_LABEL_HEIGHT);
    overlay.set_size_label_visible(true);
}

/// 将草稿的生效快照（含未提交调整预览）发布给遮罩；Slint 不计算边界。
fn publish_draft_geometry(overlay: &RegionOverlay, draft: &RegionDraft) {
    let snapshot = draft.effective_snapshot();
    let scale = draft.scale_factor();
    let selection = snapshot.region.to_selection(scale);
    let viewport = visible_controls_viewport((draft.frozen().width, draft.frozen().height), scale);
    overlay.set_sel_x(selection.x);
    overlay.set_sel_y(selection.y);
    overlay.set_sel_w(selection.width);
    overlay.set_sel_h(selection.height);
    overlay.set_draft_physical_width(snapshot.region.width as f32);
    overlay.set_draft_physical_height(snapshot.region.height as f32);
    let toolbar = effective_toolbar_rect(overlay, selection, viewport);
    if let Some((lx, ly)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        Some(toolbar),
        8.0,
        8.0,
    ) {
        overlay.set_size_label_text(format_physical_size(snapshot.region).into());
        overlay.set_size_label_x(lx);
        overlay.set_size_label_y(ly);
        overlay.set_size_label_visible(true);
    } else {
        overlay.set_size_label_visible(false);
    }
    publish_toolbar_layout(overlay, toolbar, selection, viewport);
    overlay.set_can_undo(draft.can_undo());
    overlay.set_can_redo(draft.can_redo());
}

/// 未手动摆放时由选区重新自动定位；手动摆放后选区变化不回弹，只做工作区夹取。
fn effective_toolbar_rect(
    overlay: &RegionOverlay,
    selection: Selection,
    viewport: (f32, f32),
) -> ToolbarRect {
    let automatic = place_toolbar(
        selection,
        viewport,
        toolbar_size_for_viewport(viewport),
        8.0,
        8.0,
    );
    let manual = overlay
        .get_toolbar_manual()
        .then(|| (overlay.get_toolbar_x(), overlay.get_toolbar_y()));
    resolve_toolbar(automatic, manual, viewport, 8.0)
}

/// 悬浮工具栏及其附件共用一次布局发布：工具栏矩形与状态条纵向位置始终配套。
fn publish_toolbar_layout(
    overlay: &RegionOverlay,
    toolbar: ToolbarRect,
    selection: Selection,
    viewport: (f32, f32),
) {
    overlay.set_toolbar_x(toolbar.x);
    overlay.set_toolbar_y(toolbar.y);
    overlay.set_toolbar_width(toolbar.width);
    overlay.set_toolbar_height(toolbar.height);
    overlay.set_toolbar_compact(toolbar.width < TOOLBAR_WIDE_SIZE.0);
    overlay.set_draft_status_y(place_toolbar_status_y(toolbar, selection, viewport, 8.0));
}

/// 位图与其对应的物理 Region 必须原子发布；几何移动时旧位图保持原来的逻辑尺寸和位置。
fn publish_draft_preview(overlay: &RegionOverlay, frame: &Frame, region: Region) {
    // 全屏首帧在遮罩 show 前发布，窗口因子此时可能还是占位 1.0；帧自身保留抓屏 DPI，
    // 用它计算逻辑预览，首帧才不会按实际 DPI 再放大一次，标注后的重渲染也沿用同一规则。
    let shown = preview_logical_selection(frame, region);
    overlay.set_draft_preview_x(shown.x);
    overlay.set_draft_preview_y(shown.y);
    overlay.set_draft_preview_w(shown.width);
    overlay.set_draft_preview_h(shown.height);
    overlay.set_draft_preview(frame_to_image(frame));
}

/// 只读取原始冻结帧并生成小位图；不调用标注渲染，不触碰历史或交付状态。
fn update_picker_at(
    overlay: &RegionOverlay,
    draft_slot: &Arc<Mutex<Option<RegionDraft>>>,
    frozen_source: &Arc<Mutex<Option<Frame>>>,
    state: &Arc<Mutex<PickerUiState>>,
    pointer: (f32, f32),
) {
    if overlay.get_window_mode() || overlay.get_delivering() || overlay.get_has_text_anchor() {
        hide_picker(overlay, state);
        return;
    }
    let (drawing, hex, previous_side, frozen) = {
        let Ok(mut st) = state.lock() else {
            overlay.set_picker_visible(false);
            return;
        };
        if st.drawing {
            st.visible = false;
            st.sample = None;
            st.side = None;
            overlay.set_picker_visible(false);
            return;
        }
        let guard = draft_slot.lock().ok();
        let frozen = match guard.as_ref().and_then(|g| g.as_ref()) {
            Some(d) => Some(d.frozen_arc()),
            None => {
                if st.pre_draft.is_none() {
                    st.pre_draft = frozen_source
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|f| Arc::new(f.clone())));
                }
                st.pre_draft.clone()
            }
        };
        (st.drawing, st.hex, st.side, frozen)
    };
    let _ = drawing;
    let Some(frozen) = frozen else {
        hide_picker(overlay, state);
        return;
    };
    let scale = overlay.window().scale_factor();
    let Some(x) = logical_to_pixel_index(pointer.0, scale, frozen.width) else {
        hide_picker(overlay, state);
        return;
    };
    let Some(y) = logical_to_pixel_index(pointer.1, scale, frozen.height) else {
        hide_picker(overlay, state);
        return;
    };
    if overlay.get_editing()
        && let Ok(guard) = draft_slot.lock()
        && let Some(d) = guard.as_ref()
    {
        update_live_size_label_for_edit(overlay, d);
        if !d.is_adjusting_geometry() {
            let selection = d.effective_snapshot().region.to_selection(scale);
            let inside = pointer.0 >= selection.x
                && pointer.0 <= selection.x + selection.width
                && pointer.1 >= selection.y
                && pointer.1 <= selection.y + selection.height;
            if !inside {
                drop(guard);
                hide_picker(overlay, state);
                return;
            }
        }
    }
    let Some(sample) = picker::sample_pixel(&frozen, x, y) else {
        hide_picker(overlay, state);
        return;
    };
    let cell_px = picker::magnifier_cell_px(scale);
    let Some(bitmap) = picker::magnify(&frozen, (x, y), cell_px) else {
        hide_picker(overlay, state);
        return;
    };
    let grid = picker::magnifier_grid_logical(scale);
    let widget = (picker::MAGNIFIER_LOGICAL_SIDE.max(grid), grid + 48.0);
    let viewport = (frozen.width as f32 / scale, frozen.height as f32 / scale);
    let toolbar = if overlay.get_editing() {
        Some(LogicalRect {
            x: overlay.get_toolbar_x(),
            y: overlay.get_toolbar_y(),
            width: overlay.get_toolbar_width(),
            height: overlay.get_toolbar_height(),
        })
    } else {
        None
    };
    let sw = overlay.get_sel_w();
    let sh = overlay.get_sel_h();
    let selection = if sw > 0.0 && sh > 0.0 {
        Some(LogicalRect {
            x: overlay.get_sel_x(),
            y: overlay.get_sel_y(),
            width: sw,
            height: sh,
        })
    } else {
        None
    };
    let Some(placed) =
        picker::place_magnifier(pointer, viewport, widget, toolbar, selection, previous_side)
    else {
        hide_picker(overlay, state);
        return;
    };
    let format = if hex {
        ColorFormat::Hex
    } else {
        ColorFormat::Rgb
    };
    let readout = format.format(sample.color);
    let image = bitmap_to_image(&bitmap);
    overlay.set_picker_grid_side(grid);
    overlay.set_picker_width(widget.0);
    overlay.set_picker_height(widget.1);
    overlay.set_picker_x(placed.x);
    overlay.set_picker_y(placed.y);
    overlay.set_picker_image(image);
    overlay.set_picker_coordinate(format!("({}, {})", sample.x, sample.y).into());
    overlay.set_picker_color_text(readout.into());
    overlay.set_picker_swatch(slint::Color::from_rgb_u8(
        sample.color.r,
        sample.color.g,
        sample.color.b,
    ));
    overlay.set_picker_visible(true);
    if let Ok(mut st) = state.lock() {
        st.visible = true;
        st.sample = Some(sample);
        st.side = Some(placed.side);
    }
}

fn update_live_size_label_for_edit(overlay: &RegionOverlay, draft: &RegionDraft) {
    let snapshot = draft.effective_snapshot();
    let selection = snapshot.region.to_selection(draft.scale_factor());
    let viewport = visible_controls_viewport(
        (draft.frozen().width, draft.frozen().height),
        draft.scale_factor(),
    );
    let toolbar = effective_toolbar_rect(overlay, selection, viewport);
    overlay.set_draft_status_y(place_toolbar_status_y(toolbar, selection, viewport, 8.0));
    let Some((lx, ly)) = place_size_label(
        selection,
        viewport,
        (SIZE_LABEL_WIDTH, SIZE_LABEL_HEIGHT),
        Some(toolbar),
        8.0,
        8.0,
    ) else {
        overlay.set_size_label_visible(false);
        return;
    };
    overlay.set_size_label_text(format_physical_size(snapshot.region).into());
    overlay.set_size_label_x(lx);
    overlay.set_size_label_y(ly);
    overlay.set_size_label_visible(true);
}

/// 握把拖动期间只移动视图中的工具栏，不改草稿、选区、历史或标注；位置按工作区实时夹取。
fn drag_region_toolbar(
    overlay: &RegionOverlay,
    draft_slot: &Arc<Mutex<Option<RegionDraft>>>,
    drag: ToolbarDrag,
    pointer: (f32, f32),
) {
    let Ok(guard) = draft_slot.lock() else {
        return;
    };
    let Some(draft) = guard.as_ref() else {
        return;
    };
    let viewport = visible_controls_viewport(
        (draft.frozen().width, draft.frozen().height),
        draft.scale_factor(),
    );
    let size = (overlay.get_toolbar_width(), overlay.get_toolbar_height());
    let next = drag_toolbar_position(drag, pointer, size, viewport, 8.0);
    let previous = (overlay.get_toolbar_x(), overlay.get_toolbar_y());
    if (next.0 - previous.0).abs() > 0.001 || (next.1 - previous.1).abs() > 0.001 {
        overlay.set_toolbar_x(next.0);
        overlay.set_toolbar_y(next.1);
        overlay.set_toolbar_manual(true);
    }
    if overlay.get_toolbar_manual() {
        update_live_size_label_for_edit(overlay, draft);
    }
}

/// 区域编辑态的独占异步预览：提交、撤销、切工具、松手等使用，只发布当前世代结果。
fn request_draft_preview(
    weak_overlay: slint::Weak<RegionOverlay>,
    draft: Arc<Mutex<Option<RegionDraft>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
) {
    enqueue_draft_preview(weak_overlay, draft, queue, false);
}

/// 拖动中的实时预览：完成的帧立即发布，在途期间只把待处理替换为最新手势快照。
fn request_live_draft_preview(
    weak_overlay: slint::Weak<RegionOverlay>,
    draft: Arc<Mutex<Option<RegionDraft>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
) {
    enqueue_draft_preview(weak_overlay, draft, queue, true);
}

fn enqueue_draft_preview(
    weak_overlay: slint::Weak<RegionOverlay>,
    draft: Arc<Mutex<Option<RegionDraft>>>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
    live: bool,
) {
    let snapshot = {
        let Ok(guard) = draft.lock() else {
            if let Some(overlay) = weak_overlay.upgrade() {
                overlay.set_preview_pending(false);
            }
            return;
        };
        let Some(draft) = guard.as_ref() else {
            if let Some(overlay) = weak_overlay.upgrade() {
                overlay.set_preview_pending(false);
            }
            return;
        };
        (draft.frozen_arc(), draft.effective_snapshot())
    };
    let payload = DraftPreviewJob {
        weak_overlay,
        frozen: snapshot.0,
        snapshot: snapshot.1,
    };
    let started = match queue.lock() {
        Ok(mut scheduler) => {
            if live {
                scheduler.request_live(payload)
            } else {
                scheduler.request_exclusive(payload)
            }
        }
        Err(_) => None,
    };
    if let Some(job) = started {
        spawn_draft_preview(job, queue);
    }
}

fn spawn_draft_preview(
    job: capture_flow::PreviewJob<DraftPreviewJob>,
    queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
) {
    let generation = job.generation;
    let DraftPreviewJob {
        weak_overlay,
        frozen,
        snapshot,
    } = job.payload;
    thread::spawn(move || {
        let shown_region = snapshot.region;
        let result = annotate::render_in_region(&frozen, shown_region, &snapshot.annotations);
        let _ = slint::invoke_from_event_loop(move || {
            let (publish, next) = queue
                .lock()
                .map(|mut scheduler| scheduler.finish(generation))
                .unwrap_or((false, None));
            if publish && let Some(overlay) = weak_overlay.upgrade() {
                match result {
                    Ok(frame) => publish_draft_preview(&overlay, &frame, shown_region),
                    Err(err) => overlay.set_draft_status(format!("{err}").into()),
                }
                overlay.set_preview_pending(false);
            }
            if let Some(next) = next {
                spawn_draft_preview(next, Arc::clone(&queue));
            }
        });
    });
}

fn finish_region_delivery(
    app: &MainWindow,
    overlay: &RegionOverlay,
    latest: &LatestFrame,
    draft: &Arc<Mutex<Option<RegionDraft>>>,
    frame: Frame,
    message: String,
) {
    latest.set(frame);
    app.set_has_capture(true);
    overlay.set_delivering(false);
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
    let _ = overlay.hide();
    app.set_status(message.into());
}

/// 绑定区域截图编辑态的全部标注与交付动作；与独立标注窗口共享会话、渲染和导出函数。
#[allow(clippy::too_many_arguments)]
fn bind_region_editor(
    overlay: &Rc<RegionOverlay>,
    weak_app: slint::Weak<MainWindow>,
    latest: LatestFrame,
    draft: Arc<Mutex<Option<RegionDraft>>>,
    preview_queue: Arc<Mutex<capture_flow::PreviewQueue<DraftPreviewJob>>>,
    output_epoch: Arc<capture_flow::Epoch>,
    settings: Arc<Mutex<Settings>>,
    frozen_source: Arc<Mutex<Option<Frame>>>,
    allow_picker: bool,
) {
    let picker_state = Arc::new(Mutex::new(PickerUiState::default()));
    // 悬浮工作台当前这一次按下到松开的自由画笔原始轨迹（底图物理像素）。
    let overlay_freehand_points: Rc<RefCell<Vec<annotate::Point>>> =
        Rc::new(RefCell::new(Vec::new()));
    // 抓取状态只属于当前遮罩会话；按下、移动、松手都从同一抓取偏移换算，不进入草稿历史。
    let toolbar_drag: Rc<Cell<Option<ToolbarDrag>>> = Rc::new(Cell::new(None));
    {
        let weak = overlay.as_weak();
        let drag_state = Rc::clone(&toolbar_drag);
        overlay.on_toolbar_drag_started(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_has_text_anchor() || overlay.get_delivering() {
                drag_state.set(None);
                return;
            }
            drag_state.set(Some(ToolbarDrag::begin(
                (overlay.get_toolbar_x(), overlay.get_toolbar_y()),
                (x, y),
            )));
        });
    }
    for finish in [false, true] {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let state = Arc::clone(&picker_state);
        let drag_state = Rc::clone(&toolbar_drag);
        let handler = move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                drag_state.set(None);
                return;
            };
            let Some(drag) = drag_state.get() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_has_text_anchor() || overlay.get_delivering() {
                drag_state.set(None);
                return;
            }
            drag_region_toolbar(&overlay, &draft_ui, drag, (x, y));
            hide_picker(&overlay, &state);
            if finish {
                drag_state.set(None);
            }
        };
        if finish {
            overlay.on_toolbar_drag_ended(handler);
        } else {
            overlay.on_toolbar_drag_moved(handler);
        }
    }
    {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_pointer_hover(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_resizing() {
                overlay.set_hovered_handle(-1);
            }
            if !allow_picker {
                return;
            }
            if !overlay.get_editing() && !overlay.get_window_mode() {
                let dims = frozen_ui
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|f| (f.width, f.height)));
                if let Some(dims) = dims {
                    update_live_size_label(&overlay, overlay.window().scale_factor(), dims);
                }
            }
            update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
        });
    }
    {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_hover(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let handle = draft_ui
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref()
                        .map(|d| for_resize_hover(d, (x, y), overlay.window().scale_factor()))
                })
                .flatten();
            overlay.set_hovered_handle(handle.map(resize_handle_to_index).unwrap_or(-1));
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_resize_pressed(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_delivering() || overlay.get_has_text_anchor() {
                return;
            }
            let started = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let Some(handle) = for_resize_hover(draft, (x, y), overlay.window().scale_factor())
                else {
                    return;
                };
                if draft.begin_resize(handle) {
                    draft.clear_selection();
                    draft.set_text_anchor(None);
                    overlay.set_hovered_handle(resize_handle_to_index(handle));
                    true
                } else {
                    false
                }
            };
            if started {
                overlay.set_resizing(true);
                overlay.set_preview_pending(false);
                overlay.set_draft_status("拖动调整选区；Esc 取消本次调整".into());
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_dragged(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_resizing() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                if draft.update_resize((x, y), viewport, (1, 1)).is_none() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                overlay.set_hovered_handle(
                    draft
                        .resize_handle()
                        .map(resize_handle_to_index)
                        .unwrap_or(-1),
                );
                true
            };
            if changed {
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            }
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_released(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let outcome = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_resizing() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                draft.update_resize((x, y), viewport, (1, 1));
                let changed = draft.commit_resize();
                publish_draft_geometry(&overlay, draft);
                changed
            };
            overlay.set_resizing(false);
            overlay.set_hovered_handle(-1);
            overlay.set_draft_status(if outcome {
                "已调整选区".into()
            } else {
                "选区尺寸未改变".into()
            });
            request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let state = Arc::clone(&picker_state);
        overlay.on_resize_cancelled(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let cancelled = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.cancel_resize() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                true
            };
            if cancelled {
                overlay.set_resizing(false);
                overlay.set_hovered_handle(-1);
                overlay.set_draft_status("已取消本次选区调整".into());
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
                hide_picker(&overlay, &state);
            }
        });
    }
    {
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_pressed(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_editing() || overlay.get_delivering() || overlay.get_has_text_anchor() {
                return;
            }
            let started = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if draft.begin_move((x, y)) {
                    draft.clear_selection();
                    draft.set_text_anchor(None);
                    true
                } else {
                    false
                }
            };
            if started {
                overlay.set_moving_region(true);
                overlay.set_preview_pending(false);
                overlay.set_draft_status("拖动移动选区；Esc 取消本次移动".into());
                if let Ok(mut st) = state.lock() {
                    st.drawing = false;
                }
                if allow_picker {
                    update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
                }
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_dragged(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_moving() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                if draft.update_move((x, y), viewport).is_none() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                true
            };
            if changed {
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            }
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let frozen_ui = Arc::clone(&frozen_source);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_released(move |x, y| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let outcome = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.is_moving() {
                    return;
                }
                let viewport = (draft.frozen().width, draft.frozen().height);
                draft.update_move((x, y), viewport);
                let changed = draft.commit_move();
                publish_draft_geometry(&overlay, draft);
                changed
            };
            overlay.set_moving_region(false);
            overlay.set_draft_status(if outcome {
                "已移动选区".into()
            } else {
                "选区位置未改变".into()
            });
            request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
            if allow_picker {
                update_picker_at(&overlay, &draft_ui, &frozen_ui, &state, (x, y));
            }
        });
        let weak = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let state = Arc::clone(&picker_state);
        overlay.on_region_move_cancelled(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            let cancelled = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if !draft.cancel_move() {
                    return;
                }
                publish_draft_geometry(&overlay, draft);
                true
            };
            if cancelled {
                overlay.set_moving_region(false);
                overlay.set_hovered_handle(-1);
                overlay.set_draft_status("已取消本次选区移动".into());
                request_draft_preview(weak.clone(), Arc::clone(&draft_ui), Arc::clone(&epoch));
                hide_picker(&overlay, &state);
            }
        });
    }
    {
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_shift_toggle(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_picker_visible() {
                return;
            }
            let Ok(mut st) = state.lock() else {
                return;
            };
            if !st.visible {
                return;
            }
            st.hex = !st.hex;
            if let Some(sample) = st.sample {
                let format = if st.hex {
                    ColorFormat::Hex
                } else {
                    ColorFormat::Rgb
                };
                overlay.set_picker_color_text(format.format(sample.color).into());
            }
        });
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_drawing(move |drawing| {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if drawing {
                hide_picker(&overlay, &state);
            }
            if let Ok(mut st) = state.lock() {
                st.drawing = drawing;
            }
        });
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_left_canvas(move || {
            if let Some(overlay) = weak.upgrade() {
                hide_picker(&overlay, &state);
            }
        });
        let weak = overlay.as_weak();
        let state = Arc::clone(&picker_state);
        overlay.on_picker_copy(move || {
            let Some(overlay) = weak.upgrade() else {
                return;
            };
            if !overlay.get_picker_visible() {
                return;
            }
            let payload = {
                let Ok(st) = state.lock() else {
                    return;
                };
                if !st.visible {
                    return;
                }
                let Some(sample) = st.sample else {
                    return;
                };
                Some(
                    if st.hex {
                        ColorFormat::Hex
                    } else {
                        ColorFormat::Rgb
                    }
                    .format(sample.color),
                )
            };
            let Some(value) = payload else {
                return;
            };
            match litecapper::export::clipboard::copy_text(&value) {
                Ok(()) => overlay.set_draft_status(format!("已复制颜色 {value}").into()),
                Err(err) => overlay.set_draft_status(format!("复制颜色失败：{err}").into()),
            }
        });
    }

    /// 只沿当前草稿物理边界做手柄命中，UI 不自行判断八个方向。
    fn for_resize_hover(
        draft: &RegionDraft,
        pointer: (f32, f32),
        scale: f32,
    ) -> Option<ResizeHandle> {
        hit_test_resize_handle(draft.region(), pointer, scale, 12.0)
    }

    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let preview_epoch_ui = Arc::clone(&preview_queue);
        overlay.on_annotation_tool_changed(move |index| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if overlay.get_moving_region() || overlay.get_has_text_anchor() {
                return;
            }
            if index == REGION_MOVE_TOOL {
                let had_preview = {
                    let Ok(mut guard) = draft_ui.lock() else {
                        return;
                    };
                    let Some(draft) = guard.as_mut() else {
                        return;
                    };
                    let had_preview = draft.session().drag_preview().is_some();
                    draft.clear_selection();
                    draft.set_text_anchor(None);
                    had_preview
                };
                overlay.set_active_tool(index);
                overlay.set_preview_pending(false);
                clear_draft_selection(&overlay);
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
                overlay.set_draft_status("当前工具：移动选区，在选区内按住拖动".into());
                if had_preview {
                    request_draft_preview(
                        weak_overlay.clone(),
                        Arc::clone(&draft_ui),
                        Arc::clone(&preview_epoch_ui),
                    );
                }
                return;
            }
            let Some(tool) = annotate::ToolKind::from_index(index) else {
                return;
            };
            let had_preview = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let had_preview = draft.session().drag_preview().is_some();
                draft.set_tool(tool);
                had_preview
            };
            overlay.set_active_tool(index);
            overlay.set_preview_pending(false);
            clear_draft_selection(&overlay);
            if tool != annotate::ToolKind::Text {
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
            }
            overlay.set_draft_status(format!("当前工具：{}", tool.name()).into());
            if had_preview {
                // 拖动中途切换工具：丢弃未提交的压暗预览，重绘已提交内容。
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&preview_epoch_ui),
                );
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_color_changed(move |index| {
            let Some(color) = annotate::palette_color(index) else {
                return;
            };
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
            {
                draft.set_color(color);
                overlay.set_color_index(index);
                overlay.set_annotation_color(slint_color(color));
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_size_changed(move |index| {
            let Some(size) = annotate::SizeLevel::from_index(index) else {
                return;
            };
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
            {
                draft.set_size(size);
                overlay.set_size_index(index);
                overlay.set_annotation_stroke_width(size.stroke_width());
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_arrow_style_changed(move |index| {
            let Some(arrow_style) = annotate::ArrowStyle::from_index(index) else {
                return;
            };
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
            {
                draft.set_arrow_style(arrow_style);
                overlay.set_arrow_style_index(index);
            }
        });
    }
    // ---- 聚光灯拖动中预览：与独立标注窗口共用会话候选和正式渲染，松手才记历史 ----
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_drag_updated(move |x1, y1, x2, y2, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let view_size = (view_w, view_h);
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if draft.is_adjusting_geometry() {
                    draft.clear_drag_preview();
                    false
                } else {
                    let image_size = draft.session().base_size();
                    match annotate::view_to_image((x1, y1), view_size, scale, image_size) {
                        Some(start) => {
                            let end = annotate::view_to_image_clamped(
                                (x2, y2),
                                view_size,
                                scale,
                                image_size,
                            )
                            .unwrap_or(start);
                            draft.set_drag_preview(start, end)
                        }
                        None => {
                            let had_preview = draft.session().drag_preview().is_some();
                            draft.clear_drag_preview();
                            had_preview
                        }
                    }
                }
            };
            if changed {
                // 拖动中每个完成帧都及时显示，只把尚未开始渲染的旧手势替换为最新。
                request_live_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_drag_finished(move |x1, y1, x2, y2, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let added = {
                let Ok(mut guard) = draft_ui.lock() else {
                    overlay.set_preview_pending(false);
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    overlay.set_preview_pending(false);
                    return;
                };
                let image_size = draft.session().base_size();
                let Some(start) =
                    annotate::view_to_image((x1, y1), (view_w, view_h), scale, image_size)
                else {
                    draft.clear_drag_preview();
                    overlay.set_draft_status("请在截图范围内开始拖动".into());
                    drop(guard);
                    request_draft_preview(
                        weak_overlay.clone(),
                        Arc::clone(&draft_ui),
                        Arc::clone(&epoch),
                    );
                    return;
                };
                let end =
                    annotate::view_to_image_clamped((x2, y2), (view_w, view_h), scale, image_size)
                        .unwrap_or(start);
                if draft.is_adjusting_geometry() {
                    draft.clear_drag_preview();
                    overlay.set_preview_pending(false);
                    return;
                }
                let added = draft.add_drag(start, end);
                overlay.set_can_undo(draft.can_undo());
                overlay.set_can_redo(draft.can_redo());
                if !added {
                    drop(guard);
                    overlay.set_draft_status("拖动范围太小，未添加标注".into());
                    // 松手前可能已经压暗；丢弃候选后重绘已提交内容，避免残留。
                    request_draft_preview(
                        weak_overlay.clone(),
                        Arc::clone(&draft_ui),
                        Arc::clone(&epoch),
                    );
                    return;
                }
                true
            };
            if added {
                clear_draft_selection(&overlay);
                overlay.set_draft_status("已添加标注".into());
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }
    // ---- 自由画笔（ROADMAP #22）：悬浮工作台同样累积轨迹，松开一次提交并记一步历史 ----
    {
        let weak_overlay = overlay.as_weak();
        let raw_points = Rc::clone(&overlay_freehand_points);
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_freehand_started(move |x, y, view_w, view_h| {
            let mut buffer = raw_points.borrow_mut();
            buffer.clear();
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let Ok(guard) = draft_ui.lock() else {
                return;
            };
            let Some(draft) = guard.as_ref() else {
                return;
            };
            if let Some(point) = annotate::view_to_image(
                (x, y),
                (view_w, view_h),
                scale,
                draft.session().base_size(),
            ) {
                buffer.push(point);
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let raw_points = Rc::clone(&overlay_freehand_points);
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_freehand_moved(move |x, y, view_w, view_h| {
            let mut buffer = raw_points.borrow_mut();
            if buffer.is_empty() {
                return;
            }
            let Some(overlay) = weak_overlay.upgrade() else {
                buffer.clear();
                return;
            };
            let scale = overlay.window().scale_factor();
            let Ok(guard) = draft_ui.lock() else {
                buffer.clear();
                return;
            };
            let Some(draft) = guard.as_ref() else {
                buffer.clear();
                return;
            };
            if let Some(point) = annotate::view_to_image_clamped(
                (x, y),
                (view_w, view_h),
                scale,
                draft.session().base_size(),
            ) {
                buffer.push(point);
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let raw_points = Rc::clone(&overlay_freehand_points);
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_freehand_finished(move |x, y, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                raw_points.borrow_mut().clear();
                return;
            };
            let scale = overlay.window().scale_factor();
            let view_size = (view_w, view_h);
            let added = {
                let Ok(mut guard) = draft_ui.lock() else {
                    raw_points.borrow_mut().clear();
                    overlay.set_preview_pending(false);
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    raw_points.borrow_mut().clear();
                    overlay.set_preview_pending(false);
                    return;
                };
                let image_size = draft.session().base_size();
                let mut buffer = raw_points.borrow_mut();
                if buffer.is_empty() {
                    drop(buffer);
                    overlay.set_preview_pending(false);
                    overlay.set_draft_status("请在截图范围内开始拖动".into());
                    return;
                }
                if let Some(point) =
                    annotate::view_to_image_clamped((x, y), view_size, scale, image_size)
                {
                    buffer.push(point);
                }
                let points = std::mem::take(&mut *buffer);
                drop(buffer);
                if draft.is_adjusting_geometry() {
                    overlay.set_preview_pending(false);
                    return;
                }
                if !draft.add_freehand(&points) {
                    overlay.set_preview_pending(false);
                    overlay.set_draft_status("笔画太短，未添加标注".into());
                    return;
                }
                overlay.set_can_undo(draft.can_undo());
                overlay.set_can_redo(draft.can_redo());
                true
            };
            if added {
                clear_draft_selection(&overlay);
                overlay.set_draft_status("已添加标注".into());
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_text_anchor_chosen(move |x, y, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let Ok(mut guard) = draft_ui.lock() else {
                return;
            };
            let Some(draft) = guard.as_mut() else {
                return;
            };
            let image_size = draft.session().base_size();
            match annotate::view_to_image((x, y), (view_w, view_h), scale, image_size) {
                Some(point) => {
                    draft.set_text_anchor(Some(point));
                    overlay.set_draft_status("文字输入：Enter 提交，Esc 取消".into());
                }
                None => {
                    draft.set_text_anchor(None);
                    overlay.set_has_text_anchor(false);
                    overlay.set_draft_status("请在截图范围内点击定位文字".into());
                }
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_text_submitted(move |text| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let content = text.to_string();
            if content.trim().is_empty() {
                overlay.set_draft_status("请输入文字内容".into());
                return;
            }
            let added = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                if draft.text_anchor().is_none() {
                    overlay.set_draft_status("请先在截图范围内点击文字位置".into());
                    return;
                }
                let added = draft.add_text(&content);
                overlay.set_can_undo(draft.can_undo());
                overlay.set_can_redo(draft.can_redo());
                added
            };
            if added {
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
                clear_draft_selection(&overlay);
                overlay.set_draft_status("已添加文字标注".into());
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            } else {
                overlay.set_draft_status("文字标注未添加".into());
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_text_cancelled(move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if let Ok(mut guard) = draft_ui.lock()
                && let Some(draft) = guard.as_mut()
            {
                draft.set_text_anchor(None);
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
                overlay.set_draft_status("已取消文字输入".into());
            }
        });
    }
    for is_undo in [true, false] {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        let handler = move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let changed = if is_undo { draft.undo() } else { draft.redo() };
                if changed {
                    publish_draft_geometry(&overlay, draft);
                }
                changed
            };
            if changed {
                clear_draft_selection(&overlay);
                overlay.set_has_text_anchor(false);
                overlay.set_text_input("".into());
                overlay.set_draft_status(
                    if is_undo {
                        "已撤销一步"
                    } else {
                        "已重做一步"
                    }
                    .into(),
                );
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        };
        if is_undo {
            overlay.on_annotation_undo(handler);
        } else {
            overlay.on_annotation_redo(handler);
        }
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_number_chosen(move |x, y, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let added = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let image_size = draft.session().base_size();
                let Some(point) =
                    annotate::view_to_image((x, y), (view_w, view_h), scale, image_size)
                else {
                    overlay.set_draft_status("请在截图范围内点击".into());
                    return;
                };
                let added = draft.add_number(point);
                overlay.set_can_undo(draft.can_undo());
                overlay.set_can_redo(draft.can_redo());
                added
            };
            if added {
                clear_draft_selection(&overlay);
                overlay.set_draft_status("已添加序号标注".into());
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        overlay.on_annotation_select_chosen(move |x, y, view_w, view_h| {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let bounds = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let image_size = draft.session().base_size();
                match annotate::view_to_image((x, y), (view_w, view_h), scale, image_size) {
                    Some(point) => {
                        draft.select_at(point);
                        draft.selected_bounds()
                    }
                    None => {
                        draft.clear_selection();
                        None
                    }
                }
            };
            match bounds {
                Some((bx, by, bw, bh)) => {
                    overlay.set_has_draft_selection(true);
                    overlay.set_draft_selection_x(bx);
                    overlay.set_draft_selection_y(by);
                    overlay.set_draft_selection_w(bw);
                    overlay.set_draft_selection_h(bh);
                    overlay.set_draft_status("已选中标注：按 Delete 删除，按 Esc 放弃截图".into());
                }
                None => {
                    clear_draft_selection(&overlay);
                    overlay.set_draft_status("未选中标注".into());
                }
            }
        });
    }
    {
        let weak_overlay = overlay.as_weak();
        let draft_ui = Arc::clone(&draft);
        let epoch = Arc::clone(&preview_queue);
        overlay.on_annotation_delete_selected(move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            let changed = {
                let Ok(mut guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_mut() else {
                    return;
                };
                let changed = draft.delete_selected();
                if changed {
                    overlay.set_can_undo(draft.can_undo());
                    overlay.set_can_redo(draft.can_redo());
                }
                changed
            };
            if changed {
                clear_draft_selection(&overlay);
                overlay.set_draft_status("已删除选中标注".into());
                request_draft_preview(
                    weak_overlay.clone(),
                    Arc::clone(&draft_ui),
                    Arc::clone(&epoch),
                );
            }
        });
    }

    // 复制、保存、贴图都是交付动作：成功才更新最近截图并关闭遮罩，失败保留现场。
    for delivery in 0..3 {
        let weak_overlay = overlay.as_weak();
        let weak_app_ui = weak_app.clone();
        let latest_ui = latest.clone();
        let draft_ui = Arc::clone(&draft);
        let output_epoch_ui = Arc::clone(&output_epoch);
        let settings_ui = Arc::clone(&settings);
        let handler = move || {
            let Some(overlay) = weak_overlay.upgrade() else {
                return;
            };
            if overlay.get_delivering() {
                return;
            }
            let snapshot = {
                let Ok(guard) = draft_ui.lock() else {
                    return;
                };
                let Some(draft) = guard.as_ref() else {
                    return;
                };
                if draft.is_adjusting_geometry() {
                    return;
                }
                (draft.frozen_arc(), draft.snapshot())
            };
            let save_options = settings_ui
                .lock()
                .map(|settings| settings.export_options())
                .unwrap_or_default();
            overlay.set_delivering(true);
            overlay.set_picker_visible(false);
            overlay.set_draft_status(
                match delivery {
                    0 => "复制中…",
                    1 => "保存中…",
                    _ => "贴图中…",
                }
                .into(),
            );
            let request = output_epoch_ui.begin();
            let weak_overlay_thread = weak_overlay.clone();
            let weak_app_thread = weak_app_ui.clone();
            let latest_thread = latest_ui.clone();
            let draft_thread = Arc::clone(&draft_ui);
            let epoch_thread = Arc::clone(&output_epoch_ui);
            thread::spawn(move || {
                let rendered = annotate::render_in_region(
                    &snapshot.0,
                    snapshot.1.region,
                    &snapshot.1.annotations,
                );
                let _ = slint::invoke_from_event_loop(move || {
                    if !epoch_thread.is_current(request) {
                        return;
                    }
                    let (Some(app), Some(overlay)) =
                        (weak_app_thread.upgrade(), weak_overlay_thread.upgrade())
                    else {
                        return;
                    };
                    let frame = match rendered {
                        Ok(frame) => frame,
                        Err(err) => {
                            overlay.set_delivering(false);
                            overlay.set_draft_status(format!("{err}").into());
                            return;
                        }
                    };
                    match delivery {
                        0 => match litecapper::export::copy_only(frame.clone()) {
                            Ok(outcome) => finish_region_delivery(
                                &app,
                                &overlay,
                                &latest_thread,
                                &draft_thread,
                                frame,
                                format!("已复制到剪贴板：{}", outcome.detail),
                            ),
                            Err(err) => {
                                overlay.set_delivering(false);
                                overlay.set_draft_status(format!("复制失败：{err}").into());
                            }
                        },
                        1 => {
                            match litecapper::export::save_png_only(frame.clone(), &save_options) {
                                Ok(outcome) => finish_region_delivery(
                                    &app,
                                    &overlay,
                                    &latest_thread,
                                    &draft_thread,
                                    frame,
                                    format!("已保存 PNG：{}", outcome.detail),
                                ),
                                Err(err) => {
                                    overlay.set_delivering(false);
                                    overlay.set_draft_status(format!("保存失败：{err}").into());
                                }
                            }
                        }
                        _ => match open_pin_window(frame.clone()) {
                            Ok(_) => finish_region_delivery(
                                &app,
                                &overlay,
                                &latest_thread,
                                &draft_thread,
                                frame,
                                "已贴图区域截图".into(),
                            ),
                            Err(err) => {
                                overlay.set_delivering(false);
                                overlay.set_draft_status(format!("贴图失败：{err}").into());
                            }
                        },
                    }
                });
            });
        };
        match delivery {
            0 => overlay.on_annotation_copy_requested(handler),
            1 => overlay.on_annotation_save_requested(handler),
            _ => overlay.on_annotation_pin_requested(handler),
        }
    }
}

/// 把导出汇总拼成一行 status；部分失败保留两个目标各自的文案。
fn format_status(report: ExportReport) -> String {
    let png = match report.png {
        Ok(outcome) => format!("已保存 PNG：{}", outcome.detail),
        Err(err) => format!("PNG 失败：{err}"),
    };
    let clipboard = match report.clipboard {
        Some(Ok(outcome)) => format!("已复制到剪贴板：{}", outcome.detail),
        Some(Err(err)) => format!("剪贴板失败：{err}"),
        None => "未复制到剪贴板（已在设置中关闭）".to_string(),
    };
    format!("导出完成 — {png}；{clipboard}")
}

#[cfg(windows)]
fn make_backend() -> XcapBackend {
    XcapBackend
}

#[cfg(not(windows))]
fn make_backend() -> UnsupportedBackend {
    UnsupportedBackend
}
