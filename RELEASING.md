# 发布流程（维护者用）

这里记录怎么把一个版本发出去。**打包必须在本地做**：`fnpack` 是飞牛官方的 Windows 工具，
CI 上跑不了，`.fpk` 也不会进仓库，它只作为 Release 附件存在。

## 1. 确认代码与文档

```powershell
cd backend
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cd ..\frontend
npm run build
cd ..
git status          # 应该没有构建产物、没有 target/、没有 node_modules/
```

- 新功能／接口的文档已同步（README、`docs/public-api.md`、
  `docs/storage-monitoring-feasibility.md`）；
- `CHANGELOG.md` 已包含本次版本小节；
- `fpk/manifest` 的 `maintainer` / `distributor` / `os_min_version` 是真实值
  （`os_min_version` 填你真机测过的系统版本）。

## 2. 构建并打包

```powershell
# 指定版本号，构建前端 + 交叉编译两个架构 + 用 fnpack 打包
powershell -NoProfile -File tools/build-all.ps1 -Version 1.0.1 -Pack
```

产物是 `fpk/trafficstat.fpk`。建议把它重命名成带版本号的名字再传：

```powershell
Copy-Item fpk\trafficstat.fpk fpk\trafficstat-1.0.1.fpk
```

`tools/bin/fnpack.exe` 不在仓库里，首次发布前需要自己放到该路径（见 README）。

## 3. 打标签、推上去

```powershell
git add -A
git commit -m "release: v1.0.1"
git tag -a v1.0.1 -m "v1.0.1"
git push origin main
git push origin v1.0.1
```

## 4. 在 GitHub 上开 Release

- 选刚推的 tag `v1.0.1`，标题写 `v1.0.1`；
- 说明从 `CHANGELOG.md` 对应小节复制；
- 附件上传 `trafficstat-1.0.1.fpk`，**务必核对它的版本号与 tag 一致**
  （飞牛认版本号，号一样时不会升级）；
- 若这是不兼容或有注意事项的版本，另外在说明里写清升级方式
  （应用中心「手动安装」覆盖，必要时先卸载）。

## 5. 发布后

- 应用内的「系统设置 → 更新」会读取本仓库的最新 Release，所以说明写清楚对用户更友好；
- 仓库的 About / Topics 建议填：`fnos`、`nas`、`traffic`、`rust`、`vue`、`sqlite`；
- 确认 Release 附件能下载、安装包在真机能装（真机验证过再勾掉这一步）。

## 版本号规则

`tools/build-all.ps1` 默认把修订位 +1；需要进位时用 `-Version`：

- 功能新增 → 次位进一（1.0.0 → 1.1.0）；
- 修 bug / 小改动 → 修订位进一（1.0.0 → 1.0.1）；
- 破坏性变更（数据目录、接口字段、manifest 行为）→ 主位进一（1.0.0 → 2.0.0），并在 Release 说明里
  写清迁移方式。

版本号只由脚本统一写入 `fpk/manifest`、`backend/Cargo.toml`、`frontend/package.json`，
不要手改其中一处。
