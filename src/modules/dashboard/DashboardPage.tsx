import { GridLayout, useContainerWidth, verticalCompactor } from "react-grid-layout";
import "react-grid-layout/css/styles.css";
import "react-resizable/css/styles.css";
import { useEffect, useMemo, useRef } from "react";
import { LayoutDashboard, Pin, RotateCcw } from "lucide-react";
import {
  DEFAULT_LAYOUT,
  normalizeLayout,
  useDashboard,
  type LayoutItem,
  type WidgetId,
} from "./layoutStore";
import {
  ClockCard,
  CpuCard,
  DiskCard,
  MemCard,
  NetCard,
  SysInfoCard,
} from "./widgets";
import { useApp } from "../../stores/app";
import { dashboardFloat } from "../../lib/ipc";

const WIDGET_COMPONENTS: Record<WidgetId, () => React.ReactNode> = {
  cpu: () => <CpuCard />,
  mem: () => <MemCard />,
  net: () => <NetCard />,
  disk: () => <DiskCard />,
  sysinfo: () => <SysInfoCard />,
  clock: () => <ClockCard />,
};

export function DashboardPage() {
  const layout = useDashboard((s) => s.layout);
  const loaded = useDashboard((s) => s.loaded);
  const setLayout = useDashboard((s) => s.setLayout);
  const resetLayout = useDashboard((s) => s.resetLayout);
  const loadLayout = useDashboard((s) => s.loadLayout);
  const saveLayout = useDashboard((s) => s.saveLayout);
  const { containerRef, width, mounted } = useContainerWidth({ initialWidth: 900 });
  const saveTimer = useRef<number | null>(null);
  const pushToast = useApp((s) => s.pushToast);

  useEffect(() => {
    void loadLayout();
  }, [loadLayout]);

  const handleLayoutChange = (next: readonly LayoutItem[]) => {
    const clean = normalizeLayout(next);
    setLayout(clean);
    // Debounce persistence while dragging/resizing.
    if (saveTimer.current) window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(() => {
      void saveLayout(clean);
    }, 400);
  };

  const widgets = useMemo(() => layout, [layout]);

  async function openFloat() {
    try {
      await dashboardFloat.open({ width: 640, height: 440 });
      pushToast("success", "已打开悬浮仪表盘（透明无边框，固定在最底层）");
    } catch (e) {
      pushToast("error", `打开悬浮仪表盘失败: ${String(e)}`);
    }
  }

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 border-b border-border px-4 py-2.5">
        <LayoutDashboard size={16} className="text-accent" />
        <h1 className="text-sm font-semibold">仪表盘</h1>
        <span className="text-[11px] text-muted">
          拖动卡片标题栏调整位置，拖动右下角调整大小，布局自动保存
        </span>
        <div className="ml-auto flex items-center gap-2">
          <button
            onClick={resetLayout}
            className="flex items-center gap-1 rounded-lg border border-border px-2.5 py-1.5 text-xs text-muted hover:bg-panel-2 hover:text-fg"
          >
            <RotateCcw size={12} />
            重置布局
          </button>
          <button
            onClick={() => void openFloat()}
            className="flex items-center gap-1 rounded-lg border border-accent/50 bg-accent/10 px-2.5 py-1.5 text-xs text-accent hover:bg-accent/20"
          >
            <Pin size={12} />
            固定到桌面（悬浮窗）
          </button>
        </div>
      </div>

      <div ref={containerRef} className="min-h-0 flex-1 overflow-auto p-3">
        {!loaded ? (
          <div className="text-xs text-muted">加载布局…</div>
        ) : (
          mounted && (
            <GridLayout
              width={width}
              layout={widgets as never}
              gridConfig={{ cols: 12, rowHeight: 36, margin: [12, 12] }}
              dragConfig={{ enabled: true, handle: ".widget-handle", cancel: "button, input, select, a" }}
              resizeConfig={{ enabled: true, handles: ["se"] }}
              compactor={verticalCompactor}
              onLayoutChange={handleLayoutChange as never}
            >
              {widgets.map((item) => (
                <div key={item.i} className="min-h-0">
                  {WIDGET_COMPONENTS[item.i as WidgetId]?.()}
                </div>
              ))}
            </GridLayout>
          )
        )}
      </div>
    </div>
  );
}

export { DEFAULT_LAYOUT };
