//! 硬件监控采样调度。
//!
//! ## 节奏
//!
//! - 应用运行期间，后台**每秒**采样一次，与页面是否打开无关；
//! - 前台与后台一致：每 **60 秒**把这一分钟内的全部采样批量提交，
//!   不只保留最后一条，也不求平均；
//! - 未提交的批次只在内存中；读取实时值时合并「已提交 + 待提交」并按样本
//!   标识去重；提交成功后才移出缓冲，失败保留并重试。
//!
//! ## 缓冲边界
//!
//! 内存缓冲只保留约一小时（供实时页与一小时最高值使用），更早的数据以
//! 数据库为准。突然断电可能丢失最近不足一分钟的未提交样本，这是设计上
//! 明确接受的代价（见 docs/storage-monitoring-feasibility.md §4.2）。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::datetime::now_epoch;
use crate::hardware;

/// 常规批量提交周期（秒）。
pub const COMMIT_INTERVAL_SECONDS: u64 = 60;
/// 内存缓冲保留时长，略大于一小时。
const BUFFER_RETENTION_SECONDS: i64 = 3700;
/// 「最近一小时」统计窗口（秒）。
pub const HOUR_SECONDS: i64 = 3600;

/// 一次采样：标识 + 时间戳 + 全部指标读数（结构与 hardware::probe 一致）。
#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    pub id: String,
    pub t: i64,
    pub readings: serde_json::Value,
}

/// 采样器的运行统计，用于诊断接口。
#[derive(Debug, Clone, Default, Serialize)]
pub struct MonitorStats {
    pub pending: usize,
    pub committed: usize,
    pub sampled: u64,
    pub dropped: u64,
    pub commit_failures: u64,
}

/// 采样缓冲：已提交 + 待提交，由采样任务与查询线程共享。
#[derive(Default)]
struct Buffers {
    pending: Vec<Sample>,
    committed: Vec<Sample>,
    samples_taken: u64,
    samples_dropped: u64,
    commit_failures: u64,
}

/// 提交回调：把一批样本写入数据库。失败时返回 Err，缓冲会被保留待重试。
pub type Sink = Arc<dyn Fn(&[Sample]) -> Result<(), String> + Send + Sync>;

/// 硬件监控采样器：克隆共享同一份缓冲与后台任务句柄。
pub struct MonitorSampler {
    buffers: Arc<Mutex<Buffers>>,
    task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

impl Clone for MonitorSampler {
    fn clone(&self) -> Self {
        MonitorSampler {
            buffers: self.buffers.clone(),
            task: self.task.clone(),
        }
    }
}

impl MonitorSampler {
    pub fn new() -> Self {
        MonitorSampler {
            buffers: Arc::new(Mutex::new(Buffers::default())),
            task: Arc::new(Mutex::new(None)),
        }
    }

