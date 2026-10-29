#!/usr/bin/env python3
"""核对迁移结果：new-data/db 下的周库内容必须与旧版 daily.json / state.json 完全一致。

用法：py -3 verify_migration.py <new-data目录>
退出码 0 = 全部一致；非 0 = 有差异，逐条打印。
"""
import json
import sqlite3
import sys
from datetime import date, timedelta
from pathlib import Path

RESERVED_KEY = "_legacy"


def iso_week_key(day: date) -> str:
    iso = day.isocalendar()
    return f"{iso[0]:04d}-W{iso[1]:02d}"


def main(data_dir: Path) -> int:
    daily = json.loads((data_dir / "daily.json").read_text(encoding="utf-8"))
    state = json.loads((data_dir / "state.json").read_text(encoding="utf-8"))

    # 期望值 1：日数据。旧 JSON 两种格式都归一化成 {day: {nic: (up, down)}}。
    expect_daily = {}
    for day, raw in daily.items():
        buckets = {}
        if "up" in raw or "down" in raw:  # 1.2.x 老格式
            buckets[RESERVED_KEY] = (int(raw.get("up", 0)), int(raw.get("down", 0)))
        else:
            for nic, v in raw.items():
                if isinstance(v, dict):
                    buckets[nic] = (int(v.get("up", 0)), int(v.get("down", 0)))
        expect_daily[day] = buckets

    # 期望值 2：基线（各网口计数器读数，写在最新采样时间所属的周库）。
    expect_baseline = {
        nic: (int(v["up"]), int(v["down"]), int(v["ts"]))
        for nic, v in state.get("nics", {}).items()
    }

    # 实际值：扫全部周库。
    db_dir = data_dir / "db"
    actual_daily = {}  # (day, nic) -> (up, down)
    actual_baseline = {}  # nic -> (up, down, ts)
    weeks = sorted(p.name for p in db_dir.glob("trafficstat-*.db"))
    for dbfile in db_dir.glob("trafficstat-*.db"):
        conn = sqlite3.connect(f"file:{dbfile}?mode=ro", uri=True)
        try:
            for day, nic, up, down in conn.execute(
                "SELECT day, nic, up, down FROM daily"
            ):
                key = (day, nic)
                prev = actual_daily.get(key, (0, 0))
                actual_daily[key] = (prev[0] + up, prev[1] + down)
            for nic, up, down, ts in conn.execute(
                "SELECT nic, up, down, ts FROM baseline"
            ):
                old = actual_baseline.get(nic)
                if old is None or ts > old[2]:
                    actual_baseline[nic] = (up, down, ts)
        finally:
            conn.close()

    problems = []

    # 比对 1：每一天、每个网口的 up/down 必须逐一相等。
    all_days = sorted(set(expect_daily) | {d for d, _ in actual_daily})
    for day in all_days:
        exp = expect_daily.get(day, {})
        act = {nic: v for (d, nic), v in actual_daily.items() if d == day}
        for nic in sorted(set(exp) | set(act)):
            e, a = exp.get(nic), act.get(nic)
            if e is None:
                problems.append(f"{day} {nic}: 多出数据 {a}")
            elif a is None:
                problems.append(f"{day} {nic}: 缺失（期望 {e}）")
            elif e != a:
                problems.append(f"{day} {nic}: 不一致 期望={e} 实际={a}")

    # 比对 2：基线。
    for nic in sorted(set(expect_baseline) | set(actual_baseline)):
        e = expect_baseline.get(nic)
        a = actual_baseline.get(nic)
        if e != a:
            problems.append(f"baseline {nic}: 期望={e} 实际={a}")

    # 比对 3：周文件分布应覆盖首尾日期所在周。
    first = date.fromisoformat(min(expect_daily))
    last = date.fromisoformat(max(expect_daily))
    want_weeks = set()
    cursor = first
    while cursor <= last:
        want_weeks.add(iso_week_key(cursor))
        cursor += timedelta(days=1)
    have_weeks = {w[len("trafficstat-"):-len(".db")] for w in weeks}
    if want_weeks != have_weeks:
        problems.append(
            f"周文件分布不符：期望 {sorted(want_weeks)} 实际 {sorted(have_weeks)}"
        )

    # 比对 4：迁移标记存在。
    if not (data_dir / ".json-migrated").exists():
        problems.append("缺少 .json-migrated 迁移标记")

    # 比对 5：监控表应为空（迁移不产生监控数据）。
    for dbfile in db_dir.glob("trafficstat-*.db"):
        conn = sqlite3.connect(f"file:{dbfile}?mode=ro", uri=True)
        try:
            n = conn.execute("SELECT COUNT(*) FROM monitor").fetchone()[0]
        finally:
            conn.close()
        if n:
            problems.append(f"{dbfile.name}: monitor 表有 {n} 行（应为空）")

    total_up = sum(u for b in expect_daily.values() for u, _ in b.values())
    total_down = sum(d for b in expect_daily.values() for _, d in b.values())
    print(f"源数据：{len(expect_daily)} 天，合计 up={total_up} down={total_down}")
    print(f"周库文件：{weeks or '（无）'}")
    print(f"基线：{actual_baseline}")
    if problems:
        print(f"\n发现 {len(problems)} 处不一致：")
        for p in problems:
            print(" -", p)
        return 1
    print("\n全部一致：日数据、基线、周文件分布、迁移标记均核对通过。")
    return 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1])))
