import { create } from "zustand";
import {
  commands,
  onMetricsTick,
  type MetricsSnapshot,
  type ProcessInfo,
  type SystemInfo,
} from "../lib/ipc";

/** Number of points kept for each live chart. At 1s sampling that's 5 minutes. */
export const HISTORY_LEN = 300;

export type Page = "dashboard" | "process" | "organizer" | "files" | "cleanup" | "settings";

export type Toast = {
  id: number;
  kind: "info" | "success" | "error";
  text: string;
};

type AppState = {
  page: Page;
  setPage: (p: Page) => void;

  sysInfo: SystemInfo | null;
  metrics: MetricsSnapshot | null;
  /** Timestamps (unix ms) matching the history arrays, newest last. */
  historyTs: number[];
  /** CPU total % history, newest last. */
  cpuHistory: number[];
  /** Used memory % history, newest last. */
  memHistory: number[];
  /** Network rx/tx bytes-per-second history. */
  rxHistory: number[];
  txHistory: number[];
  pollingMs: number;
  setPollingMs: (ms: number) => Promise<void>;

  processes: ProcessInfo[];
  processesLoading: boolean;
  refreshProcesses: () => Promise<void>;

  toasts: Toast[];
  pushToast: (kind: Toast["kind"], text: string) => void;
  dismissToast: (id: number) => void;

  listening: boolean;
  setListening: (v: boolean) => void;
};

let toastSeq = 0;

function pushHistory<T>(arr: T[], value: T, len = HISTORY_LEN): T[] {
  const next = arr.length >= len ? arr.slice(arr.length - len + 1) : arr.slice();
  next.push(value);
  return next;
}

export const useApp = create<AppState>((set, get) => ({
  page: "dashboard",
  setPage: (page) => set({ page }),

  sysInfo: null,
  metrics: null,
  historyTs: [],
  cpuHistory: [],
  memHistory: [],
  rxHistory: [],
  txHistory: [],
  pollingMs: 1500,
  setPollingMs: async (ms) => {
    await commands.setPollInterval(ms);
    set({ pollingMs: ms });
  },

  processes: [],
  processesLoading: false,
  refreshProcesses: async () => {
    if (get().processesLoading) return;
    set({ processesLoading: true });
    try {
      const list = await commands.getProcesses();
      set({ processes: list });
    } catch (e) {
      get().pushToast("error", `获取进程列表失败: ${String(e)}`);
    } finally {
      set({ processesLoading: false });
    }
  },

  toasts: [],
  pushToast: (kind, text) => {
    const id = ++toastSeq;
    set((s) => ({ toasts: [...s.toasts, { id, kind, text }] }));
    window.setTimeout(() => get().dismissToast(id), 4000);
  },
  dismissToast: (id) =>
    set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  listening: false,
  setListening: (listening) => set({ listening }),
}));

let unlisten: (() => void) | null = null;

/** Start listening to backend metrics events. Idempotent. */
export async function startMetricsListener() {
  if (unlisten) return;
  const state = useApp.getState();
  state.setListening(true);
  unlisten = await onMetricsTick((m) => {
    const s = useApp.getState();
    const memPct = m.mem.total > 0 ? (m.mem.used / m.mem.total) * 100 : 0;
    useApp.setState({
      metrics: m,
      historyTs: pushHistory(s.historyTs, m.ts),
      cpuHistory: pushHistory(s.cpuHistory, m.cpu.total),
      memHistory: pushHistory(s.memHistory, memPct),
      rxHistory: pushHistory(s.rxHistory, m.net.rx_rate),
      txHistory: pushHistory(s.txHistory, m.net.tx_rate),
    });
  });
}

export async function stopMetricsListener() {
  if (!unlisten) return;
  unlisten();
  unlisten = null;
  useApp.getState().setListening(false);
}
