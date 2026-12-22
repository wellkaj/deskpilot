# AGENTS.md — DeskPilot 开发约定（供 AI 与人类协作者使用）

> 每次修改代码前先读本文件。它记录仓库结构、不可违反的安全不变量、常用命令和当前进度。

## 项目一句话

DeskPilot 是本地优先的 Windows 桌面工具箱（Tauri 2 + React + Rust），包含仪表盘监控、进程管理、桌面整理与文件工具。所有数据仅本地存储，不收集遥测。

## 仓库结构

```text
deskpilot/
├─ src/                         # React 19 + TS + Tailwind v4 前端
│  ├─ lib/ipc.ts                # 所有 invoke/listen 的类型化封装（组件禁止直接 invoke）
│  ├─ lib/format.ts             # 字节/速率/百分比格式化
│  ├─ stores/app.ts             # zustand 全局状态 + metrics 事件订阅
│  ├─ components/               # Sidebar / Toaster / Sparkline(uPlot)
│  └─ modules/<feature>/        # dashboard / process / settings / placeholders
├─ src-tauri/
│  ├─ src/lib.rs                # Tauri 宿主：commands、托盘、采样线程、窗口事件
│  ├─ Cargo.toml                # [workspace] members = [".", "crates/deskpilot-core"]
│  └─ crates/deskpilot-core/    # 与 UI 无关的核心逻辑（可单测、可复用为 CLI）
│     ├─ src/collector.rs       # sysinfo 采集：CPU/内存/磁盘/网络
│     └─ src/process.rs         # 进程列表、保护名单、温和关闭(WC_CLOSE)/强制结束、CSV 导出
├─ docs/OUTLINE.md              # 产品大纲与路线图
└─ .github/workflows/ci.yml     # Windows CI：fmt/clippy/test + tsc/vite build
```

## 常用命令

```bash
npm install                      # 前端依赖
npm run tauri dev                # 开发运行（需 Rust 工具链，见下）
npm run build                    # tsc + vite build
npm run typecheck                # 仅 TS 类型检查
npm run test:core                # cargo test -p deskpilot-core
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run tauri build              # 产出 NSIS 安装包（src-tauri/target/release/bundle/nsis）
```

Rust 工具链位于 `~/.cargo/bin`（rustup stable + MSVC Build Tools + Windows SDK），bash 中若找不到 `cargo` 先 `export PATH="$HOME/.cargo/bin:$PATH"`。npm registry 为 npmmirror。

## 架构约定

- **核心逻辑放 `deskpilot-core`**，不依赖 tauri；宿主层 `src/lib.rs` 只做状态包装、事件转发、command 暴露。
- **前后端类型手工对齐**：修改 `collector.rs`/`process.rs` 中的 `#[derive(Serialize)]` 结构体时，必须同步更新 `src/lib/ipc.ts` 的同名类型。（后续可引入 tauri-specta 自动生成。）
- **采集在独立 `std::thread`**（`deskpilot-sampler`），通过 `metrics:tick` 事件广播；前端只用 `listen`，不轮询 `get_metrics`。采样间隔由 `AppState.poll_ms` 控制（250–10000ms）。
- **前端 IPC 只经 `src/lib/ipc.ts`**。不向 webview 授予 fs/shell 权限；所有文件与进程操作必须在 Rust 侧实现。
- **错误模型**：core 的公开函数返回 `Result<_, XxxError>`（thiserror + serde），前端统一用 `describeXxxError` 转成中文提示。
- 进程刷新：`sysinfo 0.40` 的 `System::new()` 返回 `Result`；CPU 列表需 `refresh_cpu_list` 才会填充；`Cpu::usage()`（非 `cpu_usage`）；`Disks::refresh_specifics(true, kind)` 两个参数。

## 安全不变量（不可违反）

1. **受保护进程禁止结束**：`process.rs::PROTECTED_NAMES` + PID 0/4；`kill_process` 必须拒绝、返回 `Protected`；自身 PID 返回 `SelfProcess`。不提供绕过选项。
2. **删除进隔离区，不直接删除**（桌面整理实施时）：移动/重命名可应用内撤销；“彻底删除/系统回收站”必须显式选择且提示不可撤销。
3. **先写 journal 再动文件**，崩溃后可回滚；撤销逆序执行且不覆盖已存在的目标文件。
4. **命名冲突不覆盖**，自动 `name (2).ext` 并把实际路径记入 journal。
5. 桌面整理只能操作用户显式加入的目录（默认仅桌面）；规则目标禁止指向系统目录或盘符根。
6. 外部组件（ffmpeg/7z）下载必须校验 sha256；仅从 Rust 侧 `Command` 启动子进程，Windows 下加 `CREATE_NO_WINDOW`，不开放 shell 插件。
7. ffmpeg 只分发 LGPL 构建；`THIRD-PARTY-NOTICES` 需随包声明。

