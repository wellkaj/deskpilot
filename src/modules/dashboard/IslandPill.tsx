import { ChevronUp, FolderOpen, Pin, RotateCcw, Sparkles, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useApp } from "../../stores/app";
import { Sparkline } from "../../components/Sparkline";
import { fmtBytes, fmtPercent, fmtRate } from "../../lib/format";
import { commands, dashboardFloat, island, islandPill } from "../../lib/ipc";
import { C_CPU, C_MEM, C_RX, C_TX } from "./widgets";

const COLLAPSED_W = 340;
const COLLAPSED_H = 44;
const EXPANDED_W = 360;
const EXPANDED_H = 500;

/**
 * Floating "dynamic island" pill pinned to the top-right corner. It is shown
 * whenever the main window is closed (hidden to tray) or minimized, and hides
 * itself as soon as the main window is back. Hover/click expands it into a
 * status panel with CPU / memory / network details.
 */
export function IslandPill() {
  const m = useApp((s) => s.metrics);
  const cpuHist = useApp((s) => s.cpuHistory);
  const memHist = useApp((s) => s.memHistory);
  const rxHist = useApp((s) => s.rxHistory);
  const txHist = useApp((s) => s.txHistory);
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
    // Rust keeps the pill anchored to the top-right corner.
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
    }, 450);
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
  const memPct = m?.mem.total ? (m.mem.used / m.mem.total) * 100 : 0;
  const rxRate = m?.net.rx_rate ?? 0;
  const txRate = m?.net.tx_rate ?? 0;

  if (!expanded) {
    return (
      <div
        data-tauri-drag-region
        onMouseEnter={expand}
        onClick={expand}
        className="flex h-screen w-screen cursor-pointer items-center gap-2 rounded-full border border-white/10 bg-black/90 px-3.5 text-white shadow-2xl"
      >
        <span className="relative flex h-2 w-2 shrink-0">
          <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-accent-2 opacity-60" />
          <span className="relative inline-flex h-2 w-2 rounded-full bg-accent-2" />
        </span>
        <span className="font-mono text-[11px] tabular-nums text-white/85">
          CPU {cpu.toFixed(0)}%
        </span>
        <span className="font-mono text-[11px] tabular-nums text-white/85">
          内存 {memPct.toFixed(0)}%
        </span>
        <span className="ml-auto font-mono text-[12px] font-medium tabular-nums">
          {now.toLocaleTimeString("zh-CN", { hour12: false, hour: "2-digit", minute: "2-digit" })}
        </span>
        <ChevronUp size={12} className="text-white/40" />
      </div>
    );
  }

  return (
    <div
      onMouseLeave={scheduleCollapse}
      className="flex h-screen w-screen flex-col overflow-hidden rounded-[22px] border border-white/10 bg-black/92 text-white shadow-2xl backdrop-blur-2xl"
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
            title="关闭灵动岛（主窗口恢复前不再显示）"
            className="rounded-full p-1.5 text-white/60 hover:bg-danger/30 hover:text-red-200"
          >
            <X size={12} />
          </button>
        </div>
      </header>

      {/* Metrics */}
      <div className="min-h-0 flex-1 space-y-2 overflow-auto px-3.5">
        {/* CPU */}
        <div className="rounded-xl border border-white/10 bg-white/[0.05] p-2.5">
          <div className="mb-1 flex items-center justify-between">
            <span className="text-[10px] text-white/50">CPU</span>
            <span className="font-mono text-sm font-semibold" style={{ color: C_CPU }}>
              {m ? fmtPercent(cpu, 1) : "--"}
            </span>
          </div>
          <Sparkline
            data={cpuHist}
            timestamps={ts}
            color={C_CPU}
            maxY={100}
            minMaxY={10}
            format={(v) => `${v.toFixed(0)}%`}
            height={74}
            label="CPU 使用率"
          />
          {m && (
            <div className="mt-1 flex items-center justify-between font-mono text-[10px] text-white/45">
              <span>{m.cpu.cores} 核心</span>
              <span className="truncate max-w-[210px]" title={m.cpu.brand}>
                {m.cpu.brand}
              </span>
            </div>
          )}
        </div>

        {/* Memory */}
        <div className="rounded-xl border border-white/10 bg-white/[0.05] p-2.5">
          <div className="mb-1 flex items-center justify-between">
            <span className="text-[10px] text-white/50">内存</span>
            <span className="font-mono text-sm font-semibold" style={{ color: C_MEM }}>
              {m ? fmtPercent(memPct, 1) : "--"}
            </span>
          </div>
          <Sparkline
            data={memHist}
            timestamps={ts}
            color={C_MEM}
            maxY={100}
            minMaxY={10}
            format={(v) => `${v.toFixed(0)}%`}
            height={62}
            label="内存使用率"
          />
          {m && (
            <div className="mt-1 space-y-1">
              <div className="h-1.5 overflow-hidden rounded-full bg-white/10">
                <div
                  className="h-full rounded-full"
                  style={{ width: `${Math.min(100, memPct)}%`, background: C_MEM }}
                />
              </div>
              <div className="flex items-center justify-between font-mono text-[10px] text-white/50">
                <span>
                  已用 {fmtBytes(m.mem.used)} / 共 {fmtBytes(m.mem.total)}
                </span>
                <span>可用 {fmtBytes(Math.max(0, m.mem.total - m.mem.used))}</span>
              </div>
              {m.mem.swap_total > 0 && (
                <div className="flex items-center justify-between font-mono text-[10px] text-white/40">
                  <span>
                    虚拟内存 {fmtBytes(m.mem.swap_used)} / {fmtBytes(m.mem.swap_total)}
                  </span>
                  <span>
                    {fmtPercent(
                      m.mem.swap_total ? (m.mem.swap_used / m.mem.swap_total) * 100 : 0,
                      0,
                    )}
                  </span>
                </div>
              )}
            </div>
          )}
        </div>

        {/* Network */}
        <div className="rounded-xl border border-white/10 bg-white/[0.05] p-2.5">
          <div className="mb-1 flex items-center justify-between">
            <span className="text-[10px] text-white/50">网络</span>
            <div className="flex gap-2.5 font-mono text-[11px]">
              <span style={{ color: C_RX }}>↓ {m ? fmtRate(rxRate) : "--"}</span>
              <span style={{ color: C_TX }}>↑ {m ? fmtRate(txRate) : "--"}</span>
            </div>
          </div>
          <Sparkline
            data={rxHist}
            timestamps={ts}
            color={C_RX}
            minMaxY={1024}
            format={(v) => fmtRate(v)}
            height={56}
            label="网络下载速率"
          />
          <div className="mt-1">
            <Sparkline
              data={txHist}
              timestamps={ts}
              color={C_TX}
              minMaxY={1024}
              format={(v) => fmtRate(v)}
              height={56}
              label="网络上传速率"
            />
          </div>
          {m && (
            <div className="mt-1 flex items-center justify-between font-mono text-[10px] text-white/50">
              <span>累计下载 {fmtBytes(m.net.rx_total)}</span>
              <span>累计上传 {fmtBytes(m.net.tx_total)}</span>
            </div>
          )}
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
