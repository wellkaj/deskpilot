import {
  Archive,
  ChevronLeft,
  ChevronRight,
  Code,
  FileText,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Music,
  Package,
  Palette,
  Pin,
  PinOff,
  Search,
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
import { island as api, type ClassifyPreview, type ScanFile } from "../../lib/ipc";
import { fmtBytes } from "../../lib/format";

const CATEGORY_ICON: Record<string, typeof ImageIcon> = {
  images: ImageIcon,
  documents: FileText,
  spreadsheets: Table2,
  presentations: FileText,
  videos: Film,
  audio: Music,
  archives: Archive,
  programs: Package,
  shortcuts: Sparkles,
  installers: Package,
  code: Code,
  fonts: Type,
  design: Palette,
  other: FolderOpen,
};

/** Number of file tiles per page in the grid. */
const PAGE_SIZE = 12;

type Tile = {
  file: ScanFile;
  groupId: string;
  groupLabel: string;
};

/**
 * Desktop organizer island — frosted-glass rounded panel (like the reference
 * app's "desktop icon收纳" panel): search box on top, icon grid in the middle,
 * "1/4" pager with arrows at the bottom. Drag files in to classify them.
 */
export function DesktopIsland() {
  const pushToast = useApp((s) => s.pushToast);
  const [preview, setPreview] = useState<ClassifyPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [onTop, setOnTop] = useState(true);
  const [dropOver, setDropOver] = useState(false);
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [removed, setRemoved] = useState<Set<string>>(new Set());
  const [lastResult, setLastResult] = useState<string | null>(null);
  const wheelLock = useRef(0);

  const errText = (e: unknown) => (typeof e === "string" ? e : String(e));

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const p = await api.classifyPreview();
      setPreview(p);
      setRemoved(new Set());
    } catch (e) {
      pushToast("error", `读取桌面失败: ${errText(e)}`);
    } finally {
      setLoading(false);
    }
  }, [pushToast]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Sync when the main window executes an organizer batch.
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

  // Drag & drop: files dragged from Explorer are moved into their category
  // folder (journaled, undoable).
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

  const allTiles: Tile[] = useMemo(() => {
    if (!preview) return [];
    const out: Tile[] = [];
    for (const g of preview.groups) {
      for (const f of g.files) {
        if (removed.has(f.path)) continue;
        out.push({ file: f, groupId: g.id, groupLabel: g.label });
      }
    }
    return out;
  }, [preview, removed]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return allTiles;
    return allTiles.filter(
      (t) =>
        t.file.name.toLowerCase().includes(q) ||
        t.groupLabel.toLowerCase().includes(q),
    );
  }, [allTiles, query]);

  const pageCount = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE));
  const safePage = Math.min(page, pageCount - 1);
  const visible = filtered.slice(safePage * PAGE_SIZE, safePage * PAGE_SIZE + PAGE_SIZE);

  useEffect(() => {
    setPage((p) => Math.min(p, pageCount - 1));
  }, [pageCount]);

  function flip(delta: number) {
    setPage((p) => Math.min(pageCount - 1, Math.max(0, p + delta)));
  }

  function handleWheel(e: React.WheelEvent) {
    if (Math.abs(e.deltaY) < 6) return;
    const now = Date.now();
    if (now - wheelLock.current < 260) return;
    wheelLock.current = now;
    flip(e.deltaY > 0 ? 1 : -1);
  }

  async function classifyAll() {
    if (!preview || preview.to_move === 0) {
      pushToast("info", "没有需要整理的文件");
      return;
    }
    setBusy("classify");
    try {
      const res = await api.classifyExecute([...removed]);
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

  const totalFiles = preview?.scanned ?? 0;

  return (
    <div
      className="relative flex h-screen w-screen flex-col overflow-hidden rounded-[26px] border border-white/15 bg-white/[0.08] text-fg shadow-2xl backdrop-blur-2xl"
      onWheel={handleWheel}
    >
      {dropOver && (
        <div className="pointer-events-none absolute inset-0 z-30 flex items-center justify-center rounded-[26px] border-2 border-dashed border-accent bg-accent/15">
          <div className="text-center">
            <Package size={30} className="mx-auto mb-1 text-accent" />
            <div className="text-sm font-medium">松开，按分类整理</div>
            <div className="mt-0.5 text-[11px] text-muted">文件会移动到桌面分类文件夹</div>
          </div>
        </div>
      )}

      {/* Top bar: search + controls */}
      <header className="flex shrink-0 items-center gap-2 px-3 pb-1 pt-3 select-none">
        <div
          data-tauri-drag-region
          className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-full border border-white/15 bg-black/25 px-3"
        >
          <Search size={13} className="shrink-0 text-muted" />
          <input
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setPage(0);
            }}
            placeholder="搜索桌面项目"
            className="min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-muted/70"
          />
          {query && (
            <button onClick={() => setQuery("")} className="text-muted hover:text-fg">
              <X size={12} />
            </button>
          )}
        </div>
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
          <Sparkles size={13} className={loading ? "animate-pulse" : ""} />
        </button>
        <button
          onClick={() => void close()}
          title="关闭"
          className="rounded-full p-1.5 text-muted hover:bg-danger/30 hover:text-red-200"
        >
          <X size={13} />
        </button>
      </header>

      {/* Grid of tiles */}
      <div className="min-h-0 flex-1 px-3 py-2">
        {loading && !preview ? (
          <div className="flex h-full items-center justify-center text-xs text-muted">读取中…</div>
        ) : filtered.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs text-muted">
            <FolderOpen size={30} className="opacity-50" />
            {query ? "没有匹配的文件" : "桌面已整理完毕"}
            <span className="text-[11px] opacity-70">把文件拖到这里，会自动移入对应分类文件夹</span>
          </div>
        ) : (
          <div className="grid w-full auto-rows-max grid-cols-4 justify-start gap-x-1.5 gap-y-2.5 content-start items-start">
            {visible.map((t) => (
              <FileTile
                key={t.file.path}
                tile={t}
                busy={busy}
                onOpen={() => void api.openPath(t.file.path).catch(() => {})}
                onReveal={() => void api.revealPath(t.file.path).catch(() => {})}
                onTrash={() => void trashOne(t.file)}
                onRemove={() => setRemoved((prev) => new Set([...prev, t.file.path]))}
              />
            ))}
          </div>
        )}
      </div>

      {/* Pager: ‹ 1/4 › */}
      <div className="flex shrink-0 items-center justify-center gap-3 pb-1 text-[11px] text-muted">
        <button
          disabled={safePage === 0}
          onClick={() => flip(-1)}
          className="rounded-full p-1 hover:bg-white/10 disabled:opacity-30"
          title="上一页"
        >
          <ChevronLeft size={15} />
        </button>
        <span className="min-w-[34px] text-center font-mono">
          {safePage + 1}/{pageCount}
        </span>
        <button
          disabled={safePage >= pageCount - 1}
          onClick={() => flip(1)}
          className="rounded-full p-1 hover:bg-white/10 disabled:opacity-30"
          title="下一页"
        >
          <ChevronRight size={15} />
        </button>
      </div>

      {/* Bottom dock: categories + classify all */}
      <footer className="flex shrink-0 items-center gap-2 px-3 pb-3 pt-1">
        <div className="flex min-w-0 flex-1 items-center gap-1 overflow-hidden">
          {(preview?.groups ?? [])
            .filter((g) => g.files.length > 0)
            .map((g) => {
              const Icon = CATEGORY_ICON[g.id] ?? FolderOpen;
              return (
                <button
                  key={g.id}
                  onClick={() => {
                    setQuery(g.label);
                    setPage(0);
                  }}
                  title={`${g.label} · ${g.files.length} 个`}
                  className={`flex h-7 shrink-0 items-center gap-1 rounded-full border px-2 text-[10px] ${
                    query === g.label
                      ? "border-accent/60 bg-accent/20 text-accent"
                      : "border-white/15 bg-white/10 hover:bg-white/20"
                  }`}
                >
                  <Icon size={11} className="text-accent" />
                  <span>{g.label}</span>
                </button>
              );
            })}
          {!preview?.groups?.length && (
            <span className="truncate text-[10px] text-muted">{lastResult ?? "拖入文件自动归类"}</span>
          )}
        </div>
        <button
          disabled={busy !== null || !preview || preview.to_move === 0}
          onClick={() => void classifyAll()}
          title={lastResult ?? ""}
          className="flex shrink-0 items-center gap-1 rounded-full bg-accent px-3 py-1.5 text-[11px] font-medium text-white hover:bg-accent/90 disabled:opacity-40"
        >
          <Sparkles size={11} />
          {busy === "classify" ? "整理中…" : `一键整理 ${preview?.to_move ?? 0}`}
        </button>
      </footer>
      <span className="sr-only">{totalFiles}</span>
    </div>
  );
}

