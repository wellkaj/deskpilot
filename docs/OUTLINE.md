# DeskPilot 项目大纲

> 更新时间：2026-12-22

## 项目定位

- **名称**：DeskPilot
- **Slogan**：`DeskPilot — 驾驭你的桌面`
- **一句话介绍**：本地优先的桌面系统工具箱，集仪表盘监控、进程管理、桌面整理、文件转换与压缩于一体。
- **目标用户**：普通 Windows 用户、学生、开发者、经常处理文件的办公人群
- **核心差异**：
  - 现代化的 Tauri 轻量架构，安装包小、资源占用低
  - 完全本地离线，隐私数据零上传
  - 模块围绕日常电脑维护与文件处理，一站式解决

---

## 一、功能模块总览

### 1. 仪表盘（Dashboard）

- 系统监控卡片：CPU、内存、磁盘、网络上下行、GPU、温度（检测能力可行时）
- 信息类卡片：Top 进程、系统信息、时钟、快捷操作入口
- 拖拽、缩放卡片，布局保存
- 多套 Dashboard Profile（工作 / 游戏 / 简洁）
- 迷你悬浮窗 + 托盘常驻
- 主题切换
- 采样策略：采样间隔可调，窗口隐藏时降低采样频率

### 2. 进程管理（Process）

- 进程列表：名称、PID、路径、CPU、内存
- 搜索、排序、按应用分组
- 结束进程：二次确认、系统关键进程保护、权限不足提示
- 进阶功能：
  - 父子进程树
  - 进程快照导出
  - 只读启动项查看

### 3. 桌面整理（DeskOrganizer）

**v1 核心**

- 扫描桌面文件，按扩展名、日期、大小分类
- 规则引擎：条件 → 动作（移动、归档、重命名），支持自定义规则
- dry-run 预览 + 一键撤销 + 操作日志
- 删除文件默认进入回收站
- 一键整理、按月份归档

**v1.1 增强**

- 失效快捷方式检查与清理
- 桌面图标位置备份与恢复
- 可选定时整理（默认关闭）

**留到 v2**

- 桌面图标分区/栅栏（Fences）
- 桌面隐藏/显示切换

### 4. 文件工具（FileTools）

- 图片批量转换：PNG / JPG / WebP / AVIF / ICO，质量控制与尺寸预设
- 音视频转换：MP4、MP3、GIF、提取音轨等 ffmpeg 预设
- 压缩与解压：ZIP、7z、tar.gz，压缩级别、分卷、密码（后期）
- 特色能力：**压缩到指定大小**
- 任务队列：拖拽添加、并发控制、进度显示、失败重试、输出命名策略

### 5. 托盘与系统

- 托盘菜单、迷你窗
- 完成/异常通知
- 开机自启、全局快捷键
- 组件管理器：ffmpeg、7z 按需下载并校验哈希
- 设置、中英文界面、自动更新

---

## 二、技术栈

| 层 | 选型 |
|---|---|
| 桌面壳 | Tauri 2 |
| 前端 | React + TypeScript + Tailwind，可选 shadcn/ui |
| 图表 | uPlot 或 ECharts |
| 拖拽布局 | react-grid-layout 或 dnd-kit |
| 长列表 | TanStack Virtual |
| 状态/持久化 | zustand + tauri-plugin-store 或 SQLite |
| 系统采集 | Rust `sysinfo` + `windows` crate |
| 图像/压缩 | `image`、`zip`、`flate2`，7z 用 sidecar |
| 音视频 | ffmpeg sidecar（LGPL 构建，按需下载） |
| 异步/日志 | tokio、tracing |
| CI/CD | GitHub Actions + tauri-action + 签名更新 |

---

## 三、架构设计

```text
React 前端（WebView）
   │  Tauri commands / events
   ▼
Rust 核心
   ├─ collector      系统指标采集
   ├─ process        进程查询与终止
   ├─ deskorganizer  桌面扫描、规则引擎、操作日志与撤销
   ├─ converter      图片/音视频转换
   ├─ archive        压缩与解压
   ├─ components     外部组件下载与校验
   └─ config/tray    配置、托盘、通知
```

**设计原则**

- 核心逻辑与界面分离，未来可复用出 CLI
- 所有危险操作（删除、移动、批量整理）先预览、可撤销
- 数据默认只存本地，不收集遥测

---

## 四、仓库结构

