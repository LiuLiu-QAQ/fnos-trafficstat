//! 报表聚合与公开接口的响应组装。
//!
//! 所有流量数值以 byte 为单位输出，前端负责换算成 KB/MB/GB。
//! 聚合只做「分组求和 + 倒序截断」，不改写底层数据。

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{json, Value};

use crate::datetime::parse_day;
use crate::store::{DayData, Traffic, RESERVED_KEY};

/// 支持的报表视图。
pub const VIEWS: [&str; 5] = ["day", "week", "month", "quarter", "year"];

/// 各视图未指定 `limit` 时的默认条数。
pub fn default_limit(view: &str) -> usize {
    match view {
        "day" => 30,
        "week" => 12,
        "month" => 12,
        "quarter" => 8,
        "year" => 5,
        _ => 30,
    }
}

/// 报表中的一行周期汇总。
#[derive(Debug, Clone, Serialize)]
pub struct Period {
    /// 周期标识，如 `2026-W41`、`2026-10`、`2026-Q4`。
    pub key: String,
    /// 展示标签，当前与 key 相同。
    pub label: String,
    /// 周期首日的 `YYYY-MM-DD`，用于排序。
    pub start: String,
    pub up: u64,
    pub down: u64,
    #[serde(rename = "total")]
    pub total: u64,
}

/// 把某一天归入指定视图的桶，返回 (桶 key, 标签, 桶首日)。
fn bucket_of(day: &str, view: &str) -> Option<(String, String, String)> {
    let date = parse_day(day)?;
    use chrono::Datelike;
    match view {
        "day" => Some((day.to_string(), day.to_string(), day.to_string())),
        "week" => {
            // ISO 周：周一为起点，跨年周归属 ISO 周年。
            let iso = date.iso_week();
            let label = format!("{}-W{:02}", iso.year(), iso.week());
            let monday =
                date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64);
            Some((label.clone(), label, monday.format("%Y-%m-%d").to_string()))
        }
        "month" => {
            let label = format!("{}-{:02}", date.year(), date.month());
            Some((label.clone(), label.clone(), format!("{label}-01")))
        }
        "quarter" => {
            let quarter = (date.month() - 1) / 3 + 1;
            let label = format!("{}-Q{}", date.year(), quarter);
            let first_month = (quarter - 1) * 3 + 1;
            Some((
                label.clone(),
                label,
                format!("{}-{:02}-01", date.year(), first_month),
            ))
        }
        "year" => {
            let label = date.year().to_string();
            Some((label.clone(), label.clone(), format!("{label}-01-01")))
        }
        _ => None,
    }
}

/// 聚合报表：把日数据按视图分桶求和。
///
/// 返回 (periods, summary)；periods 按周期开始日期倒序并截断到 `limit`
/// （limit 为 0 时取视图默认值），summary 是**本次返回的 periods** 的合计，
/// 不是全部历史累计。
pub fn build_report(
    daily: &BTreeMap<String, DayData>,
    view: &str,
    limit: usize,
    nic: Option<&str>,
) -> (Vec<Period>, Traffic) {
    let safe_view = if VIEWS.contains(&view) { view } else { "day" };
    let mut buckets: BTreeMap<String, Period> = BTreeMap::new();
    for (day_key, day) in daily {
        let entry = crate::store::sum_day(Some(day), nic);
        if entry.up == 0 && entry.down == 0 {
            continue;
        }
        let Some((key, label, start)) = bucket_of(day_key, safe_view) else {
            continue;
        };
        let target = buckets.entry(key.clone()).or_insert_with(|| Period {
            key,
            label,
            start,
            up: 0,
            down: 0,
            total: 0,
        });
        target.up += entry.up;
        target.down += entry.down;
    }
    let mut periods: Vec<Period> = buckets.into_values().collect();
    periods.sort_by(|a, b| b.start.cmp(&a.start));
    periods.truncate(if limit == 0 {
        default_limit(safe_view)
    } else {
        limit
    });
    for period in &mut periods {
        period.total = period.up + period.down;
    }
    let mut summary = Traffic::default();
    for period in &periods {
        summary.up += period.up;
        summary.down += period.down;
    }
    (periods, summary)
}

/// 公开 JSON 协议版本（与 fpk 应用版本无关）。
pub const API_VERSION: i64 = 1;

/// 组装公开接口的错误响应。
fn public_error(status: u16, code: &str, message: &str) -> (u16, Value) {
    (
        status,
        json!({
            "ok": false,
            "apiVersion": API_VERSION,
            "error": { "code": code, "message": message },
        }),
    )
}

