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
