## 改了什么 / What changed

<!-- 简述本 PR 的改动 -->

## 关联 Issue / Related issue

Closes #

## 检查清单 / Checklist

- [ ] `npm run typecheck` 与 `npm run build` 通过
- [ ] `cargo test -p deskpilot-core` 通过
- [ ] 修改了 IPC 结构体时同步更新了 `src/lib/ipc.ts`
- [ ] 涉及文件操作时遵守 `AGENTS.md` 的安全不变量（dry-run / journal / 不覆盖 / 隔离区）
- [ ] 新功能附带测试或说明为何不需要测试
