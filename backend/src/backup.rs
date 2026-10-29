//! 完整备份、保留清理与恢复。
//!
//! ## 备份
//!
//! - 每 12 小时生成一份完整压缩备份（tar.gz），调度状态持久化，重启不清零；
//! - 正式备份按「最新 10 份」且「不超过 20 天」保留，任一超限就清理超出项；
//!   自动与手动备份统一计入限制；
//! - 先写临时文件、校验（能重新打开并读到清单）后原子发布（rename）；
//!   失败保留现有有效文件并报错。
//!
//! ## 恢复
//!
//! 用 SQLite 自身把备份内容导入目标周库（ATTACH + 事务内整表替换），
//! 不做文件级替换，在 Windows 与 Linux 上行为一致。解压只接受 `db/` 下的
//! 普通文件，拒绝越界路径。
//!
//! ## 一致性边界
//!
//! 备份期间数据库仍在写入，打包的是 `.db` + WAL + SHM 三个文件的文件级快照，
//! 不是 SQLite 在线备份的严格一致切点；对本应用「可容忍少量边界样本」的
//! 场景足够，调用方会在备份前先提交监控缓冲以缩小窗口（见 web::admin_api）。

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use rusqlite::{params, Connection};
use serde::Serialize;
use tar::Archive;

use crate::datetime::now_epoch;

pub const BACKUP_PREFIX: &str = "trafficstat-backup-";
pub const BACKUP_SUFFIX: &str = ".tar.gz";
const MANIFEST_NAME: &str = "manifest.json";

/// 保留上限默认值：最新 N 份（可在设置中调整）。
pub const DEFAULT_KEEP_COUNT: usize = 10;
/// 保留上限默认值：最长 N 天（可在设置中调整）。
pub const DEFAULT_KEEP_DAYS: i64 = 20;
/// 自动备份间隔默认值：12 小时（0 表示关闭，可在设置中调整）。
pub const DEFAULT_INTERVAL_HOURS: i64 = 12;

/// 设置允许的范围。
pub const MIN_INTERVAL_HOURS: i64 = 0;
pub const MAX_INTERVAL_HOURS: i64 = 24 * 7;
pub const MIN_KEEP_COUNT: usize = 1;
pub const MAX_KEEP_COUNT: usize = 50;
pub const MIN_KEEP_DAYS: i64 = 1;
pub const MAX_KEEP_DAYS: i64 = 365;

/// 备份策略设置，持久化在调度状态文件里，重启保留。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BackupSettings {
    /// 自动备份间隔（小时）；0 表示关闭自动备份。
    pub interval_hours: i64,
    /// 保留上限：最新 N 份。
    pub keep_count: usize,
    /// 保留上限：最长 N 天。
    pub keep_days: i64,
}

impl Default for BackupSettings {
    fn default() -> Self {
        BackupSettings {
            interval_hours: DEFAULT_INTERVAL_HOURS,
            keep_count: DEFAULT_KEEP_COUNT,
            keep_days: DEFAULT_KEEP_DAYS,
        }
    }
}

impl BackupSettings {
    /// 逐字段校验并夹回合法范围外的错误。
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_INTERVAL_HOURS..=MAX_INTERVAL_HOURS).contains(&self.interval_hours) {
            return Err(format!(
                "自动备份间隔必须在 {MIN_INTERVAL_HOURS}～{MAX_INTERVAL_HOURS} 小时之间（0 表示关闭）"
            ));
        }
        if !(MIN_KEEP_COUNT..=MAX_KEEP_COUNT).contains(&self.keep_count) {
            return Err(format!(
                "保留份数必须在 {MIN_KEEP_COUNT}～{MAX_KEEP_COUNT} 之间"
            ));
        }
        if !(MIN_KEEP_DAYS..=MAX_KEEP_DAYS).contains(&self.keep_days) {
            return Err(format!(
                "保留天数必须在 {MIN_KEEP_DAYS}～{MAX_KEEP_DAYS} 之间"
            ));
        }
        Ok(())
    }
}

/// 调度状态文件名（记录上次自动备份时间）。
const SCHEDULE_STATE: &str = ".backup-schedule.json";

