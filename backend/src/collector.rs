//! 网口流量采集器。
//!
//! ## 统计口径
//!
//! 统计机器上所有「物理网口」的收发字节总和——网口上跑过的一切流量都算
//! （内网互传、公网访问、容器出网……），只有完全不经过物理网口的流量不计
//! （回环、同一网桥内容器互访）。
//!
//! 判据是 `/sys/class/net/<名字>/device` 是否存在：存在才是真物理口；
//! 网桥／bond／VLAN／veth 等逻辑设备没有该目录，因此不会与底层物理口重复计数。
//!
//! ## 数据来源
//!
//! `/proc/net/dev` 的 `rx_bytes`（第 1 列）与 `tx_bytes`（第 9 列），
//! 都是内核维护的单调递增累计值，应用侧只做差分。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Serialize;

const PROC_NET_DEV: &str = "/proc/net/dev";
const SYS_NET: &str = "/sys/class/net";

/// 回退模式（容器里看不到物理网口）下要排除的虚拟设备名前缀。
const VIRTUAL_PREFIXES: &[&str] = &[
    "docker",
    "veth",
    "br-",
    "virbr",
    "tun",
    "tap",
    "ifb",
    "wg",
    "zt",
    "tailscale",
    "bond",
];

pub type CollectorResult<T> = Result<T, String>;

/// 采集器健康状态，原样透传给前端工具栏与诊断接口。
#[derive(Debug, Clone, Serialize)]
pub struct CollectorStatus {
    /// 采集方式：nic / demo / none
    pub kind: String,
    /// ok / error / init
    pub state: String,
    pub detail: String,
    pub warn: String,
    pub error: String,
    pub ifaces: Vec<String>,
    pub interval: u64,
}

impl Default for CollectorStatus {
    fn default() -> Self {
        CollectorStatus {
            kind: "none".into(),
            state: "init".into(),
            detail: String::new(),
            warn: String::new(),
            error: String::new(),
            ifaces: Vec::new(),
            interval: 15,
        }
    }
}

/// 采集器实现：真实网口或演示数据。
pub enum Collector {
    Nic(NicCollector),
    Demo(DemoCollector),
}

impl Collector {
    /// 读一轮累计值，返回 网口名 -> (tx, rx)。
    pub fn read_each(&mut self) -> CollectorResult<BTreeMap<String, (u64, u64)>> {
        match self {
            Collector::Nic(c) => c.read_each(),
            Collector::Demo(c) => Ok(c.read_each()),
        }
    }
}

/// 解析 `/proc/net/dev` 文本，返回 网卡名 -> (rx_bytes, tx_bytes)。
///
/// 拆成纯函数便于单元测试；文件读取失败时返回空表，由调用方决定如何降级。
fn parse_dev_counters(text: &str) -> BTreeMap<String, (u64, u64)> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        // 有效行的形态：`  eth0: rx_bytes packets ... tx_bytes packets ...`
        let Some(index) = line.find(':') else {
            continue;
        };
        let name = line[..index].trim();
        if name.is_empty() {
            continue;
        }
        let columns: Vec<&str> = line[index + 1..].split_whitespace().collect();
        if columns.len() < 16 {
            continue;
        }
        if let (Ok(rx), Ok(tx)) = (columns[0].parse::<u64>(), columns[8].parse::<u64>()) {
            out.insert(name.to_string(), (rx, tx));
        }
    }
    out
}

/// 读取 `/proc/net/dev`，返回 网卡名 -> (rx_bytes, tx_bytes) 的累计值。
fn read_dev_counters() -> BTreeMap<String, (u64, u64)> {
    fs::read_to_string(PROC_NET_DEV)
        .map(|text| parse_dev_counters(&text))
        .unwrap_or_default()
}

/// 判断是否为物理网口：非回环、且在 sysfs 里挂了真实设备。
fn is_physical_iface(name: &str) -> bool {
    if name.is_empty() || name == "lo" {
        return false;
    }
    Path::new(SYS_NET).join(name).join("device").exists()
}

/// 列出当前系统上能识别的全部物理网口，按名字排序。
pub fn detect_physical_ifaces() -> Vec<String> {
    let mut names: Vec<String> = read_dev_counters()
        .keys()
        .filter(|name| is_physical_iface(name))
        .cloned()
        .collect();
    names.sort();
    names
}

/// 读开机标识（`/proc/sys/kernel/random/boot_id`），用于识别主机重启。
pub fn read_boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|text| text.trim().to_string())
        .unwrap_or_default()
}

/// 读 `/proc/stat` 的 `btime`（开机时刻，epoch 秒）；读不到返回 0。
pub fn read_boot_time() -> i64 {
    if let Ok(text) = fs::read_to_string("/proc/stat") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("btime ") {
                if let Ok(value) = rest.trim().parse::<i64>() {
                    return value;
                }
            }
        }
    }
    0
}

/// 真实网口采集器。
pub struct NicCollector {
    /// 参与统计的网口名单，启动时确定，运行期间不变。
    pub ifaces: Vec<String>,
    /// 是否走了「容器回退」路径：一张物理口都没找到时用了非虚拟网卡。
    pub container_hint: bool,
}

