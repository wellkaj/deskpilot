import { create } from "zustand";

export type WidgetId = "cpu" | "mem" | "net" | "disk" | "sysinfo" | "clock";

export const WIDGET_IDS: WidgetId[] = ["cpu", "mem", "net", "disk", "sysinfo", "clock"];

export type LayoutItem = {
  i: string;
  x: number;
  y: number;
  w: number;
  h: number;
  minW?: number;
  minH?: number;
};

export const DEFAULT_LAYOUT: LayoutItem[] = [
  { i: "cpu", x: 0, y: 0, w: 6, h: 7, minW: 4, minH: 5 },
  { i: "mem", x: 6, y: 0, w: 6, h: 7, minW: 4, minH: 5 },
  { i: "net", x: 0, y: 7, w: 6, h: 10, minW: 4, minH: 6 },
  { i: "disk", x: 6, y: 7, w: 6, h: 10, minW: 4, minH: 5 },
  { i: "sysinfo", x: 0, y: 17, w: 6, h: 6, minW: 4, minH: 4 },
  { i: "clock", x: 6, y: 17, w: 6, h: 6, minW: 4, minH: 4 },
];

type DashboardState = {
  layout: LayoutItem[];
  /** True once the persisted layout has been loaded (or defaulted). */
  loaded: boolean;
  setLayout: (layout: LayoutItem[]) => void;
  resetLayout: () => void;
  loadLayout: () => Promise<void>;
  saveLayout: (layout: LayoutItem[]) => Promise<void>;
};

const STORE_FILE = "dashboard-layout.json";
const STORE_KEY = "layout";

/** Normalise persisted data: drop unknown ids, fill missing widgets. */
export function normalizeLayout(input: unknown): LayoutItem[] {
  const byId = new Map<string, LayoutItem>();
  if (Array.isArray(input)) {
    for (const raw of input) {
      if (!raw || typeof raw !== "object") continue;
      const r = raw as Record<string, unknown>;
      const id = String(r.i ?? "");
      if (!WIDGET_IDS.includes(id as WidgetId)) continue;
      const num = (k: string, d: number) => {
        const v = Number(r[k]);
        return Number.isFinite(v) ? v : d;
      };
      byId.set(id, {
        i: id,
        x: Math.max(0, Math.round(num("x", 0))),
        y: Math.max(0, Math.round(num("y", 0))),
        w: Math.max(2, Math.round(num("w", 6))),
        h: Math.max(2, Math.round(num("h", 6))),
        minW: Math.max(2, Math.round(num("minW", 4))),
        minH: Math.max(2, Math.round(num("minH", 4))),
      });
    }
  }
  // Append any widgets missing from the saved layout at the bottom.
  let bottom = 0;
  for (const item of byId.values()) bottom = Math.max(bottom, item.y + item.h);
  for (const id of WIDGET_IDS) {
    if (!byId.has(id)) {
      const def = DEFAULT_LAYOUT.find((d) => d.i === id)!;
      byId.set(id, { ...def, y: bottom });
      bottom += def.h;
    }
  }
  return [...byId.values()];
}

export const useDashboard = create<DashboardState>((set, get) => ({
  layout: DEFAULT_LAYOUT,
  loaded: false,
  setLayout: (layout) => set({ layout }),
  resetLayout: () => {
    set({ layout: DEFAULT_LAYOUT });
    void get().saveLayout(DEFAULT_LAYOUT);
  },
  loadLayout: async () => {
    try {
      const { load } = await import("@tauri-apps/plugin-store");
      const store = await load(STORE_FILE, { autoSave: false });
      const saved = await store.get<unknown>(STORE_KEY);
      if (saved != null) {
        set({ layout: normalizeLayout(saved), loaded: true });
        return;
      }
    } catch {
      // Store unavailable (e.g. plain browser dev): keep the defaults.
    }
    set({ loaded: true });
  },
  saveLayout: async (layout) => {
    try {
      const { load } = await import("@tauri-apps/plugin-store");
      const store = await load(STORE_FILE, { autoSave: false });
      await store.set(STORE_KEY, layout);
      await store.save();
    } catch {
      // Ignore persistence failures; the layout still works for this session.
    }
  },
}));
