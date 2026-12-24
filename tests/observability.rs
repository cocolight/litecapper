// 可观测性边界：日常日志只走分级诊断入口，后台结果投递失败不再静默消失。

fn source_file(path: &str) -> String {
    let relative = path.strip_prefix("../").unwrap_or(path);
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
        .unwrap()
}

#[test]
fn shell_uses_only_leveled_diagnostics_for_operational_output() {
    let shell = include_str!("../src/shell/mod.rs");
    assert!(!shell.contains("eprintln!"));
    assert!(shell.contains("diagnostics::error(\"startup.platform\", \"initialization_failed\")"));
    for entry in [
        "src/main.rs",
        "src/shell/mod.rs",
        "src/shell/main_window.rs",
        "src/shell/annotation/preview.rs",
        "src/shell/annotation/editor_window/output.rs",
        "src/shell/overlay/mod.rs",
        "src/shell/overlay/annotation/actions.rs",
        "src/shell/overlay/region_selection.rs",
    ] {
        let source =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(entry))
                .unwrap();
        for raw in ["eprintln!", "println!", "dbg!"] {
            assert!(!source.contains(raw), "{entry} 不应直接输出 {raw}");
        }
    }
}

#[test]
fn audited_background_deliveries_report_failure_without_changing_payloads() {
    let files = [
        ("../src/shell/mod.rs", 1),
        ("../src/shell/output.rs", 1),
        ("../src/shell/annotation/preview.rs", 2),
        ("../src/shell/overlay/mod.rs", 1),
        ("../src/shell/overlay/region_selection.rs", 1),
    ];
    for (path, count) in files {
        let source = source_file(path);
        assert_eq!(
            source.matches("diagnostics::report_delivery(").count(),
            count,
            "{path} 投递点覆盖"
        );
        assert!(
            !source.contains("let _ = slint::invoke_from_event_loop"),
            "{path} 仍有静默投递"
        );
    }
    for delegated in [
        "../src/shell/main_window.rs",
        "../src/shell/annotation/editor_window/output.rs",
        "../src/shell/overlay/annotation/actions.rs",
    ] {
        let source = source_file(delegated);
        assert!(
            !source.contains("report_delivery("),
            "{delegated} 应交给共享协调器回传"
        );
        assert!(!source.contains("let _ = slint::invoke_from_event_loop"));
        assert!(!source.contains("thread::spawn("));
    }
    let coordinator = source_file("../src/shell/output.rs");
    for operation in [
        "ui.annotation.output_delivery",
        "ui.overlay.annotation_delivery",
        "ui.main.export_delivery",
    ] {
        assert!(
            coordinator.contains(operation)
                || source_file("../src/shell/annotation/editor_window/output.rs")
                    .contains(operation)
                || source_file("../src/shell/overlay/annotation/actions.rs").contains(operation)
                || source_file("../src/shell/main_window.rs").contains(operation),
            "缺少投递操作码 {operation}"
        );
    }
    let diagnostics = include_str!("../src/diagnostics.rs");
    assert!(
        diagnostics.contains(
            "pub fn report_delivery<T, E>(result: Result<T, E>, operation: &'static str)"
        )
    );
    assert!(diagnostics.contains("warn(operation, \"event_loop_unavailable\")"));
}

#[test]
fn poisoned_state_is_reported_instead_of_being_treated_as_empty_data() {
    for (path, operation, count) in [
        (
            "../src/shell/annotation/editor_window/gestures.rs",
            "ui.annotation.editor_session",
            8,
        ),
        (
            "../src/shell/overlay/annotation/gestures.rs",
            "ui.overlay.annotation_draft",
            8,
        ),
        (
            "../src/shell/overlay/picker.rs",
            "ui.overlay.picker_draft",
            1,
        ),
        (
            "../src/shell/overlay/picker.rs",
            "ui.overlay.picker_frozen",
            2,
        ),
    ] {
        let source = source_file(path);
        assert_eq!(
            source.matches(operation).count(),
            count,
            "{path} 锁失败路径 {operation}"
        );
    }
    let preview = include_str!("../src/shell/annotation/preview.rs");
    for operation in ["ui.annotation.preview_queue", "ui.overlay.preview_queue"] {
        assert!(preview.contains(&format!(
            "diagnostics::warn(\"{operation}\", \"state_poisoned\")"
        )));
    }
    let diagnostics = include_str!("../src/diagnostics.rs");
    assert!(diagnostics.contains("pub fn lock_or_report<T>"));
    assert!(diagnostics.contains("warn(operation, \"state_poisoned\")"));
}

#[test]
fn diagnostic_api_only_accepts_static_event_codes() {
    let diagnostics = include_str!("../src/diagnostics.rs");
    for name in ["debug", "info", "warn", "error"] {
        let signature = format!("pub fn {name}(operation: &'static str, outcome: &'static str)");
        assert!(
            diagnostics.contains(&signature),
            "{name} 不得接收动态路径或错误文本"
        );
    }
    assert!(diagnostics.contains("LITECAPPER_LOG"));
    assert!(diagnostics.contains(".unwrap_or(Filter::UpTo(Level::Warn))"));
    assert!(!diagnostics.contains("{err}") && !diagnostics.contains("{:?}"));
    for line in include_str!("../src/shell/annotation/preview.rs")
        .lines()
        .filter(|line| line.contains("diagnostics::warn("))
    {
        assert!(line.contains("\"ui.") && line.contains("\"state_poisoned\""));
    }
}
