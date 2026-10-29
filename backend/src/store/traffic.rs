//! 流量日数据的写入与计数器基线。
//!
//! 增量口径：应用每轮采样读网口**累计值**，与基线（上一轮累计值）做差得到
//! 增量；基线与增量在同一个事务里推进，保证「基线前进了就一定有增量落库」。

use std::collections::BTreeMap;

use rusqlite::params;

use super::{Store, StoreResult};
use crate::datetime;

impl Store {
    /// 提交一轮采样：日增量、基线与批次记录在同一个事务里写入。
    ///
    /// 增量为零也会推进基线（记录「这一轮看过、没有新流量」），
    /// 批次表里的记录用于排查重复计入等问题。
    pub fn persist_sample(
        &self,
        timestamp: i64,
        nic: &str,
        delta_up: i64,
        delta_down: i64,
        counter_up: u64,
        counter_down: u64,
    ) -> StoreResult<()> {
        let _guard = self.lock.lock().unwrap();
        let week = datetime::week_key(timestamp);
        let mut conn = self.open(&week)?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if delta_up > 0 || delta_down > 0 {
            tx.execute(
                "INSERT INTO daily(day, nic, up, down) VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(day, nic) DO UPDATE SET up = up + excluded.up, down = down + excluded.down",
                params![datetime::day_key(timestamp), nic, delta_up, delta_down],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute(
            "INSERT INTO baseline(nic, up, down, ts) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(nic) DO UPDATE SET up = excluded.up, down = excluded.down, ts = excluded.ts",
            params![nic, counter_up as i64, counter_down as i64, timestamp],
        )
        .map_err(|e| e.to_string())?;
        let batch_id = format!("{week}:{nic}:{timestamp}");
        tx.execute(
            "INSERT OR REPLACE INTO batch(batch_id, kind, created, payload) VALUES(?1, 'sample', ?2, ?3)",
            params![batch_id, timestamp, format!("{{\"up\":{delta_up},\"down\":{delta_down}}}")],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 把一段跨越多天的增量均摊到每一天（服务停机补记用），跨周时写进各自的周库。
    pub fn add_range(
        &self,
        from_ts: i64,
        to_ts: i64,
        nic: &str,
        up: u64,
        down: u64,
    ) -> StoreResult<()> {
        let _guard = self.lock.lock().unwrap();
        let start = datetime::local_date(from_ts);
        let end = datetime::local_date(to_ts);
        let days = ((end - start).num_days() + 1).max(1) as u64;
        // 均摊：前 n-1 天各写整除份额，最后一天拿余额，保证总和一点不差。
        let per_up = up / days;
        let per_down = down / days;

        let mut cursor = start;
        for index in 0..days {
            let is_last = index == days - 1;
            let step_up = if is_last {
                up - per_up * (days - 1)
            } else {
                per_up
            };
            let step_down = if is_last {
                down - per_down * (days - 1)
            } else {
                per_down
            };
            if step_up > 0 || step_down > 0 {
                let day = cursor.format("%Y-%m-%d").to_string();
                let week = datetime::week_key(datetime::day_noon_epoch(cursor));
                let conn = self.open(&week)?;
                conn.execute(
                    "INSERT INTO daily(day, nic, up, down) VALUES(?1, ?2, ?3, ?4)
                     ON CONFLICT(day, nic) DO UPDATE SET up = up + excluded.up, down = down + excluded.down",
                    params![day, nic, step_up as i64, step_down as i64],
                )
                .map_err(|e| e.to_string())?;
            }
            cursor = cursor.succ_opt().unwrap_or(end);
        }
        Ok(())
    }

    /// 按天直接累加（演示数据与测试用）。
    pub fn add(&self, day: &str, nic: &str, up: u64, down: u64) -> StoreResult<()> {
        let epoch =
            crate::datetime::day_key_epoch(day).ok_or_else(|| format!("非法日期：{day}"))?;
        let _guard = self.lock.lock().unwrap();
        let week = datetime::week_key(epoch);
        let conn = self.open(&week)?;
        conn.execute(
            "INSERT INTO daily(day, nic, up, down) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(day, nic) DO UPDATE SET up = up + excluded.up, down = down + excluded.down",
            params![day, nic, up as i64, down as i64],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 读取全部周库的基线，取每张网口时间最新的一条。
    ///
    /// 基线可能散落在多个周库（周一切库后旧周里仍是最近一次写入），
    /// 所以要扫全部周库再按时间取最新。
    pub fn read_baseline(&self) -> StoreResult<BTreeMap<String, (u64, u64, i64)>> {
        let _guard = self.lock.lock().unwrap();
        let mut out: BTreeMap<String, (u64, u64, i64)> = BTreeMap::new();
        for week in self.week_keys() {
            let conn = self.open(&week)?;
            let mut stmt = conn
                .prepare("SELECT nic, up, down, ts FROM baseline")
                .map_err(|e| e.to_string())?;
            let iter = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)? as u64,
                        row.get::<_, i64>(2)? as u64,
                        row.get::<_, i64>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for item in iter {
                let (nic, up, down, ts) = item.map_err(|e| e.to_string())?;
                match out.get(&nic) {
                    Some((_, _, existing_ts)) if *existing_ts >= ts => {}
                    _ => {
                        out.insert(nic, (up, down, ts));
                    }
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use crate::store::{temp_data_dir_for_test as temp_data_dir, Store, Traffic};

    fn noon(y: i32, m: u32, d: u32) -> i64 {
        crate::datetime::day_noon_epoch(chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap())
    }

    #[test]
    fn persist_and_read_back_across_weeks() {
        let dir = temp_data_dir("persist");
        let store = Store::new(&dir);

        // 两个时间点分属 W41 / W42（2026-10-08 周四、2026-10-15 周四）。
        store
            .persist_sample(noon(2026, 10, 8), "eth0", 100, 200, 1100, 2200)
            .unwrap();
        store
            .persist_sample(noon(2026, 10, 15), "eth0", 1, 2, 1101, 2202)
            .unwrap();

        let daily = store.all_daily().unwrap();
        assert_eq!(daily.len(), 2);
        assert_eq!(
            daily.get("2026-10-08").unwrap().get("eth0").copied(),
            Some(Traffic { up: 100, down: 200 })
        );
        // 基线取两个周库中较新的一条。
        assert_eq!(
            store.read_baseline().unwrap().get("eth0").copied(),
            Some((1101, 2202, noon(2026, 10, 15)))
        );
        assert_eq!(store.week_keys().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_range_splits_across_days() {
        let dir = temp_data_dir("addrange");
        let store = Store::new(&dir);

        // 10 MiB 均摊到 4 天：前 3 天各 2 MiB，最后一天拿余额。
        let total = 4 * 1024 * 1024 + 3;
        store
            .add_range(noon(2026, 10, 5), noon(2026, 10, 8), "eth0", total, 0)
            .unwrap();

        let daily = store.all_daily().unwrap();
        assert_eq!(daily.len(), 4);
        let sum: u64 = daily.values().map(|d| d["eth0"].up).sum();
        assert_eq!(sum, total);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_rejects_bad_date() {
        let dir = temp_data_dir("badate");
        let store = Store::new(&dir);
        assert!(store.add("2026-13-99", "eth0", 1, 1).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
