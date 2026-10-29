//! 跨架构硬件能力探测。
//!
//! ## 原则
//!
//! - 只使用实际可读的系统接口，不硬编码型号，不安装驱动、不提权；
//! - 缺少能力时对应指标标记为「不支持」并留空值，不显示假 0、不影响其他指标；
//! - 本模块所有函数都不 panic，探测失败一律降级为「不支持」。
//!
//! ## 分类
//!
//! 温度／负载／功耗／频率四类，每类都保留 CPU 与 GPU；FPS 不采集。
//! 数值单位由各指标自身给出（°C、%、W、MHz），与流量的 byte 口径相互独立。
//!
//! ## 数据来源
//!
//! - 温度：`/sys/class/hwmon/*/temp*_input`（毫摄氏度）、
//!   `/sys/class/thermal/*/temp` 兜底；
//! - 负载：`/proc/stat` 的 `cpu` 行两次采样求差；GPU 读 DRM `gpu_busy_percent`；
//! - 功耗：`/sys/class/hwmon/*/power*_input`（微瓦）；
//! - 频率：`/sys/devices/system/cpu/cpu*/cpufreq`（kHz）、hwmon `freq*_input` 兜底。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

/// 监控指标分类，顺序即前端展示顺序。
pub const CATEGORIES: [&str; 4] = ["temperature", "load", "power", "frequency"];
/// 每类下的设备栏位。
pub const DEVICES: [&str; 2] = ["cpu", "gpu"];

const HWMON: &str = "/sys/class/hwmon";
const THERMAL: &str = "/sys/class/thermal";
const CPU_FREQ: &str = "/sys/devices/system/cpu";
const PROC_STAT: &str = "/proc/stat";

/// 单个指标的读数：可用则为数值 + 单位 + 来源，不可用则整体留空。
#[derive(Debug, Clone, Serialize)]
pub struct Reading {
    pub available: bool,
    pub value: Option<f64>,
    pub unit: String,
    pub source: String,
}

impl Reading {
    pub fn ok(value: f64, unit: &str, source: &str) -> Self {
        Reading {
            available: true,
            value: Some(value),
            unit: unit.to_string(),
            source: source.to_string(),
        }
    }

    pub fn unsupported() -> Self {
        Reading {
            available: false,
            value: None,
            unit: String::new(),
            source: String::new(),
        }
    }
}

/// 主板上的额外温度传感器（CPU/GPU 之外），名字如 `acpitz/acpitz-zone0`。
#[derive(Debug, Clone, Serialize)]
pub struct ExtraTemp {
    pub name: String,
    pub value: f64,
    pub unit: String,
    pub source: String,
}

