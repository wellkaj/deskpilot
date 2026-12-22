import { ChevronDown, ChevronUp, GripHorizontal, Minus, Pin, PinOff, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { startMetricsListener, stopMetricsListener, useApp } from "../../stores/app";
import { commands } from "../../lib/ipc";
import { dashboardFloat } from "../../lib/ipc";
import { Sparkline } from "../../components/Sparkline";
import { fmtBytes, fmtPercent, fmtRate } from "../../lib/format";
import { C_CPU, C_MEM, C_RX, C_TX } from "./widgets";

const OPACITY_KEY = "deskpilot.float.opacity";
const PINNED_KEY = "deskpilot.float.pinned";

function readNum(key: string, fallback: number): number {
  try {
    const raw = localStorage.getItem(key);
    if (raw == null) return fallback;
    const n = Number(raw);
    return Number.isFinite(n) ? n : fallback;
  } catch {
    return fallback;
  }
}

/**
 * Floating dashboard: a transparent, borderless, always-at-the-bottom window
 * that shows live metrics on top of the desktop.
 */
export function FloatDashboard() {
  const m = useApp((s) => s.metrics);
  const cpuHist = useApp((s) => s.cpuHistory);
  const memHist = useApp((s) => s.memHistory);
  const rxHist = useApp((s) => s.rxHistory);
  const txHist = useApp((s) => s.txHistory);
  const ts = useApp((s) => s.historyTs);

  const [opacity, setOpacity] = useState(() => readNum(OPACITY_KEY, 0.82));
  const [pinned, setPinned] = useState(() => readNum(PINNED_KEY, 1) !== 0);
  const [now, setNow] = useState(() => new Date());
  const [collapsed, setCollapsed] = useState(false);
  const expandedSize = useRef<{ width: number; height: number } | null>(null);

  async function toggleCollapsed() {
    const win = getCurrentWindow();
    try {
      if (!collapsed) {
        const s = await win.outerSize();
        const scale = await win.scaleFactor();
        expandedSize.current = { width: s.width / scale, height: s.height / scale };
        await win.setSize(new LogicalSize(260, 44));
      } else {
        const target = expandedSize.current ?? { width: 620, height: 430 };
        await win.setSize(new LogicalSize(target.width, target.height));
      }
      setCollapsed((v) => !v);
    } catch {
      setCollapsed((v) => !v);
    }
  }

  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(t);
  }, []);

  // The float window is a separate webview: it has to subscribe to the
  // metrics stream itself and seed the history with one initial sample.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const first = await commands.getMetrics();
        if (cancelled) return;
        useApp.setState({
          metrics: first,
          historyTs: [first.ts],
          cpuHistory: [first.cpu.total],
          memHistory: [
            first.mem.total ? (first.mem.used / first.mem.total) * 100 : 0,
          ],
          rxHistory: [first.net.rx_rate],
          txHistory: [first.net.tx_rate],
        });
        await startMetricsListener();
      } catch (e) {
        console.error("float dashboard init failed", e);
      }
    })();
    return () => {
      cancelled = true;
      void stopMetricsListener();
    };
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem(OPACITY_KEY, String(opacity));
    } catch {
      /* ignore */
    }
  }, [opacity]);

  useEffect(() => {
    try {
      localStorage.setItem(PINNED_KEY, pinned ? "1" : "0");
    } catch {
      /* ignore */
    }
    void dashboardFloat.setPinned(pinned).catch(() => {});
  }, [pinned]);

  async function close() {
    try {
      await dashboardFloat.close();
    } catch {
      await getCurrentWindow().close().catch(() => {});
    }
  }

  async function minimize() {
    try {
      await getCurrentWindow().minimize();
    } catch {
      /* ignore */
    }
  }

  const cpuPct = m?.cpu.total ?? 0;
  const memUsed = m?.mem.used ?? 0;
  const memTotal = m?.mem.total ?? 0;
  const memPct = memTotal ? (memUsed / memTotal) * 100 : 0;

  if (collapsed) {
    return (
      <div
        className="flex h-screen w-screen items-center gap-2 overflow-hidden rounded-full border border-white/10 bg-[#0b0e14]/95 px-3 text-fg shadow-xl"
        style={{ opacity }}
        data-tauri-drag-region
      >
        <span className="relative flex h-2 w-2">
          <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-accent-2 opacity-60" />
          <span className="relative inline-flex h-2 w-2 rounded-full bg-accent-2" />
        </span>
        <span className="text-[11px] font-semibold">DeskPilot</span>
        <span className="font-mono text-[11px] text-muted">CPU {cpuPct.toFixed(0)}%</span>
        <button
          onClick={(e) => {
            e.stopPropagation();
            void toggleCollapsed();
          }}
          title="展开"
          className="ml-auto rounded-full p-1 text-muted hover:bg-white/10 hover:text-fg"
        >
          <ChevronDown size={12} />
        </button>
      </div>
    );
  }

  return (
    <div
      className="flex h-screen w-screen flex-col overflow-hidden rounded-2xl border border-white/10 bg-[#0b0e14]/95 text-fg shadow-2xl"
      style={{ opacity }}
    >
      {/* Drag handle / title bar */}
      <header
        data-tauri-drag-region
        className="flex shrink-0 items-center gap-2 border-b border-white/10 px-3 py-2 select-none"
      >
        <GripHorizontal size={14} className="text-muted" />
        <span className="text-xs font-semibold">DeskPilot</span>
        <span className="font-mono text-[11px] text-muted">
          {now.toLocaleTimeString("zh-CN", { hour12: false })}
        </span>
        <div className="ml-auto flex items-center gap-1">
          <button
            onClick={() => void toggleCollapsed()}
            title="收起为灵动岛胶囊"
            className="rounded-md p-1 text-muted hover:bg-white/10"
          >
            <ChevronUp size={13} />
          </button>
          <button
            onClick={() => setPinned((v) => !v)}
            title={pinned ? "已固定在桌面底层（点击取消）" : "固定到桌面底层"}
            className={`rounded-md p-1 hover:bg-white/10 ${
              pinned ? "text-accent" : "text-muted"
            }`}
          >
            {pinned ? <Pin size={13} /> : <PinOff size={13} />}
          </button>
          <button
            onClick={() => void minimize()}
            title="最小化"
            className="rounded-md p-1 text-muted hover:bg-white/10"
          >
            <Minus size={13} />
          </button>
          <button
            onClick={() => void close()}
            title="关闭悬浮窗"
            className="rounded-md p-1 text-muted hover:bg-danger/30 hover:text-red-200"
          >
            <X size={13} />
          </button>
        </div>
      </header>

      {/* Metrics */}
      <div className="min-h-0 flex-1 space-y-2 overflow-auto p-3">
        <div className="grid grid-cols-2 gap-2">
          <MiniStat label="CPU" value={m ? fmtPercent(cpuPct, 1) : "--"} color={C_CPU} />
          <MiniStat
            label="内存"
            value={m ? fmtPercent(memPct, 1) : "--"}
            sub={m ? `${fmtBytes(memUsed)} / ${fmtBytes(memTotal)}` : ""}
            color={C_MEM}
          />
        </div>

        <FloatChart
          title="CPU 使用率"
          data={cpuHist}
          timestamps={ts}
          color={C_CPU}
          maxY={100}
          minMaxY={10}
          format={(v) => `${v.toFixed(0)}%`}
        />
        <FloatChart
          title="内存使用率"
          data={memHist}
          timestamps={ts}
          color={C_MEM}
          maxY={100}
          minMaxY={10}
          format={(v) => `${v.toFixed(0)}%`}
        />
        <div className="grid grid-cols-2 gap-2">
          <FloatChart
            title="下载"
            data={rxHist}
            timestamps={ts}
            color={C_RX}
            minMaxY={1024}
            format={(v) => fmtRate(v)}
            height={86}
          />
          <FloatChart
            title="上传"
            data={txHist}
            timestamps={ts}
            color={C_TX}
            minMaxY={1024}
            format={(v) => fmtRate(v)}
            height={86}
          />
        </div>
      </div>

      {/* Footer: opacity */}
      <footer className="flex shrink-0 items-center gap-2 border-t border-white/10 px-3 py-1.5 text-[11px] text-muted">
        <span>透明度</span>
        <input
          type="range"
          min={30}
          max={100}
          value={Math.round(opacity * 100)}
          onChange={(e) => setOpacity(Number(e.target.value) / 100)}
          className="flex-1 accent-accent"
        />
        <span className="w-9 text-right font-mono">{Math.round(opacity * 100)}%</span>
      </footer>
    </div>
  );
}

function MiniStat({
  label,
  value,
  sub,
  color,
}: {
  label: string;
  value: string;
  sub?: string;
  color: string;
}) {
  return (
    <div className="rounded-lg border border-white/10 bg-white/[0.03] px-2.5 py-1.5">
      <div className="text-[10px] text-muted">{label}</div>
      <div className="font-mono text-lg font-semibold leading-tight" style={{ color }}>
        {value}
      </div>
      {sub && <div className="truncate font-mono text-[10px] text-muted">{sub}</div>}
    </div>
  );
}

function FloatChart({
  title,
  data,
  timestamps,
  color,
  maxY,
  minMaxY,
  format,
  height = 96,
}: {
  title: string;
  data: number[];
  timestamps: number[];
  color: string;
  maxY?: number;
  minMaxY?: number;
  format: (v: number) => string;
  height?: number;
}) {
  return (
    <div className="rounded-lg border border-white/10 bg-white/[0.03] px-2 py-1.5">
      <div className="mb-0.5 text-[10px] text-muted">{title}</div>
      <Sparkline
        data={data}
        timestamps={timestamps}
        color={color}
        maxY={maxY}
        minMaxY={minMaxY}
        format={format}
        height={height}
        label={title}
      />
    </div>
  );
}
