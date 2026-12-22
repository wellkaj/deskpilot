import {
  AlertTriangle,
  CheckCircle2,
  FileArchive,
  FileCog,
  FileImage,
  Film,
  FolderOpen,
  Hammer,
  Music,
  Pencil,
  RefreshCw,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useApp } from "../../stores/app";
import {
  filesDetect,
  files as api,
  onFilesProgress,
  type DetectedFile,
  type FileJobOutcome,
  type ImageOptions,
  type ImageOutput,
  type RenameMode,
  type RenameOptions,
  type RenamePreview,
  type RenameResult,
} from "../../lib/ipc";
import { fmtBytes } from "../../lib/format";

type Tool = "compress" | "zip" | "rename";

type JobItem = {
  id: string;
  kind: string;
  src: string;
  status: "running" | "done" | "failed";
  detail?: string;
  error?: string;
};

function baseName(p: string) {
  return p.split(/[\\/]/).pop() ?? p;
}

const KIND_LABEL: Record<string, string> = {
  image: "图片",
  video: "视频",
  audio: "音频",
  zip: "ZIP",
  other: "其他",
};

export function FilesPage() {
  const pushToast = useApp((s) => s.pushToast);
  const [tool, setTool] = useState<Tool>("compress");
  const [paths, setPaths] = useState<string[]>([]);
  const [detected, setDetected] = useState<Record<string, DetectedFile>>({});
  const [jobs, setJobs] = useState<JobItem[]>([]);
  const [busy, setBusy] = useState(false);
  const [ffmpeg, setFfmpeg] = useState<string | null | undefined>(undefined);
  const [dropOver, setDropOver] = useState(false);

  useEffect(() => {
    void api
      .checkMedia()
      .then(setFfmpeg)
      .catch(() => setFfmpeg(null));
  }, []);

  const addPaths = useCallback((list: string[]) => {
    if (!list.length) return;
    setPaths((prev) => [...new Set([...prev, ...list])]);
  }, []);

  // Native drag & drop: Tauri delivers real filesystem paths (HTML5 drop
  // events do not expose paths inside the webview).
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
            addPaths(event.payload.paths);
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
  }, [addPaths]);

  // Detect file kinds whenever the selection changes.
  useEffect(() => {
    if (!paths.length) {
      setDetected({});
      return;
    }
    let cancelled = false;
    void filesDetect(paths)
      .then((list) => {
        if (!cancelled) {
          setDetected(Object.fromEntries(list.map((d) => [d.path, d])));
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [paths]);

  // Progress events from the backend.
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void onFilesProgress((p) => {
      setJobs((prev) =>
        prev.map((j) =>
          j.src === p.src && j.status === "running"
            ? { ...j, detail: `${p.index}/${p.total}` }
            : j,
        ),
      );
    }).then((u) => (unlisten = u));
    return () => {
      unlisten?.();
    };
  }, []);

  const errText = (e: unknown) => (typeof e === "string" ? e : String(e));

  async function pickFiles() {
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const sel = await open({ multiple: true });
      if (!sel) return;
      const list = Array.isArray(sel) ? sel : [sel];
      addPaths(list);
    } catch (e) {
      pushToast("error", `选择文件失败: ${errText(e)}`);
    }
  }

  type JobResultShape = {
    src: string;
    dst?: string;
    src_bytes?: number;
    dst_bytes?: number;
    note?: string | null;
  };

  const runJob = useCallback(
    (
      kind: string,
      srcList: string[],
      run: () => Promise<FileJobOutcome<unknown>[]>,
      doneText: (ok: number, fail: number) => string,
    ) => {
      setBusy(true);
      const stamp = Date.now();
      const placeholders: JobItem[] = srcList.map((src, i) => ({
        id: `${stamp}-${i}-${src}`,
        kind,
        src,
        status: "running",
      }));
      setJobs((prev) => [...prev, ...placeholders]);
      void run()
        .then((outcomes) => {
          let ok = 0;
          let fail = 0;
          const typed = outcomes as FileJobOutcome<JobResultShape>[];
          const bySrc = new Map<string, FileJobOutcome<JobResultShape>>();
          for (const o of typed) {
            bySrc.set(o.status === "done" ? o.result.src : o.src, o);
          }
          const update = new Map<string, Partial<JobItem>>();
          for (const j of placeholders) {
            const o = bySrc.get(j.src);
            if (!o) continue;
            if (o.status === "done") {
              ok++;
              const r = o.result;
              const saved =
                r.src_bytes && r.dst_bytes
                  ? `${fmtBytes(r.src_bytes)} → ${fmtBytes(r.dst_bytes)}`
                  : undefined;
              update.set(j.id, {
                status: "done",
                detail: [saved, r.note].filter(Boolean).join(" · ") || undefined,
              });
            } else {
              fail++;
              update.set(j.id, { status: "failed", error: o.error });
            }
          }
          setJobs((prev) =>
            prev.map((j) => (update.has(j.id) ? { ...j, ...update.get(j.id) } : j)),
          );
          pushToast(fail ? "error" : "success", doneText(ok, fail));
        })
        .catch((e) => {
          setJobs((prev) =>
            prev.map((j) =>
              placeholders.some((p) => p.id === j.id)
                ? { ...j, status: "failed" as const, error: errText(e) }
                : j,
            ),
          );
          pushToast("error", errText(e));
        })
        .finally(() => setBusy(false));
    },
    [pushToast],
  );

  return (
    <div className="relative flex h-full flex-col">
      {dropOver && (
        <div className="pointer-events-none absolute inset-0 z-30 flex items-center justify-center bg-accent/10">
          <div className="rounded-2xl border-2 border-dashed border-accent bg-panel/95 px-8 py-6 text-center shadow-2xl">
            <FolderOpen size={28} className="mx-auto mb-2 text-accent" />
            <div className="text-sm font-medium">松开鼠标，添加文件</div>
            <div className="mt-1 text-[11px] text-muted">
              支持图片、音视频、ZIP 压缩包；重复文件自动去重
            </div>
          </div>
        </div>
      )}
      <div className="border-b border-border px-4 py-3">
        <div className="flex flex-wrap items-center gap-3">
          <div className="flex items-center gap-2">
            <FileCog size={18} className="text-accent" />
            <h1 className="text-sm font-semibold">文件瘦身</h1>
          </div>
          {ffmpeg === undefined ? (
            <span className="text-[11px] text-muted">检测 ffmpeg…</span>
          ) : ffmpeg ? (
            <span className="rounded-md border border-accent-2/30 bg-accent-2/10 px-2 py-0.5 text-[11px] text-accent-2">
              视频/音频可用
            </span>
          ) : (
            <span className="rounded-md border border-warn/30 bg-warn/10 px-2 py-0.5 text-[11px] text-warn">
              未检测到 ffmpeg：视频/音频功能不可用（安装并加入 PATH，或设置 FFMPEG_PATH）
            </span>
          )}
        </div>

        <div className="mt-3 flex gap-1">
          {(
            [
              ["compress", "压缩到指定大小", Hammer],
              ["zip", "压缩 / 解压", FileArchive],
              ["rename", "批量重命名", Pencil],
            ] as [Tool, string, typeof Hammer][]
          ).map(([id, label, Icon]) => (
            <button
              key={id}
              onClick={() => setTool(id)}
              className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs ${
                tool === id
                  ? "bg-accent/15 text-fg"
                  : "text-muted hover:bg-panel-2 hover:text-fg"
              }`}
            >
              <Icon size={13} />
              {label}
            </button>
          ))}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto">
        <div className="mx-auto max-w-4xl space-y-4 p-4">
          <FileDrop
            paths={paths}
            detected={detected}
            onPick={() => void pickFiles()}
            onRemove={(p) => setPaths((prev) => prev.filter((x) => x !== p))}
            onClear={() => setPaths([])}
          />

          {tool === "compress" && (
            <CompressPanel
              paths={paths}
              detected={detected}
              busy={busy}
              ffmpeg={!!ffmpeg}
              runJob={runJob}
              pushToast={pushToast}
            />
          )}
          {tool === "zip" && (
            <ZipPanel
              paths={paths}
              detected={detected}
              busy={busy}
              runJob={runJob}
              pushToast={pushToast}
            />
          )}
          {tool === "rename" && (
            <RenamePanel paths={paths} busy={busy} pushToast={pushToast} />
          )}

          {jobs.length > 0 && (
            <section className="rounded-xl border border-border bg-panel">
              <header className="flex items-center justify-between border-b border-border/70 px-4 py-2.5">
                <span className="text-sm font-semibold">任务记录</span>
                <button
                  onClick={() => setJobs([])}
                  className="text-[11px] text-muted hover:text-fg"
                >
                  清空
                </button>
              </header>
              <div className="max-h-64 overflow-auto">
                {jobs.map((j) => (
                  <div
                    key={j.id}
                    className="flex items-center gap-2 border-b border-border/40 px-4 py-2 text-xs last:border-0"
                  >
                    {j.status === "running" && (
                      <RefreshCw size={12} className="animate-spin text-accent" />
                    )}
                    {j.status === "done" && (
                      <CheckCircle2 size={12} className="text-accent-2" />
                    )}
                    {j.status === "failed" && (
                      <AlertTriangle size={12} className="text-danger" />
                    )}
                    <span className="w-16 shrink-0 text-[11px] text-muted">{j.kind}</span>
                    <span className="min-w-0 max-w-[180px] truncate font-mono" title={j.src}>
                      {baseName(j.src)}
                    </span>
                    <span
                      className={`min-w-0 flex-1 truncate text-[11px] ${
                        j.status === "failed" ? "text-danger" : "text-muted"
                      }`}
                      title={j.error ?? j.detail ?? ""}
                    >
                      {j.status === "running"
                        ? j.detail ?? "处理中…"
                        : j.status === "failed"
                          ? j.error
                          : j.detail ?? "完成"}
                    </span>
                  </div>
                ))}
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------

function FileDrop({
  paths,
  detected,
  onPick,
  onRemove,
  onClear,
}: {
  paths: string[];
  detected: Record<string, DetectedFile>;
  onPick: () => void;
  onRemove: (p: string) => void;
  onClear: () => void;
}) {
  const counts = useMemo(() => {
    const c: Record<string, number> = {};
    for (const p of paths) {
      const k = detected[p]?.kind ?? "other";
      c[k] = (c[k] ?? 0) + 1;
    }
    return c;
  }, [paths, detected]);

  return (
    <section className="rounded-xl border-2 border-dashed border-border bg-panel p-4">
      <div className="flex flex-wrap items-center gap-3">
        <button
          onClick={onPick}
          className="flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent/90"
        >
          <FolderOpen size={13} />
          选择文件
        </button>
        <span className="text-xs text-muted">或把文件拖到窗口任意位置</span>
        {paths.length > 0 && (
          <>
            <span className="ml-auto flex flex-wrap gap-1 text-[11px] text-muted">
              {Object.entries(counts).map(([k, n]) =>
                k === "missing" ? null : (
                  <span key={k} className="rounded bg-panel-2 px-1.5 py-0.5">
                    {KIND_LABEL[k] ?? k} {n}
                  </span>
                ),
              )}
            </span>
            <button
              onClick={onClear}
              className="rounded-lg border border-border px-2 py-1 text-[11px] text-muted hover:text-fg"
            >
              清空
            </button>
          </>
        )}
      </div>
      {paths.length > 0 && (
        <div className="mt-3 flex max-h-36 flex-wrap gap-1.5 overflow-auto">
          {paths.map((p) => {
            const d = detected[p];
            return (
              <span
                key={p}
                className="flex items-center gap-1 rounded-md border border-border bg-panel-2 px-2 py-1 text-[11px]"
                title={p}
              >
                {d?.kind === "image" && <FileImage size={10} className="text-accent" />}
                {d?.kind === "video" && <Film size={10} className="text-accent" />}
                {d?.kind === "audio" && <Music size={10} className="text-accent" />}
                {d?.kind === "zip" && <FileArchive size={10} className="text-accent" />}
                <span className="max-w-[200px] truncate font-mono">{baseName(p)}</span>
                {d && d.kind !== "other" && (
                  <span className="text-[10px] text-muted">
                    {d.kind === "missing" ? "不存在" : (KIND_LABEL[d.kind] ?? d.kind)}
                  </span>
                )}
                <button
                  onClick={() => onRemove(p)}
                  className="text-muted hover:text-danger"
                >
                  <X size={10} />
                </button>
              </span>
            );
          })}
        </div>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Compress to target size (images + video/audio)
// ---------------------------------------------------------------------------

type RunJob = (
  kind: string,
  srcList: string[],
  run: () => Promise<FileJobOutcome<unknown>[]>,
  doneText: (ok: number, fail: number) => string,
) => void;

function CompressPanel({
  paths,
  detected,
  busy,
  ffmpeg,
  runJob,
  pushToast,
}: {
  paths: string[];
  detected: Record<string, DetectedFile>;
  busy: boolean;
  ffmpeg: boolean;
  runJob: RunJob;
  pushToast: (kind: "info" | "success" | "error", text: string) => void;
}) {
  const [target, setTarget] = useState("200");
  const [unit, setUnit] = useState<"KB" | "MB">("KB");
  const [format, setFormat] = useState<ImageOutput>("auto");
  const [quality, setQuality] = useState(82);
  const [maxWidth, setMaxWidth] = useState("");
  const [suffix, setSuffix] = useState("_min");
  const [videoFormat, setVideoFormat] = useState("mp4");
  const [outDir, setOutDir] = useState<string | null>(null);

  const groups = useMemo(() => {
    const images: string[] = [];
    const otherImages: string[] = [];
    const videos: string[] = [];
    const audios: string[] = [];
    const others: string[] = [];
    const missing: string[] = [];
    for (const p of paths) {
      const d = detected[p];
      if (!d) continue;
      switch (d.kind) {
        case "image":
          (d.decodable ? images : otherImages).push(p);
          break;
        case "video":
          videos.push(p);
          break;
        case "audio":
          audios.push(p);
          break;
        case "zip":
          break;
        case "missing":
          missing.push(p);
          break;
        default:
          others.push(p);
      }
    }
    return { images, otherImages, videos, audios, others, missing };
  }, [paths, detected]);

  async function pickOutDir() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const dir = await open({ directory: true, multiple: false });
    if (typeof dir === "string") setOutDir(dir);
  }

  const targetBytes = target.trim() ? `${target.trim()}${unit}` : null;

  function runImages() {
    if (!groups.images.length) {
      pushToast("info", "请先选择可处理的图片（png / jpg / jpeg / webp / bmp）");
      return;
    }
    const options: ImageOptions = {
      format,
      quality,
      target_bytes: targetBytes,
      max_width: maxWidth.trim() ? Number(maxWidth) || null : null,
      max_height: null,
      output_dir: outDir,
      suffix: suffix.trim() ? suffix.trim() : null,
    };
    runJob(
      "图片",
      groups.images,
      () => api.processImages(groups.images, options),
      (ok, fail) => `图片处理完成：成功 ${ok}${fail ? `，失败 ${fail}` : ""}`,
    );
  }

  function runVideos() {
    const list = [...groups.videos, ...groups.audios];
    if (!list.length) {
      pushToast("info", "请先选择视频或音频文件");
      return;
    }
    const options = {
      target_bytes: targetBytes,
      format: videoFormat,
      max_width: maxWidth.trim() ? Number(maxWidth) || null : null,
      output_dir: outDir,
      suffix: suffix.trim() ? suffix.trim() : null,
    };
    const isAudioOnly = videoFormat === "mp3";
    runJob(
      isAudioOnly ? "音频" : "音视频",
      list,
      () => api.processVideos(list, options),
      (ok, fail) => `音视频处理完成：成功 ${ok}${fail ? `，失败 ${fail}` : ""}`,
    );
  }

  const targetPreview = useMemo(() => {
    if (!target.trim()) return "";
    const n = Number(target);
    if (!Number.isFinite(n)) return "";
    return `≈ ${fmtBytes(n * (unit === "MB" ? 1024 * 1024 : 1024))}`;
  }, [target, unit]);

  const hasImages = groups.images.length > 0;
  const hasMedia = groups.videos.length + groups.audios.length > 0;

  return (
    <section className="rounded-xl border border-border bg-panel p-4">
      <div className="grid grid-cols-2 gap-3 text-xs sm:grid-cols-4">
        <label className="col-span-2 space-y-1">
          <span className="text-muted">目标大小（压缩到不超过）</span>
          <div className="flex items-center gap-1.5">
            <input
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              placeholder="留空 = 只转换格式"
              className="min-w-0 flex-1 rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
            />
            <select
              value={unit}
              onChange={(e) => setUnit(e.target.value as "KB" | "MB")}
              className="rounded-md border border-border bg-panel-2 px-1.5 py-1.5 outline-none focus:border-accent"
            >
              <option value="KB">KB</option>
              <option value="MB">MB</option>
            </select>
          </div>
          <span className="text-[10px] text-muted">{targetPreview}</span>
        </label>

        <label className="space-y-1">
          <span className="text-muted">输出目录</span>
          <div className="flex items-center gap-1">
            <button
              onClick={() => void pickOutDir()}
              className="min-w-0 flex-1 truncate rounded-md border border-border bg-panel-2 px-2 py-1.5 text-left font-mono text-[11px] hover:border-accent"
              title={outDir ?? "默认：与原文件相同目录"}
            >
              {outDir ?? "原文件目录"}
            </button>
            {outDir && (
              <button
                onClick={() => setOutDir(null)}
                className="rounded border border-border p-1 text-muted hover:text-danger"
                title="恢复默认"
              >
                <X size={10} />
              </button>
            )}
          </div>
        </label>

        <label className="space-y-1">
          <span className="text-muted">输出后缀</span>
          <input
            value={suffix}
            onChange={(e) => setSuffix(e.target.value)}
            className="w-full rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
          />
        </label>

        <label className="space-y-1">
          <span className="text-muted">最大宽度（可选）</span>
          <input
            value={maxWidth}
            onChange={(e) => setMaxWidth(e.target.value)}
            placeholder="如 1920"
            className="w-full rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
          />
        </label>

        <div className="space-y-1">
          <span className="text-muted">图片格式</span>
          <select
            value={format}
            onChange={(e) => setFormat(e.target.value as ImageOutput)}
            className="w-full rounded-md border border-border bg-panel-2 px-1.5 py-1.5 outline-none focus:border-accent"
          >
            <option value="auto">自动（推荐）</option>
            <option value="jpeg">JPG</option>
            <option value="webp">WebP（无损）</option>
            <option value="png">PNG（无损）</option>
          </select>
        </div>

        <label className="space-y-1">
          <span className="text-muted">图片质量 {quality}</span>
          <input
            type="range"
            min={10}
            max={100}
            value={quality}
            onChange={(e) => setQuality(Number(e.target.value))}
            className="w-full accent-accent"
          />
        </label>

        <div className="space-y-1">
          <span className="text-muted">音视频格式</span>
          <select
            value={videoFormat}
            onChange={(e) => setVideoFormat(e.target.value)}
            className="w-full rounded-md border border-border bg-panel-2 px-1.5 py-1.5 outline-none focus:border-accent"
          >
            <option value="mp4">MP4 (H.264)</option>
            <option value="webm">WebM</option>
            <option value="mp3">MP3（提取音频）</option>
            <option value="gif">GIF</option>
          </select>
        </div>
      </div>

      <div className="mt-4 space-y-2 border-t border-border/60 pt-3 text-xs">
        <div className="flex flex-wrap items-center gap-2">
          <FileImage size={14} className="text-accent" />
          <span className="text-muted">
            图片 {groups.images.length} 个
            {groups.otherImages.length > 0 &&
              `（另有 ${groups.otherImages.length} 个格式暂不支持：${[
                ...new Set(groups.otherImages.map((p) => baseName(p).split(".").pop())),
              ]
                .join("/")
                .toUpperCase()}）`}
          </span>
          <button
            disabled={busy || !hasImages}
            onClick={runImages}
            className="ml-auto flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 font-medium text-white hover:bg-accent/90 disabled:opacity-40"
          >
            <Hammer size={13} /> {busy ? "处理中…" : `压缩 ${groups.images.length} 张图片`}
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Film size={14} className="text-accent" />
          <span className="text-muted">
            视频 {groups.videos.length} 个 · 音频 {groups.audios.length} 个
            {ffmpeg ? "" : "（需要 ffmpeg）"}
          </span>
          <button
            disabled={busy || !hasMedia || !ffmpeg}
            onClick={runVideos}
            className="ml-auto flex items-center gap-1.5 rounded-lg border border-accent/50 bg-accent/10 px-3 py-1.5 text-accent hover:bg-accent/20 disabled:opacity-40"
          >
            <Hammer size={13} /> {busy ? "处理中…" : `压缩 ${groups.videos.length + groups.audios.length} 个音视频`}
          </button>
        </div>

        {(groups.others.length > 0 ||
          groups.missing.length > 0 ||
          (paths.length > 0 && !detected[paths[0]])) && (
          <div className="flex items-start gap-1.5 rounded-lg border border-border bg-panel-2/50 px-2.5 py-1.5 text-[11px] text-muted">
            <AlertTriangle size={12} className="mt-0.5 shrink-0" />
            <span>
              {groups.others.length > 0 &&
                `${groups.others.length} 个文件类型无法识别，已忽略：${groups.others
                  .slice(0, 3)
                  .map((p) => baseName(p))
                  .join("、")}${groups.others.length > 3 ? " 等" : ""}。`}
              {groups.missing.length > 0 &&
                `${groups.missing.length} 个路径不存在。`}
              {paths.length > 0 && !detected[paths[0]] ? "正在识别文件类型…" : ""}
            </span>
          </div>
        )}
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// Zip compress / extract
// ---------------------------------------------------------------------------

function ZipPanel({
  paths,
  detected,
  busy,
  runJob,
  pushToast,
}: {
  paths: string[];
  detected: Record<string, DetectedFile>;
  busy: boolean;
  runJob: RunJob;
  pushToast: (kind: "info" | "success" | "error", text: string) => void;
}) {
  const [level, setLevel] = useState(6);
  const [target, setTarget] = useState("");
  const [unit, setUnit] = useState<"KB" | "MB">("MB");
  const [outDir, setOutDir] = useState<string | null>(null);

  const { zips, others } = useMemo(() => {
    const zips: string[] = [];
    const others: string[] = [];
    for (const p of paths) {
      const d = detected[p];
      if (!d) continue;
      if (d.kind === "zip") zips.push(p);
      else if (d.kind !== "missing") others.push(p);
    }
    return { zips, others };
  }, [paths, detected]);

  async function pickOutDir() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const dir = await open({ directory: true, multiple: false });
    if (typeof dir === "string") setOutDir(dir);
  }

  function compress() {
    if (!others.length) {
      pushToast("info", "请先选择要压缩的文件（非 .zip）");
      return;
    }
    const targetBytes = target.trim() ? `${target.trim()}${unit}` : null;
    runJob(
      "压缩",
      others,
      () =>
        api.zipCompress(others, {
          level,
          target_bytes: targetBytes,
          output_dir: outDir,
        }),
      (ok, fail) => `压缩完成：成功 ${ok}${fail ? `，失败 ${fail}` : ""}`,
    );
  }

  function extract() {
    if (!zips.length) {
      pushToast("info", "请先选择 .zip 文件");
      return;
    }
    void (async () => {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const dir = await open({
        directory: true,
        multiple: false,
        title: "选择解压目录",
      });
      if (typeof dir !== "string") return;
      runJob(
        "解压",
        zips,
        () => api.zipExtract(zips, dir),
        (ok, fail) => `解压完成：成功 ${ok}${fail ? `，失败 ${fail}` : ""}`,
      );
    })();
  }

  return (
    <section className="rounded-xl border border-border bg-panel p-4">
      <div className="grid grid-cols-2 gap-3 text-xs sm:grid-cols-4">
        <label className="space-y-1">
          <span className="text-muted">压缩级别 {level}（0=仅打包）</span>
          <input
            type="range"
            min={0}
            max={9}
            value={level}
            onChange={(e) => setLevel(Number(e.target.value))}
            className="w-full accent-accent"
          />
        </label>
        <label className="space-y-1">
          <span className="text-muted">目标大小（超出则自动分卷）</span>
          <div className="flex items-center gap-1.5">
            <input
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              placeholder="留空 = 不分卷"
              className="min-w-0 flex-1 rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
            />
            <select
              value={unit}
              onChange={(e) => setUnit(e.target.value as "KB" | "MB")}
              className="rounded-md border border-border bg-panel-2 px-1.5 py-1.5 outline-none focus:border-accent"
            >
              <option value="KB">KB</option>
              <option value="MB">MB</option>
            </select>
          </div>
        </label>
        <label className="space-y-1">
          <span className="text-muted">输出目录</span>
          <div className="flex items-center gap-1">
            <button
              onClick={() => void pickOutDir()}
              className="min-w-0 flex-1 truncate rounded-md border border-border bg-panel-2 px-2 py-1.5 text-left font-mono text-[11px] hover:border-accent"
            >
              {outDir ?? "原文件目录"}
            </button>
            {outDir && (
              <button
                onClick={() => setOutDir(null)}
                className="rounded border border-border p-1 text-muted hover:text-danger"
              >
                <X size={10} />
              </button>
            )}
          </div>
        </label>
      </div>

      <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-border/60 pt-3 text-xs">
        <span className="text-muted">
          待压缩 {others.length} 个 · 待解压 {zips.length} 个
        </span>
        <div className="ml-auto flex gap-2">
          <button
            disabled={busy || !others.length}
            onClick={compress}
            className="flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 font-medium text-white hover:bg-accent/90 disabled:opacity-40"
          >
            <FileArchive size={13} /> 压缩为 ZIP
          </button>
          <button
            disabled={busy || !zips.length}
            onClick={extract}
            className="flex items-center gap-1.5 rounded-lg border border-accent/50 bg-accent/10 px-3 py-1.5 text-accent hover:bg-accent/20 disabled:opacity-40"
          >
            <FolderOpen size={13} /> 解压 ZIP
          </button>
        </div>
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// Batch rename (preview + execute with undo)
// ---------------------------------------------------------------------------

function RenamePanel({
  paths,
  busy,
  pushToast,
}: {
  paths: string[];
  busy: boolean;
  pushToast: (kind: "info" | "success" | "error", text: string) => void;
}) {
  const [mode, setMode] = useState<RenameMode>("template");
  const [template, setTemplate] = useState("{name}_{index}.{ext}");
  const [pattern, setPattern] = useState("");
  const [replacement, setReplacement] = useState("");
  const [startIndex, setStartIndex] = useState("1");
  const [pad, setPad] = useState("2");
  const [preview, setPreview] = useState<RenamePreview | null>(null);
  const [busyLocal, setBusyLocal] = useState(false);
  const [lastResult, setLastResult] = useState<RenameResult | null>(null);

  const errText = (e: unknown) => (typeof e === "string" ? e : String(e));

  function options(): RenameOptions {
    return {
      mode,
      template: mode === "template" ? template : null,
      pattern: mode === "regex" ? pattern : null,
      replacement: mode === "regex" ? replacement : null,
      start_index: mode === "template" ? Number(startIndex) || 1 : null,
      pad: mode === "template" ? Number(pad) || 2 : null,
      dry_run: true,
    };
  }

  async function doPreview() {
    if (!paths.length) {
      pushToast("info", "请先选择要重命名的文件");
      return;
    }
    setBusyLocal(true);
    try {
      const p = await api.renamePreview(paths, options());
      setPreview(p);
      pushToast(
        "info",
        `预览：${p.changed} 个将重命名，${p.skipped} 个跳过（未修改任何文件）`,
      );
    } catch (e) {
      pushToast("error", `预览失败: ${errText(e)}`);
    } finally {
      setBusyLocal(false);
    }
  }

  async function doExecute() {
    setBusyLocal(true);
    try {
      const target = preview ? preview.rows.map((r) => r.src) : paths;
      const res = await api.renameExecute(target, options());
      setLastResult(res);
      setPreview(null);
      pushToast(
        res.failed ? "error" : "success",
        `重命名完成：成功 ${res.renamed} 个${res.failed ? `，失败 ${res.failed}` : ""}（可在桌面整理→历史记录中撤销）`,
      );
    } catch (e) {
      pushToast("error", `重命名失败: ${errText(e)}`);
    } finally {
      setBusyLocal(false);
    }
  }

  const disabled = busy || busyLocal;

  return (
    <section className="rounded-xl border border-border bg-panel p-4">
      <div className="grid grid-cols-2 gap-3 text-xs sm:grid-cols-4">
        <label className="space-y-1">
          <span className="text-muted">模式</span>
          <select
            value={mode}
            onChange={(e) => {
              setMode(e.target.value as RenameMode);
              setPreview(null);
            }}
            className="w-full rounded-md border border-border bg-panel-2 px-1.5 py-1.5 outline-none focus:border-accent"
          >
            <option value="template">模板</option>
            <option value="regex">正则替换</option>
          </select>
        </label>

        {mode === "template" ? (
          <>
            <label className="col-span-2 space-y-1">
              <span className="text-muted">模板</span>
              <input
                value={template}
                onChange={(e) => setTemplate(e.target.value)}
                className="w-full rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
                placeholder="{name}_{index}.{ext}"
              />
            </label>
            <div className="grid grid-cols-2 gap-1.5">
              <label className="space-y-1">
                <span className="text-muted">起始序号</span>
                <input
                  value={startIndex}
                  onChange={(e) => setStartIndex(e.target.value)}
                  className="w-full rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
                />
              </label>
              <label className="space-y-1">
                <span className="text-muted">补零位数</span>
                <input
                  value={pad}
                  onChange={(e) => setPad(e.target.value)}
                  className="w-full rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
                />
              </label>
            </div>
          </>
        ) : (
          <>
            <label className="space-y-1">
              <span className="text-muted">正则</span>
              <input
                value={pattern}
                onChange={(e) => setPattern(e.target.value)}
                placeholder="^IMG_\\d+_(\\d+)"
                className="w-full rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
              />
            </label>
            <label className="col-span-2 space-y-1">
              <span className="text-muted">替换为</span>
              <input
                value={replacement}
                onChange={(e) => setReplacement(e.target.value)}
                placeholder="photo_${1}"
                className="w-full rounded-md border border-border bg-panel-2 px-2 py-1.5 font-mono outline-none focus:border-accent"
              />
            </label>
          </>
        )}
      </div>

      <div className="mt-3 text-[11px] text-muted">
        模板变量：<code className="mx-1 font-mono">{"{name}"}</code>
        <code className="mx-1 font-mono">{"{ext}"}</code>
        <code className="mx-1 font-mono">{"{filename}"}</code>
        <code className="mx-1 font-mono">{"{index}"}</code>
        <code className="mx-1 font-mono">{"{yyyy}"}</code>
        <code className="mx-1 font-mono">{"{MM}"}</code>
        <code className="mx-1 font-mono">{"{dd}"}</code>
        正则替换使用 <code className="mx-1 font-mono">$1</code> 引用捕获组；若后面紧跟字母/数字/下划线，请写成{" "}
        <code className="mx-1 font-mono">{"${1}"}</code>（例如 <code className="mx-1 font-mono">{"${2}_${1}"}</code>）
      </div>

      <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-border/60 pt-3 text-xs">
        <span className="text-muted">已选 {paths.length} 个文件</span>
        <div className="ml-auto flex gap-2">
          <button
            disabled={disabled || !paths.length}
            onClick={() => void doPreview()}
            className="rounded-lg border border-accent/50 bg-accent/10 px-3 py-1.5 text-accent hover:bg-accent/20 disabled:opacity-40"
          >
            预览
          </button>
          <button
            disabled={disabled || !preview || preview.changed === 0}
            onClick={() => void doExecute()}
            className="rounded-lg bg-accent px-3 py-1.5 font-medium text-white hover:bg-accent/90 disabled:opacity-40"
          >
            确认重命名（{preview?.changed ?? 0}）
          </button>
        </div>
      </div>

      {preview && (
        <div className="mt-3 max-h-64 overflow-auto rounded-lg border border-border">
          <table className="w-full text-[11px]">
            <thead className="sticky top-0 bg-panel-2 text-muted">
              <tr>
                <th className="px-2 py-1.5 text-left font-normal">原文件名</th>
                <th className="px-2 py-1.5 text-left font-normal">新文件名</th>
                <th className="px-2 py-1.5 text-left font-normal">状态</th>
              </tr>
            </thead>
            <tbody>
              {preview.rows.map((r, i) => (
                <tr key={`${r.src}-${i}`} className="border-t border-border/40">
                  <td className="max-w-[220px] truncate px-2 py-1.5 font-mono" title={r.src}>
                    {baseName(r.src)}
                  </td>
                  <td className="max-w-[240px] truncate px-2 py-1.5 font-mono text-accent-2" title={r.dst}>
                    {r.dst ? baseName(r.dst) : "—"}
                  </td>
                  <td className="px-2 py-1.5">
                    {r.skip_reason ? (
                      <span className="text-muted">{r.skip_reason}</span>
                    ) : r.conflict ? (
                      <span className="text-warn">冲突改名</span>
                    ) : (
                      <span className="text-accent-2">将重命名</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {lastResult && (
        <div className="mt-3 rounded-lg border border-accent-2/30 bg-accent-2/5 px-3 py-2 text-[11px]">
          <div className="flex items-center gap-1.5">
            <CheckCircle2 size={12} className="text-accent-2" />
            已重命名 {lastResult.renamed} 个
            {lastResult.skipped > 0 && `，跳过 ${lastResult.skipped} 个`}
            <span className="ml-auto font-mono text-muted">
              批次 {lastResult.batch_id.slice(0, 8)}
            </span>
          </div>
        </div>
      )}
    </section>
  );
}
