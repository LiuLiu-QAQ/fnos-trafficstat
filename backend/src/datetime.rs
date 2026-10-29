//! 时间与周库命名工具。
//!
//! 沿用既有统计口径：
//! - 周一是每周的起点；
//! - 周标识使用「ISO 周年 + 两位周号」（例如 `2026-W41`），
//!   避免跨年时把不同周写进错误的周库文件；
//! - 所有日期均按 NAS 本机时区分桶，与前端展示口径一致。

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone};

/// 把 epoch 秒转成周库标识，例如 `2026-W41`。
pub fn week_key(timestamp: i64) -> String {
    let date = local_from_epoch(timestamp);
    let iso = date.iso_week();
    format!("{:04}-W{:02}", iso.year(), iso.week())
}

/// 把 epoch 秒转成日键，例如 `2026-10-10`。
pub fn day_key(timestamp: i64) -> String {
    local_from_epoch(timestamp).format("%Y-%m-%d").to_string()
}

/// 解析 `YYYY-MM-DD` 格式的日期文本。
pub fn parse_day(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

/// 某个本地日期正午对应的 epoch 秒。
///
/// 用正午而不是午夜：夏令时切换会让凌晨两点不存在或重复出现，
/// 正午在几乎所有时区规则下都落在同一天，日期归属因此稳定。
pub fn day_noon_epoch(date: NaiveDate) -> i64 {
    let Some(naive) = date.and_hms_opt(12, 0, 0) else {
        return date
            .and_hms_opt(0, 0, 0)
            .map(|n| n.and_utc().timestamp())
            .unwrap_or(0);
    };
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => dt.timestamp(),
        chrono::LocalResult::Ambiguous(a, _) => a.timestamp(),
        chrono::LocalResult::None => naive.and_utc().timestamp(),
    }
}

/// 从 epoch 秒得到本地日期。
pub fn local_date(timestamp: i64) -> NaiveDate {
    local_from_epoch(timestamp).date_naive()
}

/// 从 epoch 秒得到本地时间；时间戳超出表示范围时退回当前时刻，
/// 保证函数不 panic（该分支实际不可达，仅为防御）。
fn local_from_epoch(timestamp: i64) -> DateTime<Local> {
    Local
        .timestamp_opt(timestamp, 0)
        .single()
        .unwrap_or_else(Local::now)
}

/// 当前 UNIX 时间戳（秒）。
pub fn now_epoch() -> i64 {
    Local::now().timestamp()
}

/// 可排序的日期字符串（`YYYY-MM-DD`）转 epoch；用于把某一天归入周库。
pub fn day_key_epoch(day: &str) -> Option<i64> {
    parse_day(day).map(day_noon_epoch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn week_key_uses_iso_year() {
        // 2027-01-01 是周五，ISO 口径仍属 2026-W53，不能拼成「2027-W01」。
        let epoch = day_noon_epoch(date(2027, 1, 1));
        assert_eq!(week_key(epoch), "2026-W53");
    }

    #[test]
    fn day_key_roundtrip() {
        let day = date(2026, 10, 10);
        let key = day_key(day_noon_epoch(day));
        assert_eq!(parse_day(&key), Some(day));
        assert_eq!(day_key_epoch(&key), Some(day_noon_epoch(day)));
    }

    #[test]
    fn parse_day_rejects_garbage() {
        assert_eq!(parse_day("2026-2-30"), None);
        assert_eq!(parse_day("not-a-date"), None);
        assert_eq!(parse_day(""), None);
    }
}