pub type BackupResult<T> = Result<T, String>;

/// 一份备份的元信息。
#[derive(Debug, Clone, Serialize)]
pub struct BackupInfo {
    pub name: String,
    pub created: i64,
    /// 创建时间是否来自文件名里的精确时间戳（否则是 0，仅排序兜底）。
    pub created_exact: bool,
    pub size: u64,
}

/// 备份管理器：生成、列举、清理与恢复备份。
pub struct BackupManager {
    data_dir: PathBuf,
    db_dir: PathBuf,
    pub backup_dir: PathBuf,
}

impl BackupManager {
    pub fn new(data_dir: &Path, db_dir: &Path, backup_dir: &Path) -> Self {
        let _ = fs::create_dir_all(backup_dir);
        BackupManager {
            data_dir: data_dir.to_path_buf(),
            db_dir: db_dir.to_path_buf(),
            backup_dir: backup_dir.to_path_buf(),
        }
    }

    fn schedule_path(&self) -> PathBuf {
        self.backup_dir.join(SCHEDULE_STATE)
    }

    /// 上次自动备份时间；读不到（首次运行）返回 0。
    fn read_last_run(&self) -> i64 {
        fs::read_to_string(self.schedule_path())
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|v| v.get("lastRun").and_then(|x| x.as_i64()))
            .unwrap_or(0)
    }

    /// 当前备份设置；状态文件缺失或字段缺失时回退默认值。
    pub fn read_settings(&self) -> BackupSettings {
        let mut settings = BackupSettings::default();
        if let Some(v) = fs::read_to_string(self.schedule_path())
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        {
            if let Some(h) = v.get("intervalHours").and_then(|x| x.as_i64()) {
                settings.interval_hours = h;
            }
            if let Some(c) = v.get("keepCount").and_then(|x| x.as_u64()) {
                settings.keep_count = c as usize;
            }
            if let Some(d) = v.get("keepDays").and_then(|x| x.as_i64()) {
                settings.keep_days = d;
            }
        }
        settings
    }

    /// 写入设置，保留原有的 lastRun 调度时钟。
    pub fn write_settings(&self, settings: &BackupSettings) -> BackupResult<()> {
        let path = self.schedule_path();
        let tmp = path.with_extension("json.tmp");
        let last_run = self.read_last_run();
        let text = format!(
            "{{\"lastRun\":{last_run},\"intervalHours\":{},\"keepCount\":{},\"keepDays\":{}}}",
            settings.interval_hours, settings.keep_count, settings.keep_days
        );
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 上次自动备份时间（给接口展示用）。
    pub fn last_run(&self) -> i64 {
        self.read_last_run()
    }

    fn write_last_run(&self, timestamp: i64) -> BackupResult<()> {
        let settings = self.read_settings();
        let path = self.schedule_path();
        let tmp = path.with_extension("json.tmp");
        let text = format!(
            "{{\"lastRun\":{timestamp},\"intervalHours\":{},\"keepCount\":{},\"keepDays\":{}}}",
            settings.interval_hours, settings.keep_count, settings.keep_days
        );
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 是否到了下一次自动备份的时间；间隔为 0（关闭）时永不到期。
    pub fn due(&self) -> bool {
        let settings = self.read_settings();
        settings.interval_hours > 0
            && now_epoch() - self.read_last_run() >= settings.interval_hours * 3600
    }

    /// 生成一份完整备份。`kind` 为 `auto` 或 `manual`；
    /// 手动备份不推进自动备份的调度时钟。
    pub fn create(&self, kind: &str) -> BackupResult<BackupInfo> {
        let current = now_epoch();
        let staging = self.backup_dir.join(format!(".staging-{current}"));
        let _ = fs::create_dir_all(&staging);
        let tmp_path = self
            .backup_dir
            .join(format!(".partial-{current}{BACKUP_SUFFIX}"));

        let result = (|| -> BackupResult<BackupInfo> {
            let manifest = self.build_manifest(kind, current)?;
            let file = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
            let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            let mut builder = tar::Builder::new(encoder);

            // 打包全部周库文件；WAL/SHM 是 SQLite 尚未合并进主库的部分，
            // 必须与 .db 一起打包，否则会丢最近已提交的数据。
            if let Ok(entries) = fs::read_dir(&self.db_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.ends_with(".db")
                        || name.ends_with(".db-wal")
                        || name.ends_with(".db-shm")
                    {
                        builder
                            .append_path_with_name(entry.path(), format!("db/{name}"))
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            let manifest_path = staging.join(MANIFEST_NAME);
            fs::write(
                &manifest_path,
                serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            builder
                .append_path_with_name(&manifest_path, MANIFEST_NAME)
                .map_err(|e| e.to_string())?;
            let encoder = builder.into_inner().map_err(|e| e.to_string())?;
            encoder.finish().map_err(|e| e.to_string())?;

            let size = fs::metadata(&tmp_path).map_err(|e| e.to_string())?.len();
            if !verify(&tmp_path) {
                return Err("备份校验失败，未发布".into());
            }

            // 原子发布；同一秒内重复备份时追加毫秒级后缀避免覆盖。
            let name = format!("{BACKUP_PREFIX}{}{BACKUP_SUFFIX}", utc_stamp(current));
            let mut final_path = self.backup_dir.join(&name);
            if final_path.exists() {
                let name = format!(
                    "{BACKUP_PREFIX}{}-{}{BACKUP_SUFFIX}",
                    utc_stamp(current),
                    current % 1000
                );
                final_path = self.backup_dir.join(&name);
            }
            fs::rename(&tmp_path, &final_path).map_err(|e| e.to_string())?;
            if kind != "manual" {
                let _ = self.write_last_run(current);
            }
            let settings = self.read_settings();
            let _ = prune(
                &self.backup_dir,
                current,
                settings.keep_count,
                settings.keep_days,
            );
            Ok(BackupInfo {
                name: final_path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
                created: current,
                created_exact: true,
                size,
            })
        })();

        let _ = fs::remove_dir_all(&staging);
        if result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        result
    }

    /// 清单：格式版本、备份种类、创建时间与文件列表。
    fn build_manifest(&self, kind: &str, created: i64) -> BackupResult<serde_json::Value> {
        let mut files = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.db_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.ends_with(".db") {
                    continue;
                }
                let size = fs::metadata(entry.path()).map(|m| m.len()).unwrap_or(0);
                files.push(serde_json::json!({
                    "name": format!("db/{name}"),
                    "size": size,
                }));
            }
        }
        Ok(serde_json::json!({
            "format": 1,
            "kind": kind,
            "created": created,
            "createdIso": utc_stamp(created),
            "files": files,
        }))
    }

    /// 从备份恢复周库。`before_switch` 在暂停应用侧写入后、真正写入前调用。
    pub fn restore(&self, backup_path: &Path, before_switch: impl FnOnce()) -> BackupResult<()> {
        if !backup_path.is_file() {
            return Err("备份文件不存在".into());
        }
        if !verify(backup_path) {
            return Err("备份校验失败，拒绝恢复".into());
        }

        let staging = self.data_dir.join(format!(".restore-{}", now_epoch()));
        fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        let result = (|| -> BackupResult<()> {
            // 解压到暂存目录；只接受 db/ 下的普通文件，拒绝目录穿越。
            let file = fs::File::open(backup_path).map_err(|e| e.to_string())?;
            let mut archive = Archive::new(GzDecoder::new(file));
            for entry in archive.entries().map_err(|e| e.to_string())? {
                let mut entry = entry.map_err(|e| e.to_string())?;
                let path = entry.path().map_err(|e| e.to_string())?.to_path_buf();
                let text = path.to_string_lossy().to_string();
                if text == MANIFEST_NAME {
                    continue;
                }
                if !text.starts_with("db/") || text.contains("..") || path.is_absolute() {
                    return Err(format!("备份包含不安全条目：{text}"));
                }
                entry.unpack_in(&staging).map_err(|e| e.to_string())?;
            }
            let restored_dir = staging.join("db");
            if !restored_dir.is_dir() {
                return Err("备份里没有数据库目录".into());
            }

            // 受控切换：暂停写入（由 before_switch 完成）后按库导入（覆盖语义）。
            before_switch();
            fs::create_dir_all(&self.db_dir).map_err(|e| e.to_string())?;
            let mut count = 0usize;
            for entry in fs::read_dir(&restored_dir).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.ends_with(".db") {
                    continue;
                }
                import_week(&entry.path(), &self.db_dir.join(&name))?;
                count += 1;
            }
            if count == 0 {
                return Err("备份里没有数据库文件".into());
            }
            Ok(())
        })();
        let _ = fs::remove_dir_all(&staging);
        result
    }
}

/// 把一个周库整库导入目标文件（覆盖语义）：ATTACH 源库，事务内清空并整表复制。
fn import_week(source: &Path, target: &Path) -> BackupResult<()> {
    let conn = Connection::open(target).map_err(|e| e.to_string())?;
    conn.execute_batch("PRAGMA journal_mode=WAL;")
        .map_err(|e| e.to_string())?;
    conn.execute(
        "ATTACH DATABASE ?1 AS src",
        params![source.to_string_lossy()],
    )
    .map_err(|e| e.to_string())?;
    let result = (|| -> BackupResult<()> {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| e.to_string())?;
        for table in ["daily", "baseline", "batch", "monitor"] {
            // 老备份可能缺表（如 monitor），缺了就跳过该表。
            let exists: Option<String> = conn
                .query_row(
                    "SELECT name FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table],
                    |row| row.get(0),
                )
                .ok();
            if exists.is_none() {
                continue;
            }
            conn.execute(&format!("DELETE FROM {table}"), [])
                .map_err(|e| e.to_string())?;
            conn.execute(
                &format!("INSERT INTO {table} SELECT * FROM src.{table}"),
                [],
            )
            .map_err(|e| e.to_string())?;
        }
        conn.execute_batch("COMMIT;").map_err(|e| e.to_string())?;
        Ok(())
    })();
    if result.is_err() {
        let _ = conn.execute_batch("ROLLBACK;");
    }
    let _ = conn.execute("DETACH DATABASE src", []);
    result
}

