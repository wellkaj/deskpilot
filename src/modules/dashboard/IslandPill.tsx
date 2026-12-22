import { ChevronUp, Clock, FolderOpen, Gauge, Pin, RotateCcw, Sparkles, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useApp } from "../../stores/app";
import { Sparkline } from "../../components/Sparkline";
import { fmtBytes, fmtRate } from "../../lib/format";
import { commands, dashboardFloat, island, islandPill } from "../../lib/ipc";
import { C_CPU, C_MEM, C_RX, C_TX } from "./widgets";

const COLLAPSED_W = 360;
const COLLAPSED_H = 56;
const EXPANDED_W = 480;
const EXPANDED_H = 430;

/**
 * Minimized "dynamic island" pill: a small black capsule pinned to the top
 * center of the screen. Hover or click expands it into a status panel.
 */
export function IslandPill() {
  const m = useApp((s) => s.metrics);
  const cpuHist = useApp((s) => s.cpuHistory);
  const memHist = useApp((s) => s.memHistory);
  const rxHist = useApp((s) => s.rxHistory);
  const ts = useApp((s) => s.historyTs);
  const pushToast = useApp((s) => s.pushToast);

  const [expanded, setExpanded] = useState(false);
  const [now, setNow] = useState(() => new Date());
  const closeTimer = useRef<number | null>(null);

  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(t);
  }, []);

  // Own metrics stream for this webview.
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
        const { startMetricsListener } = await import("../../stores/app");
        await startMetricsListener();
      } catch (e) {
        console.error("pill init failed", e);
      }
    })();
    return () => {
      cancelled = true;
      void import("../../stores/app").then((m2) => m2.stopMetricsListener());
    };
  }, []);

  async function resize(w: number, h: number) {
    // Rust re-centers the pill horizontally on the primary monitor.
    try {
      await islandPill.resize(w, h);
    } catch {
      /* ignore */
    }
  }

  function expand() {
    if (closeTimer.current) window.clearTimeout(closeTimer.current);
    if (!expanded) {
      setExpanded(true);
      void resize(EXPANDED_W, EXPANDED_H);
    }
  }

  function scheduleCollapse() {
    if (closeTimer.current) window.clearTimeout(closeTimer.current);
    closeTimer.current = window.setTimeout(() => {
      setExpanded(false);
      void resize(COLLAPSED_W, COLLAPSED_H);
    }, 400);
  }

  useEffect(() => {
    return () => {
      if (closeTimer.current) window.clearTimeout(closeTimer.current);
    };
  }, []);

  async function restore() {
    try {
      await islandPill.restore();
    } catch {
      /* ignore */
    }
  }

  async function dismiss() {
    try {
      await islandPill.dismiss();
    } catch {
      /* ignore */
    }
  }

  async function openFloat() {
    try {
      await dashboardFloat.open({ width: 620, height: 430 });
      setExpanded(false);
      void resize(COLLAPSED_W, COLLAPSED_H);
    } catch (e) {
      pushToast("error", String(e));
    }
  }

  async function openIsland() {
    try {
      await island.open();
      setExpanded(false);
      void resize(COLLAPSED_W, COLLAPSED_H);
    } catch (e) {
      pushToast("error", String(e));
    }
  }

  const cpu = m?.cpu.total ?? 0;

  if (!expanded) {
    return (
      <div
        data-tauri-drag-region
        onMouseEnter={expand}
        onClick={expand}
        className="flex h-screen w-screen cursor-pointer items-center gap-2.5 rounded-full border border-white/10 bg-black/90 px-4 text-white shadow-2xl"
      >
        <span className="relative flex h-2 w-2 shrink-0">
          <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-accent-2 opacity-60" />
          <span className="relative inline-flex h-2 w-2 rounded-full bg-accent-2" />
        </span>
        <span className="text-xs font-semibold tracking-wide">DeskPilot</span>
        <span className="font-mono text-[11px] text-white/60">
          CPU {cpu.toFixed(0)}%
        </span>
        <span className="ml-auto font-mono text-[12px] font-medium tabular-nums">
          {now.toLocaleTimeString("zh-CN", { hour12: false })}
        </span>
        <ChevronUp size={12} className="text-white/40" />
      </div>
    );
  }

  return (
    <div
      onMouseLeave={scheduleCollapse}
      className="flex h-screen w-screen flex-col overflow-hidden rounded-[26px] border border-white/10 bg-black/90 text-white shadow-2xl backdrop-blur-2xl"
    >
      {/* Header */}
      <header
        data-tauri-drag-region
        className="flex shrink-0 items-center gap-2 px-4 pb-2 pt-3 select-none"
      >
        <span className="flex h-6 w-6 items-center justify-center rounded-full bg-accent/25 text-accent">
          <Sparkles size={12} />
        </span>
        <span className="text-xs font-semibold">DeskPilot</span>
        <span className="font-mono text-[10px] text-white/50">
          {now.toLocaleDateString("zh-CN", { month: "long", day: "numeric", weekday: "short" })}
        </span>
        <div className="ml-auto flex items-center gap-1">
          <button
            onClick={() => void restore()}
            title="恢复主窗口"
            className="rounded-full p-1.5 text-white/60 hover:bg-white/10 hover:text-white"
          >
            <RotateCcw size={12} />
          </button>
          <button
            onClick={() => void dismiss()}
            title="关闭灵动岛（最小化后不再显示）"
            className="rounded-full p-1.5 text-white/60 hover:bg-danger/30 hover:text-red-200"
          >
            <X size={12} />
          </button>
        </div>
      </header>

      {/* Metrics */}
      <div className="min-h-0 flex-1 space-y-2 overflow-auto px-4">
        <div className="grid grid-cols-2 gap-2">
          <div className="rounded-xl border border-white/10 bg-white/[0.05] p-2">
            <div className="mb-0.5 flex items-center gap-1 text-[10px] text-white/50">
              <Gauge size={11} /> CPU
            </div>
            <Sparkline
              data={cpuHist}
              timestamps={ts}
              color={C_CPU}
              maxY={100}
              minMaxY={10}
              format={(v) => `${v.toFixed(0)}%`}
              height={82}
              label="CPU 使用率"
            />
          </div>
          <div className="rounded-xl border border-white/10 bg-white/[0.05] p-2">
            <div className="mb-0.5 flex items-center gap-1 text-[10px] text-white/50">
              <Clock size={11} /> 内存
            </div>
            <Sparkline
              data={memHist}
              timestamps={ts}
              color={C_MEM}
              maxY={100}
              minMaxY={10}
              format={(v) => `${v.toFixed(0)}%`}
              height={82}
              label="内存使用率"
            />
          </div>
        </div>

        <div className="flex items-center gap-3 rounded-xl border border-white/10 bg-white/[0.05] px-3 py-1.5 font-mono text-[11px]">
          <span style={{ color: C_RX }}>↓ {m ? fmtRate(m.net.rx_rate) : "--"}</span>
          <span style={{ color: C_TX }}>↑ {m ? fmtRate(m.net.tx_rate) : "--"}</span>
          <span className="ml-auto text-white/50">
            {m ? `${fmtBytes(m.mem.used)} / ${fmtBytes(m.mem.total)}` : ""}
          </span>
        </div>

        <div className="rounded-xl border border-white/10 bg-white/[0.05] p-2">
          <Sparkline
            data={rxHist}
            timestamps={ts}
            color={C_RX}
            minMaxY={1024}
            format={(v) => fmtRate(v)}
            height={72}
            label="网络下载速率"
          />
        </div>
      </div>

      {/* Actions */}
      <footer className="flex shrink-0 items-center gap-2 px-3 py-2.5">
        <button
          onClick={() => void restore()}
          className="flex flex-1 items-center justify-center gap-1.5 rounded-full bg-accent px-2 py-1.5 text-[11px] font-medium text-white hover:bg-accent/90"
        >
          <RotateCcw size={12} /> 恢复主窗口
        </button>
        <button
          onClick={() => void openFloat()}
          className="flex flex-1 items-center justify-center gap-1.5 rounded-full bg-white/10 px-2 py-1.5 text-[11px] hover:bg-white/15"
        >
          <Pin size={12} /> 悬浮仪表盘
        </button>
        <button
          onClick={() => void openIsland()}
          className="flex flex-1 items-center justify-center gap-1.5 rounded-full bg-white/10 px-2 py-1.5 text-[11px] hover:bg-white/15"
        >
          <FolderOpen size={12} /> 整理岛
        </button>
      </footer>
    </div>
  );
}
