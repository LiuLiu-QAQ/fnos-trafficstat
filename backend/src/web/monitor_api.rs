//! 硬件监控接口（仅管理员）：实时值、历史序列与 CSV 导出。
//!
//! 数据来源按时间窗口自动切换：
//! - 不超过 1 小时：内存缓冲（含未提交样本），无延迟；
//! - 超过 1 小时：数据库（多周库聚合），行数据由
//!   [`crate::store::rows_to_samples`] 还原成与实时采样相同的结构。

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde_json::json;

use super::{json_response, require_admin, text_response, AppState, Params};
use crate::datetime::now_epoch;
use crate::monitor::{Sample, HOUR_SECONDS};
use crate::store::rows_to_samples;

/// `GET /api/monitor/live`：最新一次采样、最近一小时最高值与采样统计。
pub(crate) async fn live(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    let latest = state.sampler.latest();
    let sample = latest.as_ref().map(|s| s.readings.clone());
    json_response(
        200,
        json!({
            "ok": true,
            "time": now_epoch(),
            "available": latest.is_some(),
            "sample": sample,
            "hourMax": state.sampler.hour_max(),
            "categories": crate::hardware::CATEGORIES,
            "devices": crate::hardware::DEVICES,
            "stats": state.sampler.stats(),
        }),
    )
}

/// 解析窗口参数，返回 (end, span)，缺省为「现在／最近一小时」。
fn window_params(params: &std::collections::BTreeMap<String, String>) -> (i64, i64) {
    let end = params
        .get("end")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or_else(now_epoch);
    let span = params
        .get("span")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(3600)
        .max(1);
    (end, span)
}

/// 取一个时间窗口的监控样本，返回 (样本, 数据来源)。
fn monitor_window(state: &AppState, end: i64, span: i64) -> (Vec<Sample>, &'static str) {
    if span <= HOUR_SECONDS {
        (state.sampler.merge_window(span + 1), "memory")
    } else {
        let rows = state
            .store
            .read_monitor_samples(end - span, end)
            .unwrap_or_default();
        (rows_to_samples(rows), "db")
    }
}

/// `GET /api/monitor/history?span=秒`：按指标分类展开的时间序列。
pub(crate) async fn history(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    params: Params,
) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    let (end, span) = window_params(&params);
    let (mut samples, source) = monitor_window(&state, end, span);
    samples.retain(|s| s.t >= end - span && s.t <= end);
    let series = build_series(&samples);
    json_response(
        200,
        json!({
            "ok": true,
            "source": source,
            "start": end - span,
            "end": end,
            "count": samples.len(),
            "series": series,
        }),
    )
}

/// `GET /api/monitor/export.csv?span=秒`：当前窗口的 CSV 导出。
pub(crate) async fn export_csv(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    params: Params,
) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    let (end, span) = window_params(&params);
    let (mut samples, _) = monitor_window(&state, end, span);
    samples.retain(|s| s.t >= end - span && s.t <= end);

    // BOM + UTF-8：让 Excel 直接打开不乱码。
    let mut body = String::from("\u{feff}时间,类别,设备,数值,单位\n");
    for series in build_series(&samples) {
        let category = series
            .get("category")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let device = series.get("device").and_then(|v| v.as_str()).unwrap_or("");
        let unit = series.get("unit").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(points) = series.get("points").and_then(|v| v.as_array()) {
            for point in points {
                let t = point.get("t").and_then(|v| v.as_i64()).unwrap_or(0);
                let value = point.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0);
                body.push_str(&format!(
                    "{},{},{},{},{}\n",
                    format_time(t),
                    csv_safe(category),
                    csv_safe(device),
                    value,
                    unit
                ));
            }
        }
    }
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/csv; charset=utf-8")
        .header(
            "Content-Disposition",
            "attachment; filename=\"trafficstat-monitor.csv\"",
        )
        .body(Body::from(body))
        .unwrap_or_else(|_| text_response(500, "生成 CSV 失败"))
}

/// 把样本展开为 分类 × 设备 的时间序列（绘图用）。
fn build_series(samples: &[Sample]) -> Vec<serde_json::Value> {
    let mut series = Vec::new();
    for category in crate::hardware::CATEGORIES {
        for device in crate::hardware::DEVICES {
            let mut points = Vec::new();
            let mut unit = String::new();
            for sample in samples {
                let Some(entry) = sample.readings.get(category).and_then(|v| v.get(device)) else {
                    continue;
                };
                if !entry
                    .get("available")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    continue;
                }
                let Some(value) = entry.get("value").and_then(|v| v.as_f64()) else {
                    continue;
                };
                if unit.is_empty() {
                    unit = entry
                        .get("unit")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                }
                points.push(json!({ "t": sample.t, "value": value }));
            }
            series.push(json!({
                "category": category,
                "device": device,
                "unit": unit,
                "points": points,
            }));
        }
    }
    series
}

/// CSV 公式注入防护：以 =、+、-、@ 等开头的字段加单引号前缀。
fn csv_safe(text: &str) -> String {
    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_string()
    }
}

fn format_time(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_safe_escapes_formula_prefixes() {
        assert_eq!(csv_safe("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(csv_safe("+1"), "'+1");
        assert_eq!(csv_safe("temperature"), "temperature");
    }

    #[test]
    fn build_series_skips_unavailable() {
        let readings = json!({
            "temperature": {
                "cpu": { "available": true, "value": 50.0, "unit": "°C" },
                "gpu": { "available": false, "value": null, "unit": "" }
            }
        });
        let samples = vec![Sample {
            id: "1".into(),
            t: 100,
            readings,
        }];
        let series = build_series(&samples);
        let cpu = series
            .iter()
            .find(|s| s["category"] == "temperature" && s["device"] == "cpu")
            .unwrap();
        assert_eq!(cpu["points"].as_array().unwrap().len(), 1);
        let gpu = series
            .iter()
            .find(|s| s["category"] == "temperature" && s["device"] == "gpu")
            .unwrap();
        assert!(gpu["points"].as_array().unwrap().is_empty());
    }
}
