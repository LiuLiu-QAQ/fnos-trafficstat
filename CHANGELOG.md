# 更新日志

本文件记录用户可见的变化。版本号规则：三段式 `主.次.修订`，同步写入
`fpk/manifest`、`backend/Cargo.toml`、`frontend/package.json`。

## [1.0.0] - 2026-12-02

首个开源版本。

- 后端 Rust 静态编译，前端 Vue 3 + Vite + ECharts + Pinia。
- 按周 SQLite 存储，流量以 byte 为单位；日报、周报、月报、季报、年报。
- 物理网口自动识别与多网口合计；「本次运行」和「今日汇总」。
- 硬件监控：CPU/GPU 温度、负载、功耗、频率；1 小时/24 小时/7 天与 CSV 导出。
- 自动备份与恢复，备份周期、保留份数、保留天数可在线调整。
- 公开只读接口 `/api/public/overview`、`/api/public/report`。
- 桌面入口经飞牛统一网关访问，仅管理员可见；管理接口只接受网关转发的管理员身份。
- 许可证：MIT。
