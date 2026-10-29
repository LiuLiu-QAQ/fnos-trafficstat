//! 流量统计 (trafficstat) —— 飞牛 fnOS 应用服务（Rust 后端）。
//!
//! 只依赖静态编译进二进制的库，不依赖目标机上的 Python／glibc／libsqlite3，
//! 因此在 fnOS(Debian) 上零运行时依赖。
//!
//! ## 模块结构
//!
//! ```text
//! config    运行配置（命令行参数 / TRIM_* 环境变量）
//! collector 网口流量采集（物理网口 / 演示数据）
//! datetime  时间与 ISO 周标识
//! store     按周 SQLite 分库的持久化（db / backup 目录）
//! backup    完整备份、保留清理与恢复
//! hardware  跨架构硬件探测（温度/负载/功耗/频率）
//! monitor   硬件监控的逐秒采样与分钟级批量提交
//! auth      统一网关管理员身份校验
//! api       报表聚合与公开接口响应组装
//! web       HTTP 路由、静态托管与后台任务
//! ```
//!
//! ## 职责
//!
//! 1. 定期读取物理网口累计收发字节，得到「网口上跑过的全部流量」；
//! 2. 把增量按天写入按周分库的 SQLite，长期保留（单位：byte）；
//! 3. 每 12 小时生成完整压缩备份，按 10 份／20 天保留清理；
//! 4. 运行期间每秒探测硬件（温度／负载／功耗／频率），每分钟批量落盘；
//! 5. 提供 JSON 接口并托管前端构建产物。
//!
//! ## 鉴权
//!
//! `/api/public/*` 无需鉴权；`/api/monitor/*`、`/api/admin/*` 只接受
//! 飞牛统一网关转发的已登录管理员身份（`X-Trim-Isadmin: true`）。

mod api;
mod auth;
mod backup;
mod collector;
mod config;
mod datetime;
mod hardware;
mod monitor;
mod store;
mod web;

use std::sync::Arc;

use tracing::{error, info};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let config = config::Config::from_env();
    info!(
        "流量统计启动：端口 {}，数据目录 {}，采样间隔 {}s，模式 {}",
        config.port,
        config.data_dir.display(),
        config.interval_secs,
        config.collector_mode
    );

    let state = match web::AppState::bootstrap(config).await {
        Ok(state) => Arc::new(state),
        Err(err) => {
            error!("启动失败：{err}");
            std::process::exit(1);
        }
    };

    if let Err(err) = web::serve(state).await {
        error!("服务异常退出：{err}");
        std::process::exit(1);
    }
}
