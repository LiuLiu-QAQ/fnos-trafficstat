# 旧版 JSON 数据迁移与核对

这里放的是**本地演练**用的脚本，用来核对「旧版 Python 版的 JSON 数据」导入到
「新版按周 SQLite」之后是否逐字节一致。迁移逻辑本身在
`backend/src/store/migrate.rs`（后端首次启动时自动执行），**不是**这里的脚本 ——
这里只做核对，不写业务数据。

## 工作方式

把两份快照放在本目录下（两者都已在 `.gitignore` 中，真实数据不会进仓库）：

```text
tools/migrate/
├── old-data/         旧数据快照，直接拷贝使用，迁移过程不修改它
│   ├── daily.json
│   └── state.json
└── new-data/         迁移产物，可整体作为新数据目录使用
    ├── db/           trafficstat-<年>-W<周号>.db（含 -wal / -shm）
    ├── daily.json    迁移后保留的源文件
    ├── state.json
    └── .json-migrated
```

步骤：

1. 准备 `old-data/`：从 NAS 的 `@appdata/trafficstat` 里取 `daily.json`、`state.json`；
2. 用**真实后端**跑一次迁移，让 `new-data/` 成为后端的数据目录。
   非 Linux 上采集器会自动空转，不会产生任何新流量数据：

   ```powershell
   cd backend
   cargo run --release -- --data ..\tools\migrate\new-data --port 8799
   ```

   启动后 Ctrl-C 停掉即可，迁移在启动阶段完成；

3. 核对：

   ```powershell
   py -3 tools\migrate\verify_migration.py tools\migrate\new-data
   ```

   退出码 0 表示日数据、基线、周文件分布、迁移标记全部通过；非 0 会逐条打印差异。

## 其他脚本

| 脚本 | 用途 |
| --- | --- |
| `verify_migration.py` | 逐天逐网口比对新库与旧 JSON，核对基线、周分布、迁移标记、监控表为空 |
| `week_summary.py` | 按周汇总打印，人工快速扫一眼数据分布 |
| `check_monitor.py` | 检查监控表内容与时间分布 |

脚本只依赖 Python 标准库（`sqlite3` / `json`），Python 3.8+ 即可。

> 注意：本目录**不包含任何真实数据**。仓库里没有 `old-data/`、`new-data/`，
> 你需要自己准备；没有旧数据也没关系，直接跑演示模式（`--collector demo`）就能看全流程。