/// 组装公开只读接口（`/api/public/overview` 与 `/api/public/report`）的响应。
///
/// 这是公开数据的字段白名单：只输出流量数字与覆盖范围，不输出网口列表、
/// 采集详情、开机标识等页面接口才有的信息。
pub fn public_response(
    pathname: &str,
    params: &BTreeMap<String, String>,
    daily: &BTreeMap<String, DayData>,
    nics: &[String],
    demo: bool,
) -> (u16, Value) {
    let nic_value = params.get("nic").cloned().unwrap_or_else(|| "all".into());
    let nic: Option<String> = if nic_value == "all" {
        None
    } else {
        // 保留的迁移桶 `_legacy` 与未知网口一律 404，不静默当作零流量。
        if nic_value == RESERVED_KEY || !nics.contains(&nic_value) {
            return public_error(404, "nic_not_found", "Network interface not found.");
        }
        Some(nic_value.clone())
    };

    let selected: BTreeMap<String, Traffic> = daily
        .iter()
        .filter(|(_, day)| nic.as_ref().map(|n| day.contains_key(n)).unwrap_or(true))
        .map(|(k, day)| (k.clone(), crate::store::sum_day(Some(day), nic.as_deref())))
        .collect();

    let mut payload = json!({
        "ok": true,
        "apiVersion": API_VERSION,
        "time": crate::datetime::now_epoch(),
        "unit": "bytes",
        "nic": nic_value,
        "demo": demo,
    });

    if pathname.ends_with("/overview") {
        let mut total = Traffic::default();
        for value in selected.values() {
            total.up += value.up;
            total.down += value.down;
        }
        let today = crate::datetime::day_key(crate::datetime::now_epoch());
        let today_traffic = selected.get(&today).copied().unwrap_or_default();
        let keys: Vec<&String> = selected.keys().collect();
        payload["total"] = traffic_json(total.up, total.down);
        payload["today"] = json!({
            "key": today,
            "up": today_traffic.up,
            "down": today_traffic.down,
            "total": today_traffic.total(),
        });
        payload["coverage"] = json!({
            "since": keys.first(),
            "until": keys.last(),
            "days": keys.len(),
        });
    } else {
        let view = params.get("view").cloned().unwrap_or_else(|| "day".into());
        if !VIEWS.contains(&view.as_str()) {
            return public_error(
                400,
                "invalid_parameter",
                "view must be day, week, month, quarter or year.",
            );
        }
        let mut limit = default_limit(&view);
        if let Some(raw) = params.get("limit") {
            match raw.parse::<usize>() {
                Ok(value) if (1..=366).contains(&value) => limit = value,
                _ => {
                    return public_error(
                        400,
                        "invalid_parameter",
                        "limit must be an integer from 1 to 366.",
                    )
                }
            }
        }
        // 把「按网口筛选后的日流量」包回 DayData 结构复用聚合逻辑。
        let owned: BTreeMap<String, DayData> = selected
            .into_iter()
            .map(|(k, traffic)| {
                let mut day = DayData::new();
                day.insert("all".to_string(), traffic);
                (k, day)
            })
            .collect();
        let (periods, summary) = build_report(&owned, &view, limit, Some("all"));
        let list: Vec<Value> = periods
            .iter()
            .map(|p| {
                json!({
                    "key": p.key,
                    "label": p.label,
                    "start": p.start,
                    "up": p.up,
                    "down": p.down,
                    "total": p.total,
                })
            })
            .collect();
        payload["view"] = json!(view);
        payload["limit"] = json!(limit);
        payload["count"] = json!(list.len());
        payload["periods"] = json!(list);
        payload["summary"] = traffic_json(summary.up, summary.down);
    }
    (200, payload)
}

fn traffic_json(up: u64, down: u64) -> Value {
    json!({ "up": up, "down": down, "total": up + down })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    fn day_data(up: u64, down: u64) -> DayData {
        let mut day = DayData::new();
        day.insert("eth0".into(), Traffic { up, down });
        day
    }

    #[test]
    fn week_bucket_starts_on_monday() {
        // 2026-10-08 是周四；所在周的周一是 2026-10-05。
        let (key, _, start) = bucket_of("2026-10-08", "week").unwrap();
        assert_eq!(start, "2026-10-05");
        let monday = parse_day(&start).unwrap();
        assert_eq!(monday.weekday().num_days_from_monday(), 0);
        assert!(key.starts_with("2026-W"));
    }

    #[test]
    fn quarter_and_year_buckets() {
        let (key, _, start) = bucket_of("2026-11-20", "quarter").unwrap();
        assert_eq!(key, "2026-Q4");
        assert_eq!(start, "2026-10-01");
        let (key, _, start) = bucket_of("2026-02-01", "year").unwrap();
        assert_eq!(key, "2026");
        assert_eq!(start, "2026-01-01");
    }

    #[test]
    fn build_report_aggregates_and_truncates() {
        let mut daily = BTreeMap::new();
        daily.insert("2026-10-05".into(), day_data(10, 20));
        daily.insert("2026-10-06".into(), day_data(1, 2));
        daily.insert("2026-10-08".into(), day_data(5, 5));
        // 与上面同属一周，但按 day 视图应各自成行。
        let (periods, summary) = build_report(&daily, "day", 2, None);
        assert_eq!(periods.len(), 2);
        assert_eq!(periods[0].key, "2026-10-08"); // 倒序：最新的在前
                                                  // limit 截断后 summary 只含返回的周期。
        assert_eq!(summary.up, 5 + 1);
        assert_eq!(summary.down, 5 + 2);

        let (periods, summary) = build_report(&daily, "week", 0, None);
        assert_eq!(periods.len(), 1); // 三天同属一周
        assert_eq!(summary.up, 16);
        assert_eq!(summary.down, 27);
    }

    #[test]
    fn public_report_rejects_unknown_nic() {
        let daily = BTreeMap::new();
        let nics = vec!["eth0".to_string()];
        let mut params = BTreeMap::new();
        params.insert("nic".to_string(), "nope".to_string());
        let (code, body) = public_response("/api/public/report", &params, &daily, &nics, false);
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], "nic_not_found");
    }

    #[test]
    fn public_report_rejects_bad_limit() {
        let daily = BTreeMap::new();
        let nics = vec!["eth0".to_string()];
        let mut params = BTreeMap::new();
        params.insert("limit".to_string(), "0".to_string());
        let (code, body) = public_response("/api/public/report", &params, &daily, &nics, false);
        assert_eq!(code, 400);
        assert_eq!(body["error"]["code"], "invalid_parameter");
    }
}