    /// 启动后台秒级采样任务。重复调用会替换旧任务。
    pub fn start(&self, sink: Sink) {
        let buffers = self.buffers.clone();
        let handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            let mut last_commit = Instant::now();
            loop {
                ticker.tick().await;
                take_sample(&buffers);
                if last_commit.elapsed() >= Duration::from_secs(COMMIT_INTERVAL_SECONDS) {
                    commit(&buffers, &sink);
                    last_commit = Instant::now();
                }
            }
        });
        if let Some(old) = self.task.lock().unwrap().replace(handle) {
            old.abort();
        }
    }

    /// 停止采样。用调用方传入的 sink 收尾提交剩余缓冲——
    /// 恢复数据前传空 sink 即可丢弃未提交样本，避免写进即将被替换的旧库。
    pub fn stop(&self, sink: &Sink) {
        if let Some(handle) = self.task.lock().unwrap().take() {
            handle.abort();
        }
        commit(&self.buffers, sink);
    }

    /// 收尾提交：正常停止或建立备份切点前调用，
    /// 让备份包含最近一批已采样但尚未落盘的记录。
    pub fn flush(&self, sink: &Sink) {
        commit(&self.buffers, sink);
    }

    /// 最新一条样本（实时页用）。
    pub fn latest(&self) -> Option<Sample> {
        let guard = self.buffers.lock().unwrap();
        guard
            .pending
            .last()
            .or_else(|| guard.committed.last())
            .cloned()
    }

    /// 合并已提交与待提交样本，按标识去重，只取最近 `seconds` 秒。
    pub fn merge_window(&self, seconds: i64) -> Vec<Sample> {
        let start = now_epoch() - seconds;
        let guard = self.buffers.lock().unwrap();
        let mut merged: std::collections::BTreeMap<String, Sample> =
            std::collections::BTreeMap::new();
        for sample in guard.committed.iter().chain(guard.pending.iter()) {
            if sample.t >= start {
                merged.insert(sample.id.clone(), sample.clone());
            }
        }
        merged.into_values().collect()
    }

    /// 最近一小时各指标有效样本的最高值。
    pub fn hour_max(&self) -> serde_json::Map<String, serde_json::Value> {
        let samples = self.merge_window(HOUR_SECONDS);
        // key: "category.device" -> (最高值, 单位)
        let mut best: std::collections::BTreeMap<String, (f64, String)> =
            std::collections::BTreeMap::new();
        for sample in samples {
            let Some(readings) = sample.readings.as_object() else {
                continue;
            };
            for category in hardware::CATEGORIES {
                let Some(devices) = readings.get(category).and_then(|v| v.as_object()) else {
                    continue;
                };
                for device in hardware::DEVICES {
                    let Some(entry) = devices.get(device) else {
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
                    let key = format!("{category}.{device}");
                    let unit = entry
                        .get("unit")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    match best.get(&key) {
                        Some((existing, _)) if *existing >= value => {}
                        _ => {
                            best.insert(key, (value, unit));
                        }
                    }
                }
            }
        }
        let mut out = serde_json::Map::new();
        for (key, (value, unit)) in best {
            out.insert(key, serde_json::json!({ "value": value, "unit": unit }));
        }
        out
    }

    pub fn stats(&self) -> MonitorStats {
        let guard = self.buffers.lock().unwrap();
        MonitorStats {
            pending: guard.pending.len(),
            committed: guard.committed.len(),
            sampled: guard.samples_taken,
            dropped: guard.samples_dropped,
            commit_failures: guard.commit_failures,
        }
    }
}

/// 采一条样本放进待提交缓冲。
fn take_sample(buffers: &Arc<Mutex<Buffers>>) {
    let readings = hardware::probe();
    let timestamp = now_epoch();
    // 标识 = 秒时间戳 + 毫秒低位；秒级采样下足够唯一，供合并去重使用。
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_millis())
        .unwrap_or(0);
    let sample = Sample {
        id: format!("{timestamp}-{millis}"),
        t: timestamp,
        readings: serde_json::to_value(&readings).unwrap_or(serde_json::Value::Null),
    };
    let mut guard = buffers.lock().unwrap();
    guard.pending.push(sample);
    guard.samples_taken += 1;
    trim(&mut guard);
}

/// 提交一批样本：成功才移出缓冲，失败保留待重试。
fn commit(buffers: &Arc<Mutex<Buffers>>, sink: &Sink) {
    let batch: Vec<Sample> = {
        let guard = buffers.lock().unwrap();
        guard.pending.clone()
    };
    if batch.is_empty() {
        return;
    }
    if let Err(err) = sink(&batch) {
        let mut guard = buffers.lock().unwrap();
        guard.commit_failures += 1;
        tracing::warn!("监控批量提交失败，样本保留待重试：{err}");
        return;
    }
    let mut guard = buffers.lock().unwrap();
    let moved: std::collections::BTreeSet<String> = batch.iter().map(|s| s.id.clone()).collect();
    guard.pending.retain(|s| !moved.contains(&s.id));
    guard.committed.extend(batch);
    guard.committed.sort_by_key(|s| s.t);
    trim(&mut guard);
}

/// 按保留时长裁剪两个缓冲。
fn trim(buffers: &mut Buffers) {
    let cutoff = now_epoch() - BUFFER_RETENTION_SECONDS;
    buffers.pending.retain(|s| s.t >= cutoff);
    buffers.committed.retain(|s| s.t >= cutoff);
}
