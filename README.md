# DeskPilot — 驾驭你的桌面

> 本地优先的 Windows 桌面系统工具箱：仪表盘监控 · 进程管理 · 桌面整理 · 文件转换与压缩。

[![CI](https://github.com/wellkaj/deskpilot/actions/workflows/ci.yml/badge.svg)](https://github.com/wellkaj/deskpilot/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**中文** | [English](#english)

---

## 特性

- **文件瘦身（主推）**：把图片/视频**压缩到指定大小**（如"≤ 200KB"），批量转换 PNG/JPG/WebP/MP4/WebM/MP3/GIF，ZIP 压缩解压（支持目标大小分卷），批量重命名（模板/正则 + 预览 + 撤销）
- **桌面整理**：规则引擎一键整理桌面（内置 12 类分类），dry-run 预览 + 隔离区 + SQLite 日志 + 一键撤销
- **隐私**：完全本地离线运行，零遥测、零上传；图片压缩内置，音视频调用本机 ffmpeg
- **轻量**：Tauri 2 架构，安装包约 2.5MB、内存占用低
- **仪表盘**：CPU / 内存 / 磁盘 / 网络实时监控，历史曲线，托盘常驻
- **进程管理**：虚拟滚动长列表、搜索/排序/分组、受保护进程拦截、温和关闭（先让程序提示保存）与强制结束、CSV 快照导出

## 截图

> 截图与演示动图将随 v0.1 发布补充。

## 下载

前往 [GitHub Releases](../../releases) 下载 Windows 安装包（NSIS）。

## 开发

环境要求：Node.js ≥ 20、Rust stable（MSVC 工具链 + Windows SDK）、WebView2（Win11 自带）。

```bash
npm install
npm run tauri dev        # 开发模式
npm run test:core        # Rust 核心单元测试
npm run tauri build      # 构建 NSIS 安装包
```

仓库结构与开发约定见 [AGENTS.md](AGENTS.md)，产品路线图见 [docs/OUTLINE.md](docs/OUTLINE.md)。

## 路线图

| 版本 | 内容 |
|---|---|
| v0.1 | 仪表盘 + 进程管理 + 托盘/自启/设置 |
| v0.3 | 桌面整理（规则引擎、dry-run 预览、隔离区、日志、撤销） |
| v0.4 | 文件瘦身（压缩到指定大小、图片/音视频转换、ZIP、批量重命名） |
| v0.5 | 空间清理（大文件、重复文件）、仪表盘拖拽布局 |
| v0.6+ | 迷你悬浮窗、主题与 i18n、自动更新 |

完整路线图见 [docs/OUTLINE.md](docs/OUTLINE.md)。

## 许可证

[MIT](LICENSE) © 2026 DeskPilot Contributors

---

## English

DeskPilot is a local-first Windows desktop toolbox built with Tauri 2, React and Rust. It bundles a live system dashboard, a safe process manager, a rule-based desktop organizer and file conversion/archive tools — all offline, with no telemetry.

**Current (v0.4)**: File Slimmer — compress images/videos to a target size (e.g. "≤ 200KB") with batch conversion to PNG/JPG/WebP/MP4/WebM/MP3/GIF, ZIP compress/extract (auto-split to target size), batch rename (template/regex, preview + undo); DeskOrganizer — rule-based desktop organizer with dry-run preview, quarantine, SQLite journal and one-click undo; Dashboard and Process Manager with safe termination.

**Roadmap**: disk space cleanup (large/duplicate files), drag-and-drop dashboard layouts, mini widget, themes & i18n, auto-update. See [docs/OUTLINE.md](docs/OUTLINE.md).

### Build from source

```bash
npm install
npm run tauri dev
npm run tauri build
```

Requires Node.js ≥ 20, Rust stable (MSVC toolchain + Windows SDK) and WebView2.
