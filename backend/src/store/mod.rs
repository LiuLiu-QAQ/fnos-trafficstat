//! 按周 SQLite 分库的持久化存储层。
//!
//! ## 布局
//!
//! - 数据目录下分 `db/`（周库）与 `backup/`（备份）两个子目录；
//! - 每周一个数据库文件：`trafficstat-<ISO周年>-W<两位周号>.db`；
//! - 表结构：`daily`（日流量）、`baseline`（计数器基线）、`batch`（批次记录）、
//!   `monitor`（硬件监控样本）。
//!
//! ## 约定
//!
//! - 与前端契约一致：所有流量数值以 **byte** 为单位存储，前端再做单位换算；
//! - 每轮流量增量与基线在同一事务里提交：基线前进了就一定有增量落库；
//! - 写操作用进程内互斥锁串行化。SQLite 连接按操作即开即用，
//!   `synchronous=FULL` 换取掉电安全，代价是写入吞吐——对本应用的量级足够。
//!
//! 子模块按职责划分：[`traffic`] 写流量与基线、[`monitor_rows`] 读写监控样本、
//! [`migrate`] 导入旧版 JSON 数据。

mod migrate;
mod monitor_rows;
mod traffic;

// migrate_json_if_needed / record_monitor_sample 等是 `impl Store` 的固有方法，
// 随类型自动可见，无需重导出；这里只重导出自由函数。
pub use monitor_rows::rows_to_samples;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::Connection;

use crate::datetime;

/// 旧版（1.2.x 无网口归属格式）数据迁移后的归档桶名，不允许单独查询。
pub const RESERVED_KEY: &str = "_legacy";
/// 周库文件名前缀。
pub const DB_PREFIX: &str = "trafficstat-";
/// 当前表结构版本，写入 meta 表。
pub const SCHEMA_VERSION: i64 = 1;

pub type StoreResult<T> = Result<T, String>;

/// 一段流量：上传与下载字节数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Traffic {
    pub up: u64,
    pub down: u64,
}

impl Traffic {
    pub fn total(&self) -> u64 {
        self.up + self.down
    }
}

/// 一天的数据：网口 -> 收发字节。
pub type DayData = BTreeMap<String, Traffic>;

/// 存储层入口。`db_dir` / `backup_dir` / `data_dir` 公开给备份与诊断使用。
pub struct Store {
    pub db_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub data_dir: PathBuf,
    /// 串行化全部写操作的进程内锁。
    lock: Mutex<()>,
}

impl Store {
    /// 创建存储层并确保目录存在。
    pub fn new(data_dir: &Path) -> Self {
        let db_dir = data_dir.join("db");
        let backup_dir = data_dir.join("backup");
        let _ = std::fs::create_dir_all(&db_dir);
        let _ = std::fs::create_dir_all(&backup_dir);
        Store {
            db_dir,
            backup_dir,
            data_dir: data_dir.to_path_buf(),
            lock: Mutex::new(()),
        }
    }

    /// 某个周标识对应的数据库文件路径。
    pub fn week_path(&self, week: &str) -> PathBuf {
        self.db_dir.join(format!("{DB_PREFIX}{week}.db"))
    }

