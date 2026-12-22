// PNG 导出目标：把 RGBA8 帧编码为 PNG 写到固定目录（ROADMAP #4）。

use std::path::PathBuf;

use super::naming;
use super::{ExportError, ExportOutcome, ExportTarget};
use crate::capture::Frame;

/// PNG 文件导出目标。`dir_override` 仅用于测试隔离；生产用 `Default` 走固定目录。
#[derive(Clone, Debug)]
pub struct PngTarget {
    dir_override: Option<PathBuf>,
    allow_fallback: bool,
    fallback_dir: Option<PathBuf>,
}

impl Default for PngTarget {
    fn default() -> Self {
        Self {
            dir_override: None,
            allow_fallback: true,
            fallback_dir: None,
        }
    }
}

impl PngTarget {
    /// 构造一个写入指定自定义目录的目标；失败时按用户选择报告，不静默换目录。
    pub fn with_dir(dir: PathBuf) -> Self {
        Self {
            dir_override: Some(dir),
            allow_fallback: false,
            fallback_dir: None,
        }
    }

    /// 写入默认图片目录；若系统拒绝写入，可改存本地应用数据目录。
    pub fn with_default_dir(dir: PathBuf) -> Self {
        Self {
            dir_override: Some(dir),
            allow_fallback: true,
            fallback_dir: None,
        }
    }
}

enum WriteFailure {
    PermissionDenied(String),
    DefaultDirUnavailable(String),
    Other(ExportError),
}

fn write_png(frame: &Frame, dir: &std::path::Path) -> Result<PathBuf, WriteFailure> {
    if dir.as_os_str().is_empty() {
        return Err(WriteFailure::Other(ExportError::PngFailed(
            "未指定保存目录".to_string(),
        )));
    }
    std::fs::create_dir_all(dir).map_err(|e| {
        let message = format!("创建目录 {} 失败：{e}", dir.display());
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            WriteFailure::PermissionDenied(message)
        } else {
            WriteFailure::DefaultDirUnavailable(message)
        }
    })?;
    let path = next_available_path(dir, naming::now_epoch_secs());
    image::save_buffer(&path, &frame.rgba, frame.width, frame.height, image::ColorType::Rgba8).map_err(|error| {
        let denied = matches!(&error, image::ImageError::IoError(io) if io.kind() == std::io::ErrorKind::PermissionDenied);
        let message = format!("写入 {} 失败：{error}", path.display());
        if denied { WriteFailure::PermissionDenied(message) } else { WriteFailure::Other(ExportError::PngFailed(message)) }
    })?;
    Ok(path)
}

impl ExportTarget for PngTarget {
    fn export(&self, frame: &Frame) -> Result<ExportOutcome, ExportError> {
        if !frame.has_consistent_buffer() {
            return Err(ExportError::InvalidFrame);
        }
        let dir = self.dir_override.clone().unwrap_or_else(naming::export_dir);
        match write_png(frame, &dir) {
            Ok(path) => Ok(ExportOutcome {
                target: "PNG".to_string(),
                detail: path.display().to_string(),
            }),
            Err(
                WriteFailure::PermissionDenied(first) | WriteFailure::DefaultDirUnavailable(first),
            ) if self.allow_fallback => {
                let Some(fallback) = self
                    .fallback_dir
                    .clone()
                    .or_else(naming::fallback_export_dir)
                else {
                    return Err(ExportError::PngFailed(format!(
                        "{first}；当前平台没有可用的后备保存目录"
                    )));
                };
                match write_png(frame, &fallback) {
                    Ok(path) => Ok(ExportOutcome {
                        target: "PNG".to_string(),
                        detail: format!(
                            "{}（原保存位置 {} 不可写，已改存本地应用数据目录）",
                            path.display(),
                            dir.display()
                        ),
                    }),
                    Err(
                        WriteFailure::PermissionDenied(second)
                        | WriteFailure::DefaultDirUnavailable(second),
                    ) => Err(ExportError::PngFailed(format!(
                        "{first}；后备目录 {} 也不可用：{second}",
                        fallback.display()
                    ))),
                    Err(WriteFailure::Other(ExportError::PngFailed(second))) => {
                        Err(ExportError::PngFailed(format!(
                            "{first}；后备目录 {} 编码失败：{second}",
                            fallback.display()
                        )))
                    }
                    Err(WriteFailure::Other(other)) => Err(other),
                }
            }
            Err(
                WriteFailure::PermissionDenied(message)
                | WriteFailure::DefaultDirUnavailable(message),
            ) => Err(ExportError::PngFailed(format!(
                "{message}；请检查目录权限或在设置中选择可写目录"
            ))),
            Err(WriteFailure::Other(error)) => Err(error),
        }
    }
}

