# 公开流量查询 API

trafficstat 提供两个只读 HTTP 接口，用于查询流量汇总和历史报表。接口协议版本为 `1`，与应用版本号相互独立。

实现位置：

- 路由：`backend/src/web/public_api.rs`
- 参数字段与响应组装：`backend/src/api.rs`

## 接入说明

- 默认地址为 `http://NAS_IP:8788`；
- 不需要 API Key、Token、Cookie 或登录态；
- 仅支持 `GET` 和 `HEAD`，其他方法返回 405；
- 不提供写入能力，不会触发采样或修改数据；
- 默认不返回 CORS 许可头；
- 建议轮询间隔不短于应用的采样间隔，默认 15 秒。

## 单位与方向

| 字段 | 含义 |
| --- | --- |
| `up` | NAS 发出的字节数，即网口 TX |
| `down` | NAS 接收的字节数，即网口 RX |
| `total` | `up + down` |

所有流量字段都是 JSON 整数，单位为 byte。方向以 NAS 为准：其他设备从 NAS 下载文件时，增加的是 NAS 的 `up`。

累计值可能超过 JavaScript `Number` 的安全整数范围。大数值场景应使用支持 64 位整数的 JSON 解析器。

## 数据范围

- 累计值是当前保留的日历史之和，不是 NAS 出厂以来的完整总量；
- 统计范围由应用的物理网口采集口径决定；
- `nic=all` 包含所有网口的历史，以及旧版迁移数据中的无网口归属记录；
- 单网口查询只统计该网口当天有记录的数据；
- 日期按 NAS 所在时区划分；
- 周使用 ISO 周，季度使用自然季度；
- 尚未结束的日、周、月等周期只包含已有采样的部分值；
- 没有记录的日期不会补零；今日无记录时返回 0；
- `demo: true` 表示响应来自演示数据，不是真实流量。

## 累计与今日汇总

```http
GET /api/public/overview
GET /api/public/overview?nic=end0
```

响应示例：

```json
{
  "ok": true,
  "apiVersion": 1,
  "time": 1791512130,
  "unit": "bytes",
  "nic": "all",
  "demo": false,
  "total": {
    "up": 10485760,
    "down": 31457280,
    "total": 41943040
  },
  "today": {
    "key": "2026-10-09",
    "up": 1048576,
    "down": 2097152,
    "total": 3145728
  },
  "coverage": {
    "since": "2026-10-03",
    "until": "2026-10-09",
    "days": 7
  }
}
```

| 字段 | 含义 |
| --- | --- |
| `ok` | 查询是否成功，不代表采集器状态 |
| `apiVersion` | 公开协议版本，当前为 `1` |
| `time` | 生成响应时的 Unix 秒时间戳 |
| `unit` | 固定为 `bytes` |
| `nic` | `all` 或本次查询的网口名 |
| `demo` | 是否为演示模式 |
| `total` | 全部保留历史的累计值 |
| `today.key` | NAS 当前日期，格式为 `YYYY-MM-DD` |
| `today.up` / `down` / `total` | 今日流量 |
| `coverage.since` | 最早有记录的日期，无记录时为 `null` |
| `coverage.until` | 最晚有记录的日期，无记录时为 `null` |
| `coverage.days` | 有记录的日期数，不是首尾间隔 |

## 历史报表

```http
GET /api/public/report
GET /api/public/report?view=week&limit=12
GET /api/public/report?view=month&limit=6&nic=end0
```

| 参数 | 允许值 | 默认值 |
| --- | --- | --- |
| `nic` | `all` 或已知网口名 | `all` |
| `view` | `day`、`week`、`month`、`quarter`、`year` | `day` |
| `limit` | 1 到 366 的整数 | `day` 30、`week` 12、`month` 12、`quarter` 8、`year` 5 |

响应在公共字段之外增加：

```json
{
  "view": "day",
  "limit": 2,
  "count": 2,
  "periods": [
    {
      "key": "2026-10-09",
      "label": "2026-10-09",
      "start": "2026-10-09",
      "up": 100,
      "down": 200,
      "total": 300
    },
    {
      "key": "2026-10-08",
      "label": "2026-10-08",
      "start": "2026-10-08",
      "up": 50,
      "down": 150,
      "total": 200
    }
  ],
  "summary": {
    "up": 150,
    "down": 350,
    "total": 500
  }
}
```

- `periods` 按周期开始日期倒序排列；
- `key` 和 `label` 的格式依次为 `YYYY-MM-DD`、`YYYY-Www`、`YYYY-MM`、`YYYY-Qn`、`YYYY`；
- `start` 是周期第一天；
- 零流量周期不会返回，因此 `limit` 表示最多返回多少个非零周期，不保证连续；
- `summary` 是本次返回的 `periods` 合计，不是全部历史累计。

## 参数处理

- 未知参数会被忽略，不返回错误；
- 同名参数重复出现时取最后一个值；
- `nic` 为空或不存在时返回 404；
- 迁移保留名 `_legacy` 不能单独查询；
- `view` 非法或 `limit` 不在 1 到 366 范围内时返回 400。

## 错误响应

```json
{
  "ok": false,
  "apiVersion": 1,
  "error": {
    "code": "invalid_parameter",
    "message": "limit must be an integer from 1 to 366."
  }
}
```

| HTTP 状态 | `error.code` | 含义 |
| --- | --- | --- |
| 400 | `invalid_parameter` | `view` 或 `limit` 不合法 |
| 404 | `nic_not_found` | 网口不存在或不可单独查询 |

未知路径由静态资源兜底返回 404 纯文本。调用方应根据 HTTP 状态和 `error.code` 处理错误，不要依赖英文 `message` 的具体措辞。

## 调用示例

```bash
# 查询全部网口的累计和今日流量
curl --fail-with-body 'http://NAS_IP:8788/api/public/overview'

# 查询单网口最近 12 个非零周
curl --fail-with-body --get 'http://NAS_IP:8788/api/public/report' \
  --data-urlencode 'nic=end0' \
  --data-urlencode 'view=week' \
  --data-urlencode 'limit=12'

# 只读取响应头
curl --head 'http://NAS_IP:8788/api/public/overview'
```

`--fail-with-body` 需要 curl 7.76.0 或更高版本。

## 公网部署

公开接口没有认证，也不会保护同一端口上的其他路径。`/api/overview`、`/api/report` 和页面仍会暴露网口列表、采集详情和开机标识等信息。

需要公网访问时，建议使用独立域名和 HTTPS，仅放行两个公开路径：

```nginx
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

location / {
    return 404;
}
```

同时应配置连接和请求频率限制，并用防火墙阻止客户端绕过反向代理直接访问 `8788`。
