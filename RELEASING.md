# 发布流程

发布由维护者在本地完成。`fnpack` 是 Windows 工具，`.fpk` 只作为 GitHub Release 附件发布，不进入仓库。

## 1. 检查源码

```powershell
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test

cd ..\frontend
npm ci
npm run build
```

确认：

- `CHANGELOG.md` 已增加对应版本；
- 功能与接口文档已同步；
- `fpk/manifest` 中的 `maintainer`、`distributor` 和 `os_min_version` 正确；
- 工作区没有构建产物、依赖目录和本地数据。

## 2. 构建安装包

```powershell
cd traffic
powershell -NoProfile -File tools\build-all.ps1 -Version 1.0.0 -Pack
Copy-Item fpk\trafficstat.fpk fpk\trafficstat-1.0.0.fpk
```

核对以下版本号一致：

- `fpk/manifest`
- `backend/Cargo.toml`
- `frontend/package.json`
- 安装包文件名
- Git 标签

建议同时记录安装包的 SHA-256：

```powershell
Get-FileHash fpk\trafficstat-1.0.0.fpk -Algorithm SHA256
```

## 3. 提交并推送

```powershell
git add -A
git commit -m "release: v1.0.0"
git tag -a v1.0.0 -m "v1.0.0"
git push origin main
git push origin v1.0.0
```

## 4. 创建 GitHub Release

- 选择对应标签，例如 `v1.0.0`；
- 标题使用版本号；
- 说明从 `CHANGELOG.md` 对应小节整理；
- 上传 `trafficstat-1.0.0.fpk`；
- 确认附件中的 `fpk/manifest` 版本与标签一致；
- 如有升级注意事项，在说明中写明卸载、覆盖安装或数据迁移要求。

## 5. 发布后检查

- 下载 Release 附件并核对 SHA-256；
- 用 `appcenter-cli` 或飞牛应用中心完成一次安装测试；
- 确认设置页的版本检查能读取最新 Release；
- 在仓库设置中维护 About 和 Topics：`fnos`、`nas`、`traffic`、`rust`、`vue`、`sqlite`。

## 版本号规则

- 新功能：增加次版本，例如 `1.0.0` → `1.1.0`；
- Bug 修复：增加修订号，例如 `1.0.0` → `1.0.1`；
- 不兼容变更：增加主版本，例如 `1.0.0` → `2.0.0`。

版本号由构建脚本统一写入，不要手动只改一处。
