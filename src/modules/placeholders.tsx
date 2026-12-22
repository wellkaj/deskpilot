import { FolderSync, FileCog } from "lucide-react";

function Placeholder({
  icon: Icon,
  title,
  desc,
  roadmap,
}: {
  icon: typeof FolderSync;
  title: string;
  desc: string;
  roadmap: string[];
}) {
  return (
    <div className="flex h-full items-center justify-center p-8">
      <div className="max-w-md text-center">
        <div className="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-2xl border border-border bg-panel text-accent">
          <Icon size={24} />
        </div>
        <h2 className="text-lg font-semibold">{title}</h2>
        <p className="mt-2 text-sm text-muted">{desc}</p>
        <ul className="mx-auto mt-4 max-w-xs space-y-1.5 text-left text-xs text-muted">
          {roadmap.map((r) => (
            <li key={r} className="flex items-center gap-2 rounded-md border border-border bg-panel px-3 py-1.5">
              <span className="h-1.5 w-1.5 rounded-full bg-accent/70" />
              {r}
            </li>
          ))}
        </ul>
        <p className="mt-4 text-[11px] text-muted/70">开发中 · 按路线图排期</p>
      </div>
    </div>
  );
}

export function OrganizerPage() {
  return (
    <Placeholder
      icon={FolderSync}
      title="桌面整理"
      desc="扫描桌面文件，按扩展名、日期、大小自动分类归档。所有操作先预览、可撤销。"
      roadmap={[
        "扫描与分类（内置分类 + 自定义规则）",
        "规则引擎：条件 → 移动 / 重命名 / 归档",
        "dry-run 预览与一键撤销（操作日志）",
        "隔离区替代直接删除，默认安全",
      ]}
    />
  );
}

export function FilesPage() {
  return (
    <Placeholder
      icon={FileCog}
      title="文件工具"
      desc="批量图片转换、压缩解压与音视频转换，拖拽即可处理。"
      roadmap={[
        "任务队列（拖拽添加、并发控制、进度）",
        "图片批量转换 PNG / JPG / WebP / AVIF / ICO",
        "ZIP 压缩与解压",
        "批量重命名（模板 + 正则 + 预览）",
        "音视频转换与压缩到指定大小",
      ]}
    />
  );
}