/// 一次完整探测的结果；结构即监控接口的 JSON 形状。
#[derive(Debug, Clone, Serialize)]
pub struct ProbeResult {
    pub temperature: CategoryReadings,
    pub load: CategoryReadings,
    pub power: CategoryReadings,
    pub frequency: CategoryReadings,
    #[serde(rename = "extraTemperatures")]
    pub extra_temperatures: Vec<ExtraTemp>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryReadings {
    pub cpu: Reading,
    pub gpu: Reading,
}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// 读取数值并按 `scale` 换算（sysfs 里多为毫单位、微单位）。
fn read_scaled(path: &Path, scale: f64) -> Option<f64> {
    let text = read_text(path)?;
    text.parse::<f64>().ok().map(|v| v / scale)
}

/// 列出 hwmon 设备：(目录, 名字)。按目录名排序保证探测顺序稳定。
fn hwmon_dirs() -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(HWMON) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = read_text(&path.join("name"))
            .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
        out.push((path, name));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// 列出 thermal zone：(目录, 类型)。作为 hwmon 读不到时的兜底。
fn thermal_zones() -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(THERMAL) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = read_text(&path.join("type"))
            .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
        out.push((path, name));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// 设备名模糊匹配（不区分大小写的子串匹配）。
fn matches(name: &str, keys: &[&str]) -> bool {
    let lowered = name.to_lowercase();
    keys.iter().any(|k| lowered.contains(k))
}

/// CPU 温度：先试 hwmon（coretemp/k10temp/zenpower 等），再试 thermal zone。
fn cpu_temperature() -> Reading {
    for (base, name) in hwmon_dirs() {
        if !matches(&name, &["coretemp", "k10temp", "cpu", "zenpower"]) {
            continue;
        }
        if let Some(value) = read_scaled(&base.join("temp1_input"), 1000.0) {
            return Reading::ok(round1(value), "°C", &format!("hwmon/{name}"));
        }
    }
    for (base, zone) in thermal_zones() {
        let lowered = zone.to_lowercase();
        if lowered.contains("cpu") || lowered.contains("x86_pkg") || lowered.contains("soc") {
            if let Some(value) = read_scaled(&base.join("temp"), 1000.0) {
                return Reading::ok(round1(value), "°C", &format!("thermal/{zone}"));
            }
        }
    }
    Reading::unsupported()
}

/// GPU 温度：amdgpu/nouveau/i915 等驱动的 hwmon，或带 gpu 字样的 thermal zone。
fn gpu_temperature() -> Reading {
    for (base, name) in hwmon_dirs() {
        if !matches(&name, &["amdgpu", "nouveau", "i915", "gpu"]) {
            continue;
        }
        if let Some(value) = read_scaled(&base.join("temp1_input"), 1000.0) {
            return Reading::ok(round1(value), "°C", &format!("hwmon/{name}"));
        }
    }
    for (base, zone) in thermal_zones() {
        if zone.to_lowercase().contains("gpu") {
            if let Some(value) = read_scaled(&base.join("temp"), 1000.0) {
                return Reading::ok(round1(value), "°C", &format!("thermal/{zone}"));
            }
        }
    }
    Reading::unsupported()
}

/// CPU/GPU 之外的附加温度传感器：枚举所有 hwmon 的 temp*_input。
fn extra_temperatures() -> Vec<ExtraTemp> {
    let mut found = Vec::new();
    for (base, name) in hwmon_dirs() {
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        let mut inputs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .map(|n| {
                        let n = n.to_string_lossy();
                        n.starts_with("temp") && n.ends_with("_input")
                    })
                    .unwrap_or(false)
            })
            .collect();
        inputs.sort();
        for path in inputs {
            let Some(value) = read_scaled(&path, 1000.0) else {
                continue;
            };
            // 优先用内核给的 *_label（如 "Package id 0"），没有就用文件名。
            let label_path = path.with_file_name(
                path.file_name()
                    .map(|n| n.to_string_lossy().replace("_input", "_label"))
                    .unwrap_or_default(),
            );
            let label = read_text(&label_path).unwrap_or_else(|| {
                path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
            found.push(ExtraTemp {
                name: format!("{name}/{label}"),
                value: round1(value),
                unit: "°C".into(),
                source: format!("hwmon/{name}"),
            });
        }
    }
    found
}

/// 从 `/proc/stat` 读 CPU 累计时间，返回 (忙时, 总时)。
fn cpu_load_times() -> Option<(u64, u64)> {
    let text = fs::read_to_string(PROC_STAT).ok()?;
    for line in text.lines() {
        if !line.starts_with("cpu ") {
            continue;
        }
        let values: Vec<u64> = line
            .split_whitespace()
            .skip(1)
            .filter_map(|v| v.parse::<u64>().ok())
            .collect();
        if values.len() < 4 {
            return None;
        }
        let total: u64 = values.iter().sum();
        // 第 4 列是 idle，第 5 列是 iowait（存在时也算空闲）。
        let idle = values[3] + values.get(4).copied().unwrap_or(0);
        return Some((total - idle, total));
    }
    None
}

/// 负载是差分指标：需要两次采样求差，首次返回不支持。状态保存在进程内。
static LAST_LOAD: Mutex<Option<(u64, u64)>> = Mutex::new(None);

fn cpu_load() -> Reading {
    let Some((busy, total)) = cpu_load_times() else {
        return Reading::unsupported();
    };
    let mut guard = LAST_LOAD.lock().unwrap();
    let previous = *guard;
    *guard = Some((busy, total));
    let Some((prev_busy, prev_total)) = previous else {
        return Reading::unsupported();
    };
    if total <= prev_total {
        return Reading::unsupported();
    }
    let percent = (busy.saturating_sub(prev_busy)) as f64 * 100.0 / (total - prev_total) as f64;
    Reading::ok(round1(percent.clamp(0.0, 100.0)), "%", "proc/stat")
}

/// GPU 负载：目前只支持 AMD 的 DRM busy 百分比接口。
fn gpu_load() -> Reading {
    let path = Path::new("/sys/class/drm/renderD128/device/gpu_busy_percent");
    if let Some(value) = read_scaled(path, 1.0) {
        return Reading::ok(round1(value), "%", path.to_string_lossy().as_ref());
    }
    Reading::unsupported()
}

/// 依次尝试一组功耗文件（微瓦），取第一个可读的。
fn power_readings(paths: &[PathBuf], source: &str) -> Reading {
    for path in paths {
        if let Some(value) = read_scaled(path, 1_000_000.0) {
            return Reading::ok(round2(value), "W", source);
        }
    }
    Reading::unsupported()
}

/// 收集名字匹配 `keys` 的 hwmon 设备下的 power*_input 文件。
fn power_inputs(keys: &[&str]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for (base, name) in hwmon_dirs() {
        if !matches(&name, keys) {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&base) {
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .map(|n| {
                            let n = n.to_string_lossy();
                            n.starts_with("power") && n.ends_with("_input")
                        })
                        .unwrap_or(false)
                })
                .collect();
            found.sort();
            paths.extend(found);
        }
    }
    paths
}