/// 选一个不存在的文件路径：同秒冲突时递增序号。
fn next_available_path(dir: &std::path::Path, epoch_secs: u64) -> PathBuf {
    for sequence in 0..u32::MAX {
        let name = naming::png_file_name(epoch_secs, sequence);
        let path = dir.join(name);
        if !path.exists() {
            return path;
        }
    }
    // 理论上不可达：一秒内不可能用尽 u32 序号。
    dir.join(naming::png_file_name(epoch_secs, u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inconsistent_frame_is_rejected_before_write() {
        let frame = Frame {
            width: 2,
            height: 2,
            rgba: vec![0; 4], // 应为 16
            origin_x: 0,
            origin_y: 0,
            scale_factor: 1.0,
        };
        assert_eq!(
            PngTarget::default().export(&frame),
            Err(ExportError::InvalidFrame)
        );
    }

    #[test]
    fn empty_configured_dir_is_rejected_before_write() {
        let frame = Frame {
            width: 2,
            height: 2,
            rgba: vec![0; 16],
            origin_x: 0,
            origin_y: 0,
            scale_factor: 1.0,
        };
        let target = PngTarget::with_dir(PathBuf::new());
        assert!(matches!(
            target.export(&frame),
            Err(ExportError::PngFailed(message)) if message.contains("未指定保存目录")
        ));
    }

    #[test]
    fn default_dir_failure_writes_png_to_fallback_and_reports_real_path() {
        use image::GenericImageView;
        let frame = Frame {
            width: 3,
            height: 2,
            rgba: vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 1, 2, 3, 255, 4, 5, 6, 255, 7,
                8, 9, 255,
            ],
            origin_x: 0,
            origin_y: 0,
            scale_factor: 1.0,
        };
        let root =
            std::env::temp_dir().join(format!("litecapper-png-fallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("测试根目录可创建");
        let regular_file = root.join("not-a-directory");
        std::fs::write(&regular_file, b"occupied").expect("占位文件可写");
        let primary = regular_file.join("litecapper");
        let fallback = root.join("exports");
        let target = PngTarget {
            dir_override: Some(primary.clone()),
            allow_fallback: true,
            fallback_dir: Some(fallback.clone()),
        };
        let outcome = target.export(&frame).expect("默认目录不可用时应写入后备");
        assert!(
            outcome.detail.contains(&fallback.display().to_string()),
            "{} ",
            outcome.detail
        );
        assert!(outcome.detail.contains("已改存"));
        assert!(!primary.exists());
        let files: Vec<_> = std::fs::read_dir(&fallback)
            .expect("后备目录应存在")
            .map(|e| e.expect("目录项").path())
            .collect();
        assert_eq!(files.len(), 1);
        let decoded = image::open(&files[0]).expect("后备 PNG 应可解码");
        assert_eq!(decoded.dimensions(), (3, 2));
        assert_eq!(decoded.to_rgba8().into_raw(), frame.rgba);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn custom_dir_failure_does_not_silently_use_fallback() {
        let frame = Frame {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
            origin_x: 0,
            origin_y: 0,
            scale_factor: 1.0,
        };
        let root =
            std::env::temp_dir().join(format!("litecapper-png-custom-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let occupied = root.join("file");
        std::fs::write(&occupied, b"x").unwrap();
        let mut target = PngTarget::with_dir(occupied.join("child"));
        target.fallback_dir = Some(root.join("must-not-be-used"));
        assert!(matches!(
            target.export(&frame),
            Err(ExportError::PngFailed(_))
        ));
        assert!(!root.join("must-not-be-used").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
