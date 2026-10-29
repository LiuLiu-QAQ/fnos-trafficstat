//! 备份与恢复接口（仅管理员）。
//!
//! 备份前先对监控缓冲做一次收尾提交（让备份包含最近一批已采样但未落盘的
//! 记录）；恢复会先暂停监控采样，结束后自动重启——这是设计文档
//! （docs/storage-monitoring-feasibility.md §3.4／§4.2）要求的节奏。

use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use serde_json::json;
use tracing::info;

use super::{json_response, require_admin, AppState};
use crate::monitor::Sink;

/// `GET /api/admin/backups`：备份列表与调度状态。
pub(crate) async fn backup_list(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    let settings = state.backup.read_settings();
    let items = crate::backup::list_backups(&state.backup.backup_dir);
    json_response(
        200,
        json!({
            "ok": true,
            "backups": items,
            "due": state.backup.due(),
            "intervalHours": settings.interval_hours,
            "lastRun": state.backup.last_run(),
        }),
    )
}

/// `GET /api/admin/settings`：应用版本与备份策略设置。
pub(crate) async fn settings_get(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    let settings = state.backup.read_settings();
    json_response(
        200,
        json!({
            "ok": true,
            "version": env!("CARGO_PKG_VERSION"),
            "backup": {
                "intervalHours": settings.interval_hours,
                "keepCount": settings.keep_count,
                "keepDays": settings.keep_days,
                "lastRun": state.backup.last_run(),
            },
        }),
    )
}

/// `POST /api/admin/settings`：更新备份策略设置（立即持久化并生效）。
pub(crate) async fn settings_set(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::Json<serde_json::Value>,
) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    let mut settings = state.backup.read_settings();
    if let Some(v) = body.get("intervalHours") {
        match v.as_i64() {
            Some(hours) => settings.interval_hours = hours,
            None => {
                return json_response(
                    400,
                    json!({"ok": false, "error": "intervalHours 必须是整数"}),
                )
            }
        }
    }
    if let Some(v) = body.get("keepCount") {
        match v.as_u64() {
            Some(count) => settings.keep_count = count as usize,
            None => {
                return json_response(400, json!({"ok": false, "error": "keepCount 必须是整数"}))
            }
        }
    }
    if let Some(v) = body.get("keepDays") {
        match v.as_i64() {
            Some(days) => settings.keep_days = days,
            None => {
                return json_response(400, json!({"ok": false, "error": "keepDays 必须是整数"}))
            }
        }
    }
    if let Err(err) = settings.validate() {
        return json_response(400, json!({"ok": false, "error": err}));
    }
    match state.backup.write_settings(&settings) {
        Ok(()) => {
            info!("备份设置已更新：{settings:?}");
            json_response(
                200,
                json!({"ok": true, "backup": {
                    "intervalHours": settings.interval_hours,
                    "keepCount": settings.keep_count,
                    "keepDays": settings.keep_days,
                    "lastRun": state.backup.last_run(),
                }}),
            )
        }
        Err(err) => json_response(500, json!({"ok": false, "error": err})),
    }
}

/// `POST /api/admin/backup`：手动生成一份完整备份。
pub(crate) async fn backup_create(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    match create_backup(&state, "manual") {
        Ok(info) => json_response(200, json!({"ok": true, "backup": info})),
        Err(err) => json_response(500, json!({"ok": false, "error": err})),
    }
}

/// 生成一份备份（手动／自动共用）：先收尾提交监控缓冲，再打包。
pub(crate) fn create_backup(
    state: &Arc<AppState>,
    kind: &str,
) -> Result<crate::backup::BackupInfo, String> {
    if let Some(sink) = state.monitor_sink.lock().unwrap().as_ref() {
        state.sampler.flush(sink);
    }
    let result = state.backup.create(kind);
    if let Err(err) = &result {
        tracing::error!("{kind}备份失败：{err}");
    }
    result
}

/// `POST /api/admin/restore`：从指定备份恢复周库（覆盖语义）。
///
/// 流程：置恢复标志 → 停止监控采样（丢弃未提交缓冲，避免写进旧库）→
/// 导入备份 → 清恢复标志 → 用正式 sink 重启采样。
pub(crate) async fn restore(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::Json<serde_json::Value>,
) -> Response {
    if let Some(denied) = require_admin(&headers) {
        return denied;
    }
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.starts_with('.') {
        return json_response(400, json!({"ok": false, "error": "备份名称非法"}));
    }
    let path = state.backup.backup_dir.join(&name);
    if !path.is_file() {
        return json_response(404, json!({"ok": false, "error": "备份不存在"}));
    }
    {
        let mut flag = state.restoring.write().await;
        if *flag {
            return json_response(409, json!({"ok": false, "error": "已有恢复正在进行"}));
        }
        *flag = true;
    }
    // 空 sink：停止采样并丢弃未提交样本。恢复期间在当前线程上同步执行，
    // 让采样循环与查询自然停摆。
    let noop: Sink = Arc::new(|_: &[crate::monitor::Sample]| -> Result<(), String> { Ok(()) });
    state.sampler.stop(&noop);
    let result = state.backup.restore(&path, || {});
    {
        let mut flag = state.restoring.write().await;
        *flag = false;
    }
    // 无论恢复成败都重启采样；sink 缺失（理论上不会发生）只记录警告。
    let sink = state.monitor_sink.lock().unwrap().clone();
    match sink {
        Some(sink) => state.sampler.start(sink),
        None => tracing::warn!("监控 sink 缺失，恢复后未能重启采样"),
    }
    match result {
        Ok(()) => {
            info!("已从备份恢复：{name}");
            json_response(200, json!({"ok": true, "restored": name}))
        }
        Err(err) => json_response(500, json!({"ok": false, "error": err})),
    }
}
