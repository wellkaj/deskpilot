import { useApp } from "../stores/app";

export function Toaster() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismissToast);
  if (!toasts.length) return null;
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-50 flex flex-col gap-2">
      {toasts.map((t) => (
        <button
          key={t.id}
          onClick={() => dismiss(t.id)}
          className={`pointer-events-auto max-w-sm rounded-lg border px-3 py-2 text-left text-sm shadow-lg ${
            t.kind === "error"
              ? "border-danger/40 bg-danger/15 text-red-200"
              : t.kind === "success"
                ? "border-accent-2/40 bg-accent-2/15 text-emerald-200"
                : "border-border bg-panel-2 text-fg"
          }`}
        >
          {t.text}
        </button>
      ))}
    </div>
  );
}
