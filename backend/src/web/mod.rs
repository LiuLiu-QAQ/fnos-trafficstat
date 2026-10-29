//! HTTP 服务：路由、运行时状态与后台任务。
//!
//! 模块划分：
//! - 本文件：`AppState`（共享状态）、路由表、后台任务与流量采样循环；
//! - [`pages`]：页面接口（`/api/overview`、`/api/report`）；
//! - [`public_api`]：公开只读接口（`/api/public/*`，无需鉴权）；
//! - [`monitor_api`]：硬件监控接口（仅管理员）；
//! - [`admin_api`]：备份与恢复接口（仅管理员）；
//! - [`static_files`]：前端构建产物托管。
//!
//! ## 鉴权边界
//!
//! `/api/public/*` 无需鉴权；`/api/monitor/*`、`/api/admin/*` 只接受
//! 飞牛统一网关转发的已登录管理员身份（见 [`crate::auth`]）。
//! `/api/overview`、`/api/report` 是页面接口，与公开接口同端口、无鉴权，
//! 会额外暴露网口列表与采集详情；公网发布时只应放行 `/api/public/*`。

pub mod admin_api;
pub mod monitor_api;
pub mod pages;
pub mod public_api;
pub mod static_files;

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, ServiceExt};
use tokio::sync::RwLock;
use tracing::{error, info};

use crate::auth;
use crate::backup::BackupManager;
use crate::collector::{self, Collector, CollectorStatus};
use crate::config::Config;
use crate::datetime::now_epoch;
use crate::monitor::{MonitorSampler, Sink};
use crate::store::Store;

/// 查询参数的统一形态。
pub(crate) type Params = axum::extract::Query<BTreeMap<String, String>>;

/// 全局共享的应用状态，随 `Arc` 交给路由与后台任务。
pub struct AppState {
    pub config: Config,
    pub store: Arc<Store>,
    pub collector: Mutex<Option<Collector>>,
    pub status: Mutex<CollectorStatus>,
    pub sampler: MonitorSampler,
    /// 监控提交回调。恢复数据时先停采样、再在结束时用它重启，
    /// 备份前也用它做一次收尾提交（见 admin_api）。
    pub monitor_sink: Mutex<Option<Sink>>,
    pub backup: BackupManager,
    /// 恢复进行中置位，采样与查询据此短路。
    pub restoring: Arc<RwLock<bool>>,
    /// 「本次运行」的累计增量：网口 -> (up, down)。
    pub session: Mutex<BTreeMap<String, (u64, u64)>>,
    pub session_start: i64,
    /// 是否首次采样（首次只建基线，不计入 session）。
    pub first_sample: Mutex<bool>,
}

impl AppState {
    /// 初始化状态：建存储层、迁移旧 JSON 数据、准备备份管理器。
    /// 迁移失败不阻止启动（保留原文件、记录日志），但会继续写入新库。
    pub async fn bootstrap(config: Config) -> Result<Self, String> {
        let store = Store::new(&config.data_dir);
        match store.migrate_json_if_needed() {
            Ok(days) => {
                if days > 0 {
                    info!("旧数据迁移完成：{days} 天");
                }
            }
            Err(err) => {
                error!("旧数据迁移失败，已保留原 JSON 文件：{err}");
            }
        }
        let backup = BackupManager::new(&config.data_dir, &store.db_dir, &store.backup_dir);
        Ok(AppState {
            store: Arc::new(store),
            collector: Mutex::new(None),
            status: Mutex::new(CollectorStatus::default()),
            sampler: MonitorSampler::new(),
            monitor_sink: Mutex::new(None),
            backup,
            restoring: Arc::new(RwLock::new(false)),
            session: Mutex::new(BTreeMap::new()),
            session_start: now_epoch(),
            first_sample: Mutex::new(true),
            config,
        })
    }
}

