# Changelog

本文件记录 DeskPilot 的版本变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [0.5.0] - 2026-12-22

### Added
- **空间清理（Cleanup）**：只读扫描目录
  - 大文件排行（Top 50，带大小条、类型、修改时间、“打开位置”在资源管理器中定位）
  - 顶层目录/文件占用排行（Top 30）
  - 重复文件查找：先按大小分组，再对候选做 SHA-256 全量哈希，展示每组“保留/副本”与可释放空间
  - 内置快捷根目录（C:\、D:\、C:\Users），可输入或选择任意目录
- **仪表盘拖拽布局**：基于 react-grid-layout v3
  - 拖动卡片标题栏移动、拖动右下角缩放，12 列网格
  - 布局自动保存到 `dashboard-layout.json`（tauri-plugin-store），重启后恢复；支持“重置布局”
- **透明无边框悬浮仪表盘（固定到桌面）**
  - 点击仪表盘右上角「固定到桌面（悬浮窗）」打开独立窗口：透明背景、无边框、跳过任务栏、固定在最底层（always-on-bottom）
  - 显示 CPU/内存/网络实时曲线、时钟，标题栏可拖动窗口，支持透明度滑块（30–100%）与固定开关
  - 单独页面 `index.html?float=1`，共用主窗口的 metrics 事件流；窗口状态不写入主窗口的 window-state
- 核心新增 `cleanup` 模块（5 个单测），core 测试共 50 个通过


## [0.4.2] - 2026-12-22

### Changed
- 仪表盘：移除 CPU 曲线下方的分核进度条；CPU、内存、网络下载/上传曲线全部显示横坐标（时钟 HH:MM:SS）与纵坐标（百分比 / 速率），曲线随时间正确滚动
- 网络卡片拆分为下载（绿）与上传（橙）两张带坐标轴的曲线


## [0.4.1] - 2026-12-22

### Fixed
- **拖拽文件到窗口**：改用 Tauri 原生拖放事件（`getCurrentWebview().onDragDropEvent`），从文件管理器拖入即可添加，窗口任意位置可放，带全屏拖放提示层；HTML5 drop 事件在 WebView 内拿不到真实路径已弃用
- **自动识别文件类型**：后端 `files_detect` 按扩展名分类（图片/视频/音频/ZIP/其他），扩展名缺失或未知时读取文件头魔数兜底；`png/jpg/jpeg/webp/bmp` 才路由到图片解码器，gif/tiff/heic/avif 会提示暂不支持而不是硬解码失败
- 修复 ffprobe 探测音频流时被 `-select_streams v:0` 过滤导致 `has_audio` 恒为 false 的问题（影响视频压缩时是否保留音轨的判断）
- 压缩面板同时支持有图片和音视频混选：各分组独立计数、独立执行，未知类型文件明确列出并忽略
- 任务记录现在显示 `原大小 → 新大小` 与压缩备注

### Added
- `files/mod.rs`：`detect_file` / `DetectedFile` + 魔数嗅探（PNG/JPEG/WebP/BMP/GIF/MP4/M4A/ZIP/RIFF/ID3/OGG/FLAC）
- 测试：新增文件类型检测测试、音视频流程测试（有本机 ffmpeg 时真实生成视频并验证压缩/提音频/GIF；无 ffmpeg 自动跳过）

## [0.4.0] - 2026-12-22

### Added
- **文件瘦身（Files）**：定位为门面功能
  - 图片批量压缩/转换：**压缩到指定大小**（JPEG 质量二分搜索 → 仍超则分辨率二分缩小；PNG/WebP 无损直接缩分辨率），输出 JPG/PNG/WebP，支持最大宽度、输出目录、后缀，不覆盖已有文件
  - 音视频压缩/转换（系统 ffmpeg）：MP4/WebM/MP3/GIF，目标大小按 ABR 计算码率并验证超限重试，最大宽度，`FFMPEG_PATH` 或 PATH 查找，Windows 隐藏控制台窗口
  - ZIP 压缩/解压：0-9 压缩级别、解压 Zip-Slip 防护、超出目标大小时自动分卷
  - 批量重命名：模板（含 `{index}`）或正则替换，preview 预览 + 执行，写入共享 journal，可在桌面整理历史记录中撤销
  - 任务记录面板 + `files:progress` 进度事件
- core 测试：新增 17 个（共 45 个通过）

## [0.3.0] - 2026-12-22

### Added
- **桌面整理（DeskOrganizer）**
  - 桌面扫描与内置分类（图片/文档/表格/演示/视频/音频/压缩包/安装包/代码/字体/设计/其他）
  - 规则引擎：结构化 JSON 规则 + 可视化编辑（条件字段/操作符/动作、优先级上下移动、启用开关、命中即停）
  - dry-run 预览（与真实执行共用同一规划函数），冲突自动改名 `name (2).ext`，拒绝越界目标（`..`、盘符根、系统目录）
  - 规则包导入/导出、恢复默认规则
  - 执行日志（SQLite WAL）：每步先写 journal（pending → done）再动文件，崩溃后检测未完成批次并可回滚
  - 隔离区 `<AppData>/Trash/<batchId>/` 代替直接删除，支持任意批次撤销恢复
  - 撤销：逆序恢复、校验大小/mtime（改动过则跳过）、不覆盖已存在文件
  - 环境变量 `DESKPILOT_DESKTOP` 可指定用于测试的桌面目录
- `deskpilot-core` 新增 22 个 organizer 单元测试（共 28 个）

## [0.1.0] - 2026-12-22

### Added
- `deskpilot-core`：系统指标采集（CPU 总量/分核、内存、磁盘、网络速率）与系统信息
- `deskpilot-core`：进程列表、受保护进程名单、温和关闭（WM_CLOSE）与强制结束、CSV 导出
- Tauri 宿主：单实例、系统托盘（显示/隐藏/退出）、关闭到托盘、开机自启、系统通知、窗口状态记忆、后台采样线程推送 `metrics:tick`
- 前端：仪表盘（CPU/内存/网络实时曲线，磁盘/系统信息/时钟卡片）
- 前端：进程管理页（虚拟列表、搜索、排序、按应用分组、安全结束确认、快照导出）
- 前端：设置页（采样间隔、开机自启、通知测试）
- 仓库基建：MIT LICENSE、AGENTS.md、README、CI / Release 工作流、Issue/PR 模板
