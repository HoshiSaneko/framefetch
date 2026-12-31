import { memo, useMemo, useState } from "react";
import { ArrowUpRight, Copy, FolderOpen, Pause, Play, RotateCw, Trash2, X } from "lucide-react";
import { displayName, downloadRows, groupOf, remaining, type Group } from "./media";
import { Menu } from "./Menu";
import { previewPlatforms } from "./platforms";
import { Segments } from "./Segments";
import { Thumb } from "./Thumb";
import type { DownloadTask } from "./types";
import { formatBytes } from "./utils";
import { Virtual } from "./Virtual";

const names: Record<Group, string> = { run: "下载中", wait: "等待中", pause: "已暂停", fail: "失败", done: "已完成" };
const verbs = ["正在拾取", "正在搬运", "正在收集"];
const platformName = (id: string) => previewPlatforms.find(platform => platform.id === id)?.name ?? id;

export interface RowActions {
  control: (ids: string[], action: "pause" | "resume") => void;
  open: (task: DownloadTask) => void;
  remove: (tasks: DownloadTask[]) => void;
  copy: (task: DownloadTask) => void;
  reveal: (task: DownloadTask) => void;
}

export const DownloadRow = memo(function DownloadRow({ task, found, selected, many, onToggle, actions }: {
  task: DownloadTask; found?: number; selected: boolean; many: boolean; onToggle: (id: string) => void; actions: RowActions;
}) {
  const group = groupOf(task), name = displayName(task), scan = !!task.discovery;
  const percent = task.totalBytes ? Math.min(100, task.downloadedBytes / task.totalBytes * 100) : 0;
  const state = task.status === "canceled" ? "已取消" : task.status === "resolving" ? "正在读取" : scan && group === "run" ? "正在读取作品" : names[group];
  const platform = platformName(task.platform);
  const meta = task.error || [scan ? `已找到 ${found ?? 0} 个文件` : task.source !== platform && task.source, platform, !scan && task.totalBytes > 0 && formatBytes(task.totalBytes)].filter(Boolean).join(" · ");
  const [label, act, Icon] = group === "run" || group === "wait" ? ["暂停", () => actions.control([task.id], "pause"), Pause] as const
    : group === "done" ? ["打开", () => actions.open(task), ArrowUpRight] as const
      : [group === "fail" ? "重试" : "继续", () => actions.control([task.id], "resume"), group === "fail" ? RotateCw : Play] as const;
  const live = group === "run" && !scan;
  const numbers = [`${Math.floor(percent)}%`, task.speed > 0 && `${formatBytes(task.speed)}/s`, remaining(task)].filter(Boolean).join(" · ");
  const line = [percent > 0 && group !== "done" ? `${state} ${Math.floor(percent)}%` : state, meta].filter(Boolean).join(" · ");
  return <div className="download-row" data-selected={selected} data-many={many} data-group={group}>
    <div className="mark">{group === "run" ? <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 2v16M3 6l14 8M17 6L3 14"/></svg> : <i/>}
      <input type="checkbox" aria-label={`选择 ${name}`} checked={selected} onChange={() => onToggle(task.id)}/></div>
    <Thumb task={task}/>
    <div className="row-text"><strong title={name}>{name}</strong>
      {live ? <><span title={meta}>{meta}</span>
        <div className="cells" role="progressbar" aria-label={`${name} 的进度`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.floor(percent)}><i style={{ width: `calc(${Math.floor(percent / 2.5) * 2.5}% - 1.5px)` }}/></div>
        <span className="live"><em>{task.status === "resolving" ? "正在读取" : verbs[task.id.charCodeAt(0) % verbs.length]}…</em> {numbers}</span></>
        : <span className="detail" title={line}>{line}</span>}</div>
    <div className="row-actions">
      {!(scan && group === "done") && <button className="icon-button" aria-label={`${label} ${name}`} title={label} onClick={act}><Icon size={18} strokeWidth={1.8}/></button>}
      <Menu label={`${name} 的更多操作`} items={[
        ...(scan ? [] : [{ label: "复制链接", icon: <Copy size={17}/>, run: () => actions.copy(task) }]),
        ...(group === "done" && !scan ? [{ label: "打开所在位置", icon: <FolderOpen size={17}/>, run: () => actions.reveal(task) }] : []),
        { label: "移除", danger: true, icon: <Trash2 size={17}/>, run: () => actions.remove([task]) },
      ]}/></div>
  </div>;
});

export function DownloadsPage({ tasks, since, actions }: { tasks: DownloadTask[]; since: number; actions: RowActions }) {
  const [tab, setTab] = useState<Group | "">("");
  const [selecting, setSelecting] = useState(false);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const all = useMemo(() => downloadRows(tasks, since), [tasks, since]);
  const found = useMemo(() => {
    const counts = new Map<string, number>();
    for (const task of tasks) if (task.batch && !task.discovery) counts.set(task.batch.id, (counts.get(task.batch.id) ?? 0) + 1);
    return counts;
  }, [tasks]);
  const count = (group: Group) => all.filter(task => groupOf(task) === group).length;
  const rows = tab ? all.filter(task => groupOf(task) === tab) : all;
  const selected = rows.filter(task => checked.has(task.id));
  const ids = (list: DownloadTask[], ...groups: Group[]) => list.filter(task => groups.includes(groupOf(task))).map(task => task.id);
  const toggle = useMemo(() => (id: string) => setChecked(old => { const next = new Set(old); if (!next.delete(id)) next.add(id); return next; }), []);
  const bulk = (list: string[], action: "pause" | "resume") => { if (list.length) actions.control(list, action); };
  const active = ids(rows, "run", "wait"), stopped = ids(rows, "pause", "fail");
  const many = selecting || selected.length > 0;
  const finish = () => { setChecked(new Set()); setSelecting(false); };
  return <>
    <div className="toolbar">
      <Segments label="下载状态" value={tab} onChange={id => { setTab(id); finish(); }}
        options={(["", "run", "wait", "pause", "fail", "done"] as const).map(id => [id, <>{id ? names[id] : "全部"} <small>{id ? count(id) : all.length}</small></>] as const)}/>
      <button className="button quiet" disabled={!rows.length} onClick={() => many ? finish() : setSelecting(true)}>{many ? "取消选择" : "选择"}</button>
      {/* Works on the tab in view: "paused" and "failed" can be resumed while others are running. */}
      {active.length || !stopped.length ? <button className="button quiet" disabled={!active.length} onClick={() => bulk(active, "pause")}>全部暂停</button>
        : <button className="button quiet" onClick={() => bulk(stopped, "resume")}>全部继续</button>}
    </div>
    {rows.length ? <Virtual key={tab} label="下载列表" items={rows} rowHeight={(_, task) => groupOf(task) === "run" && !task.discovery ? 112 : 70} render={task =>
      <DownloadRow key={task.id} task={task} found={task.batch ? found.get(task.batch.id) : undefined} selected={checked.has(task.id)} many={many} onToggle={toggle} actions={actions}/>}/>
      : <p className="empty"><strong>这里没有下载</strong>{tab ? "换个状态看看" : "把链接粘贴到上面的输入框即可开始"}</p>}
    {many && <div className="select-bar" role="group" aria-label="批量操作"><span>已选 {selected.length} 个</span>
      <button className="button" onClick={() => setChecked(selected.length === rows.length ? new Set() : new Set(rows.map(task => task.id)))}>{rows.length > 0 && selected.length === rows.length ? "全不选" : "全选"}</button>
      <button className="button" disabled={!ids(selected, "run", "wait").length} onClick={() => bulk(ids(selected, "run", "wait"), "pause")}><Pause/>暂停</button>
      <button className="button" disabled={!ids(selected, "pause", "fail").length} onClick={() => bulk(ids(selected, "pause", "fail"), "resume")}><Play/>继续</button>
      <button className="button" disabled={!selected.length} onClick={() => actions.remove(selected)}><Trash2/>移除</button>
      <button className="button" aria-label="关闭批量操作" onClick={finish}><X/></button></div>}
  </>;
}