```text
deskpilot/
├─ src/                      # React 前端
│  ├─ modules/dashboard/
│  ├─ modules/process/
│  ├─ modules/deskorganizer/
│  ├─ modules/files/
│  ├─ modules/settings/
│  ├─ components/
│  └─ stores/
├─ src-tauri/
│  └─ src/
│     ├─ collector/
│     ├─ process/
│     ├─ deskorganizer/
│     ├─ converter/
│     ├─ archive/
│     ├─ components/
│     └─ commands.rs
├─ docs/                     # 文档站、截图
├─ .github/                  # workflows、issue/PR 模板
├─ README.md
├─ LICENSE
├─ CHANGELOG.md
└─ CONTRIBUTING.md
```

---

## 五、12 个月路线图

| 时间 | 里程碑 | 版本 |
|---|---|---|
| 第 1 月 | Tauri 骨架、托盘、仪表盘界面、CPU/内存采集与实时曲线 | v0.0.x |
| 第 2 月 | 进程列表、搜索排序、安全结束进程 | v0.1 |
| 第 3 月 | 磁盘/网络卡片、拖拽布局、多 profile、迷你悬浮窗 | v0.2 |
| 第 4 月 | **桌面整理 v1**：扫描分类、规则引擎、预览、撤销日志、快捷方式检查 | v0.3 |
| 第 5 月 | 文件工具 v1：拖拽队列、图片批量转换、ZIP 压缩解压、任务中心 | v0.4 |
| 第 6 月 | 桌面整理增强：图标位置备份恢复、定时整理、自定义规则 | v0.5 |
| 第 7 月 | 音视频转换预设、组件按需下载、压缩到指定大小、7z | v0.6 |
| 第 8 月 | GPU/温度卡片、更多仪表盘卡片、主题、中英文 | v0.7 |
| 第 9 月 | 测试与性能优化、安全审查、文档站、安装包构建 | v1.0-rc |
| 第 10 月 | 正式 v1.0 发布：安装包、自动更新、发布说明、推广 | v1.0 |
| 第 11 月 | 根据反馈修 bug、补充 v1.x 功能（PDF 工具、托盘快捷操作等） | v1.1 |
| 第 12 月 | 打磨、打包复盘、年度总结、第二年路线图 | v1.x |

---

## 六、非功能要求

- 基础安装包 < 15MB（大组件按需下载）
- 空闲 CPU < 1%，常驻内存目标约 100MB 以内
- 启动 < 2 秒，监控采样不阻塞 UI
- 所有文件操作可预览、可撤销；删除默认进回收站
- 无网络也可用；仅组件下载联网，并校验哈希
- 优先支持 Windows 10/11；架构预留 macOS/Linux

---

## 七、风险与对策

| 风险 | 对策 |
|---|---|
| 范围过大导致烂尾 | 每月交付一个可发布模块；v1 范围固定，新想法进 backlog |
| 桌面整理误操作丢文件 | dry-run、回收站、操作日志与撤销、定时默认关闭 |
| 桌面图标分区实现复杂 | 放到 v2，v1 只做文件整理和图标位置备份 |
| ffmpeg 体积与许可 | 按需下载、LGPL 构建、附第三方许可声明 |
| 温度/GPU 硬件兼容差 | 做成"尽力而为"，不支持时优雅降级 |
| 结束关键进程风险 | 关键进程白名单、二次确认、不提供强制杀进程的高级选项 |
| 学业冲突 | 每季度留 2 周缓冲，忙时进入最低维护模式 |

---

## 八、开源与运营

- 许可证：MIT 或 Apache-2.0
- 中英文 README，首屏放动图 + 下载链接
- Issue/PR 模板、`good first issue`、Conventional Commits、CHANGELOG
- 每月一篇 DevLog，发布到 GitHub Discussions、掘金或少数派
- 文档站：VitePress；演示视频放 B 站
- 发布节奏：每月至少一个版本，GitHub Releases 附安装包
- 指标：不只看 star，更看真实下载、Issue 反馈和留存用户

---

## 九、下一步（前两周任务）

1. 初始化 `deskpilot` 仓库、LICENSE、README 初稿、CI
2. 搭 Tauri 2 + React + Tailwind 工程，配置托盘和基础窗口
3. Rust 端接入 `sysinfo`，通过 event 推送 CPU/内存数据
4. 前端实现第一张实时曲线卡片和仪表盘布局框架
5. 发布 v0.0.1，跑通安装包构建流程
