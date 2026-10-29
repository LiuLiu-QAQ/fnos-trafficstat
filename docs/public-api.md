# 公开流量查询 API（第 1 版）

> 实现状态：Rust 后端已实现并写入源码；Windows 演示模式下做过接口冒烟测试；
> 已随 1.0.4 的源码一并发布。公开接口本身**尚未在 fnOS 真机上单独验收**，以本机
> 实际返回为准。本文按当前实现（`backend/src/web/public_api.rs`
> 与 `backend/src/api.rs`）描述实际行为。

## 1. 接入约定

- 默认地址为 `http://NAS_IP:8788`，端口与页面服务相同；`NAS_IP` 请换成实际地址。
- **不需要 API Key、Token、登录态或 Cookie**。任何能连到服务的人都能查询这些数据。
- 仅支持 `GET` 和 `HEAD`（`HEAD` 状态码与响应头同 `GET`、无响应体）；其他方法返回
  405（框架默认行为，空响应体）。
- 不提供任何写入能力；查询只读数据库快照，不触发采样、不写文件。
- **默认没有 CORS 许可头**：同源网页与命令行可正常请求，跨域网页拿不到数据。
- 建议轮询不要快于配置的采样间隔（默认 15 秒）。查询本身产生的流量也会在后续
  采样中计入，这是统计口径，不是查询修改了历史。

## 2. 统计口径与完整性

### 方向和单位

| 字段 | 含义 |
| --- | --- |
| `up` | NAS 向网络发出的字节数，即网口 TX |
| `down` | NAS 从网络收到的字节数，即网口 RX |
| `total` | `up + down` |

单位一律是 **byte（字节）**，不是 bit、KB 或 MB。方向以 NAS 为准：电脑下载 NAS
上的文件时，增加的是 NAS 的 `up`。所有字节字段以 JSON 整数返回。

JSON 文本本身能承载任意位数的整数，但 JavaScript 的普通 `Number` 只能精确表示到
`2^53 - 1`。累计流量很大时，调用方应使用支持 64 位整数的 JSON 解析器。

### 范围

- 累计值是**当前保留的日历史之和**（全部周库合并），不是 NAS 出厂以来的真实总流量，
  也不是 ISP 账单。
- 沿用应用口径：物理网口上经过的内网、公网流量都计入；可用 `nic` 筛选单张网口。
- `nic=all` 包含已停止采集网口的历史，以及由旧版迁移的无网口归属历史（`_legacy`
  桶）；单张网口只统计「该网口当天有记录」的日子。迁移桶 `_legacy` 不允许单独查询。
- 日期按 **NAS 服务所在时区**分桶；周为 ISO 周（周一开始，跨年周用 ISO 周年）；
  季度为自然季度。
- 当前日／周／月等尚未结束的周期只是截至已有采样的部分值。
- 缺失的历史日期不补零；今日没有记录时今日数值为 0。演示模式（`demo: true`）的
  数据不是真实流量。

## 3. 累计和今日汇总

```http
GET /api/public/overview
GET /api/public/overview?nic=end0
```

成功响应（数字为格式示例，非实测数据）：

```json
{
  "ok": true,
  "apiVersion": 1,
  "time": 1791512130,
  "unit": "bytes",
  "nic": "all",
  "demo": false,
  "total": {"up": 10485760, "down": 31457280, "total": 41943040},
  "today": {"key": "2026-10-09", "up": 1048576, "down": 2097152, "total": 3145728},
  "coverage": {"since": "2026-10-03", "until": "2026-10-09", "days": 7}
}
```

| 字段 | 含义 |
| --- | --- |
| `ok` | `true` 表示查询成功，不代表采集器健康 |
| `apiVersion` | 公开 JSON 协议版本，当前为 `1`，与 fpk 版本无关 |
| `time` | 生成本响应时的 Unix 秒时间戳 |
| `unit` | 固定为 `bytes` |
| `nic` | `all` 或本次指定的网口名 |
| `demo` | 是否为演示采集模式 |
| `total` | 所选范围（全部保留历史）的累计上／下行与合计 |
| `today` | NAS 当前日期的流量，`key` 为 `YYYY-MM-DD` |
| `coverage.since` / `until` | 最早／最晚有记录的日期；无记录时为 null |
| `coverage.days` | 有记录的日期数，不是首尾间隔天数 |

## 4. 历史报表

```http
GET /api/public/report
GET /api/public/report?view=week&limit=12
GET /api/public/report?view=month&limit=6&nic=end0
```

| 参数 | 允许值 | 默认值 |
| --- | --- | --- |
| `nic` | `all` 或已知网口名 | `all` |
| `view` | `day`、`week`、`month`、`quarter`、`year` | `day` |
| `limit` | 1～366 的整数 | 随视图：day 30／week 12／month 12／quarter 8／year 5 |

