import { Cpu, FolderOpen, Gauge, Minimize2, Pin, Sparkles } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useApp } from "../../stores/app";
import { Sparkline } from "../../components/Sparkline";
import { fmtBytes, fmtPercent, fmtRate } from "../../lib/format";
import { commands, dashboardFloat, island } from "../../lib/ipc";
import { C_CPU, C_MEM, C_RX, C_TX } from "./widgets";

/**
 * iOS Dynamic-Island style pill: collapsed to a compact capsule, expands on
 * hover/click into a live status panel. Rendered as an overlay in the main
 * window.
 */
export function DynamicIsland() {
  const m = useApp((s) => s.metrics);
  const cpuHist = useApp((s) => s.cpuHistory);
  const memHist = useApp((s) => s.memHistory);
  const rxHist = useApp((s) => s.rxHistory);
  const ts = useApp((s) => s.historyTs);
  const pushToast = useApp((s) => s.pushToast);

  const [expanded, setExpanded] = useState(false);
  const [pinnedOpen, setPinnedOpen] = useState(false);
  const [now, setNow] = useState(() => new Date());
  const collapseTimer = useRef<number | null>(null);

  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(t);
  }, []);

  function open() {
    if (collapseTimer.current) window.clearTimeout(collapseTimer.current);
    setExpanded(true);
  }

  function scheduleClose() {
    if (pinnedOpen) return;
    if (collapseTimer.current) window.clearTimeout(collapseTimer.current);
    collapseTimer.current = window.setTimeout(() => setExpanded(false), 350);
  }

  useEffect(() => {
    return () => {
      if (collapseTimer.current) window.clearTimeout(collapseTimer.current);
    };
  }, []);

  const cpu = m?.cpu.total ?? 0;
  const memPct = m?.mem.total ? (m.mem.used / m.mem.total) * 100 : 0;

  async function openFloat() {
    try {
      await dashboardFloat.open({ width: 620, height: 430 });
      setExpanded(false);
    } catch (e) {
      pushToast("error", `打开悬浮仪表盘失败: ${String(e)}`);
    }
  }

  async function openIsland() {
    try {
      await island.open();
      setExpanded(false);
    } catch (e) {
      pushToast("error", `打开桌面整理悬浮窗失败: ${String(e)}`);
    }
  }

  return (
    <div className="pointer-events-none fixed left-1/2 top-2 z-40 -translate-x-1/2">
      <div
        onMouseEnter={open}
        onMouseLeave={scheduleClose}
        onClick={() => {
          setPinnedOpen((v) => !v);
          setExpanded(true);
        }}
        className={`pointer-events-auto cursor-pointer overflow-hidden border border-white/10 bg-[#05070c]/90 text-fg shadow-2xl backdrop-blur-xl transition-all duration-300 ease-out ${
          expanded
            ? "w-[440px] rounded-[26px]"
            : "w-[240px] rounded-full hover:w-[260px]"
        }`}
      >
        {/* Collapsed capsule */}
        <div
          className={`flex items-center gap-2 px-3 transition-all duration-300 ${
            expanded ? "h-0 opacity-0" : "h-9 opacity-100"
          }`}
        >
          <span className="relative flex h-2 w-2">
            <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-accent-2 opacity-60" />
            <span className="relative inline-flex h-2 w-2 rounded-full bg-accent-2" />
          </span>
          <span className="text-[11px] font-medium">DeskPilot</span>
          <span className="ml-auto font-mono text-[11px] text-muted">
            CPU {cpu.toFixed(0)}%
          </span>
          <span className="font-mono text-[11px] text-muted">
            {now.toLocaleTimeString("zh-CN", { hour12: false, hour: "2-digit", minute: "2-digit" })}
          </span>
        </div>

        {/* Expanded panel */}
        <div
          className={`transition-all duration-300 ${
            expanded ? "max-h-[420px] opacity-100" : "max-h-0 opacity-0"
          }`}
        >
          <div className="flex items-center gap-2 px-4 pt-3">
            <span className="flex h-7 w-7 items-center justify-center rounded-full bg-accent/25 text-accent">
              <Sparkles size={14} />
            </span>
            <div className="leading-tight">
              <div className="text-xs font-semibold">DeskPilot</div>
              <div className="font-mono text-[10px] text-muted">
                {now.toLocaleTimeString("zh-CN", { hour12: false })}
              </div>
            </div>
            <div className="ml-auto flex items-center gap-1.5 font-mono text-[11px]">
              <span style={{ color: C_CPU }}>CPU {fmtPercent(cpu, 0)}</span>
              <span style={{ color: C_MEM }}>内存 {fmtPercent(memPct, 0)}</span>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2 px-4 pt-3">
            <div className="rounded-xl border border-white/10 bg-white/[0.04] p-2">
              <div className="mb-0.5 flex items-center gap-1 text-[10px] text-muted">
                <Cpu size={11} /> CPU
              </div>
              <Sparkline
                data={cpuHist}
                timestamps={ts}
                color={C_CPU}
                maxY={100}
                minMaxY={10}
                format={(v) => `${v.toFixed(0)}%`}
                height={84}
                label="CPU 使用率"
              />
            </div>
            <div className="rounded-xl border border-white/10 bg-white/[0.04] p-2">
              <div className="mb-0.5 flex items-center gap-1 text-[10px] text-muted">
                <Gauge size={11} /> 内存
              </div>
              <Sparkline
                data={memHist}
                timestamps={ts}
                color={C_MEM}
                maxY={100}
                minMaxY={10}
                format={(v) => `${v.toFixed(0)}%`}
                height={84}
                label="内存使用率"
              />
            </div>
          </div>

          <div className="flex items-center gap-3 px-4 pt-2 font-mono text-[11px]">
            <span style={{ color: C_RX }}>↓ {m ? fmtRate(m.net.rx_rate) : "--"}</span>
            <span style={{ color: C_TX }}>↑ {m ? fmtRate(m.net.tx_rate) : "--"}</span>
            <span className="ml-auto text-muted">
              {m ? `${fmtBytes(m.mem.used)} / ${fmtBytes(m.mem.total)}` : ""}
            </span>
          </div>
          <div className="px-4 pb-2">
            <Sparkline
              data={rxHist}
              timestamps={ts}
              color={C_RX}
              minMaxY={1024}
              format={(v) => fmtRate(v)}
              height={64}
              label="网络下载速率"
            />
          </div>

          <div className="flex items-center gap-2 border-t border-white/10 px-3 py-2.5">
            <button
              onClick={(e) => {
                e.stopPropagation();
                void openFloat();
              }}
              className="flex flex-1 items-center justify-center gap-1.5 rounded-full bg-accent/15 px-2 py-1.5 text-[11px] text-accent hover:bg-accent/25"
            >
              <Pin size={12} /> 悬浮仪表盘
            </button>
            <button
              onClick={(e) => {
                e.stopPropagation();
                void openIsland();
              }}
              className="flex flex-1 items-center justify-center gap-1.5 rounded-full bg-white/5 px-2 py-1.5 text-[11px] text-fg hover:bg-white/10"
            >
              <FolderOpen size={12} /> 桌面整理岛
            </button>
            <button
              onClick={(e) => {
                e.stopPropagation();
                void commands.hideToTray();
              }}
              className="flex items-center justify-center rounded-full bg-white/5 px-2.5 py-1.5 text-[11px] text-muted hover:bg-white/10 hover:text-fg"
              title="隐藏到托盘"
            >
              <Minimize2 size={12} />
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
