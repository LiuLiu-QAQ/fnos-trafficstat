# 流量统计 trafficstat

trafficstat 是一个面向飞牛 fnOS 的第三方网络流量统计应用。它读取本机物理网口的累计收发字节，按日、周、月、季、年展示上传、下载和总流量，并提供硬件监控、按周 SQLite 存储、自动备份和只读查询接口。

## 功能

| 功能 | 说明 |
| --- | --- |
| 多周期报表 | 日、周、月、季、年，可按单张网口或全部物理网口查看 |
| 实时摘要 | 展示本次运行累计和今日上传、下载、总流量 |
| 流量占比 | 显示当前周期内上传和下载所占比例 |
| 报表分页 | 每页 30、60 或 90 条，可切换周、月、季、年视图 |
| 硬件监控 | CPU、GPU 的温度、负载、功耗和频率，支持 1 小时、24 小时、7 天及 CSV 导出 |
| 数据存储 | 按 ISO 周分库的 SQLite，兼容旧版 JSON 数据迁移 |
| 备份与恢复 | 默认每 12 小时完整备份，保留份数和天数可在线调整 |
| 公开接口 | `/api/public/overview` 和 `/api/public/report`，只读、无需 API Key |
| 访问控制 | 桌面入口仅管理员可见，监控和备份接口校验飞牛统一网关身份 |

应用默认监听 `8788` 端口。数据全部保存在本地，不依赖外部数据库或云服务。

## 运行环境

- 飞牛 fnOS `1.2.0` 或更高版本；
- `aarch64` 或 `x86_64` 架构；
- 通过 fpk 安装时由专用用户运行，不需要 root；
- 若使用 Docker 部署，必须启用 `network_mode: host`，否则应用只能看到容器网卡。

## 安装

