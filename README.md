# 流量统计 trafficstat

一个飞牛 fnOS（fnOS）应用：装在 NAS 上之后，从飞牛桌面点图标就能打开，看这台机器的
网口流量 —— 日报、周报、月报、季报、年报，外加「本次运行」和「今日汇总」。

![流量统计报表页](docs/images/report.png)

> 截图待补：把 `docs/images/report.png` 换成你自己的界面截图。

**技术栈**

- **后端**：Rust，静态编译成 aarch64 / x86_64 两个 musl 二进制，包内无运行时依赖
  （不依赖 Python、glibc 或目标机的 libsqlite3）。
- **前端**：Vue 3 + Vite + ECharts + Pinia，构建产物是静态文件，由后端托管。
- **数据**：按周分库的 SQLite，流量以 **byte** 为单位保存，前端负责单位换算。

**口径：网口上跑过的一切流量都算。** 内网电脑拷文件到 NAS、SMB、公网访问 NAS、
容器出网……全都计入；只有完全不经过物理网口的流量不计（回环、容器之间的互访）。

---

## 功能

| 功能 | 说明 |
| --- | --- |
| 多周期报表 | 日／周／月／季／年，支持单网口或全部物理网口合计 |
| 本次运行 / 今日汇总 | 服务启动至今的增量、NAS 当前日期的流量 |
| 流量占比 | 该时段内上传／下载各占总量的百分比，百分比文字渲染在色块内部 |
| 报表分页 | 每页 30／60／90 条可选，页码控件在标签行末尾 |
| 硬件监控 | 温度／负载／功耗／频率，CPU 与 GPU 各一栏；1 小时／24 小时／7 天与 CSV 导出 |
| 页面刷新频率 | 1s／5s／15s／30s／1min，默认 15s，偏好按浏览器本地记忆 |
| 系统设置页 | 硬件监控页开关、自动备份周期／保留份数／保留天数、立即备份与恢复、检查更新、关于 |
| 存储 | 按周 SQLite 分库，旧版 JSON 数据首次启动自动迁移 |
| 备份 | 默认每 12 小时完整压缩备份，保留最新 10 份且不超过 20 天，可在线调整 |
| 公开只读接口 | `/api/public/overview`、`/api/public/report`，无需 Key，见 [公开 API 文档](docs/public-api.md) |

**仅管理员可见**：桌面入口按飞牛官方建议使用 `allUsers=false` 加
`control.accessPerm=readonly`，普通用户在桌面看不到本应用；硬件监控与备份／恢复接口
只接受统一网关转发的已登录管理员身份。

## 版本

| 版本 | 内容 |
| --- | --- |
| 1.0.0 | 后端改为 Rust 静态二进制，前端改为 Vue 3；按周 SQLite、备份、硬件监控 |
| 1.0.1 | Rust 版首个部署版本（2026-10-26 安装至 NAS，旧 Python 版 JSON 数据自动迁移） |
| 1.0.2 | 工具栏新增页面刷新频率选择，偏好本地记忆；「流量占比」改为时段内百分比 |
| 1.0.3 | 新增「系统设置」页面；报表分页；占比百分比文字移入色块内部 |
| 1.0.4 | 桌面入口改走飞牛统一网关（`gatewayPrefix`），修复桌面窗口内设置／备份／监控接口 403 |

发布记录与安装包见 [Releases](../../releases)；逐步变更见 [CHANGELOG.md](CHANGELOG.md)。

## 目录结构

