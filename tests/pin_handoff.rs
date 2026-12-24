//! 贴图交接的源码顺序与共享首帧闸门边界：无窗口后端无法证明 DWM 真实观感，但能锁定关键时序。

#[test]
fn pin_gate_installs_before_show_and_overlay_hides_before_clearing_image() {
    let pin = include_str!("../src/shell/pin_window.rs");
    let pin_show = pin.find(".show()").expect("贴图需要显示调用");
    let install = pin
        .find("install_cloak_until_painted")
        .expect("贴图必须安装首帧闸门");
    assert!(
        install < pin.find("pin.show()").expect("应存在 pin.show()"),
        "闸门必须在贴图映射前安装"
    );
    assert!(pin_show > install);

    let overlay = include_str!("../src/shell/overlay/mod.rs");
    let finish_start = overlay
        .find("pub(super) fn finish_region_delivery")
        .unwrap();
    let finish = &overlay[finish_start..];
    let hide = finish
        .find("let _ = overlay.hide();")
        .expect("交付完成应隐藏遮罩");
    let clear_frozen = finish.find("set_frozen(slint::Image::default())").unwrap();
    let clear_preview = finish
        .find("set_draft_preview(slint::Image::default())")
        .unwrap();
    assert!(finish_start + hide < finish_start + clear_frozen);
    assert!(finish_start + hide < finish_start + clear_preview);
    assert_eq!(
        finish.matches("set_delivering(false)").count(),
        0,
        "忙碌状态已由仍可失败的交付阶段释放，收尾不重复写入"
    );
    assert!(overlay.contains("first_frame::install_cloak_until_painted"));
    assert!(!overlay.contains("fn overlay_hwnd"));
    assert!(!include_str!("../src/shell/overlay/presentation.rs").contains("set_window_cloaked"));
}

#[test]
fn first_frame_cloak_generation_is_shared_and_failure_is_logged_not_hidden() {
    let gate = include_str!("../src/shell/first_frame.rs");
    assert!(gate.contains("RenderingSetup"));
    assert!(gate.contains("AfterRendering"));
    assert!(gate.contains("is_window_visible"));
    assert!(gate.contains("16"), "沿用现有首帧提交间隔");
    assert!(gate.contains("从未设置 cloak"));
}