function FileTile({
  tile,
  busy,
  onOpen,
  onReveal,
  onTrash,
  onRemove,
}: {
  tile: Tile;
  busy: string | null;
  onOpen: () => void;
  onReveal: () => void;
  onTrash: () => void;
  onRemove: () => void;
}) {
  const Icon = CATEGORY_ICON[tile.groupId] ?? FolderOpen;
  const [imgFailed, setImgFailed] = useState(false);
  const showIcon = Boolean(tile.file.icon) && !imgFailed;
  return (
    <div className="group relative flex min-w-0 flex-col items-start gap-1 rounded-xl px-1 py-1.5 hover:bg-white/10">
      <button
        onClick={onOpen}
        title={`${tile.file.name} · ${fmtBytes(tile.file.size)}`}
        className="flex h-10 w-10 items-center justify-center overflow-hidden rounded-xl border border-white/15 bg-gradient-to-br from-white/20 to-white/5 text-accent shadow-inner transition-transform hover:scale-105"
      >
        {showIcon ? (
          <img
            src={tile.file.icon ?? undefined}
            alt=""
            className="h-8 w-8 object-contain"
            draggable={false}
            onError={() => setImgFailed(true)}
          />
        ) : (
          <Icon size={18} />
        )}
      </button>
      <button
        onClick={onOpen}
        title={tile.file.path}
        className="w-full truncate text-left text-[10px] leading-tight text-fg/90 hover:text-accent"
      >
        {tile.file.name}
      </button>
      <div className="absolute right-0 top-0 hidden gap-0.5 rounded-full border border-white/15 bg-black/70 px-1 py-0.5 group-hover:flex">
        <button
          onClick={onReveal}
          className="rounded p-0.5 text-muted hover:text-fg"
          title="在资源管理器中显示"
        >
          <FolderOpen size={9} />
        </button>
        <button
          onClick={onTrash}
          disabled={busy !== null}
          className="rounded p-0.5 text-muted hover:text-danger"
          title="移入隔离区（可撤销）"
        >
          <Trash2 size={9} />
        </button>
        <button
          onClick={onRemove}
          className="rounded p-0.5 text-muted hover:text-fg"
          title="本次不整理"
        >
          <X size={9} />
        </button>
      </div>
    </div>
  );
}
