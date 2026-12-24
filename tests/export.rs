// 导出的纯逻辑测试：命名、帧槽与错误文案，CI 任意平台可跑。

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use litecapper::capture::Frame;
use litecapper::export::{
    ExportError, ExportOptions, ExportOutcome, ExportTarget, LatestFrame, copy_only_with,
    export_both, export_with_targets, save_png_only, save_png_only_with,
};

fn sample_frame() -> Frame {
    Frame {
        width: 2,
        height: 2,
        rgba: vec![0; 16],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

#[test]
fn latest_frame_is_empty_until_a_capture_arrives() {
    let slot = LatestFrame::default();
    assert!(slot.is_empty());
    assert_eq!(slot.get(), Err(ExportError::NoFrame));
}

#[test]
fn latest_frame_returns_the_most_recent_capture() {
    let slot = LatestFrame::default();
    let mut first = sample_frame();
    first.width = 1;
    let mut second = sample_frame();
    second.width = 9;

    slot.set(first);
    slot.set(second);

    let frame = slot.get().expect("应取到最近一帧");
    assert_eq!(frame.width, 9, "应保留最后一次截图");
}

#[test]
fn shared_latest_frame_reuses_pixels_until_replaced_without_aliasing_overwrites() {
    let slot = LatestFrame::default();
    let first = Arc::new(sample_frame());
    slot.set_shared(Arc::clone(&first));
    let observed = slot.get_shared().expect("应取到共享帧");
    assert!(Arc::ptr_eq(&observed, &first), "读取不应复制像素");

    let mut replacement = sample_frame();
    replacement.width = 9;
    let second = Arc::new(replacement);
    slot.set_shared(Arc::clone(&second));
    let latest = slot.get_shared().expect("应取到覆盖后的共享帧");
    assert!(Arc::ptr_eq(&latest, &second));
    assert_eq!(first.width, 2, "覆盖最近帧不改变此前取得的句柄");
    assert_eq!(slot.get().expect("兼容读取仍返回 owned 帧").width, 9);
}

#[test]
fn export_error_messages_are_user_facing() {
    assert!(ExportError::NoFrame.to_string().contains("请先截图"));
    assert!(ExportError::InvalidFrame.to_string().contains("数据不完整"));
    let png_err = ExportError::PngFailed("磁盘满".to_string()).to_string();
    assert!(png_err.contains("磁盘满"));
    let clip_err = ExportError::ClipboardFailed("被占用".to_string()).to_string();
    assert!(clip_err.contains("被占用"));
}

#[test]
fn export_dir_from_pictures_base_appends_app_folder() {
    let pictures = PathBuf::from("D:/OneDrive/Pictures");
    assert_eq!(
        litecapper::export::naming::export_dir_from(Some(pictures)),
        PathBuf::from("D:/OneDrive/Pictures/litecapper")
    );
}

#[test]
fn export_dir_from_missing_base_falls_back_to_relative_pictures_dir() {
    assert_eq!(
        litecapper::export::naming::export_dir_from(None),
        PathBuf::from("Pictures").join("litecapper")
    );
}

#[test]
fn configured_save_dir_receives_png_export() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "litecapper-settings-export-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);

    let options = ExportOptions {
        save_dir: Some(dir.clone()),
        copy_to_clipboard: false,
    };
    let report = export_both(&sample_frame(), &options);

    let outcome = report.png.expect("自定义目录导出应成功");
    let path = PathBuf::from(&outcome.detail);
    assert_eq!(path.parent(), Some(dir.as_path()), "PNG 应落入指定目录");
    assert!(path.exists(), "PNG 文件应落盘");
    assert!(report.clipboard.is_none(), "关闭复制时不应有剪贴板结果");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 记录调用次数的假导出目标。
struct CountingTarget {
    calls: AtomicUsize,
}

impl CountingTarget {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl ExportTarget for CountingTarget {
    fn export(&self, _frame: &Frame) -> Result<ExportOutcome, ExportError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(ExportOutcome {
            target: "fake".to_string(),
            detail: "ok".to_string(),
        })
    }
}

#[test]
fn disabled_clipboard_skips_clipboard_target() {
    let png = CountingTarget::new();
    let clipboard = CountingTarget::new();
    let options = ExportOptions {
        save_dir: None,
        copy_to_clipboard: false,
    };

    let report = export_with_targets(&sample_frame(), &options, &png, &clipboard);

    assert!(report.png.is_ok());
    assert_eq!(png.calls(), 1);
    assert_eq!(clipboard.calls(), 0, "关闭复制时不应调用剪贴板目标");
    assert_eq!(report.clipboard, None);
}

#[test]
fn enabled_clipboard_calls_clipboard_target() {
    let png = CountingTarget::new();
    let clipboard = CountingTarget::new();

    let report = export_with_targets(&sample_frame(), &ExportOptions::default(), &png, &clipboard);

    assert_eq!(clipboard.calls(), 1);
    assert!(report.clipboard.is_some());
}

#[test]
fn copy_only_with_invokes_given_clipboard_target_once() {
    let clipboard = CountingTarget::new();

    let outcome = copy_only_with(&sample_frame(), &clipboard).expect("仅复制应成功");

    assert_eq!(clipboard.calls(), 1, "仅复制只应调用剪贴板目标");
    assert_eq!(outcome.target, "fake");
}

#[test]
fn save_png_only_with_invokes_given_png_target_once() {
    let png = CountingTarget::new();

    let outcome = save_png_only_with(&sample_frame(), &png).expect("仅保存应成功");

    assert_eq!(png.calls(), 1, "仅保存只应调用 PNG 目标");
    assert_eq!(outcome.target, "fake");
}

#[test]
fn save_png_only_writes_png_even_when_options_enable_copy() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "litecapper-save-only-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let options = ExportOptions {
        save_dir: Some(dir.clone()),
        copy_to_clipboard: true,
    };

    let outcome = save_png_only(&sample_frame(), &options).expect("仅保存应写出 PNG");

    assert_eq!(outcome.target, "PNG", "仅保存不应返回剪贴板目标结果");
    let path = PathBuf::from(&outcome.detail);
    assert_eq!(path.parent(), Some(dir.as_path()));
    assert!(path.exists(), "仅保存应实际落盘");
    let _ = std::fs::remove_dir_all(&dir);
}
