//! 页面接口：应用界面专用的总览与报表。
//!
//! 与公开接口相比多返回网口列表、采集器状态、「本次运行」等运维信息；
//! 无鉴权，公网发布时应只放行 `/api/public/*`。

use std::sync::Arc;

use axum::extract::State;
use axum::response::Response;
use serde_json::json;

use super::{json_response, pick_nic, AppState, Params};
use crate::api;
use crate::datetime::{day_key, local_date, now_epoch};

/// `GET /api/overview`：今日／昨日／累计／覆盖范围／采集器状态／本次运行。
pub(crate) async fn overview(State(state): State<Arc<AppState>>, params: Params) -> Response {
    let store = &state.store;
    let nic = pick_nic(&params);
    let daily = store.all_daily().unwrap_or_default();
    let today = day_key(now_epoch());
    // 用日历减一天而不是 now-86400：夏令时切换日两者会差出一天。
    let yesterday = local_date(now_epoch())
        .pred_opt()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| today.clone());
    let today_traffic = crate::store::sum_day(daily.get(&today), nic.as_deref());
    let yesterday_traffic = crate::store::sum_day(daily.get(&yesterday), nic.as_deref());
    let total = store.total(nic.as_deref()).unwrap_or_default();
    let (since, until, days) = store.coverage().unwrap_or((None, None, 0));
    let mut nics = state.status.lock().unwrap().ifaces.clone();
    for name in store.nics().unwrap_or_default() {
        if !nics.contains(&name) {
            nics.push(name);
        }
    }
    let status = state.status.lock().unwrap();
    let session = state.session.lock().unwrap();
    let (mut session_up, mut session_down) = (0u64, 0u64);
    for (name, (up, down)) in session.iter() {
        if nic.as_deref().map(|n| n == name).unwrap_or(true) {
            session_up += up;
            session_down += down;
        }
    }
    let payload = json!({
        "ok": true,
        "time": now_epoch(),
        "nic": nic.clone().unwrap_or_else(|| "all".into()),
        "nics": nics,
        "session": { "up": session_up, "down": session_down, "startedAt": state.session_start },
        "boot": { "id": crate::collector::read_boot_id(), "startedAt": crate::collector::read_boot_time() },
        "today": { "key": today, "up": today_traffic.up, "down": today_traffic.down },
        "yesterday": { "key": yesterday, "up": yesterday_traffic.up, "down": yesterday_traffic.down },
        "total": { "up": total.up, "down": total.down },
        "coverage": { "since": since, "until": until, "days": days },
        "collector": {
            "mode": state.config.collector_mode,
            "type": status.kind,
            "detail": status.detail,
            "warn": status.warn,
            "ifaces": status.ifaces,
            "state": status.state,
            "error": status.error,
            "interval": status.interval,
            "lastSample": now_epoch(),
        },
    });
    json_response(200, payload)
}

/// `GET /api/report`：日／周／月／季／年报表。
pub(crate) async fn report(State(state): State<Arc<AppState>>, params: Params) -> Response {
    let store = &state.store;
    let view = params.get("view").cloned().unwrap_or_else(|| "day".into());
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let nic = pick_nic(&params);
    let daily = store.all_daily().unwrap_or_default();
    let (periods, summary) = api::build_report(&daily, &view, limit, nic.as_deref());
    json_response(
        200,
        json!({
            "ok": true,
            "nic": nic.unwrap_or_else(|| "all".into()),
            "view": view,
            "periods": periods,
            "summary": { "up": summary.up, "down": summary.down, "total": summary.total() },
        }),
    )
}
