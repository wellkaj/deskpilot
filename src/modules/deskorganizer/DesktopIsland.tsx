import {
  Archive,
  ChevronDown,
  ChevronUp,
  Code,
  FileText,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Layers,
  Music,
  Package,
  Palette,
  Pin,
  PinOff,
  Sparkles,
  Table2,
  Trash2,
  Type,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { useApp } from "../../stores/app";
import {
  island as api,
  type CategoryGroup,
  type ClassifyPreview,
  type ScanFile,
} from "../../lib/ipc";
import { fmtBytes } from "../../lib/format";

const CATEGORY_ICON: Record<string, typeof ImageIcon> = {
  images: ImageIcon,
  documents: FileText,
  spreadsheets: Table2,
  presentations: FileText,
  videos: Film,
  audio: Music,
  archives: Archive,
  installers: Package,
  code: Code,
  fonts: Type,
  design: Palette,
  other: FolderOpen,
};

const PAGE_SIZE = 6;

export function DesktopIsland() {
  const pushToast = useApp((s) => s.pushToast);
  const [preview, setPreview] = useState<ClassifyPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [onTop, setOnTop] = useState(true);
  const [dropOver, setDropOver] = useState(false);
  const [page, setPage] = useState(0);
  const [removed, setRemoved] = useState<Set<string>>(new Set());
  const [lastResult, setLastResult] = useState<string | null>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);

  const errText = (e: unknown) => (typeof e === "string" ? e : String(e));

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const p = await api.classifyPreview();
      setPreview(p);
      setRemoved(new Set());
      setPage(0);
    } catch (e) {
      pushToast("error", `读取桌面失败: ${errText(e)}`);
    } finally {
      setLoading(false);
    }
  }, [pushToast]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // If the main window executes an organizer batch, refresh the island so
  // moved files disappear from the category cards.
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    listen("organizer:changed", () => void refresh()).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [refresh]);

  // Drag & drop: files dragged from Explorer are dropped into the matching
  // category folder (journaled, undoable).
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          const t = event.payload.type;
          if (t === "over" || t === "enter") {
            setDropOver(true);
          } else if (t === "leave") {
            setDropOver(false);
          } else if (t === "drop") {
            setDropOver(false);
            const paths = event.payload.paths;
            if (!paths.length) return;
            setBusy("import");
            void api
              .importPaths(paths)
              .then((r) => {
                setLastResult(`已整理 ${r.moved} 个文件到分类文件夹（可在历史记录撤销）`);
                pushToast("success", `已整理 ${r.moved} 个文件`);
                void refresh();
              })
              .catch((e) => pushToast("error", `整理失败: ${errText(e)}`))
              .finally(() => setBusy(null));
          }
        }),
      )
      .then((u) => {
        if (disposed) u();
        else unlisten = u;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [pushToast, refresh]);

  // Visible groups: hide categories the user removed from this session and
  // skip empty ones.
  const groups: CategoryGroup[] = useMemo(() => {
    if (!preview) return [];
    return preview.groups
      .map((g) => ({
        ...g,
        files: g.files.filter((f) => !removed.has(f.path)),
      }))
      .filter((g) => g.files.length > 0);
  }, [preview, removed]);

  const pageCount = Math.max(1, Math.ceil(groups.length / PAGE_SIZE));
  const safePage = Math.min(page, pageCount - 1);
  const visible = groups.slice(safePage * PAGE_SIZE, safePage * PAGE_SIZE + PAGE_SIZE);

  useEffect(() => {
    setPage((p) => Math.min(p, pageCount - 1));
  }, [pageCount]);

  function scrollByPage(delta: number) {
    const next = Math.min(pageCount - 1, Math.max(0, safePage + delta));
    setPage(next);
  }

  async function classifyAll() {
    if (!preview || preview.to_move === 0) {
      pushToast("info", "没有需要整理的文件");
      return;
    }
    setBusy("classify");
    try {
      const skip = [...removed];
      const res = await api.classifyExecute(skip);
      setLastResult(`已移动 ${res.moved} 个文件到分类文件夹${res.failed ? `，失败 ${res.failed}` : ""}`);
      pushToast(
        res.failed ? "error" : "success",
        `整理完成：移动 ${res.moved} 个文件${res.failed ? `，失败 ${res.failed}` : ""}`,
      );
      await refresh();
    } catch (e) {
      pushToast("error", `整理失败: ${errText(e)}`);
    } finally {
      setBusy(null);
    }
  }

  async function trashOne(f: ScanFile) {
    setBusy(`trash:${f.path}`);
    try {
      await api.classifyExecute([f.path]);
      await refresh();
      pushToast("success", `已移入隔离区：${f.name}`);
    } catch (e) {
      pushToast("error", `移动失败: ${errText(e)}`);
    } finally {
      setBusy(null);
    }
  }

  async function close() {
    try {
      await api.close();
    } catch {
      await getCurrentWindow().close().catch(() => {});
    }
  }

  async function toggleTop() {
    const next = !onTop;
    setOnTop(next);
    try {
      await api.setOnTop(next);
    } catch {
      /* ignore */
    }
  }

  return (
    <div
      className="relative flex h-screen w-screen flex-col overflow-hidden rounded-[28px] border border-white/15 bg-[#0b0e14]/80 text-fg shadow-2xl backdrop-blur-xl"
      onWheel={(e) => {
        // Vertical wheel over the pager flips pages.
        if (Math.abs(e.deltaY) < 8) return;
        scrollByPage(e.deltaY > 0 ? 1 : -1);
      }}
    >
      {dropOver && (
        <div className="pointer-events-none absolute inset-0 z-30 flex items-center justify-center rounded-[28px] border-2 border-dashed border-accent bg-accent/15">
          <div className="text-center">
            <Package size={30} className="mx-auto mb-1 text-accent" />
            <div className="text-sm font-medium">松开，按分类整理</div>
            <div className="mt-0.5 text-[11px] text-muted">文件会移动到桌面分类文件夹</div>
          </div>
        </div>
      )}

      {/* Header (drag region) */}
      <header
        data-tauri-drag-region
        className="flex shrink-0 items-center gap-2 px-4 pb-2 pt-3 select-none"
      >
        <div className="flex h-7 w-7 items-center justify-center rounded-full bg-accent/25 text-accent">
          <Sparkles size={14} />
        </div>
        <div className="leading-tight">
          <div className="text-xs font-semibold">桌面整理</div>
          <div className="text-[10px] text-muted">
            {preview ? `${preview.scanned} 个文件 · 可整理 ${preview.to_move}` : "读取中…"}
          </div>
        </div>
        <div className="ml-auto flex items-center gap-1">
          <button
            onClick={() => void toggleTop()}
            title={onTop ? "已置顶（点击取消）" : "置顶"}
            className={`rounded-full p-1.5 hover:bg-white/10 ${onTop ? "text-accent" : "text-muted"}`}
          >
            {onTop ? <Pin size={13} /> : <PinOff size={13} />}
          </button>
          <button
            onClick={() => void refresh()}
            title="刷新"
            className="rounded-full p-1.5 text-muted hover:bg-white/10"
          >
            <Layers size={13} className={loading ? "animate-pulse" : ""} />
          </button>
          <button
            onClick={() => void close()}
            title="关闭"
            className="rounded-full p-1.5 text-muted hover:bg-danger/30 hover:text-red-200"
          >
            <X size={13} />
          </button>
        </div>
      </header>

      {/* Paged category cards */}
      <div ref={scrollerRef} className="min-h-0 flex-1 px-3 py-1">
        {loading && !preview ? (
          <div className="flex h-full items-center justify-center text-xs text-muted">读取中…</div>
        ) : groups.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs text-muted">
            <FolderOpen size={30} className="opacity-50" />
            桌面已整理完毕
            <span className="text-[11px] opacity-70">把文件拖到这里，会自动移入对应分类文件夹</span>
          </div>
        ) : (
          <div className="grid h-full grid-cols-2 gap-2.5 content-start">
            {visible.map((g) => (
              <CategoryCard
                key={g.id}
                group={g}
                busy={busy}
                onRemove={(f) =>
                  setRemoved((prev) => new Set([...prev, f.path]))
                }
                onTrash={(f) => void trashOne(f)}
                onOpen={(f) => void api.openPath(f.path).catch(() => {})}
                onReveal={(f) => void api.revealPath(f.path).catch(() => {})}
              />
            ))}
          </div>
        )}
      </div>

      {/* Pager controls */}
      {groups.length > PAGE_SIZE && (
        <div className="flex shrink-0 items-center justify-center gap-2 pb-1 text-[11px] text-muted">
          <button
            disabled={safePage === 0}
            onClick={() => scrollByPage(-1)}
            className="rounded-full p-1 hover:bg-white/10 disabled:opacity-30"
          >
            <ChevronUp size={14} />
          </button>
          <div className="flex gap-1">
            {Array.from({ length: pageCount }).map((_, i) => (
              <button
                key={i}
                onClick={() => setPage(i)}
                className={`h-1.5 w-1.5 rounded-full ${
                  i === safePage ? "bg-accent" : "bg-white/20"
                }`}
                aria-label={`第 ${i + 1} 页`}
              />
            ))}
          </div>
          <button
            disabled={safePage >= pageCount - 1}
            onClick={() => scrollByPage(1)}
            className="rounded-full p-1 hover:bg-white/10 disabled:opacity-30"
          >
            <ChevronDown size={14} />
          </button>
          <span className="ml-1 font-mono">
            {safePage + 1}/{pageCount}
          </span>
        </div>
      )}

      {/* Footer */}
      <footer className="flex shrink-0 items-center gap-2 px-3 pb-3 pt-1">
        <span className="truncate text-[10px] text-muted" title={lastResult ?? ""}>
          {lastResult ?? "滚轮/箭头翻页 · 拖入文件自动归类"}
        </span>
        <button
          disabled={busy !== null || !preview || preview.to_move === 0}
          onClick={() => void classifyAll()}
          className="ml-auto flex items-center gap-1 rounded-full bg-accent px-3 py-1.5 text-[11px] font-medium text-white hover:bg-accent/90 disabled:opacity-40"
        >
          <Sparkles size={11} />
          {busy === "classify" ? "整理中…" : `一键整理 ${preview?.to_move ?? 0}`}
        </button>
      </footer>
    </div>
  );
}

