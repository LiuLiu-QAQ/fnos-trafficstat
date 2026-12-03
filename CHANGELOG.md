# 更新日志

版本号采用三段式 `主.次.修订`，并同步写入 `fpk/manifest`、`backend/Cargo.toml` 和 `frontend/package.json`。

## [1.0.0] - 2026-12-03

首个公开发行版本。

- Rust 后端静态编译，支持 `aarch64` 和 `x86_64`；
- Vue 3 + Vite + ECharts + Pinia 前端；
- 日、周、月、季、年流量报表，多物理网口自动合计；
- 按 ISO 周分库的 SQLite 存储；
- CPU、GPU 温度、负载、功耗和频率监控；
- 自动备份、手动备份和恢复；
- 公开只读接口 `/api/public/overview`、`/api/public/report`；
- 管理员身份校验和仅管理员可见的桌面入口。
