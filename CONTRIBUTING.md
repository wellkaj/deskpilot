# 贡献指南

欢迎贡献！请先阅读 [AGENTS.md](AGENTS.md)，其中记录了仓库结构、安全不变量与常用命令。

## 开发流程

1. Fork 并克隆仓库
2. 从 `main` 创建分支：`feat/xxx`、`fix/xxx`、`docs/xxx`
3. 开发并确保以下命令全部通过：
   ```bash
   npm run typecheck
   npm run build
   cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
   cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
   cargo test --manifest-path src-tauri/Cargo.toml -p deskpilot-core
   ```
4. 使用 [Conventional Commits](https://www.conventionalcommits.org/zh-hans/) 提交：`feat: ...`、`fix: ...`
5. 发起 Pull Request，说明改动与验证方式

## 几条硬性约定

- 核心逻辑放在 `src-tauri/crates/deskpilot-core`，不依赖 tauri
- 前端 IPC 只通过 `src/lib/ipc.ts`，不直接 `invoke`
- 文件操作类功能必须做到：先预览（dry-run）、可撤销（journal）、不覆盖已存在文件、删除默认进隔离区
- 修改 IPC 结构体时同步更新 `src/lib/ipc.ts`
