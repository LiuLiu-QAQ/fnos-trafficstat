# 更新日志

本文件记录用户可见的变化。版本号规则：三段式 `主.次.修订`，同步写入
`fpk/manifest`、`backend/Cargo.toml`、`frontend/package.json`。

## [未发布]

- 开源准备：补齐双许可（MIT 或 Apache-2.0）、CONTRIBUTING、SECURITY、Issue/PR 模板与 CI。
- 修复 `backup.rs` 单元测试中的 `clippy::field_reassign_with_default` 警告
  （新版 Rust 工具链才会报出，行为不变）。
- 新增 `rust-toolchain.toml` 固定工具链版本，避免格式化与 lint 规则随
  Rust 升级漂移；`.gitattributes` 锁定换行符，防止 `fpk/cmd/*` 被检出成 CRLF。

## [1.0.4]

- 桌面入口改走飞牛统一网关：`fpk/app/ui/config` 增加 `gatewayPrefix=/app/trafficstat`，
  manifest 关闭 `disable_authorization_path`。
- 修复：在飞牛桌面窗口内，系统设置、备份、硬件监控接口因缺少网关转发的管理员身份头
  而返回 403。后端新增路由前缀剥除中间件，直连端口与经网关两种方式共用同一套路由；
  前端接口路径改为相对形式。

## [1.0.3]

- 新增「系统设置」页面（与流量统计／硬件监控同排的独立路由页，非弹窗，仅管理员生效）：
  - 通用：硬件监控页开关（默认隐藏；隐藏时顶部不显示入口，直接访问其地址自动回到
    流量页，后台采样与历史数据照常记录）。
  - 备份：自动备份周期（关闭／6 小时／12 小时／每天／每 2 天／每周）、保留份数
    （1～50）、保留天数（1～365）在线调整并立即持久化；立即备份按钮与备份列表
    （大小显示、恢复）。
  - 更新：填写 GitHub 仓库并检查最新 Release（浏览器直连 GitHub API），展示版本对比、
    更新说明与 `.fpk` 附件下载，附安装指引，仓库地址本地记忆。
  - 关于：展示版本与采集信息。
- 报表分页：每页 30／60／90 条可选（默认 30，偏好本地记忆），页码控件位于日报周报
  标签行末尾；一次最多渲染 90 行，翻页时按需向后再取历史。
- 「流量占比」百分比文字直接渲染在绿／蓝色块内部（白字居中，宽度不足 15% 的色块留空）。

## [1.0.2]

- 前端工具栏新增页面刷新频率选择（1s／5s／15s／30s／1min，默认 15s），偏好 localStorage 记忆。
- 报表「流量占比」列改为该时段内上传／下载各占总量的百分比（满宽分割条＋百分比文字）。

## [1.0.1]

- Rust 版首个正式部署版本（2026-10-26 安装至 NAS，旧 Python 版 JSON 数据自动迁移，
  17 天历史逐字节核对通过）。
- 覆盖多网口流量年报／月报等报表、公开只读接口、按周 SQLite、12 小时备份与恢复、
  CPU／GPU 硬件监控与 CSV 导出。

### 2026-10 代码审查修复

1. 监控 24 小时／7 天历史无数据：长窗口走数据库路径时把读出的行丢弃成空对象，现已按
   时间戳聚合回与实时采样相同的结构。
2. 恢复备份后硬件监控停摆：恢复流程中止采样任务但从不重启，现在恢复结束后自动重启采样。
3. 静态资源目录穿越：兜底路由对 `/../` 形态请求清洗不足，现在拒绝任何 `..` 段、
   反斜杠与空字节，穿越请求返回 403。
4. 备份前收尾提交：手动／自动备份前先把监控内存缓冲提交落盘。
5. `/api/admin/backup` 曾被误注册为 GET（POST 返回 405），已改回 POST。
6. 今日／昨日改用日历日期推算，避免夏令时切换日 `now-86400` 算出同一天。
7. 清理死代码、拆分 `store.rs`／`web.rs`、补齐注释、新增单元测试、`cargo fmt` 统一格式。

## [1.0.0]

- 后端改为 Rust 静态编译（aarch64 / x86_64 两个 musl 二进制，包内无运行时依赖），
  前端改为 Vue 3 + Vite + ECharts + Pinia。
- 数据按周分库存 SQLite，以 byte 为单位保存，前端负责单位换算。
- 每 12 小时完整备份，保留 10 份／不超过 20 天。
- 逐秒采样、每分钟批量落盘；CPU／GPU 硬件监控与 CSV 导出。
- 桌面入口按官方建议仅管理员可见。

## 历史记录（已移除的 Python 版）

早期 Python 版后端已从仓库移除，2026-10-26 从 NAS 卸载；以上 1.0.0 起的内容均为
Rust 版实现。此处仅作历史说明，不代表当前代码。

[未发布]: https://github.com/LiuLiu-QAQ/fnos-trafficstat/compare/v1.0.4...HEAD
[1.0.4]: https://github.com/LiuLiu-QAQ/fnos-trafficstat/compare/v1.0.3...v1.0.4
[1.0.3]: https://github.com/LiuLiu-QAQ/fnos-trafficstat/compare/v1.0.2...v1.0.3
[1.0.2]: https://github.com/LiuLiu-QAQ/fnos-trafficstat/compare/v1.0.1...v1.0.2
[1.0.1]: https://github.com/LiuLiu-QAQ/fnos-trafficstat/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/LiuLiu-QAQ/fnos-trafficstat/releases/tag/v1.0.0