/// 组装路由、启动后台任务并监听端口。
pub async fn serve(state: Arc<AppState>) -> Result<(), String> {
    let www_dir = state.config.www_dir.clone();
    let app = Router::new()
        // 页面接口
        .route("/api/overview", get(pages::overview))
        .route("/api/report", get(pages::report))
        // 公开只读接口（无需鉴权）
        .route("/api/public/overview", get(public_api::overview))
        .route("/api/public/report", get(public_api::report))
        // 硬件监控（仅管理员）
        .route("/api/monitor/live", get(monitor_api::live))
        .route("/api/monitor/history", get(monitor_api::history))
        .route("/api/monitor/export.csv", get(monitor_api::export_csv))
        // 备份与恢复（仅管理员）
        .route("/api/admin/backups", get(admin_api::backup_list))
        .route("/api/admin/backup", post(admin_api::backup_create))
        .route("/api/admin/restore", post(admin_api::restore))
        // 设置（仅管理员）
        .route(
            "/api/admin/settings",
            get(admin_api::settings_get).post(admin_api::settings_set),
        )
        // 静态资源兜底
        .fallback(get(move |uri: axum::http::Uri| {
            let dir = www_dir.clone();
            async move { static_files::serve(dir, uri.path()).await }
        }))
        .with_state(state.clone());

    start_background_tasks(state.clone()).await;

    let addr: SocketAddr = format!("{}:{}", state.config.bind, state.config.port)
        .parse()
        .map_err(|e| format!("监听地址非法：{e}"))?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("监听端口失败：{e}"))?;
    info!("HTTP 已监听 http://{}", addr);

    // 统一网关以 /app/trafficstat 前缀转发（不剥前缀），在路由之前剥掉再分发，
    // 使直连端口与经网关两种访问方式共用同一套路由。
    // 必须用 ServiceBuilder 在路由前包裹整个服务再 into_make_service（axum 官方
    // 的“路由前重写 URI”模式）；Router::layer 是路由后逐路由包裹，剥不动前缀。
    let app = tower::ServiceBuilder::new()
        .layer(axum::middleware::from_fn(strip_gateway_prefix))
        .service(app);
    axum::serve(listener, app.into_make_service())
        .await
        .map_err(|e| e.to_string())
}

/// 启动全部后台任务：采集器初始化、监控采样、流量采样循环、备份调度。
async fn start_background_tasks(state: Arc<AppState>) {
    // 采集器初始化（演示模式顺带补一份历史数据）。
    init_collector(&state);
    if state.config.collector_mode == "demo" {
        seed_demo_history(&state);
    }
    // 首次流量采样：只建基线。
    sample_once(&state);

    // 硬件监控：每秒采样、每分钟批量落库。sink 持锁写库，恢复期间短路。
    let sink_store = state.store.clone();
    let restoring = state.restoring.clone();
    let sink: Sink = Arc::new(
        move |batch: &[crate::monitor::Sample]| -> Result<(), String> {
            if let Ok(flag) = restoring.try_read() {
                if *flag {
                    return Err("正在恢复数据，采样写入已暂停".into());
                }
            }
            for sample in batch {
                sink_store.record_monitor_sample(sample.t, &sample.readings)?;
            }
            Ok(())
        },
    );
    *state.monitor_sink.lock().unwrap() = Some(sink.clone());
    state.sampler.start(sink);

    // 流量采样循环。
    let traffic_state = state.clone();
    tokio::spawn(async move {
        let interval = std::time::Duration::from_secs(traffic_state.config.interval_secs);
        loop {
            tokio::time::sleep(interval).await;
            sample_once(&traffic_state);
        }
    });

    // 备份调度循环：每 5 分钟检查一次是否到了 12 小时节点。
    let backup_state = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(300)).await;
            if backup_state.backup.due() {
                // 失败已在 create_backup 内记录日志，这里不额外处理。
                let _ = admin_api::create_backup(&backup_state, "auto");
            }
        }
    });
}

/// 演示历史：仅当没有任何历史数据时，生成最近 75 天的按天数据，
/// 让界面一打开就有完整的报表可看。
fn seed_demo_history(state: &Arc<AppState>) {
    let store = &state.store;
    let (_, _, days) = store.coverage().unwrap_or((None, None, 0));
    if days > 0 {
        return;
    }
    let ifaces = {
        let guard = state.collector.lock().unwrap();
        match guard.as_ref() {
            Some(Collector::Demo(demo)) => demo.ifaces.clone(),
            _ => vec!["eth0".to_string()],
        }
    };
    let weights: BTreeMap<&str, f64> = [("eth0", 1.0), ("eth1", 0.35), ("wlan0", 0.12)]
        .into_iter()
        .collect();
    // mulberry32：与 DemoCollector 相同的随机数，曲线可复现。
    let mut seed: u64 = 20261003;
    let mut rand = || {
        seed = seed.wrapping_add(0x6D2B79F5);
        let mut value = seed;
        value = (value ^ (value >> 15)).wrapping_mul(value | 1);
        value ^= value.wrapping_add((value ^ (value >> 7)).wrapping_mul(value | 61));
        ((value ^ (value >> 14)) as u32) as f64 / 4294967296.0
    };
    let today = crate::datetime::local_date(now_epoch());
    use chrono::Datelike;
    for offset in (0..75).rev() {
        let Some(day) = today.checked_sub_signed(chrono::Duration::days(offset)) else {
            continue;
        };
        // 周末流量略高，模拟家庭 NAS 的真实节奏。
        let boost = if day.weekday().num_days_from_monday() >= 5 {
            1.35
        } else {
            1.0
        };
        for nic in &ifaces {
            let weight = weights.get(nic.as_str()).copied().unwrap_or(0.5);
            let down = (rand().powf(1.6) * 180.0 + 25.0) * 1024.0 * 1024.0 * boost * weight;
            let up = down * (0.05 + rand() * 0.4);
            let _ = store.add(
                &day.format("%Y-%m-%d").to_string(),
                nic,
                up as u64,
                down as u64,
            );
        }
    }
    info!("演示模式：已生成 75 天历史样本");
}

