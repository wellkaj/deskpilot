import { useVirtualizer } from "@tanstack/react-virtual";
import { AlertTriangle, Download, RefreshCw, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useApp } from "../../stores/app";
import { commands, type ProcessError, type ProcessInfo } from "../../lib/ipc";
import { fmtBytes } from "../../lib/format";

type SortKey = "name" | "pid" | "cpu" | "memory";
type SortDir = "asc" | "desc";

const ROW_H = 34;
const PROCESS_REFRESH_MS = 2000;

export function ProcessPage() {
  const processes = useApp((s) => s.processes);
  const refresh = useApp((s) => s.refreshProcesses);
  const pushToast = useApp((s) => s.pushToast);

  const [query, setQuery] = useState("");
  const [sortKey, setSortKey] = useState<SortKey>("memory");
  const [sortDir, setSortDir] = useState<SortDir>("desc");
  const [groupByApp, setGroupByApp] = useState(false);
  const [pendingKill, setPendingKill] = useState<ProcessInfo | null>(null);
  const [graceful, setGraceful] = useState(true);
  const [busy, setBusy] = useState(false);

  // Poll the backend while this page is mounted.
  useEffect(() => {
    void refresh();
    const t = window.setInterval(() => void refresh(), PROCESS_REFRESH_MS);
    return () => window.clearInterval(t);
  }, [refresh]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    let list = q
      ? processes.filter(
          (p) =>
            p.name.toLowerCase().includes(q) ||
            String(p.pid) === q ||
            (p.exe ?? "").toLowerCase().includes(q),
        )
      : processes.slice();
    const dir = sortDir === "asc" ? 1 : -1;
    list.sort((a, b) => {
      switch (sortKey) {
        case "name":
          return a.name.localeCompare(b.name) * dir;
        case "pid":
          return (a.pid - b.pid) * dir;
        case "cpu":
          return (a.cpu - b.cpu) * dir;
        case "memory":
          return (a.memory - b.memory) * dir;
      }
    });
    return list;
  }, [processes, query, sortKey, sortDir]);

  const grouped = useMemo(() => {
    if (!groupByApp) return null;
    const map = new Map<string, ProcessInfo[]>();
    for (const p of filtered) {
      const key = p.name.toLowerCase();
      const arr = map.get(key);
      if (arr) arr.push(p);
      else map.set(key, [p]);
    }
    return [...map.entries()].sort((a, b) => b[1].length - a[1].length);
  }, [filtered, groupByApp]);

  const totalMem = useMemo(
    () => processes.reduce((acc, p) => acc + p.memory, 0),
    [processes],
  );

  function toggleSort(key: SortKey) {
    if (key === sortKey) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(key);
      setSortDir(key === "name" || key === "pid" ? "asc" : "desc");
    }
  }

  async function doExport() {
    try {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const path = await save({
        defaultPath: `deskpilot-processes-${Date.now()}.csv`,
        filters: [{ name: "CSV", extensions: ["csv"] }],
      });
      if (!path) return;
      await commands.exportProcessesCsv(path);
      pushToast("success", "进程快照已导出");
    } catch (e) {
      pushToast("error", `导出失败: ${String(e)}`);
    }
  }

  async function confirmKill() {
    if (!pendingKill) return;
    setBusy(true);
    try {
      const outcome = await commands.killProcess(pendingKill.pid, graceful);
      pushToast(
        "success",
        outcome === "CloseRequested"
          ? `已向 ${pendingKill.name} 发送关闭请求`
          : `已结束 ${pendingKill.name} (PID ${pendingKill.pid})`,
      );
      setPendingKill(null);
      void refresh();
    } catch (e) {
      pushToast("error", describeKillError(e as ProcessError));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex h-full flex-col">
      {/* Toolbar */}
      <div className="flex items-center gap-2 border-b border-border px-4 py-3">
        <div className="relative flex-1 max-w-sm">
          <Search
            size={14}
            className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-muted"
          />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索进程名、PID 或路径…"
            className="w-full rounded-lg border border-border bg-panel py-1.5 pl-8 pr-7 text-sm outline-none placeholder:text-muted/70 focus:border-accent"
          />
          {query && (
            <button
              onClick={() => setQuery("")}
              className="absolute right-2 top-1/2 -translate-y-1/2 text-muted hover:text-fg"
            >
              <X size={13} />
            </button>
          )}
        </div>

        <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted select-none">
          <input
            type="checkbox"
            checked={groupByApp}
            onChange={(e) => setGroupByApp(e.target.checked)}
            className="accent-accent"
          />
          按应用分组
        </label>

        <div className="ml-auto flex items-center gap-2 text-xs text-muted">
          <span>
            {filtered.length} / {processes.length} 个进程 · 共占用{" "}
            {fmtBytes(totalMem)}
          </span>
          <button
            onClick={() => void refresh()}
            className="flex items-center gap-1 rounded-md border border-border px-2 py-1 hover:bg-panel-2 hover:text-fg"
          >
            <RefreshCw size={12} />
            刷新
          </button>
          <button
            onClick={() => void doExport()}
            className="flex items-center gap-1 rounded-md border border-border px-2 py-1 hover:bg-panel-2 hover:text-fg"
          >
            <Download size={12} />
            导出 CSV
          </button>
        </div>
      </div>

      {/* Header */}
      <div className="grid grid-cols-[minmax(180px,1.6fr)_90px_minmax(200px,2fr)_90px_110px_90px] items-center gap-2 border-b border-border bg-panel px-4 py-1.5 text-[11px] uppercase tracking-wide text-muted">
        <SortHeader label="名称" k="name" cur={sortKey} dir={sortDir} onSort={toggleSort} />
        <SortHeader label="PID" k="pid" cur={sortKey} dir={sortDir} onSort={toggleSort} />
        <span>路径</span>
        <SortHeader label="CPU %" k="cpu" cur={sortKey} dir={sortDir} onSort={toggleSort} />
        <SortHeader label="内存" k="memory" cur={sortKey} dir={sortDir} onSort={toggleSort} />
        <span className="text-right">操作</span>
      </div>

      {/* Body */}
      <div className="min-h-0 flex-1">
        {groupByApp && grouped ? (
          <GroupedList groups={grouped} onKill={setPendingKill} />
        ) : (
          <FlatList rows={filtered} onKill={setPendingKill} />
        )}
      </div>

      {/* Kill confirmation dialog */}
      {pendingKill && (
        <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/50 p-4">
          <div className="w-full max-w-md rounded-xl border border-border bg-panel p-4 shadow-2xl">
            <div className="flex items-start gap-3">
              <div
                className={`mt-0.5 rounded-full p-1.5 ${
                  pendingKill.warn ? "bg-warn/15 text-warn" : "bg-danger/15 text-danger"
                }`}
              >
                <AlertTriangle size={16} />
              </div>
              <div className="min-w-0 flex-1">
                <h3 className="text-sm font-semibold">
                  结束进程 {pendingKill.name}？
                </h3>
                <p className="mt-1 text-xs text-muted">
                  PID {pendingKill.pid} · CPU {pendingKill.cpu.toFixed(1)}% · 内存{" "}
                  {fmtBytes(pendingKill.memory)}
                </p>
                {pendingKill.warn && (
                  <p className="mt-2 rounded-md border border-warn/30 bg-warn/10 px-2 py-1.5 text-xs text-amber-200">
                    这是系统外壳相关进程，结束它可能导致任务栏或桌面短暂消失并自动重启。
                  </p>
                )}
                {pendingKill.exe && (
                  <p className="mt-2 truncate font-mono text-[11px] text-muted">
                    {pendingKill.exe}
                  </p>
                )}
                <label className="mt-3 flex items-start gap-2 text-xs">
                  <input
                    type="checkbox"
                    checked={graceful}
                    onChange={(e) => setGraceful(e.target.checked)}
                    className="mt-0.5 accent-accent"
                  />
                  <span>
                    优先温和关闭（向窗口发送关闭请求，让程序提示保存）
                    <span className="block text-muted">
                      取消勾选将直接强制结束，未保存的数据会丢失。
                    </span>
                  </span>
                </label>
              </div>
            </div>
            <div className="mt-4 flex justify-end gap-2">
              <button
                disabled={busy}
                onClick={() => setPendingKill(null)}
                className="rounded-lg border border-border px-3 py-1.5 text-xs hover:bg-panel-2"
              >
                取消
              </button>
              <button
                disabled={busy}
                onClick={() => void confirmKill()}
                className="rounded-lg bg-danger/90 px-3 py-1.5 text-xs font-medium text-white hover:bg-danger disabled:opacity-50"
              >
                {busy ? "处理中…" : graceful ? "发送关闭请求" : "强制结束"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function SortHeader({
  label,
  k,
  cur,
  dir,
  onSort,
}: {
  label: string;
  k: SortKey;
  cur: SortKey;
  dir: SortDir;
  onSort: (k: SortKey) => void;
}) {
  return (
    <button
      onClick={() => onSort(k)}
      className={`flex items-center gap-1 text-left hover:text-fg ${
        cur === k ? "text-fg" : ""
      }`}
    >
      {label}
      {cur === k && <span className="text-[9px]">{dir === "asc" ? "▲" : "▼"}</span>}
    </button>
  );
}

function FlatList({
  rows,
  onKill,
}: {
  rows: ProcessInfo[];
  onKill: (p: ProcessInfo) => void;
}) {
  const parentRef = useRef<HTMLDivElement>(null);
  const virt = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => ROW_H,
    overscan: 12,
  });

  return (
    <div ref={parentRef} className="h-full overflow-auto">
      <div style={{ height: virt.getTotalSize(), position: "relative" }}>
        {virt.getVirtualItems().map((vi) => {
          const p = rows[vi.index];
          return (
            <ProcessRow
              key={`${p.pid}-${p.name}`}
              p={p}
              style={{
                position: "absolute",
                top: 0,
                left: 0,
                width: "100%",
                height: ROW_H,
                transform: `translateY(${vi.start}px)`,
              }}
              onKill={onKill}
            />
          );
        })}
      </div>
    </div>
  );
}

function GroupedList({
  groups,
  onKill,
}: {
  groups: [string, ProcessInfo[]][];
  onKill: (p: ProcessInfo) => void;
}) {
  // Grouped view is small enough to render directly.
  return (
    <div className="h-full overflow-auto px-3 py-2">
      <div className="space-y-1.5">
        {groups.map(([name, items]) => (
          <details key={name} className="rounded-lg border border-border bg-panel">
            <summary className="flex cursor-pointer items-center gap-2 px-3 py-2 text-sm">
              <span className="font-medium">{items[0].name}</span>
              <span className="text-xs text-muted">
                {items.length} 个进程 · 内存{" "}
                {fmtBytes(items.reduce((a, p) => a + p.memory, 0))}
              </span>
            </summary>
            <div className="border-t border-border/70">
              {items.map((p) => (
                <ProcessRow
                  key={p.pid}
                  p={p}
                  style={{ height: ROW_H }}
                  onKill={onKill}
                />
              ))}
            </div>
          </details>
        ))}
      </div>
    </div>
  );
}

function ProcessRow({
  p,
  style,
  onKill,
}: {
  p: ProcessInfo;
  style: React.CSSProperties;
  onKill: (p: ProcessInfo) => void;
}) {
  return (
    <div
      style={style}
      className="grid grid-cols-[minmax(180px,1.6fr)_90px_minmax(200px,2fr)_90px_110px_90px] items-center gap-2 border-b border-border/40 px-4 text-xs hover:bg-panel-2/60"
    >
      <span className="flex min-w-0 items-center gap-1.5">
        <span className="truncate font-medium" title={p.name}>
          {p.name}
        </span>
        {p.protected && (
          <span
            title="系统关键进程，受保护"
            className="shrink-0 rounded bg-danger/15 px-1 py-px text-[10px] text-danger"
          >
            保护
          </span>
        )}
      </span>
      <span className="font-mono text-muted">{p.pid}</span>
      <span className="truncate font-mono text-[11px] text-muted" title={p.exe ?? ""}>
        {p.exe ?? "—"}
      </span>
      <span className="font-mono" style={{ color: p.cpu > 20 ? "#f59e0b" : undefined }}>
        {p.cpu.toFixed(1)}
      </span>
      <span className="font-mono">{fmtBytes(p.memory)}</span>
      <span className="text-right">
        <button
          disabled={p.protected}
          onClick={() => onKill(p)}
          title={p.protected ? "系统关键进程，禁止结束" : "结束进程"}
          className="rounded border border-border px-2 py-0.5 text-[11px] text-muted hover:border-danger/50 hover:text-danger disabled:cursor-not-allowed disabled:opacity-30 disabled:hover:border-border disabled:hover:text-muted"
        >
          结束
        </button>
      </span>
    </div>
  );
}

function describeKillError(e: ProcessError): string {
  switch (e.code) {
    case "NotFound":
      return "进程已经退出";
    case "Protected":
      return `拒绝结束受保护的进程${e.message ? `：${e.message}` : ""}`;
    case "SelfProcess":
      return "不能结束 DeskPilot 自身";
    case "AccessDenied":
      return "权限不足：请以管理员身份运行 DeskPilot 后再试";
    case "Failed":
      return `结束失败：${e.message}`;
  }
}
