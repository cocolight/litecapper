// Windows 真实抓屏验收（ROADMAP #2）：需在带图形会话的 Windows runner 上运行。
// 验证主屏抓帧尺寸等于显示器物理分辨率、RGBA8 缓冲长度一致。
#![cfg(windows)]

use litecapper::capture::{CaptureBackend, XcapBackend};
use litecapper::region::Region;

#[test]
fn primary_capture_matches_monitor_physical_resolution() {
    let monitors = xcap::Monitor::all().expect("应能枚举显示器");
    let primary = monitors
        .into_iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .expect("应存在主显示器");

    let expected_width = primary.width().expect("应读到主屏物理宽度");
    let expected_height = primary.height().expect("应读到主屏物理高度");

    let frame = XcapBackend.capture_primary().expect("主屏抓帧应成功");

    assert_eq!(frame.width, expected_width, "帧宽应等于主屏物理宽度");
    assert_eq!(frame.height, expected_height, "帧高应等于主屏物理高度");
    assert!(frame.has_consistent_buffer(), "RGBA8 缓冲长度应等于宽×高×4");
}

#[test]
fn region_capture_matches_requested_physical_size() {
    let region = Region {
        x: 10,
        y: 10,
        width: 64,
        height: 48,
    };

    let frame = XcapBackend.capture_region(&region).expect("区域抓帧应成功");

    assert_eq!(frame.width, region.width, "帧宽应等于选区物理宽度");
    assert_eq!(frame.height, region.height, "帧高应等于选区物理高度");
    assert!(frame.has_consistent_buffer(), "RGBA8 缓冲长度应等于宽×高×4");
}
