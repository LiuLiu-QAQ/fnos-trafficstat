# 旧版 JSON 数据迁移与核对

该目录包含本地核对脚本，用于比较旧版 JSON 数据与迁移后的周库。迁移逻辑本身在 `backend/src/store/migrate.rs`，由后端首次启动时自动执行；这里的脚本只读取数据并输出核对结果。

准备数据结构：

```text
tools/migrate/
├── old-data/
│   ├── daily.json
│   └── state.json
└── new-data/
    ├── db/
    │   └── trafficstat-<年>-W<周号>.db
    ├── daily.json
    ├── state.json
    └── .json-migrated
```

步骤：

1. 将 NAS 数据目录中的 `daily.json`、`state.json` 放入 `old-data/`；
2. 用真实后端执行一次迁移，把 `new-data/` 作为数据目录：

   ```powershell
   cd backend
   cargo run --release -- --data ..\tools\migrate\new-data --port 8799
   ```

   迁移在启动阶段完成，看到服务启动后可以停止进程；
3. 运行核对：

   ```powershell
   py -3 tools\migrate\verify_migration.py tools\migrate\new-data
   ```

退出码为 0 表示日数据、基线、周文件分布、迁移标记和监控表检查通过。

## 脚本

| 脚本 | 用途 |
| --- | --- |
| `verify_migration.py` | 比较旧 JSON 与新周库，检查基线、周分布、迁移标记和监控表 |
| `week_summary.py` | 按周打印天数、收发合计和 schema 版本 |
| `check_monitor.py` | 检查监控样本表的分组和行数 |

脚本只使用 Python 标准库，Python 3.8 或更高版本可运行。

`old-data/` 与 `new-data/` 已在 `.gitignore` 中排除。仓库不包含真实迁移数据，需要自行准备。