impl NicCollector {
    /// 决定要统计哪些网口，优先级：手动指定 > 自动物理口 > 非虚拟网卡回退。
    ///
    /// 探测结论写进 `status`，让前端能解释「为什么统计的是这几张口」。
    pub fn resolve(requested: &str, status: &mut CollectorStatus) -> CollectorResult<NicCollector> {
        let counters = read_dev_counters();
        let physical = detect_physical_ifaces();
        let want: Vec<String> = requested
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        // 1. 手动指定：只保留确实存在的名字，全部不存在则报错。
        if !want.is_empty() {
            let missing: Vec<String> = want
                .iter()
                .filter(|name| !counters.contains_key(*name))
                .cloned()
                .collect();
            if !missing.is_empty() {
                status.warn = format!("这些网口不存在，已忽略：{}", missing.join(", "));
            }
            let ifaces: Vec<String> = want
                .into_iter()
                .filter(|name| counters.contains_key(name))
                .collect();
            if ifaces.is_empty() {
                return Err("没有找到可统计的网口，请用 --iface 手动指定".into());
            }
            return Ok(NicCollector {
                ifaces,
                container_hint: false,
            });
        }

        // 2. 自动：全部物理口。
        if !physical.is_empty() {
            return Ok(NicCollector {
                ifaces: physical,
                container_hint: false,
            });
        }

        // 3. 回退：一张物理口都没有（多半是容器没用 host 网络），
        //    退而求其次统计非虚拟网卡，并提示用户核查部署方式。
        let fallback: Vec<String> = counters
            .keys()
            .filter(|name| {
                name.as_str() != "lo" && !VIRTUAL_PREFIXES.iter().any(|p| name.starts_with(p))
            })
            .cloned()
            .collect();
        if fallback.is_empty() {
            return Err("没有找到可统计的网口，请用 --iface 手动指定".into());
        }
        Ok(NicCollector {
            ifaces: fallback,
            container_hint: true,
        })
    }

    /// 返回 网口名 -> (tx, rx)，与对外接口的 up/down 口径一致（先 tx 后 rx）。
    pub fn read_each(&self) -> CollectorResult<BTreeMap<String, (u64, u64)>> {
        let counters = read_dev_counters();
        if counters.is_empty() {
            return Err("读不到 /proc/net/dev，当前系统不支持这种采集方式".into());
        }
        let mut out = BTreeMap::new();
        for name in &self.ifaces {
            if let Some((rx, tx)) = counters.get(name) {
                out.insert(name.clone(), (*tx, *rx));
            }
        }
        if out.is_empty() {
            return Err(format!("网口不存在：{}", self.ifaces.join(", ")));
        }
        Ok(out)
    }
}

/// 演示采集器：在非 Linux 环境（例如 Windows 开发机）预览界面用，
/// 顺带演示多网口场景。曲线由固定种子生成，可复现。
pub struct DemoCollector {
    pub ifaces: Vec<String>,
    counters: BTreeMap<String, [u64; 2]>,
    seed: u64,
}

impl DemoCollector {
    pub fn new() -> Self {
        let ifaces = vec!["eth0".to_string(), "eth1".to_string(), "wlan0".to_string()];
        let mut counters = BTreeMap::new();
        for name in &ifaces {
            counters.insert(name.clone(), [0, 0]);
        }
        DemoCollector {
            ifaces,
            counters,
            seed: 20261003,
        }
    }

    /// mulberry32 伪随机数；种子固定，保证演示曲线可复现。
    fn rand(&mut self) -> f64 {
        self.seed = self.seed.wrapping_add(0x6D2B79F5);
        let mut value = self.seed;
        value = (value ^ (value >> 15)).wrapping_mul(value | 1);
        value ^= value.wrapping_add((value ^ (value >> 7)).wrapping_mul(value | 61));
        ((value ^ (value >> 14)) as u32) as f64 / 4294967296.0
    }

    /// 累加一轮模拟流量，返回 网口名 -> (累计 up, 累计 down)。
    pub fn read_each(&mut self) -> BTreeMap<String, (u64, u64)> {
        // 各网口的相对权重，以及白天／深夜的总量差异，让曲线更像真实负载。
        let weights = [1.0_f64, 0.35, 0.12];
        let hour = local_hour();
        let scale = if (8..24).contains(&hour) { 1.0 } else { 0.3 };
        let mut out = BTreeMap::new();
        // 先拷贝名单：rand 需要 &mut self，不能与迭代借用共存。
        let ifaces = self.ifaces.clone();
        for (index, name) in ifaces.iter().enumerate() {
            let weight = weights.get(index).copied().unwrap_or(0.5);
            let up = (self.rand().powi(3) * 30.0 * 1024.0 * 1024.0 * scale * weight) as u64;
            let down = (self.rand().powi(2) * 90.0 * 1024.0 * 1024.0 * scale * weight) as u64;
            let slot = self
                .counters
                .get_mut(name)
                .expect("演示网口表在构造时已初始化");
            slot[0] += up;
            slot[1] += down;
            out.insert(name.clone(), (slot[0], slot[1]));
        }
        out
    }
}

fn local_hour() -> u32 {
    use chrono::Timelike;
    chrono::Local::now().hour()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0
  eth0: 1000 2 0 0 0 0 0 0 2000 2 0 0 0 0 0 0
  bad0: 1 2
";

    #[test]
    fn parse_maps_rx_and_tx_bytes() {
        let counters = parse_dev_counters(SAMPLE);
        assert_eq!(counters.get("lo"), Some(&(100, 100)));
        assert_eq!(counters.get("eth0"), Some(&(1000, 2000)));
        // 列数不足的行（bad0）被跳过，而不是解析出错误数字。
        assert!(!counters.contains_key("bad0"));
    }

    #[test]
    fn parse_skips_malformed_lines() {
        assert!(parse_dev_counters("garbage without colon").is_empty());
        assert!(parse_dev_counters("").is_empty());
    }
}
