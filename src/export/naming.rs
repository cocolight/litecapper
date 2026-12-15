// 导出命名与路径：固定目录 + 时间戳，纯函数便于单测（ROADMAP #4）。

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// 文件名前缀。
const FILE_PREFIX: &str = "litecapper-";

/// 把给定时间（Unix 秒）格式化为 `YYYYMMDD-HHMMSS` 的 UTC 时间串。
///
/// 这里用 civil-from-days 算法，避免引入 chrono 依赖（无时区配置需求，导出名用 UTC 足够）。
pub fn timestamp_compact(epoch_secs: u64) -> String {
    let days = (epoch_secs / 86_400) as i64;
    let secs_of_day = epoch_secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// 生成 PNG 文件名：`litecapper-YYYYMMDD-HHMMSS.png`；序号 >0 时追加 `-N`。
pub fn png_file_name(epoch_secs: u64, sequence: u32) -> String {
    let stamp = timestamp_compact(epoch_secs);
    if sequence == 0 {
        format!("{FILE_PREFIX}{stamp}.png")
    } else {
        format!("{FILE_PREFIX}{stamp}-{sequence}.png")
    }
}

/// 导出根目录：Windows 用 `%USERPROFILE%/Pictures/litecapper`，类 Unix 用 `$HOME/Pictures/litecapper`。
/// 环境变量缺失时回退到当前目录下的 `Pictures/litecapper`。
pub fn export_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("USERPROFILE")
    } else {
        std::env::var_os("HOME")
    };
    match base {
        Some(path) => PathBuf::from(path).join("Pictures").join("litecapper"),
        None => PathBuf::from("Pictures").join("litecapper"),
    }
}

/// 当前 Unix 秒；系统时间早于 epoch 时返回 0。
pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Howard Hinnant 的 civil_from_days：把 Unix 天数转为 (年, 月, 日)。
fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_formats_known_epoch() {
        // 2021-01-01 00:00:00 UTC = 1609459200
        assert_eq!(timestamp_compact(1_609_459_200), "20210101-000000");
    }

    #[test]
    fn png_file_name_includes_sequence_when_colliding() {
        assert_eq!(
            png_file_name(1_609_459_200, 0),
            "litecapper-20210101-000000.png"
        );
        assert_eq!(
            png_file_name(1_609_459_200, 2),
            "litecapper-20210101-000000-2.png"
        );
    }
}