```text
trafficstat/
├── backend/                后端源码（Rust）
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs           入口：启动服务与后台任务
│       ├── config.rs         运行配置（命令行 / TRIM_* 环境变量）
│       ├── collector.rs      采集器：物理网口 / 演示数据
│       ├── datetime.rs       时间与 ISO 周标识
│       ├── store/            按周 SQLite 分库的持久化层
│       │   ├── mod.rs          存储结构、周库工具与日数据读取
│       │   ├── traffic.rs      流量写入与计数器基线
│       │   ├── monitor_rows.rs 硬件监控样本的读写与聚合
│       │   └── migrate.rs      旧版 JSON 数据迁移
│       ├── backup.rs         完整备份、保留清理与恢复
│       ├── hardware.rs       跨架构硬件探测（温度/负载/功耗/频率）
│       ├── monitor.rs        逐秒采样、每分钟批量提交与内存缓冲
│       ├── auth.rs           统一网关管理员身份校验
│       ├── api.rs            报表聚合与公开接口响应
│       └── web/              HTTP 层
│           ├── mod.rs          共享状态、路由表与后台任务
│           ├── pages.rs        页面接口（/api/overview、/api/report）
│           ├── public_api.rs   公开只读接口（/api/public/*）
│           ├── monitor_api.rs  硬件监控接口与 CSV 导出
│           ├── admin_api.rs    备份与恢复接口
│           └── static_files.rs 前端产物托管（含路径清洗）
├── frontend/               前端源码（Vue 3 + Vite + ECharts + Pinia）
│   ├── package.json
│   ├── vite.config.js        构建产物直接输出到 fpk/app/www
│   └── src/
├── fpk/                    打包目录
│   ├── manifest              应用元数据
│   ├── config/privilege      运行身份（专用包用户，不需要 root）
│   ├── config/resource       资源声明
│   ├── app/ui/config         桌面入口定义（iframe，仅管理员可见）
│   ├── app/ui/images/        桌面图标
│   └── cmd/                  生命周期脚本
├── docs/
│   ├── public-api.md                        公开接口字段、示例、错误码与部署边界
│   └── storage-monitoring-feasibility.md    存储/备份/监控的设计与边界
└── tools/
    ├── build-frontend.ps1    构建前端（Vue）到 fpk/app/www
    ├── build-backend.ps1     交叉编译 Rust 后端到 fpk/app/bin
    ├── build-all.ps1         一键构建 + 版本号管理（可选 -Pack 打包）
    ├── admin-proxy.py        本地开发用的管理员头注入代理（模拟飞牛网关）
    └── migrate/              旧版 JSON 数据的本地迁移与核对脚本
```

以下内容**不在仓库里**，都是可以在本地或 CI 重新生成的：

| 路径 | 生成方式 |
| --- | --- |
| `backend/target/`、`frontend/node_modules/` | 编译 / 安装依赖时自动生成 |
| `fpk/app/www/` | `tools/build-frontend.ps1`（或 `npm run build`） |
| `fpk/app/bin/aarch64|/x86_64/trafficstat` | `tools/build-backend.ps1` 交叉编译 |
| `fpk/*.fpk` | `tools/build-all.ps1 -Pack`（用 fnpack 打包） |
| `tools/bin/fnpack.exe` | 飞牛官方打包工具，见下文「构建与打包」 |

## 快速开始（本地演示）

需要本机装有 Rust 工具链和 Node.js。后端可以用演示数据跑起来，不碰真实网口：

```powershell
# 后端：演示模式，监听 8788；--www 指向前端构建产物
cd backend
cargo run --release -- --collector demo --port 8788 --www ..\fpk\app\www
```

```powershell
# 前端开发模式（热更新，接口代理到 8788）
cd frontend
npm install
npm run dev
```

演示模式会自动生成 75 天的历史数据，所以打开就能看到完整的日/周/月/季/年报表。
数据落在 `--data` 指定的目录（不传就是 `backend/../_data`），删掉即可重来。
演示模式在 Windows / macOS 上也能跑（界面调试用）；真实采集需要 Linux。

本地调试管理员接口（设置页、备份列表、硬件监控历史等）时，直接访问端口会因缺少
飞牛网关身份头而被拒（403）。用 `tools/admin-proxy.py` 起一个注入管理员头的本地反代：

```powershell
py -3 tools\admin-proxy.py    # 监听 18789，转发到 127.0.0.1:18788 并注入身份头
```

后端用 `--port 18788` 启动，浏览器访问 `http://127.0.0.1:18789/` 即可完整体验管理员功能。

## 安装到飞牛 NAS

1. 从 [Releases](../../releases) 下载 `trafficstat-<版本>.fpk`（自己构建的话见下一节）；
2. 打开「飞牛应用中心 → 手动安装」，选择该 `.fpk`；
3. 安装完成后回到飞牛桌面，点「流量统计」图标即可。

命令行等价写法：

```bash
sudo appcenter-cli install-fpk /path/to/trafficstat-1.0.4.fpk
```

