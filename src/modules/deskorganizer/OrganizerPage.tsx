import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  Clock,
  Download,
  Eye,
  FileText,
  FolderCog,
  Layers,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useApp } from "../../stores/app";
import {
  island,
  organizer as api,
  type BatchResult,
  type BatchSummary,
  type CategoryDef,
  type OrganizerOverview,
  type OpRecord,
  type OrganizerPlan,
  type PlanRow,
  type Rule,
  type RuleAction,
  type RuleCondition,
  type RuleField,
  type RuleOp,
  type ScanFile,
} from "../../lib/ipc";
import { fmtBytes } from "../../lib/format";

type Tab = "plan" | "rules" | "history";

const FIELD_LABEL: Record<RuleField, string> = {
  name: "文件名",
  extension: "扩展名",
  size: "大小",
  createdDaysAgo: "创建天数",
  modifiedDaysAgo: "修改天数",
  accessedDaysAgo: "访问天数",
};

const OP_LABEL: Record<RuleOp, string> = {
  eq: "等于",
  in: "属于列表",
  contains: "包含",
  glob: "通配符",
  regex: "正则",
  gt: "大于",
  lt: "小于",
  between: "介于",
};

function isNumericField(f: RuleField) {
  return f === "size" || f.endsWith("DaysAgo");
}

function valueToInput(v: unknown): string {
  if (Array.isArray(v)) return v.map(String).join(", ");
  if (v === null || v === undefined) return "";
  return String(v);
}

function inputToValue(field: RuleField, op: RuleOp, text: string): unknown {
  const t = text.trim();
  if (op === "in") {
    return t
      .split(/[,，\n]/)
      .map((s) => s.trim())
      .filter(Boolean);
  }
  if (op === "between") {
    const parts = t.split(/[,，~-]/).map((s) => s.trim()).filter(Boolean);
    return parts.slice(0, 2).map((p) => parseScalar(field, p));
  }
  return parseScalar(field, t);
}

function parseScalar(field: RuleField, s: string): unknown {
  if (isNumericField(field)) {
    const n = Number(s.replace(/[,_]/g, ""));
    return Number.isFinite(n) ? n : s;
  }
  return s;
}

