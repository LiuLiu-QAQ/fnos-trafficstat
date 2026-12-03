# 贡献指南

提交前请先创建 Issue 说明问题或改动范围，避免重复工作。

## 开发环境

- 使用 `rust-toolchain.toml` 固定的 Rust 工具链；
- Node.js 20 或更高版本；
- 本地界面调试可使用演示模式，不要求连接 NAS。

```powershell
cd backend
cargo run --release -- --collector demo --port 8788 --www ..\fpk\app\www
```

```powershell
cd frontend
npm install
npm run dev
```

## 提交前检查

```powershell
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test

cd ..\frontend
npm ci
npm run build
```

要求：

- `cargo clippy` 无警告；
- 不在代码中通过 `#[allow(dead_code)]` 掩盖无用代码；
- 前端构建成功；
- 涉及界面的改动在演示模式下检查主要流程；
- 提交信息说明改动内容和原因。

## 文档同步

新增或修改功能时，需要同步更新对应文档：

| 改动内容 | 文档 |
| --- | --- |
| 功能、构建方式、目录结构、运行要求 | `README.md` |
| 公开查询接口的字段、参数、示例和错误码 | `docs/public-api.md` |
| 存储、备份、恢复和硬件监控设计 | `docs/storage-monitoring-feasibility.md` |
| 用户可见变化 | `CHANGELOG.md` |

状态描述应区分源码修改、构建成功、安装包生成、真机验收和 NAS 部署。

## 构建产物

以下内容不要提交：

- `backend/target/`
- `frontend/node_modules/`
- `fpk/app/bin/`
- `fpk/app/www/`
- `fpk/*.fpk`
- `tools/bin/`
- 本地数据目录、数据库、日志和迁移数据

版本号由 `tools/build-all.ps1` 统一更新，不要只改三处版本文件中的一处。

## 许可证

项目采用 MIT 许可证。除非贡献者另有明确说明，提交内容按 MIT 许可证授权。