也可以不打包，直接把两个架构的二进制和前端产物放到 NAS 上运行：

```bash
/path/to/bin/aarch64/trafficstat --port 8788 --data /vol1/1000/docker/traffic/data --www /path/to/www
```

**不需要 root**，专用用户即可 —— `/proc/net/dev`、`/sys/class/net` 和 `hwmon` 都是可读的。
启动日志会打印识别到的物理网口，确认没问题再去打包。

> **升级注意**：飞牛认版本号，`version` 跟已装的一样时 `install-fpk` 会直接回
> 「Application is installed」而不做升级。要覆盖升级得先 `uninstall` 再装，
> 或者把 `version` 递增后再打包。

## 构建与打包

前置条件：

- Rust 工具链（rustup）；
- Node.js + npm；
- 交叉编译：`rustup target add aarch64-unknown-linux-musl x86_64-unknown-linux-musl`，
  并安装 `cargo-zigbuild` 与 `zig`（`build-backend.ps1` 用的是 `cargo zigbuild`）；
- **fnpack**：飞牛官方打包工具。仓库不收录该二进制，请从飞牛官方开发者文档 /
  社区渠道下载 Windows 版，放到 `tools/bin/fnpack.exe`（`tools/bin/` 已在 `.gitignore` 中）。

一键构建（默认自动递增版本号修订位）：

```powershell
# 构建前端 + 交叉编译两个架构，版本号修订位 +1
powershell -NoProfile -File tools/build-all.ps1

# 不动版本号，只重新构建
powershell -NoProfile -File tools/build-all.ps1 -NoBump

# 指定版本号（三段式）
powershell -NoProfile -File tools/build-all.ps1 -Version 1.1.0

# 构建后再用 fnpack 打包
powershell -NoProfile -File tools/build-all.ps1 -Pack
```

版本号会同时写入 `fpk/manifest`、`backend/Cargo.toml` 和 `frontend/package.json`，
三处必须保持一致。

打包前建议先改 `fpk/manifest` 里的 `maintainer` / `distributor`（仓库里是占位值），
以及 `os_min_version`（填你实际测试过的系统版本）。

## 配置项

命令行参数优先级高于环境变量。

| 参数 | 环境变量 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `--port` | `TRIM_SERVICE_PORT` / `TRAFFIC_PORT` | `8788` | 监听端口，和 `manifest` 里的 `service_port` 对应 |
| `--data` | `TRIM_PKGVAR` | `app/../_data` | 数据目录 |
| `--interval` | `TRAFFIC_INTERVAL` | `15` | 采样间隔（秒） |
| `--iface` | `TRAFFIC_IFACE` | 自动（全部物理网口） | 只统计指定的网口，逗号分隔，例如 `eth0,eth1` |
| `--collector` | `TRAFFIC_COLLECTOR` | `auto` | `auto` / `nic` 用真实网口，`demo` 用演示数据 |
| `--bind` | `TRAFFIC_BIND` | `0.0.0.0` | 监听地址 |

## 统计口径

**网口上跑过的一切流量都算。**

数据来源是每张物理网口的累计收发字节（`/proc/net/dev` 的 `rx_bytes` / `tx_bytes`）。
只要经过物理网口就算，不管对方是内网还是公网。

| 流量类型 | 是否计入 | 原因 |
| --- | --- | --- |
| 内网电脑 ↔ NAS（SMB、拷贝文件、网页） | **计入** | 走物理网口 |
| NAS 自己访问外网 | **计入** | 走物理网口 |
| 从公网访问 NAS 上的服务 | **计入** | 走物理网口 |
| 容器访问外网 | **计入** | 出网时经过物理网口 |
| 容器 ↔ 容器（同一网桥内） | 不计 | 只在宿主内部交换，不碰物理网口 |
| 容器 ↔ 宿主（经网桥） | 不计 | 不经过物理网口 |
| 回环 127.0.0.1 | 不计 | 不经过物理网口 |
| 网桥 / bond / VLAN 自身的计数 | 不单独计 | 它们的流量已在物理口上算过一次 |

**为什么按物理网口求和，而不是固定统计某一张网卡：** `br0`、`bond0`、`eth0.10`
都是逻辑设备，它们承载的流量同时也经过底下的物理口，两个都算就会翻倍。判据是
`/sys/class/net/<名字>/device` 是否存在 —— 存在才是真物理口。