## 桌面整理模块（已实现）

- 代码：`src-tauri/crates/deskpilot-core/src/organizer/`（`categories / rules / planner / journal / executor / mod`）
- 数据文件（`%LOCALAPPDATA%\com.deskpilot.app\`）：`organizer-rules.json`、`organizer-journal.db`（WAL）、`Trash/<batchId>/`
- 测试辅助：环境变量 `DESKPILOT_DESKTOP` 可把“桌面”指向沙箱目录（开发/验收用），未设置时用 `%USERPROFILE%\Desktop`
- 关键不变量已由单测覆盖：dry-run 不动文件、规划与执行一致性、冲突改名、`..`/盘符根/系统目录拒绝、先 journal 后动文件、崩溃未完成批次可回滚、隔离区可恢复、撤销跳过被改文件、撤销不覆盖新建同名文件

## 文件瘦身模块（v0.4 已实现）

- 代码：`src-tauri/crates/deskpilot-core/src/files/`（`size / image / archive / rename / mod`）
- `image.rs`：批量图片转换 + **压缩到指定大小**（JPEG 质量二分 → 仍超则分辨率二分缩小；PNG/WebP 无损直接缩分辨率；输出不覆盖已有文件，自动 `name (2)`）
- `archive.rs`：ZIP 压缩（0-9 级别）/ 解压（Zip-Slip 校验：拒绝 `..`、绝对路径、盘符）；目标大小超出时自动拆分为分卷 `*.partNNN`
- `rename.rs`：模板 / 正则批量重命名，preview 不动文件，execute 写入共享 organizer journal（可在「桌面整理 → 历史记录」撤销）
- `mod.rs`：音视频处理（调用系统 `ffmpeg`/`ffprobe`，`FFMPEG_PATH` 或 PATH 查找，Windows 加 `CREATE_NO_WINDOW`；MP4/WebM/MP3/GIF；有目标大小时 ABR 计算码率并验证、超限重试）
- 命令：`files_check_media / files_process_images / files_process_videos / files_zip_compress / files_zip_extract / files_rename_preview / files_rename_execute`，进度事件 `files:progress`
- 前端：`src/modules/files/FilesPage.tsx`（原生拖放 `onDragDropEvent`、选择文件、文件类型徽标、压缩面板按检测结果分图片/音视频两组、ZIP 面板、重命名面板 + 预览、任务记录列表）
- 文件类型识别：`files::detect_file`（扩展名优先，魔数兜底），命令 `files_detect`；图片解码器仅支持 png/jpg/jpeg/webp/bmp（以 `decodable` 字段区分）

## 空间清理与仪表盘（v0.5 已实现）

- `deskpilot-core/src/cleanup.rs`：`scan_disk`（大文件 Top N + 顶层目录占用）、`find_duplicates`（大小分组 → SHA-256）、`reveal_in_dir`；全部只读
- 命令：`cleanup_scan / cleanup_find_duplicates / cleanup_reveal`
- 前端：`src/modules/cleanup/CleanupPage.tsx`（侧边栏「空间清理」），大文件/目录占用/重复文件三个页签
- 仪表盘拖拽布局：`src/modules/dashboard/layoutStore.ts`（zustand + tauri-plugin-store `dashboard-layout.json`）、`widgets.tsx`（卡片组件，标题栏带 `widget-handle`）、`DashboardPage.tsx`（`GridLayout` + `useContainerWidth`，RGL v3）
- 悬浮仪表盘：`FloatDashboard.tsx`（`index.html?float=1`），命令 `dashboard_float_open/close/set_pinned`；窗口 `dashboard-float` 透明、无边框、`always_on_bottom`、跳过任务栏、不写入 window-state；capabilities 已包含 `dashboard-float` 与 `store:default`
- 注意：`tauri.conf.json` 主窗口不需要透明；悬浮窗在 Rust 端用 `WebviewWindowBuilder` 创建

## 灵动岛与桌面整理悬浮窗（v0.6 已实现）

- 主窗口顶栏：`src/modules/dashboard/DynamicIsland.tsx`（胶囊悬停/点击展开，内含 CPU/内存/网络曲线与快捷入口），挂在 `App.tsx`
- 悬浮仪表盘收起：`FloatDashboard.tsx` 标题栏 ChevronUp 按钮 → `setSize(LogicalSize(260,44))`，胶囊显示 CPU% + 呼吸灯
- 桌面整理岛：`src/modules/deskorganizer/DesktopIsland.tsx`（`index.html?island=1`），Rust `island_open/close/set_on_top/set_size`
  - 窗口：透明、无边框、`always_on_top(true)`、跳过任务栏、位于主显示器工作区右下角，尺寸 360×520（最小 280×280）
  - 核心逻辑：`organizer/classify.rs`（`preview_desktop` / `classify_desktop` / `import_paths`），命令 `organizer_classify_preview` / `organizer_classify_execute` / `organizer_import_paths`
  - 窗口间同步：主窗口整理/撤销后 emit `organizer:changed`，岛监听并刷新
- 空间清理隔离：`cleanup::trash_files` + 命令 `cleanup_trash`（复用 organizer journal，历史记录可撤销）
- 通用命令：`open_path` / `reveal_path`（走 opener 插件）
- capabilities 新增窗口 `desktop-island`，权限新增 `set-always-on-top / set-size / set-position / hide`

## 最小化灵动岛与桌面整理岛改版（v0.7 已实现）

- 最小化胶囊：`src-tauri/src/lib.rs` 的 `spawn_pill_monitor` 线程每 350ms 检查主窗口 `is_minimized()`，最小化且未被用户关闭时创建/显示 `island-pill` 窗口（`index.html?pill=1`，360×56，顶部居中，透明/无边框/置顶/跳过任务栏）；恢复主窗口后自动隐藏
  - 命令：`island_pill_open / island_pill_dismiss / island_pill_resize / island_pill_restore`
  - 前端：`src/modules/dashboard/IslandPill.tsx`（悬停/点击展开到 480×430，展示曲线与快捷操作）
- 桌面整理岛改版：`src/modules/deskorganizer/DesktopIsland.tsx`（磨砂玻璃面板 + 搜索框 + 图标网格每页 12 个 + `‹ 1/4 ›` 分页 + 底部分类快捷图标 + 一键整理）
- capabilities 窗口列表新增 `island-pill`

## 当前进度（2026-12-22）

- [x] 仓库初始化：MIT LICENSE、.gitignore、Tauri 2 + React 19 + Tailwind v4 脚手架、Rust workspace
- [x] `deskpilot-core`：collector（CPU/内存/磁盘/网络 + SystemInfo）、process（列表/保护/温和关闭 WM_CLOSE/强制结束/CSV），6 个单测通过
- [x] Tauri 宿主：单实例、托盘（显示/隐藏/退出）、关闭到托盘、自启、通知、窗口状态、`metrics:tick` 推送、全部 commands
- [x] 前端：仪表盘（CPU/内存/网络曲线 + 磁盘/系统信息/时钟卡片）、进程管理页（虚拟列表、搜索、排序、分组、安全结束确认框、CSV 导出）、设置页（采样间隔/自启/通知测试）、占位页
- [x] 桌面整理 v0.3：扫描分类、规则引擎（JSON + 可视化编辑）、dry-run、journal/隔离区/撤销、规则导入导出（28 个 core 测试通过）
- [x] 文件瘦身 v0.4：压缩到指定大小（图片质量/分辨率二分、视频 ABR）、音视频格式转换、ZIP 压缩/解压/分卷、批量重命名（可撤销）
- [x] 仪表盘拖拽布局（react-grid-layout v3）+ 透明无边框悬浮仪表盘（固定桌面）
- [x] 空间清理（大文件排行、目录占用、重复文件查找）
- [ ] 迷你悬浮窗、多 profile、主题、i18n
- [ ] GitHub Actions CI、自动更新（updater + 签名）、规则包导入导出

## 文档索引

- `docs/OUTLINE.md`：产品定位、模块、12 个月路线图、风险
- `docs/PLAN.md`：架构决策、各模块细化设计、功能增删建议、优化清单

## 提交与发布约定

- Conventional Commits（feat/fix/docs/chore/refactor/test/ci）
- 版本号：`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 三处同步
- 危险操作相关的 PR 必须附带 dry-run/撤销路径的测试
