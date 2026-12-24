// ---- 真实子进程：环境变量初始化、stderr 输出与错误边界均在独立进程中验证 ----

#[test]
fn diagnostics_child_emits_events() {
    if std::env::var_os("LITECAPPER_DIAGNOSTIC_CHILD").is_none() {
        return;
    }
    use litecapper::diagnostics;
    diagnostics::debug("child.debug", "emitted");
    diagnostics::info("child.info", "emitted");
    diagnostics::warn("child.warn", "emitted");
    diagnostics::error("child.error", "emitted");
    diagnostics::report_delivery(Err::<(), ()>(()), "child.delivery");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mutex = std::sync::Mutex::new(1_u8);
    let _ = std::panic::catch_unwind(|| {
        let _guard = mutex.lock().unwrap();
        panic!("poison child mutex");
    });
    std::panic::set_hook(previous);
    assert!(diagnostics::lock_or_report(mutex.lock(), "child.lock").is_none());
}

fn run_diagnostic_child(level: Option<&str>) -> String {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        "diagnostics_child_emits_events",
        "--nocapture",
        "--test-threads=1",
    ]);
    command
        .env_remove("LITECAPPER_LOG")
        .env_remove("LITECAPPER_DIAGNOSTIC_CHILD");
    if let Some(level) = level {
        command.env("LITECAPPER_LOG", level);
    }
    command.env("LITECAPPER_DIAGNOSTIC_CHILD", "1");
    let output = command.output().expect("应能启动诊断子进程");
    assert!(
        output.status.success(),
        "诊断子进程失败: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stderr).expect("stderr 应为 UTF-8")
}

fn assert_levels(stderr: &str, present: &[&str], absent: &[&str]) {
    for line in present {
        assert!(
            stderr.lines().any(|entry| entry == *line),
            "缺少 {line:?}\n{stderr}"
        );
    }
    for forbidden in absent {
        assert!(
            !stderr.contains(forbidden),
            "不应出现 {forbidden:?}\n{stderr}"
        );
    }
}

const ERROR_LINE: &str = "[ERROR] child.error emitted";
const WARN_LINE: &str = "[WARN] child.warn emitted";
const INFO_LINE: &str = "[INFO] child.info emitted";
const DEBUG_LINE: &str = "[DEBUG] child.debug emitted";
const DELIVERY_LINE: &str = "[WARN] child.delivery event_loop_unavailable";
const LOCK_LINE: &str = "[WARN] child.lock state_poisoned";

#[test]
fn process_stderr_obeys_default_debug_warn_error_and_off_levels() {
    let default = run_diagnostic_child(None);
    assert_levels(
        &default,
        &[ERROR_LINE, WARN_LINE, DELIVERY_LINE, LOCK_LINE],
        &["[DEBUG]", "[INFO]"],
    );
    let debug = run_diagnostic_child(Some("DeBuG"));
    assert_levels(
        &debug,
        &[
            ERROR_LINE,
            WARN_LINE,
            INFO_LINE,
            DEBUG_LINE,
            DELIVERY_LINE,
            LOCK_LINE,
        ],
        &["child mutex"],
    );
    let info = run_diagnostic_child(Some("info"));
    assert_levels(
        &info,
        &[ERROR_LINE, WARN_LINE, INFO_LINE, DELIVERY_LINE, LOCK_LINE],
        &["[DEBUG]"],
    );
    let error = run_diagnostic_child(Some("error"));
    assert_levels(&error, &[ERROR_LINE], &["[WARN]", "[INFO]", "[DEBUG]"]);
    let invalid = run_diagnostic_child(Some("trace"));
    assert_levels(
        &invalid,
        &[ERROR_LINE, WARN_LINE, DELIVERY_LINE, LOCK_LINE],
        &["[DEBUG]", "[INFO]"],
    );
    let off = run_diagnostic_child(Some("off"));
    assert_levels(
        &off,
        &[],
        &["[ERROR]", "[WARN]", "[INFO]", "[DEBUG]", "child."],
    );
}