多张物理网口会**自动全部求和**；只想统计其中几张，用 `--iface eth0,eth1` 指定。
数字包含以太网帧头，所以会比文件的实际大小略大一点，这是网卡计数器的正常口径。

### 部署前提

进程必须运行在**宿主机的网络命名空间**里。

- fpk 原生安装：没问题，直接跑在宿主机上。
- Docker 部署：**必须加 `network_mode: host`**。否则 `/proc/net/dev` 看到的是容器
  自己的网卡，读到的数字会接近 0。应用检测到「一张物理网口都没有」时会在界面右上角
  给出提示。

## 存储、备份与硬件监控

### 数据存储

流量与硬件样本都写入**按周分库的 SQLite**，数据目录下再分 `db/` 与 `backup/`：

```text
<数据目录>/
├── db/
│   ├── trafficstat-2026-W41.db
│   └── ...
├── backup/                     本应用生成的完整压缩备份
└── .json-migrated              旧 JSON 迁移完成标记
```

- 首次启动时，如果检测到旧版 `daily.json` / `state.json`，会事务导入对应周库，
  并保留原文件供核对；迁移成功后才写入 `.json-migrated` 标记。
- 每轮流量增量与基线在**同一个事务**里提交；跨周的时间段按样本自身时间归属到各周库。
- 运行日志输出到标准输出，由飞牛服务框架收集（`/var/log/apps/trafficstat.log`）。

`tools/migrate/` 下的脚本可用于本地核对旧 JSON 与新周库是否逐字节一致，用法见
[`tools/migrate/`](tools/migrate/) 目录内注释；真实数据快照不入库（见 `.gitignore`）。

### 自动备份与保留

- 自动备份周期、保留份数与保留天数**可在「系统设置 → 备份」中在线调整**
  （`GET`／`POST /api/admin/settings`，仅管理员），持久化在
  `backup/.backup-schedule.json`，重启保留；默认每 12 小时、最新 10 份、
  不超过 20 天，周期设为「关闭」则停止自动备份。停机错过周期只补做一份。
- 手动备份同样计入保留限制。清理只处理本应用生成的备份，不删除 `db/` 原始库和其他文件。
- 备份先写临时文件、校验后原子发布；失败保留现有有效备份并报错。

### 硬件监控

- 应用运行期间，后台**每秒**探测一次温度／负载／功耗／频率，CPU 与 GPU 各一栏；
  每 **60 秒**把这一分钟内的**全部**采样批量写入 DB，不只保留最后一条或平均值。
- 监控页面打开时每秒刷新，读取的是「已提交数据 + 未提交内存缓冲」合并去重后的结果。
- 缺少设备、驱动或权限时对应栏目显示「不支持」，留空值，不输出异常堆栈、不显示假 0。
- 支持 1 小时／24 小时／7 天范围与 CSV 导出；页面同时显示当前值与最近一小时最高值。

### 权限

- 桌面入口：`allUsers=false` + `control.accessPerm=readonly`，**普通用户看不到本应用**。
- `/api/monitor/*`、`/api/admin/*` 只接受统一网关转发的已登录管理员身份
  （`X-Trim-Isadmin: true`）；直接访问服务端口时自带的同名 Header 不被信任。
- 对公网发布时只放行 `/api/public/*`，其余路径不要暴露。

## 公开查询接口

| 方法与路径 | 用途 | 参数 |
| --- | --- | --- |
| `GET /api/public/overview` | 累计、今日上传／下载和历史覆盖范围 | 可选 `nic`，默认 `all` |
| `GET /api/public/report` | 日／周／月／季／年报表 | 可选 `nic`、`view`、`limit`，最多 366 个周期 |

两个路径也支持 `HEAD`，无需 Key；其他方法返回 405。流量以 **NAS 视角**的整数字节表示：
`up` 是 NAS 发出，`down` 是 NAS 接收，`total` 为两者之和。响应标记快照时间与演示模式；
未知网口和非法 `view`／`limit` 返回 4xx，不会静默当作零流量或默认值。

