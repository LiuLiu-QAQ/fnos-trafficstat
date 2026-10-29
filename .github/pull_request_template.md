## 改了什么

<!-- 一两句话说明改动内容；关联的 Issue 用 "Closes #12" 形式写 -->

## 为什么

<!-- 解决什么问题；如果改了统计口径或接口行为，说明理由 -->

## 怎么验证的

- [ ] `cd backend; cargo fmt --all -- --check`
- [ ] `cd backend; cargo clippy --all-targets -- -D warnings`（零警告）
- [ ] `cd backend; cargo test`
- [ ] `cd frontend; npm run build`
- [ ] 演示模式手工点过相关界面（`--collector demo`）

<!-- 真机（NAS）验证过就说明型号与系统版本；没验证请如实写「仅本地/演示模式验证」 -->

## 文档与版本号

- [ ] 新增／修改功能或接口时，已同步更新对应文档（README / docs/public-api.md /
      docs/storage-monitoring-feasibility.md）
- [ ] 用户可见的变化已写入 CHANGELOG.md
- [ ] 若涉及版本号：`fpk/manifest`、`backend/Cargo.toml`、`frontend/package.json`
      三处一致（未手动改，而是走 `tools/build-all.ps1`）
- [ ] 没有提交任何构建产物（`fpk/app/www`、`fpk/app/bin`、`*.fpk`、`target/`、
      `node_modules/`、`tools/bin/`）

## 其他说明

<!-- 截图、性能数字、已知的不足、后续待办 -->
