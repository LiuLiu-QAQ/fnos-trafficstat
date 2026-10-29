//! 硬件监控样本的读写。
//!
//! 一次采样在 `monitor` 表里展开为多行（每个 指标分类 × 设备 一行），
//! 主键 `(ts, category, device)` 天然按提交批次去重——同一秒重复提交
//! 只会覆盖不会重复计数。读取时再按时间戳聚合回与实时采样相同的结构。

use rusqlite::{params, Connection};

use super::{Store, StoreResult};
use crate::datetime;
use crate::monitor::Sample;

/// `monitor` 表的一行：某时刻某设备某指标的读数。
#[derive(Debug, Clone)]
pub struct MonitorRow {
    pub ts: i64,
    pub category: String,
    pub device: String,
    pub available: bool,
    pub value: Option<f64>,
    pub unit: String,
    pub source: String,
}

impl Store {
    /// 把一批样本（`hardware::probe` 的 JSON 形状）展开写入 monitor 表。
    pub fn record_monitor_sample(
        &self,
        timestamp: i64,
        readings: &serde_json::Value,
    ) -> StoreResult<()> {
        let _guard = self.lock.lock().unwrap();
        let week = datetime::week_key(timestamp);
        let mut conn = self.open(&week)?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if let Some(obj) = readings.as_object() {
            for (category, devices) in obj {
                let Some(devices) = devices.as_object() else {
                    continue;
                };
                for (device, entry) in devices {
                    let available = entry
                        .get("available")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let value = entry.get("value").and_then(|v| v.as_f64());
                    let unit = entry.get("unit").and_then(|v| v.as_str()).unwrap_or("");
                    let source = entry.get("source").and_then(|v| v.as_str()).unwrap_or("");
                    tx.execute(
                        "INSERT OR REPLACE INTO monitor(ts, category, device, available, value, unit, source)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![
                            timestamp,
                            category,
                            device,
                            if available { 1 } else { 0 },
                            // 不可用的样本不留数值，避免 0 被当成真实读数。
                            if available { value } else { None },
                            unit,
                            source
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 读取一个时间窗口内的监控行（自动覆盖涉及的多个周库），按时间升序。
    pub fn read_monitor_samples(&self, start_ts: i64, end_ts: i64) -> StoreResult<Vec<MonitorRow>> {
        let _guard = self.lock.lock().unwrap();
        let mut rows = Vec::new();
        for week in self.weeks_covering(start_ts, end_ts) {
            if !self.week_path(&week).exists() {
                continue;
            }
            let conn = self.open(&week)?;
            rows.extend(read_monitor_conn(&conn, start_ts, end_ts)?);
        }
        rows.sort_by_key(|r| r.ts);
        Ok(rows)
    }
}

/// 从单个连接读取时间窗口内的监控行。
fn read_monitor_conn(
    conn: &Connection,
    start_ts: i64,
    end_ts: i64,
) -> StoreResult<Vec<MonitorRow>> {
    let mut stmt = conn
        .prepare(
            "SELECT ts, category, device, available, value, unit, source
             FROM monitor WHERE ts >= ?1 AND ts <= ?2 ORDER BY ts ASC",
        )
        .map_err(|e| e.to_string())?;
    let iter = stmt
        .query_map(params![start_ts, end_ts], |row| {
            Ok(MonitorRow {
                ts: row.get(0)?,
                category: row.get(1)?,
                device: row.get(2)?,
                available: row.get::<_, i64>(3)? != 0,
                value: row.get(4)?,
                unit: row.get(5)?,
                source: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for item in iter {
        rows.push(item.map_err(|e| e.to_string())?);
    }
    Ok(rows)
}

/// 把数据库行按时间戳聚合回 `Sample`，结构与实时采样的 `readings` 完全一致
/// （`{分类: {设备: {available, value, unit, source}}}`），
/// 这样历史查询与内存缓冲可以走同一条序列化/绘图路径。
pub fn rows_to_samples(rows: Vec<MonitorRow>) -> Vec<Sample> {
    // ts -> readings 对象
    let mut by_ts: std::collections::BTreeMap<i64, serde_json::Map<String, serde_json::Value>> =
        std::collections::BTreeMap::new();
    for row in rows {
        let readings = by_ts.entry(row.ts).or_default();
        let device_entry = serde_json::json!({
            "available": row.available,
            "value": row.value,
            "unit": row.unit,
            "source": row.source,
        });
        let category = readings
            .entry(row.category)
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        if let serde_json::Value::Object(devices) = category {
            devices.insert(row.device, device_entry);
        }
    }
    by_ts
        .into_iter()
        .map(|(t, readings)| Sample {
            id: t.to_string(),
            t,
            readings: serde_json::Value::Object(readings),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{temp_data_dir_for_test as temp_data_dir, Store};

    #[test]
    fn record_read_and_regroup() {
        let dir = temp_data_dir("regroup");
        let store = Store::new(&dir);
        let readings = serde_json::json!({
            "temperature": {
                "cpu": { "available": true, "value": 45.5, "unit": "°C", "source": "hwmon/k10temp" },
                "gpu": { "available": false, "value": null, "unit": "", "source": "" }
            }
        });
        let ts = crate::datetime::now_epoch();
        store.record_monitor_sample(ts, &readings).unwrap();

        let rows = store.read_monitor_samples(ts - 1, ts + 1).unwrap();
        assert_eq!(rows.len(), 2);

        let samples = rows_to_samples(rows);
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].t, ts);
        let cpu = &samples[0].readings["temperature"]["cpu"];
        assert_eq!(cpu["available"], serde_json::json!(true));
        assert_eq!(cpu["value"], serde_json::json!(45.5));
        let gpu = &samples[0].readings["temperature"]["gpu"];
        assert_eq!(gpu["available"], serde_json::json!(false));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
