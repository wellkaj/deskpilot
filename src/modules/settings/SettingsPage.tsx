import { Bell, Power, Timer } from "lucide-react";
import { useEffect, useState } from "react";
import { useApp } from "../../stores/app";
import { commands } from "../../lib/ipc";

export function SettingsPage() {
  const pollingMs = useApp((s) => s.pollingMs);
  const setPollingMs = useApp((s) => s.setPollingMs);
  const pushToast = useApp((s) => s.pushToast);
  const [autostart, setAutostart] = useState<boolean | null>(null);

  useEffect(() => {
    void commands
      .getAutostart()
      .then(setAutostart)
      .catch(() => setAutostart(false));
  }, []);

  async function toggleAutostart(v: boolean) {
    try {
      const actual = await commands.setAutostart(v);
      setAutostart(actual);
      pushToast("success", actual ? "已开启开机自启" : "已关闭开机自启");
    } catch (e) {
      pushToast("error", `设置失败: ${String(e)}`);
    }
  }

  async function testNotification() {
    try {
      const { isPermissionGranted, requestPermission, sendNotification } =
        await import("@tauri-apps/plugin-notification");
      let granted = await isPermissionGranted();
      if (!granted) {
        granted = (await requestPermission()) === "granted";
      }
      if (granted) {
        sendNotification({ title: "DeskPilot", body: "通知功能工作正常 🎉" });
      } else {
        pushToast("error", "通知权限被拒绝");
      }
    } catch (e) {
      pushToast("error", `通知失败: ${String(e)}`);
    }
  }

  return (
    <div className="mx-auto max-w-2xl space-y-4 p-6">
      <h1 className="text-lg font-semibold">设置</h1>

      <section className="rounded-xl border border-border bg-panel">
        <div className="flex items-center justify-between px-4 py-3">
          <div className="flex items-center gap-3">
            <Timer size={16} className="text-muted" />
            <div>
              <div className="text-sm">监控采样间隔</div>
              <div className="text-xs text-muted">
                隐藏到托盘后可降低频率以省电
              </div>
            </div>
          </div>
          <select
            value={pollingMs}
            onChange={(e) => {
              void setPollingMs(Number(e.target.value));
            }}
            className="rounded-lg border border-border bg-panel-2 px-2 py-1.5 text-xs outline-none focus:border-accent"
          >
            <option value={500}>0.5 秒</option>
            <option value={1000}>1 秒</option>
            <option value={1500}>1.5 秒（默认）</option>
            <option value={3000}>3 秒</option>
            <option value={5000}>5 秒</option>
          </select>
        </div>
        <div className="flex items-center justify-between border-t border-border/70 px-4 py-3">
          <div className="flex items-center gap-3">
            <Power size={16} className="text-muted" />
            <div>
              <div className="text-sm">开机自启</div>
              <div className="text-xs text-muted">登录 Windows 后自动启动</div>
            </div>
          </div>
          <button
            role="switch"
            aria-checked={autostart ?? false}
            disabled={autostart === null}
            onClick={() => void toggleAutostart(!(autostart ?? false))}
            className={`relative h-6 w-11 rounded-full transition-colors ${
              autostart ? "bg-accent" : "bg-panel-2 border border-border"
            }`}
          >
            <span
              className={`absolute top-0.5 h-5 w-5 rounded-full bg-white transition-transform ${
                autostart ? "translate-x-[22px]" : "translate-x-0.5"
              }`}
            />
          </button>
        </div>
        <div className="flex items-center justify-between border-t border-border/70 px-4 py-3">
          <div className="flex items-center gap-3">
            <Bell size={16} className="text-muted" />
            <div>
              <div className="text-sm">系统通知</div>
              <div className="text-xs text-muted">任务完成或异常时通知</div>
            </div>
          </div>
          <button
            onClick={() => void testNotification()}
            className="rounded-lg border border-border px-3 py-1.5 text-xs hover:bg-panel-2"
          >
            发送测试通知
          </button>
        </div>
      </section>

      <section className="rounded-xl border border-border bg-panel px-4 py-3 text-xs text-muted">
        <div className="flex justify-between py-0.5">
          <span>版本</span>
          <span className="font-mono">0.7.2</span>
        </div>
        <div className="flex justify-between py-0.5">
          <span>许可证</span>
          <span>MIT</span>
        </div>
        <div className="flex justify-between py-0.5">
          <span>数据存储</span>
          <span>仅本地</span>
        </div>
      </section>
    </div>
  );
}