fn cpu_power() -> Reading {
    power_readings(
        &power_inputs(&["coretemp", "k10temp", "cpu", "zenpower", "soc"]),
        "hwmon/power",
    )
}

fn gpu_power() -> Reading {
    power_readings(
        &power_inputs(&["amdgpu", "nouveau", "i915", "gpu"]),
        "hwmon/power",
    )
}

/// CPU 频率：所有核心当前频率的平均值（kHz -> MHz）。
fn cpu_frequency() -> Reading {
    let mut values = Vec::new();
    if let Ok(entries) = fs::read_dir(CPU_FREQ) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            // 只看 cpu0、cpu1…，跳过 cpufreq/policy 等非核心目录。
            if !name.starts_with("cpu") || name == "cpufreq" {
                continue;
            }
            if !name[3..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let base = entry.path();
            let value = read_scaled(&base.join("cpufreq/scaling_cur_freq"), 1000.0)
                .or_else(|| read_scaled(&base.join("cpufreq/cpuinfo_cur_freq"), 1000.0));
            if let Some(v) = value {
                values.push(v);
            }
        }
    }
    if values.is_empty() {
        return Reading::unsupported();
    }
    let average = values.iter().sum::<f64>() / values.len() as f64;
    Reading::ok(average.round(), "MHz", "cpufreq/scaling_cur_freq")
}

/// GPU 频率：hwmon 的 freq*_input（Hz -> MHz）。
fn gpu_frequency() -> Reading {
    for (base, name) in hwmon_dirs() {
        if !matches(&name, &["amdgpu", "nouveau", "i915", "gpu"]) {
            continue;
        }
        if let Some(value) = read_scaled(&base.join("freq1_input"), 1_000_000.0) {
            return Reading::ok(value.round(), "MHz", &format!("hwmon/{name}"));
        }
    }
    Reading::unsupported()
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// 一次完整硬件探测。不 panic，失败一律降级为「不支持」。
pub fn probe() -> ProbeResult {
    ProbeResult {
        temperature: CategoryReadings {
            cpu: cpu_temperature(),
            gpu: gpu_temperature(),
        },
        load: CategoryReadings {
            cpu: cpu_load(),
            gpu: gpu_load(),
        },
        power: CategoryReadings {
            cpu: cpu_power(),
            gpu: gpu_power(),
        },
        frequency: CategoryReadings {
            cpu: cpu_frequency(),
            gpu: gpu_frequency(),
        },
        extra_temperatures: extra_temperatures(),
    }
}
