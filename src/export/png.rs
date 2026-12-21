// PNG 导出目标：把 RGBA8 帧编码为 PNG 写到固定目录（ROADMAP #4）。

use std::path::PathBuf;

use super::naming;
use super::{ExportError, ExportOutcome, ExportTarget};
use crate::capture::Frame;

/// PNG 文件导出目标。`dir_override` 仅用于测试隔离；生产用 `Default` 走固定目录。
#[derive(Clone, Debug, Default)]
pub struct PngTarget {
    dir_override: Option<PathBuf>,
}

impl PngTarget {
    /// 构造一个写入指定目录的目标，供测试隔离使用。
    pub fn with_dir(dir: PathBuf) -> Self {
        Self {
            dir_override: Some(dir),
        }
    }
}

impl ExportTarget for PngTarget {
    fn export(&self, frame: &Frame) -> Result<ExportOutcome, ExportError> {
        if !frame.has_consistent_buffer() {
            return Err(ExportError::InvalidFrame);
        }

        let dir = self.dir_override.clone().unwrap_or_else(naming::export_dir);
        if dir.as_os_str().is_empty() {
            return Err(ExportError::PngFailed("未指定保存目录".to_string()));
        }
        std::fs::create_dir_all(&dir)
            .map_err(|e| ExportError::PngFailed(format!("创建目录 {} 失败：{e}", dir.display())))?;

        let path = next_available_path(&dir, naming::now_epoch_secs());
        image::save_buffer(
            &path,
            &frame.rgba,
            frame.width,
            frame.height,
            image::ColorType::Rgba8,
        )
        .map_err(|e| ExportError::PngFailed(format!("编码 PNG 失败：{e}")))?;

        Ok(ExportOutcome {
            target: "PNG".to_string(),
            detail: path.display().to_string(),
        })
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
}