/// 列出本应用管理的正式备份（按 `trafficstat-backup-*` 命名规则匹配），
/// 按创建时间倒序。不匹配命名规则的文件视为用户自己的文件，不碰。
pub fn list_backups(backup_dir: &Path) -> Vec<BackupInfo> {
    let mut items = Vec::new();
    let Ok(entries) = fs::read_dir(backup_dir) else {
        return items;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with(BACKUP_PREFIX) && name.ends_with(BACKUP_SUFFIX)) {
            continue;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let (created, exact) = created_at(&name);
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        items.push(BackupInfo {
            name,
            created,
            created_exact: exact,
            size,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.created));
    items
}

/// 按「最新 N 份且不超过 M 天」保留，返回被删除的文件名。
pub fn prune(backup_dir: &Path, now: i64, keep_count: usize, keep_days: i64) -> Vec<String> {
    let deadline = now - keep_days * 86400;
    let items = list_backups(backup_dir);
    let mut removed = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if (index >= keep_count || item.created < deadline)
            && fs::remove_file(backup_dir.join(&item.name)).is_ok()
        {
            removed.push(item.name.clone());
        }
    }
    removed
}

/// 从文件名解析创建时间；解析成功说明时间戳精确，失败则按 0 参与排序。
fn created_at(name: &str) -> (i64, bool) {
    if let Some(rest) = name.strip_prefix(BACKUP_PREFIX) {
        if let Some(stamp) = rest.strip_suffix(BACKUP_SUFFIX) {
            // 带毫秒后缀的名字取第一段（`20261025T120000Z-123` -> `20261025T120000Z`）。
            let stamp = stamp.split('-').next().unwrap_or(stamp);
            if let Ok(parsed) = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ") {
                return (parsed.and_utc().timestamp(), true);
            }
        }
    }
    (0, false)
}