    /// 磁盘上已有的周库标识，按时间升序。
    ///
    /// 只认 `YYYY-Www` 命名的文件，避免把目录里的杂物当周库打开
    /// （`Connection::open` 会创建新文件）。
    pub fn week_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.db_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if let Some(rest) = name.strip_prefix(DB_PREFIX) {
                    if let Some(week) = rest.strip_suffix(".db") {
                        if is_week_key(week) {
                            keys.push(week.to_string());
                        }
                    }
                }
            }
        }
        keys.sort();
        keys
    }

    /// 一段连续时间（`from_ts`..=`to_ts`，本地日期口径）跨越的所有周标识。
    pub fn weeks_covering(&self, from_ts: i64, to_ts: i64) -> Vec<String> {
        let mut keys = Vec::new();
        let mut cursor = datetime::local_date(from_ts);
        let end = datetime::local_date(to_ts);
        while cursor <= end {
            let key = datetime::week_key(datetime::day_noon_epoch(cursor));
            if keys.last() != Some(&key) {
                keys.push(key);
            }
            match cursor.succ_opt() {
                Some(next) => cursor = next,
                None => break,
            }
        }
        keys
    }

    /// 打开（必要时创建）一个周库并确保表结构就绪。
    fn open(&self, week: &str) -> StoreResult<Connection> {
        let conn = Connection::open(self.week_path(week)).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
        )
        .map_err(|e| e.to_string())?;
        Self::ensure_schema(&conn)?;
        Ok(conn)
    }

    /// 建表（幂等）并写入表结构版本。
    fn ensure_schema(conn: &Connection) -> StoreResult<()> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS daily (
                day  TEXT NOT NULL,
                nic  TEXT NOT NULL,
                up   INTEGER NOT NULL DEFAULT 0,
                down INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (day, nic)
            );
            CREATE TABLE IF NOT EXISTS baseline (
                nic  TEXT PRIMARY KEY,
                up   INTEGER NOT NULL,
                down INTEGER NOT NULL,
                ts   INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS batch (
                batch_id TEXT PRIMARY KEY,
                kind     TEXT NOT NULL,
                created  INTEGER NOT NULL,
                payload  TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS monitor (
                ts        INTEGER NOT NULL,
                category  TEXT NOT NULL,
                device    TEXT NOT NULL,
                available INTEGER NOT NULL,
                value     REAL,
                unit      TEXT,
                source    TEXT,
                PRIMARY KEY (ts, category, device)
            );
            CREATE INDEX IF NOT EXISTS idx_monitor_category
                ON monitor(category, device, ts);
            "#,
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES('schema_version', ?1)",
            rusqlite::params![SCHEMA_VERSION.to_string()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---------- 读取 ----------

    /// 读取全部周库的日数据，合并为 日键 -> {网口: 流量}。
    pub fn all_daily(&self) -> StoreResult<BTreeMap<String, DayData>> {
        let _guard = self.lock.lock().unwrap();
        let mut out: BTreeMap<String, DayData> = BTreeMap::new();
        for week in self.week_keys() {
            let conn = self.open(&week)?;
            let daily = read_daily_conn(&conn)?;
            for (day, nics) in daily {
                let target = out.entry(day).or_default();
                for (nic, traffic) in nics {
                    let slot = target.entry(nic).or_default();
                    slot.up += traffic.up;
                    slot.down += traffic.down;
                }
            }
        }
        Ok(out)
    }

    /// 全部历史的累计流量（可按网口筛选）。
    pub fn total(&self, nic: Option<&str>) -> StoreResult<Traffic> {
        let daily = self.all_daily()?;
        let mut total = Traffic::default();
        for day in daily.values() {
            let part = sum_day(Some(day), nic);
            total.up += part.up;
            total.down += part.down;
        }
        Ok(total)
    }

    /// 出现过的网口名单（不含迁移桶 `_legacy`）。
    pub fn nics(&self) -> StoreResult<Vec<String>> {
        let daily = self.all_daily()?;
        let mut names = std::collections::BTreeSet::new();
        for day in daily.values() {
            for name in day.keys() {
                if name != RESERVED_KEY {
                    names.insert(name.clone());
                }
            }
        }
        Ok(names.into_iter().collect())
    }

    /// 覆盖范围：(最早日键, 最晚日键, 有数据的天数)。天数不等于首尾间隔。
    pub fn coverage(&self) -> StoreResult<(Option<String>, Option<String>, usize)> {
        let daily = self.all_daily()?;
        let keys: Vec<String> = daily
            .iter()
            .filter(|(_, day)| !day.is_empty())
            .map(|(k, _)| k.clone())
            .collect();
        if keys.is_empty() {
            return Ok((None, None, 0));
        }
        let days = keys.len();
        Ok((
            Some(keys[0].clone()),
            Some(keys[keys.len() - 1].clone()),
            days,
        ))
    }
}

/// 校验周标识格式：恰好 `YYYY-Www`（8 个字符）。
fn is_week_key(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 8
        && bytes[4] == b'-'
        && bytes[5] == b'W'
        && bytes[..4].iter().all(|b| b.is_ascii_digit())
        && bytes[6..].iter().all(|b| b.is_ascii_digit())
}

/// 汇总一天的数据；`nic` 为 None 时合计全部网口。
pub fn sum_day(day: Option<&DayData>, nic: Option<&str>) -> Traffic {
    let Some(day) = day else {
        return Traffic::default();
    };
    if let Some(nic) = nic {
        return day.get(nic).copied().unwrap_or_default();
    }
    let mut total = Traffic::default();
    for traffic in day.values() {
        total.up += traffic.up;
        total.down += traffic.down;
    }
    total
}

/// 读一个连接里的全部日数据。
pub(crate) fn read_daily_conn(conn: &Connection) -> StoreResult<BTreeMap<String, DayData>> {
    let mut out: BTreeMap<String, DayData> = BTreeMap::new();
    let mut stmt = conn
        .prepare("SELECT day, nic, up, down FROM daily")
        .map_err(|e| e.to_string())?;
    let iter = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for item in iter {
        let (day, nic, up, down) = item.map_err(|e| e.to_string())?;
        out.entry(day).or_default().insert(
            nic,
            Traffic {
                up: up.max(0) as u64,
                down: down.max(0) as u64,
            },
        );
    }
    Ok(out)
}

/// 测试辅助：建一个互不冲突的临时数据目录。
#[cfg(test)]
pub(crate) fn temp_data_dir_for_test(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "trafficstat-store-test-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_millis()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_week_key_validates_format() {
        assert!(is_week_key("2026-W41"));
        assert!(!is_week_key("2026-W4"));
        assert!(!is_week_key("2026-W411"));
        assert!(!is_week_key("garbage"));
        assert!(!is_week_key("2026W41"));
    }

    #[test]
    fn week_keys_ignores_foreign_files() {
        let dir = temp_data_dir_for_test("weekkeys");
        let store = Store::new(&dir);
        std::fs::write(store.db_dir.join("trafficstat-2026-W41.db"), b"").unwrap();
        std::fs::write(store.db_dir.join("trafficstat-notes.txt"), b"").unwrap();
        std::fs::write(store.db_dir.join("trafficstat-foo.db"), b"").unwrap();
        assert_eq!(store.week_keys(), vec!["2026-W41".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn weeks_covering_spans_multiple_weeks() {
        let dir = temp_data_dir_for_test("weekscovering");
        let store = Store::new(&dir);
        // 2026-10-05（周一）到 2026-10-12（下周一），跨 W41/W42 两周。
        let from =
            crate::datetime::day_noon_epoch(chrono::NaiveDate::from_ymd_opt(2026, 10, 5).unwrap());
        let to =
            crate::datetime::day_noon_epoch(chrono::NaiveDate::from_ymd_opt(2026, 10, 12).unwrap());
        let weeks = store.weeks_covering(from, to);
        assert_eq!(weeks.len(), 2);
        assert!(weeks[0].ends_with("W41"));
        assert!(weeks[1].ends_with("W42"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sum_day_filters_by_nic() {
        let mut day = DayData::new();
        day.insert("eth0".into(), Traffic { up: 10, down: 20 });
        day.insert("eth1".into(), Traffic { up: 1, down: 2 });
        assert_eq!(sum_day(Some(&day), None), Traffic { up: 11, down: 22 });
        assert_eq!(
            sum_day(Some(&day), Some("eth1")),
            Traffic { up: 1, down: 2 }
        );
        assert_eq!(sum_day(Some(&day), Some("nope")), Traffic::default());
        assert_eq!(sum_day(None, None), Traffic::default());
    }
}
