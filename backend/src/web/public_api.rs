//! 公开只读接口：向第三方暴露的最小流量数据集。
//!
//! 字段白名单由 [`crate::api::public_response`] 统一组装，
//! 语义与限制见 docs/public-api.md。

use std::sync::Arc;

use axum::extract::State;
use axum::response::Response;

use super::{json_response, AppState, Params};
use crate::api;

/// `GET /api/public/overview`：累计、今日上传／下载与历史覆盖范围。
pub(crate) async fn overview(State(state): State<Arc<AppState>>, params: Params) -> Response {
    common(&state, "/api/public/overview", &params)
}

/// `GET /api/public/report`：日／周／月／季／年报表。
pub(crate) async fn report(State(state): State<Arc<AppState>>, params: Params) -> Response {
    common(&state, "/api/public/report", &params)
}

fn common(
    state: &Arc<AppState>,
    path: &str,
    params: &std::collections::BTreeMap<String, String>,
) -> Response {
    let daily = state.store.all_daily().unwrap_or_default();
    let nics = state.store.nics().unwrap_or_default();
    let demo = state.config.collector_mode == "demo";
    let (code, payload) = api::public_response(path, params, &daily, &nics, demo);
    json_response(code, payload)
}
