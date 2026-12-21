// 用户设置的纯逻辑测试：默认值、JSON 往返、损坏回退与路径解析（ROADMAP #12）。

use std::ffi::OsString;
use std::path::PathBuf;

use litecapper::platform::hotkey::HotkeySpec;
use litecapper::settings::{
    Settings, load_from, parse_json, parse_with_fallback, save_to, settings_path_from, to_json,
};

fn sample_settings() -> Settings {
    Settings {
        save_dir: Some(PathBuf::from("D:\\Shots")),
        hotkey: HotkeySpec::parse("Ctrl+Shift+F2").expect("测试快捷键应合法"),
        copy_to_clipboard: false,
        autostart: true,
    }
}

#[test]
fn defaults_match_documented_values() {
    let settings = Settings::default();
    assert_eq!(settings.save_dir, None);
    assert_eq!(settings.hotkey.to_string(), "Ctrl+Alt+S");
    assert!(settings.copy_to_clipboard);
    assert!(!settings.autostart);

    let options = settings.export_options();
    assert_eq!(options.save_dir, None);
    assert!(options.copy_to_clipboard);
}

#[test]
fn json_roundtrip_preserves_all_fields() {
    let settings = sample_settings();
    let text = to_json(&settings).expect("序列化应成功");
    let parsed = parse_json(&text).expect("解析应成功");
    assert_eq!(parsed.settings, settings);
    assert_eq!(parsed.warning, None);
}

#[test]
fn corrupt_json_falls_back_to_defaults_with_warning() {
    let loaded = parse_with_fallback("{not valid json");
    assert_eq!(loaded.settings, Settings::default());
    let warning = loaded.warning.expect("损坏配置应带提示");
    assert!(warning.contains("损坏"));
    assert!(warning.contains("回退默认"));
}

#[test]
fn missing_fields_use_defaults() {
    let loaded = parse_with_fallback(r#"{"save_dir":"D:\\Pics"}"#);
    assert_eq!(loaded.settings.save_dir, Some(PathBuf::from("D:\\Pics")));
    assert_eq!(loaded.settings.hotkey, HotkeySpec::default());
    assert!(loaded.settings.copy_to_clipboard);
    assert!(!loaded.settings.autostart);
    assert_eq!(loaded.warning, None);
}

#[test]
fn invalid_hotkey_falls_back_and_keeps_other_fields() {
    let text = r#"{"save_dir":null,"hotkey":"Shift+S","copy_to_clipboard":false,"autostart":true}"#;
    let parsed = parse_json(text).expect("其他字段合法时不应整份失败");
    assert_eq!(parsed.settings.hotkey, HotkeySpec::default());
    assert!(!parsed.settings.copy_to_clipboard);
    assert!(parsed.settings.autostart);
    let warning = parsed.warning.expect("非法快捷键应带提示");
    assert!(warning.contains("快捷键"));
}

#[test]
fn empty_save_dir_is_treated_as_default() {
    let parsed = parse_json(r#"{"save_dir":""}"#).expect("空路径应按默认目录处理");
    assert_eq!(parsed.settings.save_dir, None);
    assert_eq!(parsed.warning, None);
}

#[test]
fn settings_path_prefers_appdata_then_xdg_then_home() {
    let appdata = settings_path_from(
        Some(OsString::from("C:\\Users\\q\\AppData\\Roaming")),
        None,
        None,
    )
    .expect("APPDATA 应能定位");
    assert_eq!(
        appdata,
        PathBuf::from("C:\\Users\\q\\AppData\\Roaming")
            .join("litecapper")
            .join("settings.json")
    );

    let xdg = settings_path_from(
        None,
        Some(OsString::from("/tmp/xdg")),
        Some(OsString::from("/home/q")),
    )
    .expect("XDG_CONFIG_HOME 应能定位");
    assert_eq!(
        xdg,
        PathBuf::from("/tmp/xdg")
            .join("litecapper")
            .join("settings.json")
    );

    let home =
        settings_path_from(None, None, Some(OsString::from("/home/q"))).expect("HOME 应能兜底");
    assert_eq!(
        home,
        PathBuf::from("/home/q")
            .join(".config")
            .join("litecapper")
            .join("settings.json")
    );

    assert_eq!(settings_path_from(None, None, None), None);
}

#[test]
fn save_and_load_roundtrip_in_temp_dir() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "litecapper-settings-test-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("nested").join("settings.json");

    let missing = load_from(&path);
    assert_eq!(missing.settings, Settings::default());
    assert_eq!(missing.warning, None);

    let settings = sample_settings();
    save_to(&path, &settings).expect("保存设置应成功");
    let loaded = load_from(&path);
    assert_eq!(loaded.settings, settings);
    assert_eq!(loaded.warning, None);

    std::fs::write(&path, "{broken").expect("应能写入损坏配置");
    let broken = load_from(&path);
    assert_eq!(broken.settings, Settings::default());
    assert!(
        broken
            .warning
            .expect("损坏配置应带提示")
            .contains("回退默认")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
