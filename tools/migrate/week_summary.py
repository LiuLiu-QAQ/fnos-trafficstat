#!/usr/bin/env python3
"""按周打印流量汇总，人工快速扫一眼数据分布是否正常。

用法：
    py -3 week_summary.py <new-data 目录>

会扫描 <目录>/db/trafficstat-*.db，逐个打印天数、up/down 合计与 schema 版本。
"""
import glob
import os
import sys

import sqlite3


def main(data_dir: str) -> int:
    pattern = os.path.join(data_dir, "db", "trafficstat-*.db")
    files = sorted(glob.glob(pattern))
    if not files:
        print(f"没有找到周库：{pattern}")
        return 1

    print("files:", len(files))
    for path in files:
        conn = sqlite3.connect("file:" + path + "?mode=ro", uri=True)
        try:
            days, up, down = conn.execute(
                "SELECT COUNT(DISTINCT day), SUM(up), SUM(down) FROM daily"
            ).fetchone()
            row = conn.execute(
                "SELECT value FROM meta WHERE key='schema_version'"
            ).fetchone()
            ver = row[0] if row else "?"
            print(
                os.path.basename(path),
                days,
                "days up=",
                up,
                "down=",
                down,
                "schema=v" + str(ver),
            )
        finally:
            conn.close()
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        print(__doc__)
        sys.exit(2)
    sys.exit(main(sys.argv[1]))
