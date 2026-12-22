# DeskPilot 细化方案与架构决策

> 配对文档：[OUTLINE.md](OUTLINE.md)（产品大纲）。本文件记录落地层面的决策、各模块设计、功能增删建议与优化清单，供开发与 AI 协作者参考。

## 1. v1.0 范围锁定

**v1.0 交付**：仪表盘（基础卡片 + 拖拽布局）→ 进程管理 → 桌面整理 v1 → 图片批量转换 + ZIP + 批量重命名 → 托盘/设置/自启/更新。

**v1 明确不做**（进 backlog，防止范围蔓延）：音视频转换与 7z 组件（v0.6+）、压缩到指定大小（v0.7+）、多 Dashboard Profile、迷你悬浮窗、主题切换、i18n（v0.8+）、桌面图标分区（v2）、注册表清理/系统优化类功能（不做）。

## 2. 关键架构决策

| 决策 | 结论 | 理由 |
|---|---|---|
| 核心逻辑位置 | 独立 crate `src-tauri/crates/deskpilot-core`，不依赖 tauri | 单测不需要起 Tauri；可复用出 CLI；AI 改动不被宏/窗口状态干扰 |
| 前后端契约 | 手工对齐 `ipc.ts` 与 Rust serde 结构体；后续引入 tauri-specta 自动生成 | 现阶段模块少，手工可控；接口稳定后再上代码生成 |
| 存储分层 | UI 偏好/窗口状态 → `tauri-plugin-store`（JSON）；整理规则、操作日志、任务队列 → SQLite（`rusqlite` bundled，WAL） | 可查询、可迁移、崩溃安全 |
| 采样模型 | 独立 `std::thread` 持有 `sysinfo::System`，按间隔 `emit("metrics:tick")`；前端只 `listen` 不轮询 | 不阻塞 tokio runtime 与 IPC；隐藏降频只改 `poll_ms` |
| 外部组件（ffmpeg/7z） | **运行时按需下载**到 `%LOCALAPPDATA%\DeskPilot\components\<id>\<ver>\`，Rust `Command` 启动（Windows 加 `CREATE_NO_WINDOW`），不开放 shell 插件；下载校验 sha256；ffmpeg 仅 LGPL 构建 | 与“按需下载 + 安装包 < 15MB”一致；避免 `externalBin` 打包矛盾与 GPL 分发问题 |
| 规则引擎格式 | 结构化 JSON + 可视化编辑 + 导入导出“规则包”，不做文本 DSL | AI 与用户都易读写；类型可校验 |
| 删除与撤销 | 系统回收站无法可靠地程序化还原 → “应用内撤销”依赖应用隔离区；移动/重命名直接可撤销；“彻底删除/系统回收站”需显式选择且提示不可撤销 | 解决大纲中“删除进回收站 + 一键撤销”的矛盾 |
| 进程终止 | 两级：先 `WM_CLOSE` 温和关闭（让应用提示保存），再 `TerminateProcess`（用户可在确认框取消温和关闭） | 减少数据丢失；sysinfo `kill()` 仅保证发出信号 |
| 前端权限 | webview 不授予 fs/shell 权限，所有文件/进程操作在 Rust command 完成 | 最小权限；CSP 严格 |

## 3. 模块细化设计

### 3.1 Collector（已实现于 `deskpilot-core/src/collector.rs`）

- `MetricsSnapshot { ts, cpu{total, per_core, brand, cores}, mem{used, total, swap_used, swap_total}, disks[], net{rx_rate, tx_rate, rx_total, tx_total} }`
- `SystemInfo` 启动时读取一次：主机名、OS、内核、CPU 品牌、逻辑核心、总内存。
- 采样：`refresh_cpu_usage()` + `refresh_memory_specifics(ram+swap)` + 磁盘 `refresh_specifics(true, storage)` + 网络 `refresh(true)`；网络速率由 `received()/transmitted()`（两次刷新间字节增量）除以实际间隔得出。
- sysinfo 0.40 注意点：`System::new()` 返回 `Result`；CPU 列表需 `refresh_cpu_list`；核使用率是 `Cpu::usage()`；首次进程 CPU 使用率不可用（`ProcessMonitor` 首轮置 0）。
- 后续：温度（WMI，`spawn_blocking`，10s 一次，失败静默降级）、GPU（NVML best-effort，不可用则不显示卡片）、窗口隐藏时自动切 5s。

### 3.2 Process（已实现于 `deskpilot-core/src/process.rs` 与进程页）

- 保护名单 `PROTECTED_NAMES` + PID 0/4；次级警告名单 `WARN_NAMES`（explorer/dwm）；自身 PID 硬禁止。
- `kill_process(monitor, pid, self_pid, graceful)`：先校验保护规则 → `graceful` 时 `EnumWindows` 找该 PID 可见顶层窗口并发 `WM_CLOSE`（成功返回 `CloseRequested`）→ 否则 `OpenProcess(PROCESS_TERMINATE)` + `TerminateProcess`（返回 `Terminated`；`OpenProcess` 失败映射 `AccessDenied`）。
- 前端：虚拟列表（TanStack Virtual，行高 34）、搜索（名称/PID/路径）、4 列排序、按应用分组、2s 刷新、确认弹窗（含保护提示与温和关闭勾选）、保护进程按钮禁用、CSV 导出（`dialog.save` 选路径）。
- 计划（v0.2+）：父子进程树、只读启动项查看。

### 3.3 DeskOrganizer（设计已定，待实现）

内置分类（扩展名 → 类别）：图片 / 文档 / 表格 / 演示 / 视频 / 音频 / 压缩包 / 安装包 / 代码 / 字体 / 设计 / 其他，用户可覆盖。

**规则 Schema**（`docs/spec/organizer-rules.schema.json`）：

```json
{
  "id": "rule-uuid",
  "name": "30天前的安装包归档",
  "enabled": true,
  "priority": 10,
  "match": "all",
  "conditions": [
    { "field": "extension", "op": "in", "value": ["exe", "msi"] },
    { "field": "modifiedDaysAgo", "op": "gt", "value": 30 }
  ],
  "actions": [{ "type": "move", "target": "{desktop}/安装包/{yyyy}-{MM}" }],
  "stopOnMatch": true
}
```

- 条件字段：`name / extension / size / createdDaysAgo / modifiedDaysAgo / accessedDaysAgo`；操作符 `eq, in, contains, glob, regex, gt, lt, between`。
- 动作：`move / rename / archive / trash`；模板变量 `{name} {ext} {yyyy} {MM} {dd} {category} {desktop}`。
- 执行语义：按 `priority` 排序，命中且 `stopOnMatch` 即停；默认只处理桌面顶层文件，不递归，跳过隐藏/系统文件和被占用文件（记失败不中断批次）。
- 删除策略：默认动作 “trash” 移入应用隔离区 `%LOCALAPPDATA%\DeskPilot\Trash\<batchId>\`（可应用内撤销）；“彻底删除/进系统回收站”用 `IFileOperation` + `FOF_ALLOWUNDO`，需显式选择且不可撤销。隔离区超 30 天或超容量时提示清理。
- **Journal 表**（SQLite）：

```sql
CREATE TABLE batches(id TEXT PRIMARY KEY, created_at INTEGER, status TEXT,
  total INTEGER, done INTEGER, undone_at INTEGER);
