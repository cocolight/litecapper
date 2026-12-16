// 平台模块的纯逻辑测试：菜单事件映射、托盘图标与错误文案（CI 任意平台可跑）。

use litecapper::platform::event_from_menu_id;
use litecapper::platform::tray_icon_rgba;

use litecapper::platform::PlatformError;
use litecapper::platform::PlatformEvent;

use litecapper::platform::MENU_ID_QUIT;
use litecapper::platform::MENU_ID_SHOW;
use litecapper::platform::TRAY_ICON_SIZE;

#[test]
fn menu_ids_map_to_expected_platform_events() {
    assert_eq!(
        event_from_menu_id(MENU_ID_SHOW),
        Some(PlatformEvent::ShowWindow)
    );
    assert_eq!(event_from_menu_id(MENU_ID_QUIT), Some(PlatformEvent::Quit));
    assert_eq!(event_from_menu_id("unknown"), None);
}

#[test]
fn tray_icon_rgba_has_expected_size_and_center_dot() {
    let rgba = tray_icon_rgba();
    assert_eq!(rgba.len(), (TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4) as usize);

    let center = (TRAY_ICON_SIZE / 2) as usize;
    let index = (center * TRAY_ICON_SIZE as usize + center) * 4;
    assert_eq!(&rgba[index..index + 4], &[255, 59, 48, 255]);

    // 角落像素透明。
    assert_eq!(rgba[3], 0);
}

#[test]
fn platform_error_messages_are_user_facing() {
    let unsupported = PlatformError::Unsupported.to_string();
    assert!(unsupported.contains("Windows"));
    let init = PlatformError::InitFailed("快捷键被占用".to_string()).to_string();
    assert!(init.contains("快捷键被占用"));
    let scroll = PlatformError::ScrollFailed("光标不可用".to_string()).to_string();
    assert!(scroll.contains("光标不可用"));
}
