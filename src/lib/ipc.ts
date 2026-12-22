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