**安全边界**：公开接口与页面接口共用监听端口，且没有鉴权；默认不启用 CORS。
若需公网接入，应由反向代理精确放行两个公开路径，并阻止绕过代理直接访问整个端口。
完整字段语义、示例与 nginx 配置见 [公开 API 文档](docs/public-api.md)。

## 实测验收记录（2026-10-03，真机 fnOS）

测试机：飞牛 fnOS（Debian 12 底，aarch64），物理网口只有一张 `end0`，
另有 `docker0` 和 4 个 `br-*` 网桥、若干 `veth`。

**1. 网口识别**：应用只挑出 `end0`，所有网桥 / veth 一个都没被算进去。

**2. 四类流量对照**（各 200 MiB）：

| 流量类型 | 实际传输 | `end0` 增量 | 是否计入 |
| --- | --- | --- | --- |
| 内网下载（NAS → 电脑） | 200 MiB | tx +215,675,125 | 计入 |
| 内网上传（电脑 → NAS） | 200 MiB | rx +222,295,898 | 计入 |
| 回环 127.0.0.1 | 200 MiB | 0 | 不计 |
| 容器网桥（宿主 ↔ 容器、容器 ↔ 容器） | 400 MiB | 0 | 不计 |

**3. 计数精度**：做一次已知大小的下载（200 MiB = 209,715,200 字节），网口真实 `tx`
增量 210,277,613 字节，应用记录 210,296,692 字节，**差 19,079 字节（0.009%）**
—— 这点差值就是基线读取那一两秒的 SSH 噪声。采样点校验：应用记录里的读数与同一时刻
`/proc/net/dev` 的值**完全相同**。

**4. 采集器读数与 `/proc/net/dev` 手工求和逐字节一致**（每次采样都校验）。

**5. 应用形态**：`type: iframe`，装在飞牛桌面上是个图标，点开在桌面窗口里显示，
以专用用户 `trafficstat` 运行，不需要 root。

**6. 安装 / 卸载**：`appcenter-cli install-fpk` 安装、`uninstall` 卸载均正常。
注意卸载**不会**删 `/vol1/@appdata/trafficstat`（历史数据）以及 `@appconf` /
`@apphome` / `@appmeta` 下的空目录，要清理得手动删。

## 开发与测试

```powershell
cd backend
cargo test          # 单元测试（时间口径、采集解析、存储、备份清理、路由辅助等）
cargo clippy        # 静态检查
cargo fmt           # 统一格式（提交前建议跑一次）
```

代码按职责分模块（见目录结构），每个模块顶部有 `//!` 文档注释说明职责与边界。

## 已知限制

- 主机重启会让内核计数器归零，重启到应用启动之间那一小段流量统计不到（影响可忽略）。
- 只统计这一台机器。想看整个局域网每台设备的流量，得在路由器上做。
- 应用没运行的那段时间不丢流量，但会按天均摊补记，不精确到分钟。
- 手动重启这个应用，「本次运行」的数字会清零。
- 界面不跟随飞牛桌面主题切换，用系统深浅色偏好自动适配。
- 公开接口无需鉴权，不带公网网关级限流与连接保护，也不默认启用 CORS；
  不能直接把整个服务端口当作已隔离的公网 API。
- 备份是数据库文件的文件级快照（含 WAL/SHM），不是 SQLite 在线备份的严格一致切点；
  备份前会先提交监控缓冲缩小窗口，极端情况下边界处可能差最后一批写入。
- 恢复备份会覆盖同名周库的表内容；恢复完成后监控采样自动重启。

## 贡献

欢迎提 Issue 和 PR。提交前请看一下 [CONTRIBUTING.md](CONTRIBUTING.md)；
安全问题请按 [SECURITY.md](SECURITY.md) 私下反馈，不要开公开 Issue。

## 许可证

本项目采用 **MIT 或 Apache-2.0** 双许可，你可以任选其一：

- [LICENSE-MIT](LICENSE-MIT)（https://opensource.org/licenses/MIT）
- [LICENSE-APACHE](LICENSE-APACHE)（http://www.apache.org/licenses/LICENSE-2.0）

`backend/Cargo.toml` 与 `frontend/package.json` 中的声明与此一致。
除非另有说明，你提交的贡献按上述双许可授权。

「飞牛」「fnOS」是其各自权利人的商标，本项目与飞牛官方无隶属关系，
只是一个第三方应用。
