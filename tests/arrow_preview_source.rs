// 箭头预览的公式只保留在 annotate/arrow.rs；界面层仅透传并绘制 Rust 发布的点。

#[test]
fn slint_arrow_preview_contains_no_geometry_formulas() {
    let source = include_str!("../src/ui/components/arrow_preview.slint");
    for forbidden in [
        "head-length",
        "dir-x",
        "dir-y",
        "end-base",
        "start-base",
        "taper-half",
        "shaft-start-x",
        "shaft-end-x",
        "end-left-x",
        "start-left-x",
        "sqrt(",
        "stroke-head",
        "style-index",
        "input px",
    ] {
        assert!(
            !source.contains(forbidden),
            "界面层不应重新计算 {forbidden}"
        );
    }
    assert!(source.contains("in property <[float]> geometry"));
    assert_eq!(source.matches("root.geometry[").count(), 43);
}

#[test]
fn both_hosts_publish_rust_preview_geometry_to_the_shared_layer() {
    let editor = include_str!("../src/shell/annotation/editor_window/gestures.rs");
    let overlay = include_str!("../src/shell/overlay/annotation/gestures.rs");
    for host in [editor, overlay] {
        assert!(host.contains("gesture_flow::update_drag("));
        assert!(host.contains("gesture_flow::finish_drag("));
        assert!(host.contains("set_arrow_geometry(arrow_preview_model("));
        assert!(
            !host.contains("annotate::arrow::preview_geometry("),
            "几何公式只在共享模块"
        );
    }
    let layer = include_str!("../src/ui/components/annotation_preview_layer.slint");
    assert!(layer.contains("in property <[float]> arrow-geometry"));
    assert!(layer.contains("geometry: root.arrow-geometry;"));
    assert!(!layer.contains("style-index: root.arrow-style-index"));
    let shared = include_str!("../src/app/gesture_flow.rs");
    assert!(shared.contains("annotate::arrow::preview_geometry("));
    assert!(shared.contains("ToolKind::Arrow"));
}