function CategoryCard({
  group,
  busy,
  onRemove,
  onTrash,
  onOpen,
  onReveal,
}: {
  group: CategoryGroup;
  busy: string | null;
  onRemove: (f: ScanFile) => void;
  onTrash: (f: ScanFile) => void;
  onOpen: (f: ScanFile) => void;
  onReveal: (f: ScanFile) => void;
}) {
  const Icon = CATEGORY_ICON[group.id] ?? FolderOpen;
  return (
    <div className="flex min-h-0 flex-col rounded-2xl border border-white/10 bg-white/[0.06] p-2">
      <div className="mb-1 flex items-center gap-1.5 px-0.5">
        <Icon size={12} className="text-accent" />
        <span className="text-[11px] font-medium">{group.label}</span>
        <span className="text-[10px] text-muted">{group.files.length}</span>
      </div>
      <div className="min-h-0 flex-1 space-y-1 overflow-auto">
        {group.files.map((f) => (
          <div
            key={f.path}
            className="group flex items-center gap-1 rounded-lg bg-black/20 px-1.5 py-1"
            title={`${f.name} · ${fmtBytes(f.size)}`}
          >
            <button
              onClick={() => onOpen(f)}
              className="min-w-0 flex-1 truncate text-left font-mono text-[10px] hover:text-accent"
              title="打开文件"
            >
              {f.name}
            </button>
            <button
              onClick={() => onReveal(f)}
              className="hidden rounded p-0.5 text-muted hover:text-fg group-hover:block"
              title="在资源管理器中显示"
            >
              <FolderOpen size={10} />
            </button>
            <button
              onClick={() => onTrash(f)}
              disabled={busy !== null}
              className="hidden rounded p-0.5 text-muted hover:text-danger group-hover:block"
              title="移入隔离区（可撤销）"
            >
              <Trash2 size={10} />
            </button>
            <button
              onClick={() => onRemove(f)}
              className="hidden rounded p-0.5 text-muted hover:text-fg group-hover:block"
              title="本次不整理"
            >
              <X size={10} />
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}
