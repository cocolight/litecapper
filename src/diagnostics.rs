//! 统一的诊断输出：默认只显示警告和错误，仅记录静态事件码，不格式化用户数据。
//! `LITECAPPER_LOG=debug|info|warn|error|off` 可在排查问题时调整级别。

use std::io::Write;
use std::sync::OnceLock;

/// 日志级别；数值越大越详细，过滤器放行数值不大于自身的记录。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    Off,
    UpTo(Level),
}

impl Filter {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "error" => Some(Self::UpTo(Level::Error)),
            "warn" => Some(Self::UpTo(Level::Warn)),
            "info" => Some(Self::UpTo(Level::Info)),
            "debug" => Some(Self::UpTo(Level::Debug)),
            _ => None,
        }
    }

    fn allows(self, level: Level) -> bool {
        matches!(self, Self::UpTo(max) if level <= max)
    }
}

fn configured_filter() -> Filter {
    static FILTER: OnceLock<Filter> = OnceLock::new();
    *FILTER.get_or_init(|| {
        std::env::var("LITECAPPER_LOG")
            .ok()
            .and_then(|value| Filter::parse(&value))
            .unwrap_or(Filter::UpTo(Level::Warn))
    })
}

/// 写入一条仅含级别、静态操作码与静态结果码的诊断；返回是否实际输出。
fn write_record(
    writer: &mut impl Write,
    filter: Filter,
    level: Level,
    operation: &'static str,
    outcome: &'static str,
) -> bool {
    if !filter.allows(level) {
        return false;
    }
    let line = format!("[{}] {} {}\n", level.label(), operation, outcome);
    writer.write_all(line.as_bytes()).is_ok()
}

fn emit(level: Level, operation: &'static str, outcome: &'static str) {
    let filter = configured_filter();
    if !filter.allows(level) {
        return;
    }
    let mut stderr = std::io::stderr().lock();
    let _ = write_record(&mut stderr, filter, level, operation, outcome);
}

/// 记录后台结果无法投递给界面事件循环；只报告结果类别，不输出错误载荷。
pub fn report_delivery<T, E>(result: Result<T, E>, operation: &'static str) {
    if result.is_err() {
        warn(operation, "event_loop_unavailable");
    }
}

/// 读取共享状态；锁中毒时记录静态操作码并拒绝继续使用可能不一致的状态。
pub fn lock_or_report<T>(result: std::sync::LockResult<T>, operation: &'static str) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(_) => {
            warn(operation, "state_poisoned");
            None
        }
    }
}

/// 详细过程，仅显式开启 debug 时输出。
pub fn debug(operation: &'static str, outcome: &'static str) {
    emit(Level::Debug, operation, outcome);
}
/// 正常关键节点，仅显式开启 info/debug 时输出。
pub fn info(operation: &'static str, outcome: &'static str) {
    emit(Level::Info, operation, outcome);
}
/// 预期外的降级或失败，默认输出。
pub fn warn(operation: &'static str, outcome: &'static str) {
    emit(Level::Warn, operation, outcome);
}
/// 阻断当前功能的错误，默认输出。
pub fn error(operation: &'static str, outcome: &'static str) {
    emit(Level::Error, operation, outcome);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_explicit_levels_filter_records() {
        let default = Filter::parse("").unwrap_or(Filter::UpTo(Level::Warn));
        assert!(default.allows(Level::Error) && default.allows(Level::Warn));
        assert!(!default.allows(Level::Info) && !default.allows(Level::Debug));
        for (name, max) in [
            ("error", Level::Error),
            ("WARN", Level::Warn),
            (" info ", Level::Info),
            ("Debug", Level::Debug),
        ] {
            let filter = Filter::parse(name).unwrap();
            assert!(filter.allows(max));
            for lower in [Level::Error, Level::Warn, Level::Info, Level::Debug] {
                assert_eq!(filter.allows(lower), lower <= max);
            }
        }
        assert!(!Filter::parse("off").unwrap().allows(Level::Error));
        assert!(Filter::parse("trace").is_none());
    }

    #[test]
    fn writer_receives_only_static_event_fields_above_threshold() {
        let mut output = Vec::new();
        assert!(!write_record(
            &mut output,
            Filter::UpTo(Level::Warn),
            Level::Info,
            "ui.annotation",
            "dropped"
        ));
        assert!(output.is_empty());
        assert!(write_record(
            &mut output,
            Filter::UpTo(Level::Warn),
            Level::Warn,
            "ui.annotation",
            "receiver_dropped"
        ));
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "[WARN] ui.annotation receiver_dropped\n"
        );
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("closed"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        assert!(!write_record(
            &mut Closed,
            Filter::UpTo(Level::Warn),
            Level::Warn,
            "ui.main",
            "delivery_failed"
        ));
    }

    #[test]
    fn poisoned_lock_is_rejected_instead_of_returning_partial_state() {
        let mutex = std::sync::Mutex::new(7_u32);
        let _ = std::panic::catch_unwind(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison for test");
        });
        assert!(lock_or_report(mutex.lock(), "test.annotation").is_none());
        assert_eq!(lock_or_report(Ok(9_u32), "test.annotation"), Some(9));
    }
}