/// 按配置初始化采集器，结论写进状态（前端工具栏可见）。
fn init_collector(state: &Arc<AppState>) {
    let mut status = state.status.lock().unwrap();
    status.interval = state.config.interval_secs;
    if state.config.collector_mode == "demo" {
        let demo = collector::DemoCollector::new();
        status.kind = "demo".into();
        status.state = "ok".into();
        status.detail = "演示数据（不是真实流量）".into();
        status.ifaces = demo.ifaces.clone();
        *state.collector.lock().unwrap() = Some(Collector::Demo(demo));
        return;
    }
    if !cfg!(target_os = "linux") {
        status.state = "error".into();
        status.error =
            "当前系统不是 Linux，没有 /proc/net/dev 可读；本地预览请加 --collector demo".into();
        return;
    }
    match collector::NicCollector::resolve(&state.config.iface, &mut status) {
        Ok(nic) => {
            status.kind = "nic".into();
            status.state = "ok".into();
            status.detail = format!("物理网口 {}", nic.ifaces.join(", "));
            status.ifaces = nic.ifaces.clone();
            if nic.container_hint {
                status.warn =
                    "没有发现物理网口，读到的可能是容器自己的网卡；容器部署请用 host 网络模式"
                        .into();
            }
            *state.collector.lock().unwrap() = Some(Collector::Nic(nic));
        }
        Err(err) => {
            status.state = "error".into();
            status.error = err;
        }
    }
}

/// 一轮流量采样：读累计值、与基线做差、同事务提交增量与基线。
///
/// 三种情形：
/// 1. 正常：差值计入当天与「本次运行」；
/// 2. 服务停过（基线时间距现在超过 4 个采样间隔）：增量按天均摊补记，
///    不计入「本次运行」；
/// 3. 计数器变小（网卡重启／热插拔）：丢弃本轮差值，只重建基线。
fn sample_once(state: &Arc<AppState>) {
    // 恢复进行中拿不到读锁就跳过本轮。
    if state.restoring.try_read().map(|g| *g).unwrap_or(true) {
        return;
    }
    let readings = {
        let mut guard = state.collector.lock().unwrap();
        match guard.as_mut() {
            Some(collector) => match collector.read_each() {
                Ok(readings) => readings,
                Err(err) => {
                    let mut status = state.status.lock().unwrap();
                    status.state = "error".into();
                    status.error = err;
                    return;
                }
            },
            None => return,
        }
    };

    let now = now_epoch();
    let baseline = state.store.read_baseline().unwrap_or_default();
    let mut deltas = BTreeMap::new();

    for (nic, (up, down)) in &readings {
        let previous = baseline.get(nic);
        let (mut delta_up, mut delta_down) = (0i64, 0i64);
        if let Some((prev_up, prev_down, prev_ts)) = previous {
            if *up >= *prev_up && *down >= *prev_down {
                delta_up = (*up - *prev_up) as i64;
                delta_down = (*down - *prev_down) as i64;
                if now - *prev_ts > state.config.interval_secs as i64 * 4 {
                    // 服务停过：把这一段均摊到跨越的每一天，不计入「本次运行」。
                    let _ = state.store.add_range(
                        *prev_ts,
                        now,
                        nic,
                        delta_up.max(0) as u64,
                        delta_down.max(0) as u64,
                    );
                    delta_up = 0;
                    delta_down = 0;
                }
            }
        }
        let _ = state
            .store
            .persist_sample(now, nic, delta_up, delta_down, *up, *down);
        deltas.insert(nic.clone(), (delta_up, delta_down));
    }

    // 「本次运行」= 服务启动后累加的增量；首次采样只建基线，不计入。
    let mut first = state.first_sample.lock().unwrap();
    if !*first {
        let mut session = state.session.lock().unwrap();
        for (nic, (delta_up, delta_down)) in &deltas {
            if *delta_up <= 0 && *delta_down <= 0 {
                continue;
            }
            let slot = session.entry(nic.clone()).or_insert((0, 0));
            slot.0 += (*delta_up).max(0) as u64;
            slot.1 += (*delta_down).max(0) as u64;
        }
    }
    *first = false;

    let mut status = state.status.lock().unwrap();
    status.state = "ok".into();
    status.error.clear();
    status.ifaces = readings.keys().cloned().collect();
}

