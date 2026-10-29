# 贡献指南

感谢愿意帮忙。这个项目是飞牛 fnOS 上的第三方应用，改动面比较小，规则也简单。

## 开发环境

- Rust 工具链与 Node.js。Rust 版本由根目录 `rust-toolchain.toml` 固定
  （rustup 会自动安装并使用它），**CI 用的是同一个版本** ——
  请不要改成本机的 stable 后提交格式化结果，否则两边 `cargo fmt` 结论不一致；
  需要升级时改 `rust-toolchain.toml` 的 `channel`，并把格式化 diff 一起提交；
- 快速验证界面用演示模式，不需要 NAS：

  ```powershell
  cd backend
  cargo run --release -- --collector demo --port 8788 --www ..\fpk\app\www
  ```

  前端另开一个终端 `cd frontend; npm install; npm run dev`（热更新，接口代理到 8788）。

- 调试管理员接口（系统设置、备份、硬件监控历史）需要注入网关身份头，
  用 `py -3 tools\admin-proxy.py`，后端以 `--port 18788` 启动，
  浏览器访问 `http://127.0.0.1:18789/`。

## 提交前自检

```powershell
cd backend
cargo fmt
cargo clippy --all-targets
cargo test
```

- 保持 `cargo clippy` 零警告；不要为了消除警告而加 `#[allow(dead_code)]`。
- 代码按职责分模块，模块顶部用 `//!` 说明职责与边界。
- 提交信息写清楚「改了什么 / 为什么」，涉及版本号的改动请说明三处文件是否同步。

## 文档同步（重要）

**每新增或修改一个功能／接口，必须同步更新对应文档，不能只改代码。**

| 改动类型 | 需要同步的文档 |
| --- | --- |
| 目录结构、构建方式、功能与状态 | [README.md](README.md) |
| 公开查询接口的字段、示例、错误码 | [docs/public-api.md](docs/public-api.md) |
| 存储、备份、硬件监控的设计与边界 | [docs/storage-monitoring-feasibility.md](docs/storage-monitoring-feasibility.md) |
| 用户可见的变化 | [CHANGELOG.md](CHANGELOG.md) |

状态用语要区分清楚：「代码已写入」「前端已构建」「双架构二进制已生成」
「安装包已生成」「运行已验收」「NAS 已部署」不是一回事，不要混着写。

## 构建产物不要提交

`backend/target/`、`frontend/node_modules/`、`fpk/app/www/`、`fpk/app/bin/`、
`fpk/*.fpk`、`tools/bin/` 都已列入 `.gitignore`。前端产物请用
`tools/build-frontend.ps1` 生成，不要手工改 `fpk/app/www` 里的文件，也不要用它们
反向覆盖 `frontend/src`。

版本号由 `tools/build-all.ps1` 统一维护，会同时写入 `fpk/manifest`、
`backend/Cargo.toml`、`frontend/package.json`，请勿只改其中一处。

## 许可证

本项目采用 MIT 或 Apache-2.0 双许可。除非你另有明确说明，你提交的贡献按上述双许可
授权，不附加额外条款。
