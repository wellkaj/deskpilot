// Typed wrappers around the Rust commands. Keep all IPC boundaries here so
// components never call `invoke` directly.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type CpuMetrics = {
  total: number;
  per_core: number[];
  brand: string;
  cores: number;
};

export type MemMetrics = {
  used: number;
  total: number;
  swap_used: number;
  swap_total: number;
};

export type DiskMetrics = {
  name: string;
  mount: string;
  fs: string;
  used: number;
  total: number;
  removable: boolean;
};

export type NetMetrics = {
  rx_rate: number;
  tx_rate: number;
  rx_total: number;
  tx_total: number;
};

export type MetricsSnapshot = {
  ts: number;
  cpu: CpuMetrics;
  mem: MemMetrics;
  disks: DiskMetrics[];
  net: NetMetrics;
};

export type SystemInfo = {
  hostname: string;
  os_name: string;
  os_version: string;
  kernel: string;
  cpu_brand: string;
  logical_cores: number;
  total_memory: number;
};

export type ProcessInfo = {
  pid: number;
  ppid: number | null;
  name: string;
  exe: string | null;
  cpu: number;
  memory: number;
  status: string;
  start_time: number | null;
  protected: boolean;
  warn: boolean;
};

export type KillOutcome = "Terminated" | "CloseRequested";

export type ProcessError =
  | { code: "NotFound" }
  | { code: "Protected"; message: string }
  | { code: "SelfProcess" }
  | { code: "AccessDenied" }
  | { code: "Failed"; message: string };

export const commands = {
  getSystemInfo: () => invoke<SystemInfo>("get_system_info"),
  getMetrics: () => invoke<MetricsSnapshot>("get_metrics"),
  getProcesses: () => invoke<ProcessInfo[]>("get_processes"),
  killProcess: (pid: number, graceful: boolean) =>
    invoke<KillOutcome>("kill_process", { pid, graceful }).then(
      (r) => r,
      (e: unknown) => {
        throw normalizeProcessError(e);
      },
    ),
  setPollInterval: (ms: number) => invoke<void>("set_poll_interval", { ms }),
  exportProcessesCsv: (path: string) =>
    invoke<void>("export_processes_csv", { path }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) =>
    invoke<boolean>("set_autostart", { enabled }),
  hideToTray: () => invoke<void>("hide_to_tray"),
  showMainWindow: () => invoke<void>("show_main_window"),
};

function normalizeProcessError(e: unknown): ProcessError {
  if (e && typeof e === "object" && "code" in e) {
    return e as ProcessError;
  }
  return { code: "Failed", message: String(e) };
}

export function onMetricsTick(
  cb: (m: MetricsSnapshot) => void,
): Promise<UnlistenFn> {
  return listen<MetricsSnapshot>("metrics:tick", (e) => cb(e.payload));
}

// ---------------------------------------------------------------------------
// DeskOrganizer
// ---------------------------------------------------------------------------

export type CategoryDef = {
  id: string;
  label: string;
  exts: string[];
};

export type OrganizerOverview = {
  desktop_dir: string;
  data_dir: string;
  quarantine_dir: string;
  scanned: number;
  matched: number;
  rules_enabled: number;
  rules_total: number;
  unfinished_batches: number;
};

export type MatchMode = "all" | "any";
export type RuleField =
  | "name"
  | "extension"
  | "size"
  | "createdDaysAgo"
  | "modifiedDaysAgo"
  | "accessedDaysAgo";
export type RuleOp =
  | "eq"
  | "in"
  | "contains"
  | "glob"
  | "regex"
  | "gt"
  | "lt"
  | "between";
export type RuleAction =
  | { type: "move"; target: string }
  | { type: "rename"; template: string }
  | { type: "trash" };

export type RuleCondition = {
  field: RuleField;
  op: RuleOp;
  value: unknown;
};

export type Rule = {
  id: string;
  name: string;
  enabled: boolean;
  priority: number;
  match_mode: MatchMode;
  conditions: RuleCondition[];
  actions: RuleAction[];
  stop_on_match: boolean;
};

export type ScanFile = {
  path: string;
  name: string;
  ext: string;
  category: string;
  category_label: string;
  size: number;
  modified: number;
  created: number;
  has_rule: boolean;
  /** Shell icon as a PNG data URL, when available. */
  icon?: string | null;
};

export type PlanRow = {
  seq: number;
  src: string;
  dst: string;
  kind: "move" | "rename" | "trash";
  rule_id: string;
  rule_name: string;
  size: number;
  mtime: number;
  conflict_renamed: boolean;
};

export type OrganizerPlan = {
  desktop: string;
  scanned: number;
  matched: number;
  skipped: number;
  rows: PlanRow[];
};

