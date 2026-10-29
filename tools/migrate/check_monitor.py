#!/usr/bin/env python3
"""检查监控表内容，确认采样确实落库、分类与设备覆盖符合预期。

用法：
    py -3 check_monitor.py <周库 .db 文件>
    py -3 check_monitor.py <数据目录>        # 扫描该目录 db/ 下的全部周库
"""
import glob
import os
import sqlite3
import sys


def report_one(path: str) -> None:
    conn = sqlite3.connect("file:" + path + "?mode=ro", uri=True)
    try:
        rows = conn.execute(
            "SELECT category, device, available, COUNT(*), MAX(value) "
            "FROM monitor GROUP BY category, device, available"
        ).fetchall()
        total = conn.execute("SELECT COUNT(*) FROM monitor").fetchone()[0]
    finally:
        conn.close()
    print(f"--- {os.path.basename(path)} ---")
    print("monitor groups:", rows if rows else "(empty)")
    print("total rows:", total)


def main(target: str) -> int:
    if os.path.isdir(target):
        files = sorted(glob.glob(os.path.join(target, "db", "trafficstat-*.db")))
        if not files:
            print(f"目录里没有周库：{target}")
            return 1
        for path in files:
            report_one(path)
        return 0
    if os.path.isfile(target):
        report_one(target)
        return 0
    print(f"路径不存在：{target}")
    return 1


if __name__ == "__main__":
    if len(sys.argv) != 2:
        print(__doc__)
        sys.exit(2)
    sys.exit(main(sys.argv[1]))
