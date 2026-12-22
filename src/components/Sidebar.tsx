import { Gauge, ListTree, FolderSync, FileCog, Settings, Minimize2, HardDrive } from "lucide-react";
import { useApp, type Page } from "../stores/app";
import { commands } from "../lib/ipc";

const NAV: { id: Page; label: string; icon: typeof Gauge; hint: string }[] = [
  { id: "dashboard", label: "仪表盘", icon: Gauge, hint: "系统监控" },
  { id: "process", label: "进程管理", icon: ListTree, hint: "进程列表与结束" },
  { id: "organizer", label: "桌面整理", icon: FolderSync, hint: "规则整理桌面" },
  { id: "files", label: "文件工具", icon: FileCog, hint: "转换与压缩" },
  { id: "cleanup", label: "空间清理", icon: HardDrive, hint: "大文件与重复文件" },
  { id: "settings", label: "设置", icon: Settings, hint: "偏好" },
];

export function Sidebar() {
  const page = useApp((s) => s.page);
  const setPage = useApp((s) => s.setPage);

  return (
    <aside className="flex h-full w-[196px] shrink-0 flex-col border-r border-border bg-panel">
      <div className="flex items-center gap-2 px-4 pb-3 pt-4">
        <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-accent/20 text-accent text-sm font-bold">
          DP
        </div>
        <div className="leading-tight">
          <div className="text-sm font-semibold">DeskPilot</div>
          <div className="text-[11px] text-muted">驾驭你的桌面</div>
        </div>
      </div>

      <nav className="flex-1 space-y-1 px-2 py-2">
        {NAV.map((item) => {
          const Icon = item.icon;
          const active = page === item.id;
          return (
            <button
              key={item.id}
              onClick={() => setPage(item.id)}
              className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left text-sm transition-colors ${
                active
                  ? "bg-accent/15 text-fg"
                  : "text-muted hover:bg-panel-2 hover:text-fg"
              }`}
              title={item.hint}
            >
              <Icon size={17} className={active ? "text-accent" : ""} />
              <span>{item.label}</span>
            </button>
          );
        })}
      </nav>

      <div className="border-t border-border p-2">
        <button
          onClick={() => commands.hideToTray()}
          className="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-xs text-muted hover:bg-panel-2 hover:text-fg"
          title="最小化到托盘"
        >
          <Minimize2 size={14} />
          隐藏到托盘
        </button>
        <div className="px-3 pt-1 text-[10px] text-muted/70">
          v{import.meta.env.VITE_APP_VERSION ?? "0.7.0"} · 本地运行
        </div>
      </div>
    </aside>
  );
}