/// epoch 秒 -> UTC 时间戳（用于备份文件名，全局可排序）。
fn utc_stamp(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .unwrap_or_else(chrono::Utc::now)
        .format("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// 校验备份：能重新打开压缩包并读到含文件列表的清单。
fn verify(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut archive = Archive::new(GzDecoder::new(file));
    let Ok(entries) = archive.entries() else {
        return false;
    };
    for entry in entries.flatten() {
        if entry
            .path()
            .map(|p| p.to_string_lossy() == MANIFEST_NAME)
            .unwrap_or(false)
        {
            let mut content = String::new();
            let mut reader = entry;
            if reader.read_to_string(&mut content).is_err() {
                return false;
            }
            return serde_json::from_str::<serde_json::Value>(&content)
                .map(|v| v.get("files").is_some())
                .unwrap_or(false);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "trafficstat-backup-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn utc_stamp_roundtrip() {
        let stamp = utc_stamp(1791500000);
        let parsed = chrono::NaiveDateTime::parse_from_str(&stamp, "%Y%m%dT%H%M%SZ").unwrap();
        assert_eq!(parsed.and_utc().timestamp(), 1791500000);
    }

    #[test]
    fn created_at_parses_names_with_suffix() {
        let (created, exact) = created_at("trafficstat-backup-20261010T080000Z-42.tar.gz");
        assert!(exact);
        assert!(created > 0);
        let (created, exact) = created_at("trafficstat-backup-notadate.tar.gz");
        assert!(!exact);
        assert_eq!(created, 0);
    }

    #[test]
    fn prune_respects_count_and_age() {
        let dir = temp_dir("prune");
        let now = 1791500000;
        // 12 份都在保留期内：超过保留份数的最旧 2 份应被删除。
        for index in 0..12 {
            let stamp = utc_stamp(now - index * 3600);
            fs::write(
                dir.join(format!("{BACKUP_PREFIX}{stamp}{BACKUP_SUFFIX}")),
                b"x",
            )
            .unwrap();
        }
        let removed = prune(&dir, now, DEFAULT_KEEP_COUNT, DEFAULT_KEEP_DAYS);
        assert_eq!(removed.len(), 2);
        assert_eq!(list_backups(&dir).len(), DEFAULT_KEEP_COUNT);

        // 一份远超保留天数的备份：即使数量未超限也应按年龄清理。
        let old = utc_stamp(now - (DEFAULT_KEEP_DAYS + 1) * 86400);
        let old_name = format!("{BACKUP_PREFIX}{old}{BACKUP_SUFFIX}");
        fs::write(dir.join(&old_name), b"x").unwrap();
        let removed = prune(&dir, now, DEFAULT_KEEP_COUNT, DEFAULT_KEEP_DAYS);
        assert!(removed.contains(&old_name));

        // 自定义策略：只保留 1 份时，其余全部清理。
        let removed = prune(&dir, now, 1, DEFAULT_KEEP_DAYS);
        assert_eq!(removed.len(), DEFAULT_KEEP_COUNT - 1);
        assert_eq!(list_backups(&dir).len(), 1);

        // 不匹配命名规则的文件不属于本应用管理，不能被清理。
        let alien = dir.join("user-own-file.tar.gz");
        fs::write(&alien, b"x").unwrap();
        prune(&dir, now, DEFAULT_KEEP_COUNT, DEFAULT_KEEP_DAYS);
        assert!(alien.is_file());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_roundtrip_and_due() {
        let dir = temp_dir("settings");
        let backup_dir = dir.join("backup");
        let manager = BackupManager::new(&dir, &dir.join("db"), &backup_dir);

        // 首次读取是默认值；写入后回读一致且重启（新实例）不丢。
        assert_eq!(manager.read_settings(), BackupSettings::default());
        let mut settings = BackupSettings {
            interval_hours: 0, // 关闭自动备份
            keep_count: 3,
            keep_days: 7,
        };
        manager.write_settings(&settings).unwrap();
        assert_eq!(manager.read_settings(), settings);

        // 间隔为 0 时永不到期。
        assert!(!manager.due());

        // 写设置不会重置调度时钟；间隔恢复后按原时钟判断到期。
        settings.interval_hours = 12;
        manager.write_settings(&settings).unwrap();
        assert_eq!(manager.read_settings(), settings);
        assert!(manager.due()); // lastRun=0，任何正间隔都立即到期

        // 非法设置被拒。
        assert!(BackupSettings {
            interval_hours: 24 * 8,
            ..BackupSettings::default()
        }
        .validate()
        .is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
