import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  FolderOpen,
  HardDrive,
  Search,
} from "lucide-react";
import { useCallback, useState } from "react";
import { useApp } from "../../stores/app";
import {
  cleanup as api,
  cleanupTrash,
  type DirEntry,
  type DuplicateGroup,
  type DuplicateReport,
  type LargeFile,
  type ScanReport,
} from "../../lib/ipc";
import { fmtBytes } from "../../lib/format";

type Tab = "large" | "dirs" | "dupes";

const PRESET_ROOTS = ["C:\\", "D:\\", "C:\\Users"];

export function CleanupPage() {
  const pushToast = useApp((s) => s.pushToast);
  const [root, setRoot] = useState("C:\\");
  const [tab, setTab] = useState<Tab>("large");
  const [report, setReport] = useState<ScanReport | null>(null);
  const [dupes, setDupes] = useState<DuplicateReport | null>(null);
  const [scanning, setScanning] = useState(false);
  const [dupScanning, setDupScanning] = useState(false);

  const errText = (e: unknown) => (typeof e === "string" ? e : String(e));

  const scan = useCallback(async () => {
    if (!root.trim()) {
      pushToast("info", "请输入要扫描的目录");
      return;
    }
    setScanning(true);
    try {
      const r = await api.scan(root, 50, 30);
      setReport(r);
      setDupes(null);
      pushToast(
        "success",
        `扫描完成：${r.scanned_files} 个文件，共 ${fmtBytes(r.scanned_bytes)}（${r.elapsed_ms} ms）`,
      );
    } catch (e) {
      pushToast("error", `扫描失败: ${errText(e)}`);
    } finally {
      setScanning(false);
    }
  }, [root, pushToast]);

  const scanDupes = useCallback(async () => {
    if (!root.trim()) {
      pushToast("info", "请输入要扫描的目录");
      return;
    }
    setDupScanning(true);
    try {
      const r = await api.findDuplicates(root);
      setDupes(r);
      pushToast(
        r.groups.length ? "info" : "success",
        r.groups.length
          ? `发现 ${r.groups.length} 组重复文件，可释放 ${fmtBytes(r.total_wasted)}`
          : "未发现重复文件",
      );
    } catch (e) {
      pushToast("error", `查重失败: ${errText(e)}`);
    } finally {
      setDupScanning(false);
    }
  }, [root, pushToast]);

  async function pickRoot() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const dir = await open({ directory: true, multiple: false });
    if (typeof dir === "string") setRoot(dir);
  }

  async function reveal(path: string) {
    try {
      await api.reveal(path);
    } catch (e) {
      pushToast("error", `打开位置失败: ${errText(e)}`);
    }
  }

  async function trash(paths: string[]) {
    if (!paths.length) return;
    try {
      const r = await cleanupTrash(paths);
      pushToast(
        r.failed ? "error" : "success",
        `已移入隔离区 ${r.moved} 个（释放 ${fmtBytes(r.freed_bytes)}）${r.failed ? `，失败 ${r.failed}` : ""}，可在「桌面整理 → 历史记录」撤销`,
      );
      if (tab === "large") void scan();
      else if (tab === "dupes") void scanDupes();
    } catch (e) {
      pushToast("error", `移入隔离区失败: ${errText(e)}`);
    }
  }

  return (
    <div className="flex h-full flex-col">
      <div className="border-b border-border px-4 py-3">
        <div className="flex flex-wrap items-center gap-2">
          <HardDrive size={18} className="text-accent" />
          <h1 className="text-sm font-semibold">空间清理</h1>
          <span className="text-[11px] text-muted">只读扫描 · 不会自动删除任何文件</span>
        </div>

        <div className="mt-3 flex flex-wrap items-center gap-2">
          <div className="flex min-w-[280px] flex-1 items-center gap-1.5">
            <input
              value={root}
              onChange={(e) => setRoot(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void scan();
              }}
              placeholder="要扫描的目录，例如 C:\\ 或 C:\\Users\\me\\Downloads"
              className="min-w-0 flex-1 rounded-lg border border-border bg-panel px-2.5 py-1.5 font-mono text-xs outline-none focus:border-accent"
            />
            <button
              onClick={() => void pickRoot()}
              className="flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs hover:bg-panel-2"
            >
              <FolderOpen size={13} /> 选择目录
            </button>
          </div>
          <button
            disabled={scanning}
            onClick={() => void scan()}
            className="flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent/90 disabled:opacity-50"
          >
            <Search size={13} className={scanning ? "animate-pulse" : ""} />
            {scanning ? "扫描中…" : "扫描"}
          </button>
          <button
            disabled={dupScanning}
            onClick={() => void scanDupes()}
            className="flex items-center gap-1.5 rounded-lg border border-accent/50 bg-accent/10 px-3 py-1.5 text-xs text-accent hover:bg-accent/20 disabled:opacity-50"
          >
            <Copy size={13} className={dupScanning ? "animate-pulse" : ""} />
            {dupScanning ? "查重中…" : "查找重复文件"}
          </button>
        </div>

        <div className="mt-2 flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
          <span>快捷：</span>
          {PRESET_ROOTS.map((p) => (
            <button
              key={p}
              onClick={() => setRoot(p)}
              className={`rounded-md border px-2 py-0.5 font-mono ${
                root === p
                  ? "border-accent/50 bg-accent/10 text-accent"
                  : "border-border hover:bg-panel-2"
              }`}
            >
              {p}
            </button>
          ))}
        </div>

        {report && (
          <div className="mt-3 flex flex-wrap gap-2 text-[11px] text-muted">
            <span className="rounded-md border border-border bg-panel px-2 py-1">
              文件 <b className="font-mono text-fg">{report.scanned_files}</b>
            </span>
            <span className="rounded-md border border-border bg-panel px-2 py-1">
              总计 <b className="font-mono text-fg">{fmtBytes(report.scanned_bytes)}</b>
            </span>
            <span className="rounded-md border border-border bg-panel px-2 py-1">
              耗时 <b className="font-mono text-fg">{report.elapsed_ms} ms</b>
            </span>
            <span
              className="max-w-[320px] truncate rounded-md border border-border bg-panel px-2 py-1 font-mono"
              title={report.root}
            >
              {report.root}
            </span>
            {report.truncated && (
              <span className="flex items-center gap-1 rounded-md border border-warn/30 bg-warn/10 px-2 py-1 text-warn">
                <AlertTriangle size={11} /> 文件数达到上限，结果可能不完整
              </span>
            )}
          </div>
        )}

        <div className="mt-3 flex gap-1">
          {(
            [
              ["large", "大文件排行", "large"],
              ["dirs", "目录占用", "dirs"],
              ["dupes", "重复文件", "dupes"],
            ] as [Tab, string, Tab][]
          ).map(([id, label]) => (
            <button
              key={id}
              onClick={() => setTab(id)}
              className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs ${
                tab === id
                  ? "bg-accent/15 text-fg"
                  : "text-muted hover:bg-panel-2 hover:text-fg"
              }`}
            >
              {label}
              {id === "large" && report && (
                <span className="rounded bg-panel-2 px-1 text-[10px]">
                  {report.large_files.length}
                </span>
              )}
              {id === "dirs" && report && (
                <span className="rounded bg-panel-2 px-1 text-[10px]">
                  {report.top_dirs.length}
                </span>
              )}
              {id === "dupes" && dupes && (
                <span className="rounded bg-panel-2 px-1 text-[10px]">
                  {dupes.groups.length}
                </span>
              )}
            </button>
          ))}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto">
        {tab === "large" && (
          <LargeFilesTab
            files={report?.large_files ?? []}
            onReveal={(p) => void reveal(p)}
            onTrash={(p) => void trash([p])}
          />
        )}
        {tab === "dirs" && (
          <DirsTab dirs={report?.top_dirs ?? []} onReveal={(p) => void reveal(p)} />
        )}
        {tab === "dupes" && (
          <DupesTab
            report={dupes}
            scanning={dupScanning}
            onReveal={(p) => void reveal(p)}
            onTrash={(paths) => void trash(paths)}
          />
        )}
      </div>
    </div>
  );
}

function EmptyHint({ text }: { text: string }) {
  return (
    <div className="flex h-full items-center justify-center p-8">
      <div className="text-center text-xs text-muted">{text}</div>
    </div>
  );
}

function LargeFilesTab({
  files,
  onReveal,
  onTrash,
}: {
  files: LargeFile[];
  onReveal: (p: string) => void;
  onTrash: (p: string) => void;
}) {
  if (!files.length) {
    return <EmptyHint text="点击「扫描」查看目录中最大的 50 个文件" />;
  }
  const max = files[0]?.size || 1;
  return (
    <div className="mx-auto max-w-5xl p-4">
      <div className="overflow-hidden rounded-xl border border-border bg-panel">
        <table className="w-full text-xs">
          <thead className="bg-panel-2 text-[11px] text-muted">
            <tr>
              <th className="w-10 px-2 py-2 text-left font-normal">#</th>
              <th className="px-2 py-2 text-left font-normal">文件</th>
              <th className="w-20 px-2 py-2 text-left font-normal">类型</th>
              <th className="w-48 px-2 py-2 text-left font-normal">大小</th>
              <th className="w-28 px-2 py-2 text-left font-normal">修改时间</th>
              <th className="w-20 px-2 py-2 text-right font-normal">操作</th>
            </tr>
          </thead>
          <tbody>
            {files.map((f, i) => (
              <tr key={f.path} className="border-t border-border/50 hover:bg-panel-2/50">
                <td className="px-2 py-1.5 font-mono text-muted">{i + 1}</td>
                <td className="max-w-[360px] px-2 py-1.5">
                  <div className="truncate font-medium" title={f.path}>
                    {f.name}
                  </div>
                  <div className="truncate font-mono text-[10px] text-muted" title={f.path}>
                    {f.path}
                  </div>
                </td>
                <td className="px-2 py-1.5 text-muted">{f.category}</td>
                <td className="px-2 py-1.5">
                  <div className="flex items-center gap-2">
                    <span className="w-16 text-right font-mono">{fmtBytes(f.size)}</span>
                    <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-panel-2">
                      <div
                        className="h-full rounded-full bg-accent"
                        style={{ width: `${Math.max(2, (f.size / max) * 100)}%` }}
                      />
                    </div>
                  </div>
                </td>
                <td className="px-2 py-1.5 font-mono text-[11px] text-muted">
                  {f.modified
                    ? new Date(f.modified * 1000).toLocaleDateString("zh-CN")
                    : "-"}
                </td>
                <td className="px-2 py-1.5 text-right">
                  <div className="flex justify-end gap-1">
                    <button
                      onClick={() => onReveal(f.path)}
                      className="rounded border border-border px-2 py-0.5 text-[11px] text-muted hover:border-accent/50 hover:text-accent"
                    >
                      打开位置
                    </button>
                    <button
                      onClick={() => onTrash(f.path)}
                      className="rounded border border-border px-2 py-0.5 text-[11px] text-muted hover:border-danger/50 hover:text-danger"
                      title="移入隔离区，可在历史记录撤销"
                    >
                      隔离
                    </button>
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="mt-2 text-[11px] text-muted">
        提示：点击「打开位置」会在资源管理器中选中该文件，删除操作由你自行决定，DeskPilot 不会自动删除。
      </p>
    </div>
  );
}

function DirsTab({
  dirs,
  onReveal,
}: {
  dirs: DirEntry[];
  onReveal: (p: string) => void;
}) {
  if (!dirs.length) {
    return <EmptyHint text="点击「扫描」查看顶层目录/文件的占用排行" />;
  }
  const max = dirs[0]?.size || 1;
  return (
    <div className="mx-auto max-w-4xl space-y-2 p-4">
      {dirs.map((d) => (
        <div
          key={d.path}
          className="rounded-xl border border-border bg-panel px-3 py-2.5"
        >
          <div className="flex items-center gap-2 text-xs">
            <span className="truncate font-medium" title={d.path}>
              {d.name}
              {!d.is_file && "/"}
            </span>
            <span className="text-[11px] text-muted">
              {d.is_file ? "文件" : `${d.files} 个文件`}
            </span>
            <span className="ml-auto font-mono">{fmtBytes(d.size)}</span>
            <button
              onClick={() => onReveal(d.path)}
              className="rounded border border-border px-2 py-0.5 text-[11px] text-muted hover:border-accent/50 hover:text-accent"
            >
              打开位置
            </button>
          </div>
          <div className="mt-1.5 h-2 overflow-hidden rounded-full bg-panel-2">
            <div
              className="h-full rounded-full bg-accent"
              style={{ width: `${Math.max(1.5, (d.size / max) * 100)}%` }}
            />
          </div>
          <div className="mt-1 truncate font-mono text-[10px] text-muted" title={d.path}>
            {d.path}
          </div>
        </div>
      ))}
    </div>
  );
}

function DupesTab({
  report,
  scanning,
  onReveal,
  onTrash,
}: {
  report: DuplicateReport | null;
  scanning: boolean;
  onReveal: (p: string) => void;
  onTrash: (paths: string[]) => void;
}) {
  if (!report) {
    return (
      <EmptyHint
        text={
          scanning
            ? "正在按 大小 → SHA-256 两阶段查找重复文件…"
            : "点击上方「查找重复文件」，按内容哈希精确查找（仅列出，不自动删除）"
        }
      />
    );
  }
  if (!report.groups.length) {
    return <EmptyHint text={`在 ${report.root} 下未发现重复文件`} />;
  }
  return (
    <div className="mx-auto max-w-4xl space-y-2 p-4">
      <div className="flex flex-wrap items-center gap-2 rounded-xl border border-warn/30 bg-warn/10 px-3 py-2 text-xs text-amber-200">
        <AlertTriangle size={13} />
        共 {report.groups.length} 组重复，占用 {fmtBytes(report.total_wasted)}；建议每组保留一份，其余自行清理。
      </div>
      {report.groups.map((g) => (
        <DupGroup key={`${g.hash}-${g.keep}`} g={g} onReveal={onReveal} onTrash={onTrash} />
      ))}
    </div>
  );
}

function DupGroup({
  g,
  onReveal,
  onTrash,
}: {
  g: DuplicateGroup;
  onReveal: (p: string) => void;
  onTrash: (paths: string[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div className="rounded-xl border border-border bg-panel">
      <button
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center gap-2 px-3 py-2 text-left text-xs"
      >
        <Chevron size={13} className="text-muted" />
        <CheckCircle2 size={13} className="text-accent-2" />
        <span className="font-mono font-medium">{fmtBytes(g.size)}</span>
        <span className="text-muted">× {g.copies.length + 1} 份</span>
        <span className="ml-auto font-mono text-[11px] text-warn">
          可释放 {fmtBytes(g.wasted_bytes)}
        </span>
      </button>
      {open && (
        <div className="border-t border-border/60 px-3 py-2 text-[11px]">
          <div className="mb-2 flex justify-end">
            <button
              onClick={() => onTrash(g.copies)}
              className="rounded border border-danger/40 bg-danger/10 px-2 py-1 text-[11px] text-danger hover:bg-danger/20"
              title="把该组所有副本移入隔离区，可在历史记录撤销"
            >
              副本移入隔离区（{g.copies.length} 个，释放 {fmtBytes(g.wasted_bytes)}）
            </button>
          </div>
          <div className="flex items-center gap-2">
            <span className="rounded bg-accent-2/15 px-1.5 py-0.5 text-accent-2">保留</span>
            <span className="min-w-0 flex-1 truncate font-mono" title={g.keep}>
              {g.keep}
            </span>
            <button
              onClick={() => onReveal(g.keep)}
              className="rounded border border-border px-2 py-0.5 text-muted hover:text-accent"
            >
              打开位置
            </button>
          </div>
          {g.copies.map((c) => (
            <div key={c} className="mt-1.5 flex items-center gap-2">
              <span className="rounded bg-warn/15 px-1.5 py-0.5 text-warn">副本</span>
              <span className="min-w-0 flex-1 truncate font-mono" title={c}>
                {c}
              </span>
              <button
                onClick={() => onReveal(c)}
                className="rounded border border-border px-2 py-0.5 text-muted hover:text-accent"
              >
                打开位置
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
