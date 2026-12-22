import { Cpu, MemoryStick, HardDrive, Network, Activity, Info, Clock } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useApp } from "../../stores/app";
import { Sparkline } from "../../components/Sparkline";
import { fmtBytes, fmtPercent, fmtRate } from "../../lib/format";

const C_CPU = "#4f8cff";
const C_MEM = "#a78bfa";
const C_RX = "#34d399";
const C_TX = "#f59e0b";

function Card({
  title,
  icon: Icon,
  right,
  children,
  className = "",
}: {
  title: string;
  icon: typeof Cpu;
  right?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <section
      className={`flex h-full flex-col overflow-hidden rounded-xl border border-border bg-panel ${className}`}
    >
      <header className="flex items-center justify-between border-b border-border/70 px-3 py-2">
        <div className="flex items-center gap-2 text-xs font-medium tracking-wide text-muted">
          <Icon size={14} />
          {title}
        </div>
        {right}
      </header>
      <div className="min-h-0 flex-1 p-3">{children}</div>
    </section>
  );
}

export function DashboardPage() {
  return (
    <div className="mx-auto flex max-w-[1200px] flex-col gap-3 p-4">
      <div className="grid grid-cols-2 gap-3">
        <CpuCard />
        <MemCard />
      </div>
      <div className="grid grid-cols-2 gap-3">
        <NetCard />
        <DiskCard />
      </div>
      <div className="grid grid-cols-2 gap-3">
        <SysInfoCard />
        <ClockCard />
      </div>
    </div>
  );
}

function CpuCard() {
  const m = useApp((s) => s.metrics);
  const hist = useApp((s) => s.cpuHistory);
  const pct = m?.cpu.total ?? 0;
  return (
    <Card
      title="CPU"
      icon={Cpu}
      right={<span className="text-[11px] text-muted">{m?.cpu.cores ?? "-"} 逻辑核心</span>}
    >
      <div className="flex items-baseline gap-2">
        <span className="font-mono text-2xl font-semibold" style={{ color: C_CPU }}>
          {m ? fmtPercent(pct, 1) : "--"}
        </span>
        <span className="truncate text-xs text-muted">{m?.cpu.brand ?? ""}</span>
      </div>
      <div className="mt-2">
        <Sparkline
          data={hist}
          color={C_CPU}
          maxY={100}
          minMaxY={10}
          format={(v) => `${v.toFixed(0)}%`}
          label="CPU 使用率"
        />
      </div>
      {m && m.cpu.per_core.length > 0 && (
        <div className="mt-1 flex flex-wrap gap-1">
          {m.cpu.per_core.map((v, i) => (
            <div
              key={i}
              title={`核心 ${i}: ${v.toFixed(0)}%`}
              className="h-1.5 w-5 overflow-hidden rounded-sm bg-panel-2"
            >
              <div
                className="h-full bg-accent"
                style={{ width: `${Math.min(100, Math.max(0, v))}%` }}
              />
            </div>
          ))}
        </div>
      )}
    </Card>
  );
}

function MemCard() {
  const m = useApp((s) => s.metrics);
  const hist = useApp((s) => s.memHistory);
  const used = m?.mem.used ?? 0;
  const total = m?.mem.total ?? 0;
  const pct = total ? (used / total) * 100 : 0;
  return (
    <Card
      title="内存"
      icon={MemoryStick}
      right={
        <span className="font-mono text-[11px] text-muted">
          {m ? `${fmtBytes(used)} / ${fmtBytes(total)}` : "--"}
        </span>
      }
    >
      <div className="flex items-baseline gap-2">
        <span className="font-mono text-2xl font-semibold" style={{ color: C_MEM }}>
          {m ? fmtPercent(pct, 1) : "--"}
        </span>
        {m && m.mem.swap_total > 0 && (
          <span className="text-xs text-muted">
            虚拟内存 {fmtBytes(m.mem.swap_used)} / {fmtBytes(m.mem.swap_total)}
          </span>
        )}
      </div>
      <div className="mt-2">
        <Sparkline
          data={hist}
          color={C_MEM}
          maxY={100}
          minMaxY={10}
          format={(v) => `${v.toFixed(0)}%`}
          label="内存使用率"
        />
      </div>
    </Card>
  );
}