export function OrganizerPage() {
  const pushToast = useApp((s) => s.pushToast);
  const [tab, setTab] = useState<Tab>("plan");

  const [overview, setOverview] = useState<OrganizerOverview | null>(null);
  const [categories, setCategories] = useState<CategoryDef[]>([]);
  const [scanFiles, setScanFiles] = useState<ScanFile[]>([]);
  const [rules, setRules] = useState<Rule[]>([]);
  const [plan, setPlan] = useState<OrganizerPlan | null>(null);
  const [history, setHistory] = useState<BatchSummary[]>([]);
  const [lastResult, setLastResult] = useState<BatchResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);

  const errText = (e: unknown) => (typeof e === "string" ? e : String(e));

  const refreshAll = useCallback(async () => {
    setLoading(true);
    try {
      const [ov, cats, files, rs, hist] = await Promise.all([
        api.overview(),
        api.categories(),
        api.scan(),
        api.listRules(),
        api.history(),
      ]);
      setOverview(ov);
      setCategories(cats);
      setScanFiles(files);
      setRules(rs);
      setHistory(hist);
    } catch (e) {
      pushToast("error", `加载失败: ${errText(e)}`);
    } finally {
      setLoading(false);
    }
  }, [pushToast]);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll]);

  async function runPreview() {
    setBusy("plan");
    try {
      const p = await api.plan();
      setPlan(p);
      setLastResult(null);
      pushToast(
        "info",
        p.rows.length
          ? `预览：将整理 ${p.rows.length} 个文件（未修改任何文件）`
          : "没有匹配规则的可整理文件",
      );
    } catch (e) {
      pushToast("error", `预览失败: ${errText(e)}`);
    } finally {
      setBusy(null);
    }
  }

  async function runExecute() {
    setBusy("execute");
    try {
      const res = await api.execute();
      setLastResult(res);
      setPlan(null);
      void (await import("@tauri-apps/api/event")).emit("organizer:changed");
      pushToast(
        res.failed ? "error" : "success",
        `整理完成：成功 ${res.succeeded} 个${res.failed ? `，失败 ${res.failed} 个` : ""}`,
      );
      await refreshAll();
      setTab("history");
    } catch (e) {
      pushToast("error", `整理失败: ${errText(e)}`);
    } finally {
      setBusy(null);
    }
  }

  async function runUndo(batchId: string) {
    setBusy(`undo:${batchId}`);
    try {
      const res = await api.undo(batchId);
      pushToast(
        res.skipped.length ? "info" : "success",
        res.skipped.length
          ? `已撤销 ${res.restored} 个，跳过 ${res.skipped.length} 个（${res.skipped[0].reason}）`
          : `已撤销并恢复 ${res.restored} 个文件`,
      );
      void (await import("@tauri-apps/api/event")).emit("organizer:changed");
      await refreshAll();
    } catch (e) {
      pushToast("error", `撤销失败: ${errText(e)}`);
    } finally {
      setBusy(null);
    }
  }

  async function openDir(path: string) {
    try {
      const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
      await revealItemInDir(path);
    } catch (e) {
      pushToast("error", `打开目录失败: ${errText(e)}`);
    }
  }

  const categoryCounts = useMemo(() => {
    const map = new Map<string, { count: number; size: number; label: string }>();
    for (const f of scanFiles) {
      const cur = map.get(f.category) ?? {
        count: 0,
        size: 0,
        label: f.category_label,
      };
      cur.count += 1;
      cur.size += f.size;
      map.set(f.category, cur);
    }
    return map;
  }, [scanFiles]);

  return (
    <div className="flex h-full flex-col">
      {/* Header */}
      <div className="border-b border-border px-4 py-3">
        <div className="flex flex-wrap items-center gap-3">
          <div className="flex items-center gap-2">
            <FolderCog size={18} className="text-accent" />
            <h1 className="text-sm font-semibold">桌面整理</h1>
          </div>
          {overview && (
            <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted">
              <span className="rounded-md border border-border bg-panel px-2 py-1">
                桌面文件 <b className="font-mono text-fg">{overview.scanned}</b>
              </span>
              <span className="rounded-md border border-border bg-panel px-2 py-1">
                启用规则 <b className="font-mono text-fg">{overview.rules_enabled}</b>/
                {overview.rules_total}
              </span>
              <span
                className="max-w-[280px] truncate rounded-md border border-border bg-panel px-2 py-1 font-mono"
                title={overview.desktop_dir}
              >
                {overview.desktop_dir}
              </span>
              <button
                onClick={() => void openDir(overview.desktop_dir)}
                className="rounded-md border border-border bg-panel px-2 py-1 hover:text-fg"
              >
                打开桌面
              </button>
            </div>
          )}
          <div className="ml-auto flex items-center gap-2">
            <button
              onClick={() => void refreshAll()}
              disabled={loading}
              className="flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs hover:bg-panel-2 disabled:opacity-50"
            >
              <RefreshCw size={12} className={loading ? "animate-spin" : ""} />
              刷新
            </button>
            <button
              onClick={() => void runPreview()}
              disabled={busy !== null}
              className="flex items-center gap-1 rounded-lg border border-accent/50 bg-accent/10 px-2.5 py-1.5 text-xs text-accent hover:bg-accent/20 disabled:opacity-50"
            >
              <Eye size={12} />
              预览整理
            </button>
            <button
              onClick={() => setTab("rules")}
              disabled={busy !== null}
              className="flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs hover:bg-panel-2 disabled:opacity-50"
            >
              <Plus size={12} />
              编辑规则
            </button>
            <button
              onClick={() => void island.open().catch(() => {})}
              className="flex items-center gap-1 rounded-lg border border-accent/50 bg-accent/10 px-2.5 py-1.5 text-xs text-accent hover:bg-accent/20"
              title="打开桌面分类悬浮窗"
            >
              <Layers size={12} />
              桌面整理悬浮窗
            </button>
          </div>
        </div>

        {overview && overview.unfinished_batches > 0 && (
          <div className="mt-3 flex items-start gap-2 rounded-lg border border-warn/30 bg-warn/10 px-3 py-2 text-xs text-amber-200">
            <AlertTriangle size={14} className="mt-0.5 shrink-0" />
            <span>
              检测到上次整理被中断（{overview.unfinished_batches} 个未完成批次）。请到
              「历史记录」中撤销这些批次，以恢复文件。
            </span>
          </div>
        )}

        {/* Tabs */}
        <div className="mt-3 flex gap-1">
          {(
            [
              ["plan", "整理预览", FileText],
              ["rules", "规则", FolderCog],
              ["history", "历史记录", Clock],
            ] as [Tab, string, typeof FileText][]
          ).map(([id, label, Icon]) => (
            <button
              key={id}
              onClick={() => setTab(id)}
              className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs ${
                tab === id
                  ? "bg-accent/15 text-fg"
                  : "text-muted hover:bg-panel-2 hover:text-fg"
              }`}
            >
              <Icon size={13} />
              {label}
              {id === "history" && history.length > 0 && (
                <span className="rounded bg-panel-2 px-1 text-[10px]">{history.length}</span>
              )}
            </button>
          ))}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto">
        {tab === "plan" && (
          <PlanView
            plan={plan}
            scanFiles={scanFiles}
            categoryCounts={categoryCounts}
            categories={categories}
            lastResult={lastResult}
            busy={busy}
            onExecute={() => void runExecute()}
          />
        )}
        {tab === "rules" && (
          <RulesView
            rules={rules}
            onChange={setRules}
            onSaved={(rs) => {
              setRules(rs);
              void refreshAll();
              setPlan(null);
            }}
            pushToast={pushToast}
          />
        )}
        {tab === "history" && (
          <HistoryView
            history={history}
            busy={busy}
            onUndo={(id) => void runUndo(id)}
          />
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Plan view
// ---------------------------------------------------------------------------

function PlanView({
  plan,
  scanFiles,
  categoryCounts,
  categories,
  lastResult,
  busy,
  onExecute,
}: {
  plan: OrganizerPlan | null;
  scanFiles: ScanFile[];
  categoryCounts: Map<string, { count: number; size: number; label: string }>;
  categories: CategoryDef[];
  lastResult: BatchResult | null;
  busy: string | null;
  onExecute: () => void;
}) {
  const labelOf = (id: string) =>
    categories.find((c) => c.id === id)?.label ?? id;

  return (
    <div className="mx-auto max-w-5xl space-y-4 p-4">
      {plan && (
        <section className="rounded-xl border border-accent/30 bg-panel">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 px-4 py-3">
            <div className="text-sm">
              <span className="font-semibold">整理预览</span>
              <span className="ml-2 text-xs text-muted">
                将移动 / 重命名 / 隔离 <b className="text-fg">{plan.matched}</b>{" "}
                个文件（扫描 {plan.scanned}，跳过 {plan.skipped}）
              </span>
            </div>
            <div className="flex items-center gap-2">
              <span className="text-[11px] text-muted">这是 dry-run 预览，尚未修改任何文件</span>
              <button
                disabled={busy !== null || plan.rows.length === 0}
                onClick={onExecute}
                className="flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent/90 disabled:opacity-50"
              >
                <CheckCircle2 size={13} />
                {busy === "execute" ? "执行中…" : "确认执行"}
              </button>
            </div>
          </div>
          {plan.rows.length === 0 ? (
            <div className="px-4 py-6 text-center text-xs text-muted">
              没有匹配规则的文件。可以在「规则」里启用或新建规则，然后重新预览。
            </div>
          ) : (
            <div className="overflow-auto">
              <table className="w-full text-xs">
                <thead className="text-[11px] text-muted">
                  <tr className="border-b border-border/60">
                    <th className="px-3 py-2 text-left font-normal">操作</th>
                    <th className="px-3 py-2 text-left font-normal">源</th>
                    <th className="px-3 py-2 text-left font-normal">目标</th>
                    <th className="px-3 py-2 text-left font-normal">规则</th>
                    <th className="px-3 py-2 text-right font-normal">大小</th>
                  </tr>
                </thead>
                <tbody>
                  {plan.rows.map((r) => (
                    <PlanRowLine key={r.seq} row={r} />
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
      )}

      {lastResult && (
        <section className="rounded-xl border border-accent-2/30 bg-panel px-4 py-3 text-xs">
          <div className="flex items-center gap-2 font-medium">
            <CheckCircle2 size={14} className="text-accent-2" />
            上次整理完成：成功 {lastResult.succeeded} / {lastResult.total}
            {lastResult.failed > 0 && (
              <span className="text-danger">，失败 {lastResult.failed}</span>
            )}
            <span className="ml-auto font-mono text-[10px] text-muted">
              批次 {lastResult.batch_id.slice(0, 8)}
            </span>
          </div>
          {lastResult.ops
            .filter((o) => o.status === "failed")
            .map((o) => (
              <div key={o.seq} className="mt-1 text-danger">
                {o.src.split(/[\\/]/).pop()}：{o.error}
              </div>
            ))}
        </section>
      )}

      {/* Desktop scan summary */}
      <section className="rounded-xl border border-border bg-panel">
        <header className="flex items-center justify-between border-b border-border/70 px-4 py-2.5">
          <span className="text-sm font-semibold">桌面文件分类</span>
          <span className="text-[11px] text-muted">只读预览 · 共 {scanFiles.length} 个文件</span>
        </header>
        {scanFiles.length === 0 ? (
          <div className="px-4 py-6 text-center text-xs text-muted">桌面为空</div>
        ) : (
          <>
            <div className="flex flex-wrap gap-2 px-4 py-3">
              {[...categoryCounts.entries()]
                .sort((a, b) => b[1].count - a[1].count)
                .map(([id, c]) => (
                  <div
                    key={id}
                    className="rounded-lg border border-border bg-panel-2 px-2.5 py-1.5 text-xs"
                  >
                    <span className="font-medium">{c.label ?? labelOf(id)}</span>
                    <span className="ml-2 font-mono text-muted">
                      {c.count} · {fmtBytes(c.size)}
                    </span>
                  </div>
                ))}
            </div>
            <div className="max-h-72 overflow-auto border-t border-border/60">
              <table className="w-full text-xs">
                <thead className="sticky top-0 bg-panel text-[11px] text-muted">
                  <tr className="border-b border-border/60">
                    <th className="px-3 py-1.5 text-left font-normal">文件名</th>
                    <th className="px-3 py-1.5 text-left font-normal">分类</th>
                    <th className="px-3 py-1.5 text-right font-normal">大小</th>
                    <th className="px-3 py-1.5 text-right font-normal">可被规则整理</th>
                  </tr>
                </thead>
                <tbody>
                  {scanFiles.map((f) => (
                    <tr key={f.path} className="border-b border-border/40 hover:bg-panel-2/50">
                      <td className="max-w-[280px] truncate px-3 py-1.5" title={f.path}>
                        {f.name}
                      </td>
                      <td className="px-3 py-1.5 text-muted">{f.category_label}</td>
                      <td className="px-3 py-1.5 text-right font-mono">{fmtBytes(f.size)}</td>
                      <td className="px-3 py-1.5 text-right">
                        {f.has_rule ? (
                          <span className="text-accent-2">是</span>
                        ) : (
                          <span className="text-muted">—</span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </>
        )}
      </section>
    </div>
  );
}

const KIND_LABEL: Record<PlanRow["kind"], string> = {
  move: "移动",
  rename: "重命名",
  trash: "隔离",
};

function PlanRowLine({ row }: { row: PlanRow }) {
  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const sameDir =
    row.src.replace(/[\\/][^\\/]*$/, "") === row.dst.replace(/[\\/][^\\/]*$/, "");
  return (
    <tr className="border-b border-border/40 hover:bg-panel-2/50">
      <td className="px-3 py-1.5">
        <span
          className={`rounded px-1.5 py-0.5 text-[10px] ${
            row.kind === "trash"
              ? "bg-warn/15 text-warn"
              : "bg-accent/15 text-accent"
          }`}
        >
          {KIND_LABEL[row.kind]}
        </span>
      </td>
      <td className="max-w-[220px] truncate px-3 py-1.5 font-mono text-[11px]" title={row.src}>
        {base(row.src)}
      </td>
      <td
        className="max-w-[300px] truncate px-3 py-1.5 font-mono text-[11px] text-muted"
        title={row.dst}
      >
        {sameDir ? base(row.dst) : row.dst}
        {row.conflict_renamed && (
          <span className="ml-1.5 rounded bg-warn/15 px-1 text-[10px] text-warn">冲突改名</span>
        )}
      </td>
      <td className="max-w-[140px] truncate px-3 py-1.5 text-muted" title={row.rule_name}>
        {row.rule_name}
      </td>
      <td className="px-3 py-1.5 text-right font-mono">{fmtBytes(row.size)}</td>
    </tr>
  );
}

// ---------------------------------------------------------------------------
// Rules view
// ---------------------------------------------------------------------------

function newRule(): Rule {
  return {
    id: `custom-${crypto.randomUUID?.() ?? Date.now()}`,
    name: "新规则",
    enabled: true,
    priority: 100,
    match_mode: "all",
    conditions: [],
    actions: [{ type: "move", target: "{desktop}/整理/{category}" }],
    stop_on_match: true,
  };
}

function RulesView({
  rules,
  onChange,
  onSaved,
  pushToast,
}: {
  rules: Rule[];
  onChange: (rules: Rule[]) => void;
  onSaved: (rules: Rule[]) => void;
  pushToast: (kind: "info" | "success" | "error", text: string) => void;
}) {
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);

  const update = (next: Rule[]) => {
    onChange(next);
    setDirty(true);
  };

  async function save() {
    setBusy("save");
    try {
      // Normalise any condition values still held as raw input text.
      const normalized = rules.map((r) => ({
        ...r,
        conditions: r.conditions.map((c) =>
          typeof c.value === "string"
            ? { ...c, value: inputToValue(c.field, c.op, c.value) }
            : c,
        ),
      }));
      await api.saveRules(normalized);
      setDirty(false);
      pushToast("success", "规则已保存");
      onSaved(normalized);
    } catch (e) {
      pushToast("error", `保存失败: ${String(e)}`);
    } finally {
      setBusy(null);
    }
  }

  async function reset() {
    setBusy("reset");
    try {
      const rs = await api.resetRules();
      setDirty(false);
      pushToast("success", "已恢复默认规则");
      onSaved(rs);
    } catch (e) {
      pushToast("error", `重置失败: ${String(e)}`);
    } finally {
      setBusy(null);
    }
  }

  async function exportRules() {
    try {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const path = await save({
        defaultPath: "deskpilot-rules.json",
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!path) return;
      if (dirty) await api.saveRules(rules);
      await api.exportRules(path);
      pushToast("success", "规则已导出");
    } catch (e) {
      pushToast("error", `导出失败: ${String(e)}`);
    }
  }

  async function importRules() {
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const path = await open({
        multiple: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!path || Array.isArray(path)) return;
      const rs = await api.importRules(path);
      setDirty(false);
      pushToast("success", `已导入 ${rs.length} 条规则`);
      onSaved(rs);
    } catch (e) {
      pushToast("error", `导入失败: ${String(e)}`);
    }
  }

  const sorted = useMemo(
    () => rules.map((r, i) => ({ r, i })).sort((a, b) => a.r.priority - b.r.priority),
    [rules],
  );

  // `order` is the position in the priority-sorted list, not the index in
  // the `rules` array.
  function move(order: number, delta: number) {
    const cur = sorted[order];
    const target = sorted[order + delta];
    if (!cur || !target) return;
    const next = rules.slice();
    const a = next[cur.i];
    const b = next[target.i];
    if (!a || !b) return;
    [a.priority, b.priority] = [b.priority, a.priority];
    if (a.priority === b.priority) {
      a.priority = b.priority + (delta > 0 ? 1 : -1);
    }
    update(next);
  }

  return (
    <div className="mx-auto max-w-5xl space-y-3 p-4">
      <div className="flex flex-wrap items-center gap-2">
        <button
          onClick={() => update([...rules, newRule()])}
          className="flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs hover:bg-panel-2"
        >
          <Plus size={12} /> 新建规则
        </button>
        <button
          disabled={busy !== null || !dirty}
          onClick={() => void save()}
          className="flex items-center gap-1 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent/90 disabled:opacity-40"
        >
          <Save size={12} /> {dirty ? "保存规则" : "已保存"}
        </button>
        <button
          disabled={busy !== null}
          onClick={() => void exportRules()}
          className="flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs hover:bg-panel-2"
        >
          <Download size={12} /> 导出
        </button>
        <button
          disabled={busy !== null}
          onClick={() => void importRules()}
          className="flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs hover:bg-panel-2"
        >
          <Upload size={12} /> 导入
        </button>
        <button
          disabled={busy !== null}
          onClick={() => void reset()}
          className="ml-auto flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs text-muted hover:bg-panel-2 hover:text-fg"
        >
          <RotateCcw size={12} /> 恢复默认规则
        </button>
      </div>

      {sorted.map(({ r, i }, order) => (
        <RuleCard
          key={r.id}
          rule={r}
          index={i}
          canUp={order > 0}
          canDown={order < sorted.length - 1}
          onMove={(d) => move(order, d)}
          onChange={(next) => {
            const arr = rules.slice();
            arr[i] = next;
            update(arr);
          }}
          onDelete={() => update(rules.filter((_, idx) => idx !== i))}
        />
      ))}
    </div>
  );
}

function RuleCard({
  rule,
  canUp,
  canDown,
  onMove,
  onChange,
  onDelete,
}: {
  rule: Rule;
  index: number;
  canUp: boolean;
  canDown: boolean;
  onMove: (delta: number) => void;
  onChange: (r: Rule) => void;
  onDelete: () => void;
}) {
  const patch = (p: Partial<Rule>) => onChange({ ...rule, ...p });

  function patchCondition(ci: number, p: Partial<RuleCondition>) {
    const conditions = rule.conditions.slice();
    conditions[ci] = { ...conditions[ci], ...p };
    patch({ conditions });
  }

  function patchAction(ai: number, a: RuleAction) {
    const actions = rule.actions.slice();
    actions[ai] = a;
    patch({ actions });
  }

  return (
    <section
      className={`rounded-xl border bg-panel ${
        rule.enabled ? "border-border" : "border-border/50 opacity-70"
      }`}
    >
      <header className="flex flex-wrap items-center gap-2 border-b border-border/70 px-3 py-2">
        <input
          type="checkbox"
          checked={rule.enabled}
          onChange={(e) => patch({ enabled: e.target.checked })}
          className="accent-accent"
          title="启用规则"
        />
        <input
          value={rule.name}
          onChange={(e) => patch({ name: e.target.value })}
          className="min-w-[140px] flex-1 rounded-md border border-transparent bg-transparent px-2 py-1 text-sm font-medium outline-none hover:border-border focus:border-accent"
        />
        <label className="flex items-center gap-1 text-[11px] text-muted">
          优先级
          <input
            type="number"
            value={rule.priority}
            onChange={(e) => patch({ priority: Number(e.target.value) || 0 })}
            className="w-16 rounded-md border border-border bg-panel-2 px-1.5 py-0.5 font-mono text-xs outline-none focus:border-accent"
          />
        </label>
        <select
          value={rule.match_mode}
          onChange={(e) => patch({ match_mode: e.target.value as Rule["match_mode"] })}
          className="rounded-md border border-border bg-panel-2 px-1.5 py-1 text-xs outline-none focus:border-accent"
        >
          <option value="all">满足全部条件</option>
          <option value="any">满足任一条件</option>
        </select>
        <label className="flex items-center gap-1 text-[11px] text-muted">
          <input
            type="checkbox"
            checked={rule.stop_on_match}
            onChange={(e) => patch({ stop_on_match: e.target.checked })}
            className="accent-accent"
          />
          命中后停止
        </label>
        <div className="ml-auto flex items-center gap-1">
          <button
            disabled={!canUp}
            onClick={() => onMove(-1)}
            className="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted hover:text-fg disabled:opacity-30"
            title="优先级上移"
          >
            ↑
          </button>
          <button
            disabled={!canDown}
            onClick={() => onMove(1)}
            className="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted hover:text-fg disabled:opacity-30"
            title="优先级下移"
          >
            ↓
          </button>
          <button
            onClick={onDelete}
            className="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted hover:border-danger/50 hover:text-danger"
            title="删除规则"
          >
            <Trash2 size={12} />
          </button>
        </div>
      </header>

      <div className="space-y-2 px-3 py-3">
        {/* Conditions */}
        <div className="space-y-1.5">
          {rule.conditions.length === 0 && (
            <div className="text-[11px] text-warn">
              还没有条件：空条件规则不会匹配任何文件，请添加至少一个条件。
            </div>
          )}
          {rule.conditions.map((c, ci) => {
            const numeric = isNumericField(c.field);
            return (
              <div key={ci} className="flex flex-wrap items-center gap-1.5 text-xs">
                <span className="w-10 text-[11px] text-muted">条件</span>
                <select
                  value={c.field}
                  onChange={(e) =>
                    patchCondition(ci, {
                      field: e.target.value as RuleField,
                      op: isNumericField(e.target.value as RuleField) ? "gt" : "in",
                      value: "",
                    })
                  }
                  className="rounded-md border border-border bg-panel-2 px-1.5 py-1 outline-none focus:border-accent"
                >
                  {(Object.keys(FIELD_LABEL) as RuleField[]).map((f) => (
                    <option key={f} value={f}>
                      {FIELD_LABEL[f]}
                    </option>
                  ))}
                </select>
                <select
                  value={c.op}
                  onChange={(e) =>
                    patchCondition(ci, { op: e.target.value as RuleOp, value: "" })
                  }
                  className="rounded-md border border-border bg-panel-2 px-1.5 py-1 outline-none focus:border-accent"
                >
                  {(numeric
                    ? (["gt", "lt", "between", "eq"] as RuleOp[])
                    : (["in", "eq", "contains", "glob", "regex"] as RuleOp[])
                  ).map((op) => (
                    <option key={op} value={op}>
                      {OP_LABEL[op]}
                    </option>
                  ))}
                </select>
                <input
                  value={valueToInput(c.value)}
                  onChange={(e) =>
                    patchCondition(ci, {
                      value: e.target.value,
                    })
                  }
                  onBlur={(e) =>
                    patchCondition(ci, {
                      value: inputToValue(c.field, c.op, e.target.value),
                    })
                  }
                  placeholder={
                    c.op === "in"
                      ? "逗号分隔，如 png, jpg, webp"
                      : c.op === "between"
                        ? "如 1, 30"
                        : numeric && c.field === "size"
                          ? "如 100MB 或 1048576"
                          : numeric
                            ? "如 30"
                            : "输入匹配值"
                  }
                  className="min-w-[220px] flex-1 rounded-md border border-border bg-panel-2 px-2 py-1 font-mono text-xs outline-none placeholder:text-muted/60 focus:border-accent"
                />
                <button
                  onClick={() =>
                    patch({ conditions: rule.conditions.filter((_, i) => i !== ci) })
                  }
                  className="rounded border border-border p-1 text-muted hover:text-danger"
                  title="删除条件"
                >
                  <X size={11} />
                </button>
              </div>
            );
          })}
          <button
            onClick={() =>
              patch({
                conditions: [
                  ...rule.conditions,
                  { field: "extension", op: "in", value: [] },
                ],
              })
            }
            className="flex items-center gap-1 text-[11px] text-muted hover:text-fg"
          >
            <Plus size={11} /> 添加条件
          </button>
        </div>

        {/* Actions */}
        <div className="space-y-1.5 border-t border-border/60 pt-2">
          {rule.actions.length === 0 && (
            <div className="text-[11px] text-warn">还没有动作，规则不会产生任何效果。</div>
          )}
          {rule.actions.map((a, ai) => (
            <div key={ai} className="flex flex-wrap items-center gap-1.5 text-xs">
              <span className="w-10 text-[11px] text-muted">动作</span>
              <select
                value={a.type}
                onChange={(e) => {
                  const t = e.target.value as RuleAction["type"];
                  if (t === "move")
                    patchAction(ai, { type: "move", target: "{desktop}/整理/{category}" });
                  else if (t === "rename")
                    patchAction(ai, { type: "rename", template: "{name}_{yyyy}-{MM}.{ext}" });
                  else patchAction(ai, { type: "trash" });
                }}
                className="rounded-md border border-border bg-panel-2 px-1.5 py-1 outline-none focus:border-accent"
              >
                <option value="move">移动到</option>
                <option value="rename">重命名为</option>
                <option value="trash">移入隔离区（可撤销）</option>
              </select>
              {a.type === "move" && (
                <input
                  value={a.target}
                  onChange={(e) => patchAction(ai, { type: "move", target: e.target.value })}
                  className="min-w-[260px] flex-1 rounded-md border border-border bg-panel-2 px-2 py-1 font-mono text-xs outline-none focus:border-accent"
                />
              )}
              {a.type === "rename" && (
                <input
                  value={a.template}
                  onChange={(e) =>
                    patchAction(ai, { type: "rename", template: e.target.value })
                  }
                  className="min-w-[260px] flex-1 rounded-md border border-border bg-panel-2 px-2 py-1 font-mono text-xs outline-none focus:border-accent"
                />
              )}
              {a.type === "trash" && (
                <span className="text-[11px] text-muted">
                  移入 DeskPilot 隔离区，可在历史记录中一键恢复
                </span>
              )}
              <button
                onClick={() => patch({ actions: rule.actions.filter((_, i) => i !== ai) })}
                className="rounded border border-border p-1 text-muted hover:text-danger"
                title="删除动作"
              >
                <X size={11} />
              </button>
            </div>
          ))}
          <button
            onClick={() => patch({ actions: [...rule.actions, { type: "move", target: "{desktop}/整理/{category}" }] })}
            className="flex items-center gap-1 text-[11px] text-muted hover:text-fg"
          >
            <Plus size={11} /> 添加动作
          </button>
        </div>

        <div className="border-t border-border/60 pt-2 text-[11px] text-muted">
          可用变量：
          <code className="mx-1 font-mono">{"{name}"}</code>
          <code className="mx-1 font-mono">{"{filename}"}</code>
          <code className="mx-1 font-mono">{"{ext}"}</code>
          <code className="mx-1 font-mono">{"{category}"}</code>
          <code className="mx-1 font-mono">{"{label}"}</code>
          <code className="mx-1 font-mono">{"{desktop}"}</code>
          <code className="mx-1 font-mono">{"{rule}"}</code>
          <code className="mx-1 font-mono">{"{yyyy}"}</code>
          <code className="mx-1 font-mono">{"{MM}"}</code>
          <code className="mx-1 font-mono">{"{dd}"}</code>
          <code className="mx-1 font-mono">{"{HH}"}</code>
          <code className="mx-1 font-mono">{"{mm}"}</code>
        </div>
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// History view
// ---------------------------------------------------------------------------

function HistoryView({
  history,
  busy,
  onUndo,
}: {
  history: BatchSummary[];
  busy: string | null;
  onUndo: (id: string) => void;
}) {
  // Batch id currently expanded to show its operations (null = none).
  const [openId, setOpenId] = useState<string | null>(null);
  const [ops, setOps] = useState<Record<string, OpRecord[]>>({});

  async function toggle(id: string) {
    if (openId === id) {
      setOpenId(null);
      return;
    }
    setOpenId(id);
    if (!ops[id]) {
      try {
        const list = await api.batchOps(id);
        setOps((prev) => ({ ...prev, [id]: list }));
      } catch {
        // keep expanded with an empty list
        setOps((prev) => ({ ...prev, [id]: [] }));
      }
    }
  }

  if (history.length === 0) {
    return (
      <div className="flex h-full items-center justify-center p-8">
        <div className="text-center text-xs text-muted">
          <Archive size={28} className="mx-auto mb-2 opacity-50" />
          还没有整理记录。执行一次整理后，可以在这里查看并撤销。
        </div>
      </div>
    );
  }
  return (
    <div className="mx-auto max-w-5xl space-y-2 p-4">
      {history.map((b) => {
        const date = new Date(b.created_at * 1000);
        const isUndone = b.status === "undone";
        const isRunning = b.status === "running";
        return (
          <div
            key={b.id}
            className="flex flex-wrap items-center gap-3 rounded-xl border border-border bg-panel px-4 py-3 text-xs"
          >
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="font-medium">
                  {date.toLocaleString("zh-CN", { hour12: false })}
                </span>
                <span
                  className={`rounded px-1.5 py-0.5 text-[10px] ${
                    isUndone
                      ? "bg-panel-2 text-muted"
                      : isRunning
                        ? "bg-warn/15 text-warn"
                        : "bg-accent-2/15 text-accent-2"
                  }`}
                >
                  {isUndone ? "已撤销" : isRunning ? "被中断" : "已完成"}
                </span>
                <span className="font-mono text-[10px] text-muted">
                  #{b.id.slice(0, 8)}
                </span>
              </div>
              <div className="mt-1 truncate font-mono text-[11px] text-muted" title={b.desktop}>
                {b.desktop}
              </div>
            </div>
            <div className="font-mono text-muted">
              成功 {b.done} / {b.total}
            </div>
            <button
              onClick={() => void toggle(b.id)}
              className="rounded-lg border border-border px-2.5 py-1.5 text-xs text-muted hover:bg-panel-2 hover:text-fg"
            >
              {openId === b.id ? "收起明细" : "明细"}
            </button>
            {b.can_undo && (
              <button
                disabled={busy !== null}
                onClick={() => onUndo(b.id)}
                className="flex items-center gap-1 rounded-lg border border-accent/40 bg-accent/10 px-2.5 py-1.5 text-xs text-accent hover:bg-accent/20 disabled:opacity-50"
              >
                <RotateCcw size={12} className={busy === `undo:${b.id}` ? "animate-spin" : ""} />
                撤销
              </button>
            )}
            {openId === b.id && (
              <div className="mt-1 max-h-56 w-full overflow-auto rounded-lg border border-border/70 bg-panel-2/40">
                {(ops[b.id] ?? []).length === 0 ? (
                  <div className="px-3 py-2 text-[11px] text-muted">
                    {(ops[b.id] ?? []).length === 0 && b.total === 0 ? "没有操作记录" : "加载中…"}
                  </div>
                ) : (
                  <table className="w-full text-[11px]">
                    <tbody>
                      {(ops[b.id] ?? []).map((o) => (
                        <tr key={o.id} className="border-b border-border/30 last:border-0">
                          <td className="w-14 px-2 py-1 text-muted">{KIND_LABEL[o.kind as PlanRow["kind"]] ?? o.kind}</td>
                          <td className="max-w-[180px] truncate px-2 py-1 font-mono" title={o.src}>
                            {o.src.split(/[\/]/).pop()}
                          </td>
                          <td className="max-w-[260px] truncate px-2 py-1 font-mono text-muted" title={o.dst}>
                            → {o.dst}
                          </td>
                          <td className="px-2 py-1 text-right">
                            <span
                              className={
                                o.status === "done"
                                  ? "text-accent-2"
                                  : o.status === "failed"
                                    ? "text-danger"
                                    : o.status === "undone"
                                      ? "text-muted"
                                      : "text-warn"
                              }
                            >
                              {o.status === "done"
                                ? "成功"
                                : o.status === "failed"
                                  ? `失败${o.error ? `：${o.error}` : ""}`
                                  : o.status === "undone"
                                    ? "已撤销"
                                    : "进行中"}
                            </span>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