export type BatchResult = {
  batch_id: string;
  total: number;
  succeeded: number;
  failed: number;
  ops: {
    seq: number;
    src: string;
    dst: string;
    kind: string;
    status: string;
    error: string | null;
  }[];
};

export type UndoResult = {
  batch_id: string;
  restored: number;
  skipped: { src: string; dst: string; reason: string }[];
};

export type BatchSummary = {
  id: string;
  created_at: number;
  status: string;
  desktop: string;
  total: number;
  done: number;
  undone_at: number | null;
  can_undo: boolean;
};

export type OpRecord = {
  id: number;
  batch_id: string;
  seq: number;
  kind: string;
  src: string;
  dst: string;
  size: number;
  mtime: number;
  status: string;
  error: string | null;
};

export const organizer = {
  overview: () => invoke<OrganizerOverview>("organizer_overview"),
  categories: () => invoke<CategoryDef[]>("organizer_categories"),
  scan: () => invoke<ScanFile[]>("organizer_scan"),
  listRules: () => invoke<Rule[]>("organizer_list_rules"),
  saveRules: (rules: Rule[]) => invoke<void>("organizer_save_rules", { rules }),
  resetRules: () => invoke<Rule[]>("organizer_reset_rules"),
  plan: () => invoke<OrganizerPlan>("organizer_plan"),
  execute: () => invoke<BatchResult>("organizer_execute"),
  history: () => invoke<BatchSummary[]>("organizer_history"),
  batchOps: (batchId: string) =>
    invoke<OpRecord[]>("organizer_batch_ops", { batchId }),
  undo: (batchId: string) =>
    invoke<UndoResult>("organizer_undo", { batchId }),
  exportRules: (path: string) =>
    invoke<void>("organizer_export_rules", { path }),
  importRules: (path: string) =>
    invoke<Rule[]>("organizer_import_rules", { path }),
};

// ---------------------------------------------------------------------------
// File tools
// ---------------------------------------------------------------------------

export type ImageOutput = "jpeg" | "png" | "webp" | "auto";

export type ImageOptions = {
  format: ImageOutput;
  quality: number;
  target_bytes: string | number | null;
  max_width: number | null;
  max_height: number | null;
  output_dir: string | null;
  suffix: string | null;
};

export type ImageResult = {
  src: string;
  dst: string;
  src_bytes: number;
  dst_bytes: number;
  width: number;
  height: number;
  quality: number;
  lossless: boolean;
  note: string | null;
};

export type VideoOptions = {
  target_bytes: string | number | null;
  format: string;
  max_width: number | null;
  output_dir: string | null;
  suffix: string | null;
};

export type VideoResult = {
  src: string;
  dst: string;
  src_bytes: number;
  dst_bytes: number;
  target_bytes: number | null;
  note: string | null;
};

export type ZipCompressOptions = {
  level: number;
  target_bytes: string | number | null;
  output_dir: string | null;
};

export type ZipResult = {
  src: string;
  dst: string;
  src_bytes: number;
  dst_bytes: number;
  entries: number;
  volumes: string[];
  note: string | null;
};

export type ZipExtractResult = {
  src: string;
  dst_dir: string;
  files: number;
  bytes: number;
};

export type RenameMode = "template" | "regex";

export type RenameOptions = {
  mode: RenameMode;
  template: string | null;
  pattern: string | null;
  replacement: string | null;
  start_index: number | null;
  pad: number | null;
  dry_run: boolean;
};

export type RenameRow = {
  src: string;
  dst: string;
  conflict: boolean;
  skip_reason: string | null;
};

export type RenamePreview = {
  rows: RenameRow[];
  changed: number;
  skipped: number;
};

export type RenameResult = {
  batch_id: string;
  renamed: number;
  failed: number;
  skipped: number;
  rows: RenameRow[];
};

export type FileJobOutcome<T> =
  | { status: "done"; result: T }
  | { status: "failed"; src: string; error: string };

export const files = {
  checkMedia: () => invoke<string | null>("files_check_media"),
  processImages: (paths: string[], options: ImageOptions) =>
    invoke<FileJobOutcome<ImageResult>[]>("files_process_images", {
      paths,
      options: { ...options, target_bytes: options.target_bytes || null },
    }),
  processVideos: (paths: string[], options: VideoOptions) =>
    invoke<FileJobOutcome<VideoResult>[]>("files_process_videos", {
      paths,
      options: { ...options, target_bytes: options.target_bytes || null },
    }),
  zipCompress: (paths: string[], options: ZipCompressOptions) =>
    invoke<FileJobOutcome<ZipResult>[]>("files_zip_compress", {
      paths,
      options: { ...options, target_bytes: options.target_bytes || null },
    }),
  zipExtract: (paths: string[], dstDir: string) =>
    invoke<FileJobOutcome<ZipExtractResult>[]>("files_zip_extract", {
      paths,
      dstDir,
    }),
  renamePreview: (paths: string[], options: RenameOptions) =>
    invoke<RenamePreview>("files_rename_preview", { paths, options }),
  renameExecute: (paths: string[], options: RenameOptions) =>
    invoke<RenameResult>("files_rename_execute", {
      paths,
      options: { ...options, dry_run: false },
    }),
};

