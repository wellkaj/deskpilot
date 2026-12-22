# Changelog

本文件记录 DeskPilot 的版本变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### Added
- `deskpilot-core`：系统指标采集（CPU 总量/分核、内存、磁盘、网络速率）与系统信息
- `deskpilot-core`：进程列表、受保护进程名单、温和关闭（WM_CLOSE）与强制结束、CSV 导出
- Tauri 宿主：单实例、系统托盘（显示/隐藏/退出）、关闭到托盘、开机自启、系统通知、窗口状态记忆、后台采样线程推送 `metrics:tick`
- 前端：仪表盘（CPU/内存/网络实时曲线，磁盘/系统信息/时钟卡片）
- 前端：进程管理页（虚拟列表、搜索、排序、按应用分组、安全结束确认、快照导出）
- 前端：设置页（采样间隔、开机自启、通知测试）
- 仓库基建：MIT LICENSE、AGENTS.md、README、CI / Release 工作流、Issue/PR 模板

## [0.1.0] - 2026-12-22

- 首个开发版本（见 Unreleased）