CREATE TABLE ops(id INTEGER PRIMARY KEY, batch_id TEXT, seq INTEGER,
  kind TEXT, src TEXT, dst TEXT, size INTEGER, mtime INTEGER,
  status TEXT, error TEXT);
```

- 每步先写 journal（`pending → done`）再动文件；崩溃后启动可检测未完成批次并回滚/续做；撤销逆序校验目标仍在且大小/mtime 未变，冲突不覆盖。
- 命名冲突自动 `name (2).ext`，实际路径写入 journal；dry-run 与真实执行共用同一规划函数；路径全程 `PathBuf`（`dunce` 处理规范化）。
- 安全边界：仅操作用户显式加入的目录（默认桌面）；规则目标禁止系统目录/盘符根。
- v1.1 增强：失效快捷方式检查、桌面图标位置备份恢复、可选定时整理（默认关闭）。

### 3.4 FileTools（待实现）

- 任务队列：SQLite 持久化，状态机 `queued → running → done / failed / cancelled`；`AtomicBool` 取消；`Semaphore` 并发（默认 `min(4, CPU/2)`）；进度事件 100ms 节流。
- 图片：`image` crate（AVIF 走 feature），EXIF 方向校正、可选保留元数据、质量/尺寸预设，多尺寸 ICO 用 `ico` crate；CPU 密集 `spawn_blocking` + `rayon`。
- 压缩包：ZIP 先行，解压做 Zip-Slip 校验（拒绝 `..` 与绝对路径）。
- 批量重命名（建议优先做）：模板 + 正则 + 预览，复用 organizer 的命名模板与撤销机制。
- “压缩到指定大小”（v0.7+）：图片二分质量；视频 ffmpeg 两遍 ABR；归档探测档位、超出则自动分卷并在预览里明确告知。

### 3.5 组件与更新

- `components.json`：`id, version, os, arch, mirrors[], sha256, size, license`；下载校验后原子改名启用。
- 自动更新：`tauri-plugin-updater` + GitHub Releases `latest.json`，`tauri signer generate` 生成密钥，私钥放 GitHub Secrets，`tauri-action` 出草稿 Release；Windows 无 Authenticode 签名会有 SmartScreen 提示。

## 4. 功能添加建议（按性价比）

| 优先级 | 功能 | 理由 |
|---|---|---|
| 高 | 批量重命名 | 复用 organizer 的预览/撤销基础设施，成本低需求高 |
| 高 | 规则包导入导出 + 配置备份 | 可分享规则，社区传播点 |
| 高 | 命令面板（Ctrl+K） | 纯前端、成本低、提升专业感 |
| 中 | 重复文件查找（大小 → 哈希两阶段，只列出不自动删） | 归入桌面整理/空间清理 |
| 中 | 大文件/目录体积分析 | 和磁盘卡片互补，高频痛点 |
| 中 | 便携模式（检测 `portable` 标记则数据存 exe 同目录） | 工具箱类用户在意 |
| 中 | 托盘快捷动作（一键 dry-run 整理） | 已有托盘的延伸 |
| 低 | 主题系统、中英双语 | 后期统一做 |

## 5. 优化清单

- 仪表盘用 uPlot（已采用，~45KB，`setData` 命令式更新不触发 React 重渲染）；`react-grid-layout` v3 API：`useContainerWidth` + `GridLayout` + 显式 `layouts`/`LayoutItem`，不再用 `data-grid` 旧写法。
- 前端按模块 `React.lazy` 代码分割；更新检查延迟到启动后几秒。
- CI：`cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test -p deskpilot-core`、`tsc --noEmit`、`vite build`；后续加 `cargo audit`/Dependabot。
- 错误模型统一（thiserror + 可序列化错误码）；command 返回 `Result<T, AppError>`，不 panic 穿过 IPC。
- 每次里程碑拆垂直切片 PR + 可执行验收标准；规则规划、冲突命名、撤销回滚、Zip-Slip、大小解析必须有单测。

## 6. 实施进度

- [x] v0.1：仓库基建 + Rust workspace + `deskpilot-core` collector/process + Tauri 宿主（托盘/单实例/自启/通知/窗口状态/采样线程）+ 前端仪表盘/进程页/设置页（已由用户验收）
- [x] v0.3：DeskOrganizer（SQLite journal、规则引擎、dry-run、隔离区、撤销、规则导入导出）——`organizer/` 模块 22 个单测 + 前端页面
  - 实现落点：`organizer/{categories,rules,planner,journal,executor,mod}.rs`；隐藏到托盘后采样降频 5 倍
  - 与设计差异：内置规则在规划时按“展开后的实际动作”执行（如 rename 后 move 合并为最终目标路径），journal 只记录真实文件系统操作
- [x] v0.4：文件瘦身 FileTools（压缩到指定大小、图片/音视频转换、ZIP 压缩解压分卷、批量重命名）
  - 实现落点：`files/{size,image,archive,rename,mod}.rs`；命令 `files_*`；前端 `modules/files/FilesPage.tsx`
  - 定位调整：README 改为“文件瘦身主推”，压缩到指定大小为门面功能；音视频走系统 ffmpeg（`FFMPEG_PATH`/PATH），不捆绑分发
  - 说明：图片 WebP 输出为无损（image crate 无有损 WebP 编码）；ZIP 超目标大小采用分卷而非强行重压
- [x] v0.4.1：文件瘦身修复与增强——原生拖放（`onDragDropEvent`，窗口任意位置可放）、自动识别文件类型（扩展名 + 魔数，命令 `files_detect`）、图片/音视频混选分组执行、ffprobe `has_audio` 修复、任务记录显示压缩前后大小；新增检测/音视频/重命名边界测试
- [x] v0.5：空间清理（大文件排行、目录占用、重复文件查找，只读）+ RGL 拖拽布局持久化（tauri-plugin-store）+ 透明无边框悬浮仪表盘（固定桌面，always-on-bottom）
  - 实现落点：`core/src/cleanup.rs`；命令 `cleanup_*` / `dashboard_float_*`；前端 `modules/cleanup/CleanupPage.tsx`、`modules/dashboard/{widgets,layoutStore,FloatDashboard}.tsx`
  - 悬浮窗：`WebviewWindowBuilder` 创建 `dashboard-float`，`decorations(false)` + `transparent(true)` + `shadow(false)` + `skip_taskbar(true)` + `always_on_bottom(true)`；前端 `?float=1` 路由 + 自带 metrics 订阅；透明度为 CSS 不透明度（30–100%）
- [x] v0.6：灵动岛风格顶栏（主窗口胶囊 + 悬浮仪表盘收起胶囊）、桌面整理悬浮窗（透明置顶、分类卡片纵向翻页、拖入自动归类）、空间清理隔离操作（大文件/重复副本 → 隔离区，可撤销）
  - 实现落点：`organizer/classify.rs`、`cleanup::trash_files`；命令 `island_*` / `organizer_classify_*` / `organizer_import_paths` / `cleanup_trash` / `open_path` / `reveal_path`
  - 桌面整理岛窗口：`desktop-island`（透明、无边框、置顶、跳过任务栏、右下角定位）
- [ ] v0.7+：温度/GPU 卡片、主题、i18n、自动更新
- [ ] v0.5+：规则包、重复文件、大文件分析、组件下载器、音视频、i18n、自动更新