从 [Releases](https://github.com/LiuLiu-QAQ/fnos-trafficstat/releases) 下载对应版本的 `trafficstat-<版本>.fpk`，打开「飞牛应用中心 → 手动安装」，选择安装包即可。

命令行安装：

```bash
sudo appcenter-cli install-fpk /path/to/trafficstat-1.0.0.fpk
```

飞牛按版本号判断升级。安装相同版本时可能提示 `Application is installed`，需要先卸载或改用更高版本。

## 本地运行

本地开发需要 Rust 和 Node.js。演示模式会生成 75 天历史数据，不会读取真实网口。

```powershell
# 启动后端，监听 8788
cd backend
cargo run --release -- --collector demo --port 8788 --www ..\fpk\app\www
```

```powershell
# 另开终端启动前端开发服务器
cd frontend
npm install
npm run dev
```

管理接口会校验飞牛网关身份。需要在本地调试设置、备份或硬件监控时，可以启动身份注入代理：

```powershell
# 后端改用 18788 端口
cargo run --release -- --collector demo --port 18788 --www ..\fpk\app\www

# 另开终端
py -3 tools\admin-proxy.py
```

然后访问 `http://127.0.0.1:18789/`。

## 构建与打包

构建环境：

- Rust 工具链由 `rust-toolchain.toml` 固定；
- Node.js 与 npm；
- Rust 目标：`aarch64-unknown-linux-musl`、`x86_64-unknown-linux-musl`；
- `cargo-zigbuild` 与 Zig；
- 飞牛官方 `fnpack.exe`，放在 `tools/bin/fnpack.exe`。该二进制不进入仓库。

常用命令：

```powershell
# 构建前端和两个架构的后端，版本号修订位加 1
powershell -NoProfile -File tools/build-all.ps1

# 保持当前版本号
powershell -NoProfile -File tools/build-all.ps1 -NoBump

# 指定版本
powershell -NoProfile -File tools/build-all.ps1 -Version 1.0.0

# 构建并生成 fpk
powershell -NoProfile -File tools/build-all.ps1 -Version 1.0.0 -Pack
```

版本号同时写入 `fpk/manifest`、`backend/Cargo.toml` 和 `frontend/package.json`。构建产物包括：

- `fpk/app/www/`：前端静态文件；
- `fpk/app/bin/aarch64/trafficstat`、`fpk/app/bin/x86_64/trafficstat`：静态链接后端；
- `fpk/trafficstat.fpk`：安装包。

这些路径均不进入 Git 仓库。

## 配置

命令行参数优先于环境变量。

| 参数 | 环境变量 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `--port` | `TRIM_SERVICE_PORT` / `TRAFFIC_PORT` | `8788` | HTTP 监听端口 |
| `--bind` | `TRAFFIC_BIND` | `0.0.0.0` | 监听地址 |
| `--data` | `TRIM_PKGVAR` | 应用目录旁的 `_data` | 数据目录 |
| `--www` | `TRAFFIC_WWW` | 应用目录下的 `www` | 前端文件目录 |
| `--interval` | `TRAFFIC_INTERVAL` | `15` | 流量采样间隔，最小 5 秒 |
| `--iface` | `TRAFFIC_IFACE` | 自动 | 只统计指定网口，逗号分隔 |
| `--collector` | `TRAFFIC_COLLECTOR` | `auto` | `auto` / `nic` 为真实采集，`demo` 为演示数据 |

## 统计口径

应用读取 `/proc/net/dev` 中物理网口的 `rx_bytes` 和 `tx_bytes`。判断物理网口的依据是 `/sys/class/net/<名称>/device` 是否存在，因此网桥、bond、VLAN、veth 等逻辑设备不会重复计数。

| 流量类型 | 是否计入 | 原因 |
| --- | --- | --- |
| 内网设备与 NAS 互传 | 计入 | 经过物理网口 |
| NAS 访问外网 | 计入 | 经过物理网口 |
| 公网访问 NAS 上的服务 | 计入 | 经过物理网口 |
| 容器访问外网 | 计入 | 出网时经过物理网口 |
| 容器之间、容器与宿主机之间 | 不计 | 只经过虚拟网桥 |
| 回环接口 | 不计 | 不经过物理网口 |

多张物理网口会合并统计。网卡计数器包含以太网帧头，所以统计值会比文件实际大小略大。

## 数据与备份

默认数据目录结构：

```text
<数据目录>/
├── db/
│   ├── trafficstat-2026-W41.db
│   └── ...
├── backup/
│   └── trafficstat-backup-*.tar.gz
└── .json-migrated
```

- 每个 ISO 周使用一个 SQLite 数据库，流量和硬件监控样本都写入周库；
- 首次启动时如发现旧版 `daily.json` / `state.json`，会导入周库并保留源文件；
- 自动备份默认每 12 小时一次，保留最新 10 份且不超过 20 天；
- 备份周期、保留份数和保留天数可在「系统设置 → 备份」中调整；
- 备份先写临时文件并校验，成功后再原子发布。

备份是同一数据目录内的本地副本，不能替代异机备份。恢复操作会覆盖同名周库中的表内容，执行前会要求确认。

## 公开查询接口

| 方法与路径 | 用途 | 参数 |
| --- | --- | --- |
| `GET /api/public/overview` | 累计、今日流量和历史覆盖范围 | 可选 `nic` |
| `GET /api/public/report` | 日、周、月、季、年报表 | 可选 `nic`、`view`、`limit` |

两个接口都支持 `HEAD`，无需认证，其他方法返回 405。流量单位为 byte，方向以 NAS 为准：`up` 是发送，`down` 是接收。

完整字段、错误码和公网部署示例见 [docs/public-api.md](docs/public-api.md)。

## 安全边界

- `/api/public/*` 没有认证，任何能访问该端口的人都能读取流量数据；
- 页面接口 `/api/overview`、`/api/report` 也无需登录，并会暴露网口和采集状态；
- `/api/monitor/*`、`/api/admin/*` 只信任飞牛统一网关转发的管理员身份；
- 需要公网访问时，应使用反向代理只放行公开接口，并用防火墙阻止绕过代理直连端口；
- 默认不返回 CORS 许可头。

## 已知限制

- 只统计本机流量，不统计局域网中其他设备的流量；
- 应用未运行时不会实时采样；重启后会按停机区间补记日累计，但「本次运行」从服务启动时重新计算；
- 主机重启或网卡重新插拔会使内核计数器归零，应用会重建基线，不把归零误算成流量；
- 备份是文件级快照，不是 SQLite 在线备份的严格一致切点，极端情况下可能缺少边界处最后一批写入；
- 监控样本每秒采集，常规每 60 秒批量写入。进程被强制终止时，最近未提交的样本可能丢失；
- 界面跟随系统深浅色偏好，不跟随飞牛桌面主题。

## 开发与贡献

开发要求和提交检查见 [CONTRIBUTING.md](CONTRIBUTING.md)。安全问题请按 [SECURITY.md](SECURITY.md) 私下反馈。

## 许可证

本项目采用 MIT 许可证，详见 [LICENSE](LICENSE)。

「飞牛」「fnOS」是其各自权利人的商标，本项目与飞牛官方无隶属关系。
