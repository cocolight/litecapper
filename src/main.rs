// litecapper 入口：只做窗口创建与 UI 回调接线，业务逻辑在 lib 暴露的模块里。
// 运行: cargo run
slint::include_modules!();

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use slint::ComponentHandle;

use litecapper::annotate;
use litecapper::app::about;
use litecapper::app::annotate_flow::AnnotationSession;
use litecapper::app::capture_flow::{self, RegionAction};
use litecapper::app::pin_flow::{PinError, PinId, PinManager};
use litecapper::app::scroll_flow::{self, LongCaptureError, LongCaptureOptions, ScrollDriver};
use litecapper::capture::{CaptureBackend, Frame, WindowInfo};

use litecapper::capture::{hit_test_logical, window_region};
use litecapper::export::{ExportReport, LatestFrame};
use litecapper::pin::initial_window_position;
use litecapper::platform::{self, HotkeySpec, KeyRecord, PlatformEvent, ScrollInput};
use litecapper::region::Selection;
use litecapper::settings::{self, Settings};

#[cfg(not(windows))]
use litecapper::capture::UnsupportedBackend;
#[cfg(windows)]
use litecapper::capture::XcapBackend;

/// 选区确认后的用途：普通区域截图、窗口截图或长截图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OverlayMode {
    Region,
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
    // 标注会话与预览渲染代次：预览渲染在工作线程执行，过期结果丢弃。
    let annotation_session: Arc<Mutex<Option<AnnotationSession>>> = Arc::new(Mutex::new(None));
    let annotation_epoch = Arc::new(capture_flow::Epoch::default());
    let editor_export_epoch = Arc::new(capture_flow::Epoch::default());

    // ---- 全屏截图（ROADMAP #2）----
    {
        let weak = app.as_weak();
        let epoch_ui = Arc::clone(&epoch);
        let latest_ui = latest.clone();
        app.on_capture(move || {
            if let Some(app) = weak.upgrade() {
                app.set_status("截图中…".into());
            }

            let request = epoch_ui.begin();
            let weak = weak.clone();
            let epoch_thread = Arc::clone(&epoch_ui);
            let latest_thread = latest_ui.clone();

            thread::spawn(move || {
                let backend = make_backend();
                let result = capture_flow::capture(&backend, request);
                let _ = slint::invoke_from_event_loop(move || {
                    // 过期结果直接丢弃（ADR-0003）：只响应最新一次点击。
                    if !epoch_thread.is_current(result.request) {
                        return;
                    }
                    if let Some(app) = weak.upgrade() {
                        let status = match result.outcome {
                            Ok(frame) => {
                                let size = (frame.width, frame.height);
                                latest_thread.set(frame);
                                format!("截图就绪：{}×{} 物理像素", size.0, size.1)
                            }
                            Err(err) => format!("{err}"),
                        };
                        app.set_status(status.into());
                    }
                });
            });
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
            let session = AnnotationSession::open(frame);
            let base_preview = session.base().clone();
            match session_ui.lock() {
                Ok(mut slot) => *slot = Some(session),
                Err(_) => {
                    app.set_status("截图状态异常，请重试".into());
                    return;
                }
            }
            editor.set_preview(frame_to_image(&base_preview));
            editor.set_image_physical_width(base_preview.width as f32);
            editor.set_image_physical_height(base_preview.height as f32);
            editor.set_annotation_stroke_width(annotate::DEFAULT_STROKE_WIDTH);
            editor.set_active_tool(0);
            editor.set_can_undo(false);
            editor.set_can_redo(false);
            clear_editor_selection(&editor);
            editor.set_has_text_anchor(false);
            editor.set_text_input("".into());
            editor.set_preview_pending(false);
            editor.set_status("标注：选择工具后在画布上拖动或点击".into());
            editor.show().expect("显示标注窗口失败");
            editor.set_display_scale(editor.window().scale_factor());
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
        editor.on_tool_changed(move |index| {
            let Some(tool) = annotate::ToolKind::from_index(index) else {
                return;
            };
            let mut guard = match session_ui.lock() {
                Ok(guard) => guard,
                Err(_) => return,
            };
            if let Some(session) = guard.as_mut() {
                session.set_tool(tool);
            }
            if let Some(editor) = weak_editor.upgrade() {
                editor.set_active_tool(index);
                editor.set_preview_pending(false);
                clear_editor_selection(&editor);
                if tool != annotate::ToolKind::Text {
                    editor.set_has_text_anchor(false);
                }
                editor.set_status(format!("当前工具：{}", tool.name()).into());
            }
        });
    }

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_epoch);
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
                    editor.set_preview_pending(false);
                    editor.set_status("请在截图范围内开始拖动".into());
                    return;
                };
                let end = annotate::view_to_image_clamped((x2, y2), view_size, scale, image_size)
                    .unwrap_or(start);
                if !session.add_drag(start, end) {
                    editor.set_preview_pending(false);
                    editor.set_status("拖动范围太小，未添加标注".into());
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
                    editor.set_status("已定位文字位置：在工具栏输入文字后点「添加文字」".into());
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
        let epoch_ui = Arc::clone(&annotation_epoch);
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
        let epoch_ui = Arc::clone(&annotation_epoch);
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
        let epoch_ui = Arc::clone(&annotation_epoch);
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
        let epoch_ui = Arc::clone(&annotation_epoch);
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
                    editor.set_status("已选中标注，点「删除选中」移除".into());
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
        let epoch_ui = Arc::clone(&annotation_epoch);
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
        editor.on_pin_requested(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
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
            let weak_editor_thread = weak_editor.clone();
            thread::spawn(move || {
                let result = annotate::render(&snapshot.0, &snapshot.1);
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(editor) = weak_editor_thread.upgrade() else {
                        return;
                    };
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

    {
        let weak_editor = editor.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let export_epoch = Arc::clone(&editor_export_epoch);
        let settings_ui = Arc::clone(&current_settings);
        editor.on_export_image(move || {
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            let snapshot = {
                let Ok(guard) = session_ui.lock() else {
                    return;
                };
                let Some(session) = guard.as_ref() else {
                    return;
                };
                (session.base().clone(), session.annotations().to_vec())
            };
            let export_options = settings_ui
                .lock()
                .map(|settings| settings.export_options())
                .unwrap_or_default();
            editor.set_status("导出中…".into());
            let request = export_epoch.begin();
            let weak_editor_thread = weak_editor.clone();
            let epoch_thread = Arc::clone(&export_epoch);
            thread::spawn(move || {
                // 标注合成、PNG 编码与剪贴板写入都在工作线程执行。
                let message = match annotate::render(&snapshot.0, &snapshot.1) {
                    Ok(frame) => {
                        format_status(litecapper::export::export_both(frame, &export_options))
                    }
                    Err(err) => format!("{err}"),
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if !epoch_thread.is_current(request) {
                        return;
                    }
                    if let Some(editor) = weak_editor_thread.upgrade() {
                        editor.set_status(message.into());
                    }
                });
            });
        });
    }

    {
        let weak_editor = editor.as_weak();
        let weak_app = app.as_weak();
        let session_ui = Arc::clone(&annotation_session);
        let epoch_ui = Arc::clone(&annotation_epoch);
        editor.on_close_requested(move || {
            epoch_ui.begin();
            if let Some(editor) = weak_editor.upgrade() {
                editor.hide().expect("隐藏标注窗口失败");
                editor.set_preview(slint::Image::default());
                editor.set_preview_pending(false);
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
                about_window.show().expect("显示关于窗口失败");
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
                    "当前平台不支持全局快捷键、开机自启与文件夹选择框，其余设置可正常保存"
                        .to_string()
                }
                .into(),
            );
            sw.show().expect("显示设置窗口失败");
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
    let platform_result = platform::Platform::start(
        move |event| {
            let weak_app = weak_app_platform.clone();
            let epoch = Arc::clone(&epoch_platform);
            let latest = latest_platform.clone();
            let frozen = Arc::clone(&frozen_platform);
            let mode = Arc::clone(&mode_platform);
            let settings = Arc::clone(&settings_platform);
            let _ = slint::invoke_from_event_loop(move || match event {
                PlatformEvent::ShowWindow => {
                    if let Some(app) = weak_app.upgrade() {
                        show_main_window_front(&app);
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

/// 新建并显示选区遮罩，绑定本次选区的确认/取消回调。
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

    let frame_origin = (frame.origin_x, frame.origin_y);
    let frame_size = (frame.width, frame.height);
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
        let epoch_cb = Arc::clone(&epoch);
        let latest_cb = latest.clone();
        let frozen_cb = Arc::clone(&frozen);
        let candidates = Rc::clone(&window_candidates);
        overlay.on_window_clicked(move |x, y| {
            let (Some(app), Some(overlay)) = (weak_app_cb.upgrade(), weak_overlay.upgrade()) else {
                return;
            };
            let scale = overlay.window().scale_factor();
            let Some(idx) = hit_test_logical(&candidates, frame_origin, (x, y), scale) else {
                // 未命中窗口：保持遮罩与冻结帧，等待重新点击或 Esc 取消。
                return;
            };
            let Some(region) = window_region(frame_origin, frame_size, &candidates[idx]) else {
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
                app.set_status("窗口截图已失效，请重新点击截图".into());
                return;
            };

            let request = epoch_cb.begin();
            overlay.hide().expect("隐藏选区遮罩失败");
            let status = match capture_flow::capture_region(
                &frozen_frame,
                request,
                RegionAction::Confirm,
                region,
            ) {
                capture_flow::RegionOutcome::Captured { result, .. } => match result.outcome {
                    Ok(frame) => {
                        let size = (frame.width, frame.height);
                        latest_cb.set(frame);
                        format!(
                            "窗口截图就绪：{}×{} 物理像素（{}）",
                            size.0,
                            size.1,
                            candidates[idx].display_name()
                        )
                    }
                    Err(err) => format!("{err}"),
                },
                capture_flow::RegionOutcome::Cancelled => "已取消窗口截图".into(),
            };
            app.set_status(status.into());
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
            }
            overlay.hide().expect("隐藏选区遮罩失败");

            let request = epoch_cb.begin();
            if mode == OverlayMode::Long {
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

                    let message = match outcome {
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
                            Some(format!(
                                "长截图完成：{}×{} 物理像素（{} 帧）{suffix} — {}",
                                size.0,
                                size.1,
                                result.frame_count,
                                format_status(report)
                            ))
                        }
                        Err(LongCaptureError::Cancelled) => None,
                        Err(err) => Some(format!("{err}")),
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
                        }
                    });
                });
                return;
            }

            let outcome =
                capture_flow::capture_region(&frozen_frame, request, RegionAction::Confirm, region);
            match outcome {
                capture_flow::RegionOutcome::Cancelled => {
                    app.set_status("已取消区域截图".into());
                }
                capture_flow::RegionOutcome::Captured { region, result } => {
                    let status = match result.outcome {
                        Ok(frame) => {
                            let size = (frame.width, frame.height);
                            latest_cb.set(frame);
                            format!(
                                "区域截图就绪：{}×{} 物理像素（选区 {}×{}）",
                                size.0, size.1, region.width, region.height
                            )
                        }
                        Err(err) => format!("{err}"),
                    };
                    app.set_status(status.into());
                }
            }
        });
    }

    // 用户按 Esc 取消：隐藏遮罩、清空冻结帧，不产生图像。
    {
        let weak_app_cb = weak_app.clone();
        let weak_overlay = overlay.as_weak();
        let frozen_cb = Arc::clone(&frozen);
        overlay.on_region_cancelled(move || {
            if let (Some(app), Some(overlay)) = (weak_app_cb.upgrade(), weak_overlay.upgrade()) {
                overlay.hide().expect("隐藏选区遮罩失败");
                if let Ok(mut slot) = frozen_cb.lock() {
                    *slot = None;
                }
                let status = if mode == OverlayMode::Long {
                    "已取消长截图，未产生图像"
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
        OverlayMode::Window => "窗口截图：移动鼠标选择窗口，点击确认，Esc 取消",
        OverlayMode::Long => "长截图：拖动选择滚动区域，Esc 取消",
    };
    app.set_status(prompt.into());
}

/// 恢复并置前显示主窗口；仅在需要时改变最小化/可见状态，避免多余的窗口状态切换引发布局闪动。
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

/// 在工作线程按当前会话重渲染预览；过期结果由 epoch 丢弃。
fn request_preview(
    weak_editor: slint::Weak<AnnotationEditor>,
    session: Arc<Mutex<Option<AnnotationSession>>>,
    epoch: Arc<capture_flow::Epoch>,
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
        (session.base().clone(), session.annotations().to_vec())
    };
    let request = epoch.begin();
    let epoch_thread = Arc::clone(&epoch);
    thread::spawn(move || {
        let result = annotate::render(&snapshot.0, &snapshot.1);
        let _ = slint::invoke_from_event_loop(move || {
            if !epoch_thread.is_current(request) {
                return;
            }
            let Some(editor) = weak_editor.upgrade() else {
                return;
            };
            match result {
                Ok(frame) => editor.set_preview(frame_to_image(&frame)),
                Err(err) => editor.set_status(format!("{err}").into()),
            }
            // 新预览与合成帧在同一 UI 回调内更新后再撤掉橡皮筋，避免矩形闪一下。
            editor.set_preview_pending(false);
        });
    });
}

/// 清空标注窗口的选中高亮显示（选中态由 AnnotationSession 维护）。
fn clear_editor_selection(editor: &AnnotationEditor) {
    editor.set_has_selection(false);
    editor.set_selection_x(0.0);
    editor.set_selection_y(0.0);
    editor.set_selection_w(0.0);
    editor.set_selection_h(0.0);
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
