import { useEffect } from "react";
import { Sidebar } from "./components/Sidebar";
import { Toaster } from "./components/Toaster";
import { DashboardPage } from "./modules/dashboard/DashboardPage";
import { DynamicIsland } from "./modules/dashboard/DynamicIsland";
import { ProcessPage } from "./modules/process/ProcessPage";
import { OrganizerPage } from "./modules/deskorganizer/OrganizerPage";
import { FilesPage } from "./modules/files/FilesPage";
import { CleanupPage } from "./modules/cleanup/CleanupPage";
import { SettingsPage } from "./modules/settings/SettingsPage";
import { commands } from "./lib/ipc";
import { startMetricsListener, stopMetricsListener, useApp } from "./stores/app";

export default function App() {
  const page = useApp((s) => s.page);

  // Load static system info, then start the live metrics stream.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const info = await commands.getSystemInfo();
        const first = await commands.getMetrics();
        if (cancelled) return;
        const s = useApp.getState();
        useApp.setState({
          sysInfo: info,
          metrics: first,
          historyTs: [first.ts],
          cpuHistory: [first.cpu.total],
          memHistory: [
            first.mem.total ? (first.mem.used / first.mem.total) * 100 : 0,
          ],
          rxHistory: [first.net.rx_rate],
          txHistory: [first.net.tx_rate],
        });
        void s;
        await startMetricsListener();
      } catch (e) {
        console.error("failed to initialise app", e);
      }
    })();
    return () => {
      cancelled = true;
      void stopMetricsListener();
    };
  }, []);

  return (
    <div className="flex h-full w-full">
      <Sidebar />
      <main className="min-w-0 flex-1 overflow-auto bg-bg">
        {page === "dashboard" && <DashboardPage />}
        {page === "process" && <ProcessPage />}
        {page === "organizer" && <OrganizerPage />}
        {page === "files" && <FilesPage />}
        {page === "cleanup" && <CleanupPage />}
        {page === "settings" && <SettingsPage />}
      </main>
      <DynamicIsland />
      <Toaster />
    </div>
  );
}