/// 解析查询参数里的 `nic`：空或 `all` 表示全部网口。
pub(crate) fn pick_nic(params: &BTreeMap<String, String>) -> Option<String> {
    let raw = params.get("nic").cloned().unwrap_or_default();
    if raw.is_empty() || raw == "all" {
        None
    } else {
        Some(raw)
    }
}

/// 统一网关的应用前缀（与 `fpk/app/ui/config` 里的 `gatewayPrefix` 一致）。
pub const GATEWAY_PREFIX: &str = "/app/trafficstat";

/// 剥除网关前缀的中间件：
/// - `/app/trafficstat/api/...` → `/api/...`（带查询串原样保留）；
/// - `/app/trafficstat`（无斜杠）→ 301 到 `/app/trafficstat/`，
///   保证页面内相对路径（`api/...`、`./assets/...`）在文档地址下正确解析；
/// - 其余路径不动，直连端口的访问方式完全不受影响。
async fn strip_gateway_prefix(
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let path = req.uri().path().to_string();
    if path == GATEWAY_PREFIX {
        let location = format!("{GATEWAY_PREFIX}/");
        return Response::builder()
            .status(StatusCode::MOVED_PERMANENTLY)
            .header("Location", location)
            .body(axum::body::Body::empty())
            .unwrap_or_else(|_| StatusCode::MOVED_PERMANENTLY.into_response());
    }
    if let Some(rest) = path.strip_prefix(GATEWAY_PREFIX) {
        let rest = if rest.is_empty() { "/" } else { rest };
        let target = match req.uri().query() {
            Some(query) => format!("{rest}?{query}"),
            None => rest.to_string(),
        };
        if let Ok(uri) = target.parse::<axum::http::Uri>() {
            *req.uri_mut() = uri;
        }
    }
    next.run(req).await
}

/// 统一的管理员校验：未通过则返回 403 响应。
pub(crate) fn require_admin(headers: &axum::http::HeaderMap) -> Option<Response> {
    if auth::gateway_admin(headers) {
        None
    } else {
        Some(json_response(
            403,
            serde_json::json!({"ok": false, "error": "需要已登录的飞牛管理员身份（请通过统一网关访问）。"}),
        ))
    }
}

/// JSON 响应。
pub(crate) fn json_response(code: u16, payload: serde_json::Value) -> Response {
    let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(payload)).into_response()
}

/// 纯文本响应。
pub(crate) fn text_response(code: u16, text: &str) -> Response {
    let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    Response::builder()
        .status(status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .body(axum::body::Body::from(text.to_string()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(test)]
mod gateway_prefix_tests {
    use super::*;
    use axum::routing::get;
    use tower::ServiceExt;

    fn probe_router(
    ) -> impl tower::Service<axum::extract::Request, Response = Response, Error = std::convert::Infallible>
    {
        tower::ServiceBuilder::new()
            .layer(axum::middleware::from_fn(strip_gateway_prefix))
            .service(Router::new().route("/", get(|| async { "/" })).route(
                "/probe",
                get(|uri: axum::http::Uri| async move { uri.to_string() }),
            ))
    }

    fn request(uri: &str) -> axum::extract::Request {
        axum::http::Request::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn strips_prefix_and_keeps_query() {
        let res = probe_router()
            .oneshot(request("/app/trafficstat/probe?a=1&b=2"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"/probe?a=1&b=2");
    }

    #[tokio::test]
    async fn prefix_root_maps_to_root() {
        let res = probe_router()
            .oneshot(request("/app/trafficstat/"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"/");
    }

    #[tokio::test]
    async fn bare_prefix_redirects_with_slash() {
        let res = probe_router()
            .oneshot(request("/app/trafficstat"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::MOVED_PERMANENTLY);
        let expected = format!("{GATEWAY_PREFIX}/");
        let location = res.headers().get("Location").and_then(|v| v.to_str().ok());
        assert_eq!(location, Some(expected.as_str()));
    }

    #[tokio::test]
    async fn direct_paths_pass_through() {
        let res = probe_router()
            .oneshot(request("/probe?direct=1"))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"/probe?direct=1");
    }
}
