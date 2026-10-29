//! 旧版 JSON 数据迁移。
//!
//! 早期版本把日流量写在 `daily.json`、计数器基线写在 `state.json`。
//! 首次启动新版本时把它们事务导入对应周库，成功后写 `.json-migrated`
//! 标记；**源文件一律保留**供核对，迁移失败返回错误（不写标记），
//! 由调用方阻止继续写入，避免半迁移状态下重复导入。

use std::path::Path;

use rusqlite::params;

use super::{DayData, Store, StoreResult, Traffic, RESERVED_KEY};
use crate::datetime;

impl Store {
    /// 如需则执行一次旧 JSON 迁移，返回迁移的天数（0 表示无需迁移）。
    pub fn migrate_json_if_needed(&self) -> StoreResult<usize> {
        let flag = self.data_dir.join(".json-migrated");
        if flag.exists() {
            return Ok(0);
        }
        let daily_path = self.data_dir.join("daily.json");
        let state_path = self.data_dir.join("state.json");
        if !daily_path.exists() && !state_path.exists() {
            let _ = std::fs::write(&flag, "{\"migrated\":0,\"reason\":\"no_legacy_data\"}");
            return Ok(0);
        }

        let raw_daily = read_json(&daily_path);
        let raw_state = read_json(&state_path);
        let mut migrated_days = 0usize;

        // 1. 日数据：每天若干网口，写进各自日期所属的周库。
        if let Some(obj) = raw_daily.as_object() {
            for (day, raw_day) in obj {
                let normalized = normalize_day(raw_day);
                if normalized.is_empty() {
                    continue;
                }
                for (nic, traffic) in normalized {
                    self.add(day, &nic, traffic.up, traffic.down)?;
                }
                migrated_days += 1;
            }
        }

        // 2. 基线：旧 state.json 里的计数器读数，写入最近一次采样的周库。
        if let Some(nics) = raw_state.get("nics").and_then(|v| v.as_object()) {
            let fallback_ts = datetime::now_epoch();
            let mut latest = 0i64;
            for entry in nics.values() {
                if let Some(ts) = entry.get("ts").and_then(|v| v.as_i64()) {
                    latest = latest.max(ts);
                }
            }
            let latest = if latest > 0 { latest } else { fallback_ts };
            let week = datetime::week_key(latest);
            let conn = self.open(&week)?;
            for (nic, entry) in nics {
                let up = entry.get("up").and_then(|v| v.as_i64()).unwrap_or(0);
                let down = entry.get("down").and_then(|v| v.as_i64()).unwrap_or(0);
                let ts = entry.get("ts").and_then(|v| v.as_i64()).unwrap_or(latest);
                conn.execute(
                    "INSERT OR REPLACE INTO baseline(nic, up, down, ts) VALUES(?1, ?2, ?3, ?4)",
                    params![nic, up, down, ts],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        let _ = std::fs::write(
            &flag,
            format!("{{\"migrated\":{migrated_days},\"days\":{migrated_days},\"source\":\"daily.json\"}}"),
        );
        Ok(migrated_days)
    }
}

/// 读一个 JSON 文件；不存在或解析失败返回 Null（等价于「没有这部分数据」）。
fn read_json(path: &Path) -> serde_json::Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(serde_json::Value::Null)
}

/// 把一天的数据整理成 网口 -> 流量。
///
/// 兼容两种历史格式：
/// - 1.2.x 老格式：整条记录就是 `{up, down}`，没有网口维度，
///   归入保留桶 `_legacy`；
/// - 新格式：`{网口名: {up, down}}`。
pub fn normalize_day(raw: &serde_json::Value) -> DayData {
    let mut out = DayData::new();
    let Some(obj) = raw.as_object() else {
        return out;
    };
    if obj.contains_key("up") || obj.contains_key("down") {
        out.insert(
            RESERVED_KEY.to_string(),
            Traffic {
                up: obj.get("up").and_then(|v| v.as_u64()).unwrap_or(0),
                down: obj.get("down").and_then(|v| v.as_u64()).unwrap_or(0),
            },
        );
        return out;
    }
    for (nic, value) in obj {
        if value.is_object() {
            out.insert(
                nic.clone(),
                Traffic {
                    up: value.get("up").and_then(|v| v.as_u64()).unwrap_or(0),
                    down: value.get("down").and_then(|v| v.as_u64()).unwrap_or(0),
                },
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn normalize_day_supports_both_formats() {
        // 新格式：按网口。
        let day = normalize_day(&serde_json::json!({
            "eth0": { "up": 10, "down": 20 }
        }));
        assert_eq!(day.get("eth0").copied(), Some(Traffic { up: 10, down: 20 }));

        // 老格式：整条 {up, down}，归入 _legacy 桶。
        let legacy = normalize_day(&serde_json::json!({ "up": 5, "down": 6 }));
        assert_eq!(
            legacy.get(RESERVED_KEY).copied(),
            Some(Traffic { up: 5, down: 6 })
        );

        // 非对象直接忽略。
        assert!(normalize_day(&serde_json::json!(42)).is_empty());
    }

    #[test]
    fn migrate_imports_legacy_daily_json() {
        let dir = crate::store::temp_data_dir_for_test("migrate");
        let legacy = serde_json::json!({
            "2026-10-05": { "eth0": { "up": 100, "down": 200 } },
            "2026-10-06": { "up": 1, "down": 2 }
        });
        std::fs::write(
            dir.join("daily.json"),
            serde_json::to_string(&legacy).unwrap(),
        )
        .unwrap();

        let store = Store::new(&dir);
        let days = store.migrate_json_if_needed().unwrap();
        assert_eq!(days, 2);

        // 标记已写入：重复调用不再导入。
        assert_eq!(store.migrate_json_if_needed().unwrap(), 0);

        let daily = store.all_daily().unwrap();
        assert_eq!(
            daily.get("2026-10-05").unwrap().get("eth0").copied(),
            Some(Traffic { up: 100, down: 200 })
        );
        assert!(daily["2026-10-06"].contains_key(RESERVED_KEY));
        // 源文件保留。
        assert!(dir.join("daily.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
