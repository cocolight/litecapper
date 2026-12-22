// 平台模块的纯逻辑测试：菜单事件映射、托盘图标与错误文案（CI 任意平台可跑）。

use litecapper::platform::autostart_command;
use litecapper::platform::event_from_menu_id;
use litecapper::platform::hotkey::{HotkeySpec, global_hotkey_text};
use litecapper::platform::tray_icon_rgba;

use litecapper::platform::PlatformError;
use litecapper::platform::PlatformEvent;

use litecapper::platform::MENU_ID_ABOUT;
use litecapper::platform::MENU_ID_QUIT;
use litecapper::platform::MENU_ID_SETTINGS;
use litecapper::platform::MENU_ID_SHOW;
use litecapper::platform::TRAY_ICON_SIZE;
use litecapper::platform::TRAY_MENU;

#[test]
fn menu_ids_map_to_expected_platform_events() {
    assert_eq!(
        event_from_menu_id(MENU_ID_SHOW),
        Some(PlatformEvent::ShowWindow)
    );
    assert_eq!(
        event_from_menu_id(MENU_ID_SETTINGS),
        Some(PlatformEvent::ShowSettings)
    );
    assert_eq!(
        event_from_menu_id(MENU_ID_ABOUT),
        Some(PlatformEvent::ShowAbout)
    );
    assert_eq!(event_from_menu_id(MENU_ID_QUIT), Some(PlatformEvent::Quit));
    assert_eq!(event_from_menu_id("unknown"), None);
}

#[test]
fn tray_menu_has_requested_items_in_order() {
    let labels: Vec<&str> = TRAY_MENU.iter().map(|entry| entry.label).collect();
    assert_eq!(labels, ["显示主界面", "设置", "关于", "退出"]);
    let ids: Vec<&str> = TRAY_MENU.iter().map(|entry| entry.id).collect();
    assert_eq!(
        ids,
        [MENU_ID_SHOW, MENU_ID_SETTINGS, MENU_ID_ABOUT, MENU_ID_QUIT]
    );
    for entry in TRAY_MENU {
        assert!(
            event_from_menu_id(entry.id).is_some(),
            "{} 应映射到平台事件",
            entry.label
        );
    }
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
    let autostart = PlatformError::AutostartFailed("拒绝访问".to_string()).to_string();
    assert!(autostart.contains("开机自启"));
    assert!(autostart.contains("拒绝访问"));
    let folder = PlatformError::FolderFailed("对话框不可用".to_string()).to_string();
    assert!(folder.contains("文件夹选择框"));
}

#[test]
fn hotkey_spec_maps_to_global_hotkey_text() {
    let spec = HotkeySpec::parse("Ctrl+Alt+S").expect("默认快捷键应可解析");
    assert_eq!(global_hotkey_text(&spec), "Ctrl+Alt+KeyS");

    let spec = HotkeySpec::parse("Win+Shift+F2").expect("含 Win 与功能键应可解析");
    assert_eq!(global_hotkey_text(&spec), "Shift+Super+F2");

    let spec = HotkeySpec::parse("Ctrl+7").expect("数字键应可解析");
    assert_eq!(global_hotkey_text(&spec), "Ctrl+Digit7");
}

#[test]
fn autostart_command_quotes_exe_path() {
    assert_eq!(
        autostart_command("C:\\Program Files\\litecapper\\litecapper.exe"),
        "\"C:\\Program Files\\litecapper\\litecapper.exe\""
    );
    assert_eq!(
        autostart_command("C:\\litecapper.exe"),
        "\"C:\\litecapper.exe\""
    );
}
