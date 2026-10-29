//! 运行配置：命令行参数优先，其次环境变量（飞牛用 TRIM_* 传进来），最后默认值。

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub bind: String,
    pub data_dir: PathBuf,
    /// 流量采样间隔（秒）。与硬件监控的每秒采样相互独立。
    pub interval_secs: u64,
    pub iface: String,
    pub collector_mode: String,
    /// 前端构建产物目录（fpk 布局下是 app/www）。
    pub www_dir: PathBuf,
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    let flag = format!("--{name}");
    let mut index = 0;
    while index < args.len() {
        if args[index] == flag {
            return args.get(index + 1).cloned();
        }
        index += 1;
    }
    None
}

fn pick(args: &[String], name: &str, env_name: &str, default: &str) -> String {
    if let Some(value) = arg_value(args, name) {
        if !value.is_empty() {
            return value;
        }
    }
    if let Ok(value) = std::env::var(env_name) {
        if !value.is_empty() {
            return value;
        }
    }
    default.to_string()
}

impl Config {
    pub fn from_env() -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();

        // 二进制位于 <app>/bin/<arch>/trafficstat，前端在 <app>/www。
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
        let bin_dir = exe
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let arch_dir = bin_dir
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| bin_dir.clone());
        let app_dir = arch_dir
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| arch_dir.clone());

        let default_data = app_dir
            .parent()
            .map(|p| p.join("_data"))
            .unwrap_or_else(|| PathBuf::from("_data"));

        let port = pick(&args, "port", "TRIM_SERVICE_PORT", "8788")
            .parse::<u16>()
            .unwrap_or(8788);
        let interval = pick(&args, "interval", "TRAFFIC_INTERVAL", "15")
            .parse::<u64>()
            .unwrap_or(15)
            .max(5);

        Config {
            port,
            bind: pick(&args, "bind", "TRAFFIC_BIND", "0.0.0.0"),
            data_dir: PathBuf::from(pick(
                &args,
                "data",
                "TRIM_PKGVAR",
                &default_data.to_string_lossy(),
            )),
            interval_secs: interval,
            iface: pick(&args, "iface", "TRAFFIC_IFACE", ""),
            collector_mode: pick(&args, "collector", "TRAFFIC_COLLECTOR", "auto").to_lowercase(),
            www_dir: {
                // 优先用命令行/环境变量指定的前端目录，便于本地开发与非常规布局。
                let explicit = pick(&args, "www", "TRAFFIC_WWW", "");
                if explicit.is_empty() {
                    app_dir.join("www")
                } else {
                    PathBuf::from(explicit)
                }
            },
        }
    }
}