在公共字段之外，响应增加：

```json
{
  "view": "day",
  "limit": 2,
  "count": 2,
  "periods": [
    {"key": "2026-10-09", "label": "2026-10-09", "start": "2026-10-09", "up": 100, "down": 200, "total": 300},
    {"key": "2026-10-08", "label": "2026-10-08", "start": "2026-10-08", "up": 50, "down": 150, "total": 200}
  ],
  "summary": {"up": 150, "down": 350, "total": 500}
}
```

- `periods` 按周期开始日期**倒序**；每个周期的 `key`/`label` 格式依次为 `YYYY-MM-DD`、
  `YYYY-Www`（ISO 周年）、`YYYY-MM`、`YYYY-Qn`、`YYYY`，`start` 是周期首日。
- 不返回零流量周期，因此 `limit=30` 是最近最多 30 个**非零**周期，不保证连续。
- `count` 是 `periods` 实际长度；`summary` 是**本次返回的 periods** 的合计，
  不是全部历史累计。

## 5. 参数处理与错误响应

当前实现的参数处理是宽松模式：

- 未知参数（包括拼错的）会被**忽略**，不报错；重复参数取最后一个。
- `nic` 为空字符串或未知名字时返回 404；保留名 `_legacy` 同样 404。
- `view` 不在允许值内、`limit` 不是 1～366 的整数时返回 400。

错误响应统一为：

```json
{
  "ok": false,
  "apiVersion": 1,
  "error": { "code": "invalid_parameter", "message": "limit must be an integer from 1 to 366." }
}
```

| HTTP 状态 | error.code | 含义 |
| --- | --- | --- |
| 400 | `invalid_parameter` | `view` 或 `limit` 不合法 |
| 404 | `nic_not_found` | 没有该网口，或查询保留的迁移桶 |

其他情况由框架兜底：未知路径落到静态资源兜底返回 404 纯文本；非 GET/HEAD 方法
返回 405 空响应体。调用方应依据 HTTP 状态与 `error.code` 分支处理，不要依赖
`message` 的英文措辞。

例：`GET /api/public/report?limit=0` 返回 HTTP 400，`error.code` 为
`invalid_parameter`。

## 6. 调用示例

```bash
# 查询所有网口的累计和今日流量；不附带任何 Key 或认证头。
curl --fail-with-body 'http://NAS_IP:8788/api/public/overview'

# 查询单卡的最近 12 个非零周；特殊字符由 curl 做 URL 编码。
curl --fail-with-body --get 'http://NAS_IP:8788/api/public/report' \
  --data-urlencode 'nic=end0' \
  --data-urlencode 'view=week' \
  --data-urlencode 'limit=12'

# 只取状态码和响应头。
curl --head 'http://NAS_IP:8788/api/public/overview'
```

`--fail-with-body` 需要 curl 7.76.0 或更新版本。以上命令已在本地演示模式验证
（2026-10-25），真机上的行为待验收。

## 7. 对公网发布时的边界

**`/api/public/*` 不是鉴权措施，也没有给其他接口增加访问控制。**
`/api/overview`、`/api/report` 和页面仍在同一监听端口上，会额外暴露网口列表、
采集详情、开机标识等。直接把整个 8788 端口暴露到公网，等于把这些一起公开。

建议仅在可信网络中直连；需要公网接入时使用反向代理：

1. 独立域名／虚拟主机，精确放行本文件的两个路径，其余默认拒绝；
2. 配置 HTTPS、连接／读取超时、频率与并发限制；
3. 用防火墙阻止客户端绕过代理直连 8788；
4. 保持只读边界，不给匿名查询附加配置管理或文件读取入口。

```nginx
# 只允许这两个精确路径（放在本 API 专用、已配置 HTTPS 和限流的 server 块内）。
location = /api/public/overview {
    proxy_pass http://127.0.0.1:8788;
    proxy_connect_timeout 3s;
    proxy_read_timeout 10s;
}

location = /api/public/report {
    proxy_pass http://127.0.0.1:8788;
    proxy_connect_timeout 3s;
    proxy_read_timeout 10s;
}

# 默认拒绝，阻断页面与内部接口。
location / {
    return 404;
}
```

## 8. 实现说明

- 路由：`backend/src/web/public_api.rs`；响应组装与字段白名单：`backend/src/api.rs`
  的 `public_response`。
- 页面接口 `/api/overview`、`/api/report` 的路径、参数与响应字段保持原有行为，
  本 API 是其字段白名单子集。
- 鉴权：`/api/monitor/*`、`/api/admin/*` 只接受统一网关转发的管理员身份
  （`X-Trim-Isadmin: true`），与公开接口无关。
- 不引入任何 Key 配置或额外数据文件；查询走与页面相同的周库读取路径。