function NetCard() {
  const m = useApp((s) => s.metrics);
  const rx = useApp((s) => s.rxHistory);
  const tx = useApp((s) => s.txHistory);
  const peak = useMemo(
    () => Math.max(1, ...rx.slice(-60), ...tx.slice(-60)),
    [rx, tx],
  );
  return (
    <Card
      title="网络"
      icon={Network}
      right={
        <div className="flex gap-3 font-mono text-[11px]">
          <span style={{ color: C_RX }}>↓ {m ? fmtRate(m.net.rx_rate) : "--"}</span>
          <span style={{ color: C_TX }}>↑ {m ? fmtRate(m.net.tx_rate) : "--"}</span>
        </div>
      }
    >
      <Sparkline
        data={rx}
        color={C_RX}
        minMaxY={peak}
        format={(v) => fmtRate(v)}
        label="网络下载速率"
        height={150}
      />
      <div className="mt-1 text-[11px] text-muted">
        累计 ↓ {m ? fmtBytes(m.net.rx_total) : "--"} · ↑{" "}
        {m ? fmtBytes(m.net.tx_total) : "--"}
      </div>
    </Card>
  );
}

function DiskCard() {
  const m = useApp((s) => s.metrics);
  const disks = m?.disks ?? [];
  return (
    <Card title="磁盘" icon={HardDrive}>
      {disks.length === 0 && (
        <div className="text-xs text-muted">暂无磁盘数据</div>
      )}
      <div className="space-y-2.5">
        {disks.map((d) => {
          const pct = d.total ? (d.used / d.total) * 100 : 0;
          return (
            <div key={d.mount}>
              <div className="mb-1 flex items-center justify-between text-xs">
                <span className="flex items-center gap-2">
                  <span className="font-mono">{d.mount}</span>
                  <span className="text-muted">
                    {d.name} · {d.fs}
                  </span>
                </span>
                <span className="font-mono text-muted">
                  {fmtBytes(d.used)} / {fmtBytes(d.total)}
                </span>
              </div>
              <div className="h-2 overflow-hidden rounded-full bg-panel-2">
                <div
                  className="h-full rounded-full transition-all"
                  style={{
                    width: `${Math.min(100, pct)}%`,
                    background: pct > 90 ? "#ef4444" : pct > 75 ? "#f59e0b" : C_CPU,
                  }}
                />
              </div>
            </div>
          );
        })}
      </div>
    </Card>
  );
}

function SysInfoCard() {
  const info = useApp((s) => s.sysInfo);
  if (!info) {
    return (
      <Card title="系统信息" icon={Info}>
        <div className="text-xs text-muted">加载中…</div>
      </Card>
    );
  }
  return (
    <Card title="系统信息" icon={Info}>
      <dl className="grid grid-cols-[80px_1fr] gap-x-2 gap-y-1.5 text-xs">
        <dt className="text-muted">主机名</dt>
        <dd className="truncate font-mono">{info.hostname}</dd>
        <dt className="text-muted">系统</dt>
        <dd className="truncate">{info.os_name} {info.os_version}</dd>
        <dt className="text-muted">内核</dt>
        <dd className="font-mono">{info.kernel}</dd>
        <dt className="text-muted">处理器</dt>
        <dd className="truncate">{info.cpu_brand}</dd>
        <dt className="text-muted">核心数</dt>
        <dd className="font-mono">{info.logical_cores}</dd>
        <dt className="text-muted">总内存</dt>
        <dd className="font-mono">{fmtBytes(info.total_memory)}</dd>
      </dl>
    </Card>
  );
}

function ClockCard() {
  const [now, setNow] = useState(() => new Date());
  const uptime = useApp((s) => s.metrics?.ts ?? 0);
  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(t);
  }, []);
  void uptime;
  return (
    <Card title="时钟" icon={Clock} right={<Activity size={12} className="text-accent-2" />}>
      <div className="flex h-full flex-col items-center justify-center">
        <div className="font-mono text-4xl font-semibold tracking-wider">
          {now.toLocaleTimeString("zh-CN", { hour12: false })}
        </div>
        <div className="mt-2 text-xs text-muted">
          {now.toLocaleDateString("zh-CN", {
            year: "numeric",
            month: "long",
            day: "numeric",
            weekday: "long",
          })}
        </div>
      </div>
    </Card>
  );
}
