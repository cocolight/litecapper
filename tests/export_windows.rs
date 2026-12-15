// Windows 导出验收（ROADMAP #4）：PNG 往返与剪贴板往返，需图形会话。
#![cfg(windows)]

use std::path::PathBuf;

use image::GenericImageView;
use litecapper::capture::Frame;
use litecapper::export;

fn sample_frame() -> Frame {
    // 2×2 RGBA8，固定像素便于回读比对。
    Frame {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
        origin_x: 0,
        origin_y: 0,
        scale_factor: 1.0,
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("litecapper-export-test-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("应能创建测试临时目录");
    dir
}

#[test]
fn png_roundtrip_preserves_dimensions_and_pixels() {
    let dir = temp_dir("png");
    let frame = sample_frame();

    let target = export::png::PngTarget::with_dir(dir.clone());
    let outcome = export::ExportTarget::export(&target, &frame).expect("PNG 导出应成功");
    let path = PathBuf::from(&outcome.detail);
    assert!(path.exists(), "PNG 文件应落盘");

    let decoded = image::open(&path).expect("PNG 应可被图片查看器/解码器打开");
    assert_eq!(decoded.dimensions(), (frame.width, frame.height));
    let rgba = decoded.to_rgba8();
    assert_eq!(rgba.as_raw(), &frame.rgba, "回读像素应与导出帧一致");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 备份并恢复系统剪贴板：测试写入 2×2 样例帧，不能让真实剪贴板内容被覆盖。
struct ClipboardGuard {
    image: Option<(usize, usize, Vec<u8>)>,
    text: Option<String>,
}

impl ClipboardGuard {
    fn capture() -> Self {
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            return Self {
                image: None,
                text: None,
            };
        };
        let image = clipboard
            .get_image()
            .ok()
            .map(|img| (img.width, img.height, img.bytes.into_owned()));
        let text = clipboard.get_text().ok();
        Self { image, text }
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            return;
        };
        if let Some((width, height, bytes)) = &self.image {
            let data = arboard::ImageData {
                width: *width,
                height: *height,
                bytes: std::borrow::Cow::Borrowed(bytes.as_slice()),
            };
            let _ = clipboard.set_image(data);
        } else if let Some(text) = &self.text {
            let _ = clipboard.set_text(text.as_str());
        } else {
            let _ = clipboard.clear();
        }
    }
}

#[test]
fn clipboard_roundtrip_preserves_image_dimensions() {
    let _guard = ClipboardGuard::capture();

    let frame = sample_frame();

    let target = export::clipboard::ClipboardTarget;
    export::ExportTarget::export(&target, &frame).expect("Windows 剪贴板导出应成功");

    let image = arboard::Clipboard::new()
        .expect("应能打开剪贴板")
        .get_image()
        .expect("应能从剪贴板读回图像");
    assert_eq!(image.width, frame.width as usize);
    assert_eq!(image.height, frame.height as usize);
}