export function onFilesProgress(
  cb: (p: { kind: string; index: number; total: number; src: string }) => void,
): Promise<UnlistenFn> {
  return listen("files:progress", (e) => cb(e.payload as never));
}

export type DetectedFile = {
  path: string;
  name: string;
  ext: string;
  kind: "image" | "video" | "audio" | "zip" | "other" | "missing";
  size: number;
  decodable: boolean;
};

export const filesDetect = (paths: string[]) =>
  invoke<DetectedFile[]>("files_detect", { paths });

// ---------------------------------------------------------------------------
// Disk cleanup (v0.5)
// ---------------------------------------------------------------------------

export type LargeFile = {
  path: string;
  name: string;
  ext: string;
  size: number;
  modified: number;
  category: string;
};

export type DirEntry = {
  path: string;
  name: string;
  size: number;
  files: number;
  is_file: boolean;
  modified: number;
};

export type ScanReport = {
  root: string;
  scanned_files: number;
  scanned_bytes: number;
  elapsed_ms: number;
  large_files: LargeFile[];
  top_dirs: DirEntry[];
  truncated: boolean;
};

export type DuplicateGroup = {
  hash: string;
  size: number;
  keep: string;
  copies: string[];
  wasted_bytes: number;
};

export type DuplicateReport = {
  root: string;
  scanned_files: number;
  groups: DuplicateGroup[];
  total_wasted: number;
  elapsed_ms: number;
};

export const cleanup = {
  scan: (root: string, largeLimit = 50, dirLimit = 30) =>
    invoke<ScanReport>("cleanup_scan", { root, largeLimit, dirLimit }),
  findDuplicates: (root: string) =>
    invoke<DuplicateReport>("cleanup_find_duplicates", { root }),
  reveal: (path: string) => invoke<void>("cleanup_reveal", { path }),
};

// ---------------------------------------------------------------------------
// Floating dashboard window
// ---------------------------------------------------------------------------

export const dashboardFloat = {
  open: (size?: { width: number; height: number; x?: number; y?: number }) =>
    invoke<void>("dashboard_float_open", {
      width: size?.width ?? null,
      height: size?.height ?? null,
      x: size?.x ?? null,
      y: size?.y ?? null,
    }),
  close: () => invoke<void>("dashboard_float_close"),
  setPinned: (pinned: boolean) =>
    invoke<void>("dashboard_float_set_pinned", { pinned }),
};

// ---------------------------------------------------------------------------
// Desktop island (v0.6): one-click classification + floating category window
// ---------------------------------------------------------------------------

export type CategoryGroup = {
  id: string;
  label: string;
  files: ScanFile[];
  to_move: number;
};

export type ClassifyPreview = {
  desktop: string;
  scanned: number;
  to_move: number;
  groups: CategoryGroup[];
};

export type ClassifyResult = {
  batch_id: string;
  moved: number;
  failed: number;
  skipped: number;
};

export const island = {
  open: () => invoke<void>("island_open"),
  close: () => invoke<void>("island_close"),
  setOnTop: (onTop: boolean) => invoke<void>("island_set_on_top", { onTop }),
  setSize: (width: number, height: number) =>
    invoke<void>("island_set_size", { width, height }),
  classifyPreview: () => invoke<ClassifyPreview>("organizer_classify_preview"),
  classifyExecute: (skipPaths?: string[]) =>
    invoke<ClassifyResult>("organizer_classify_execute", {
      skipPaths: skipPaths ?? null,
    }),
  importPaths: (paths: string[]) =>
    invoke<ClassifyResult>("organizer_import_paths", { paths }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
};

export const cleanupTrash = (paths: string[]) =>
  invoke<TrashResult>("cleanup_trash", { paths });

export type TrashResult = {
  batch_id: string;
  moved: number;
  failed: number;
  freed_bytes: number;
  errors: string[];
};

export const islandPill = {
  open: () => invoke<void>("island_pill_open"),
  dismiss: () => invoke<void>("island_pill_dismiss"),
  resize: (width: number, height: number) =>
    invoke<void>("island_pill_resize", { width, height }),
  restore: () => invoke<void>("island_pill_restore"),
};
