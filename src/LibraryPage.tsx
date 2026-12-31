import { memo, useMemo, useState } from "react";
import { Copy, FolderOpen, Play, Search, Trash2 } from "lucide-react";
import { byName, describe, displayName, kindOf, matches, sorted, sourceKey, type LibraryFilter } from "./media";
import { Menu, Select } from "./Menu";
import { PlatformIcon } from "./PlatformIcon";
import { Thumb } from "./Thumb";
import type { DownloadTask } from "./types";
import { Virtual } from "./Virtual";

export interface LibraryActions {
  /** `list` is what the viewer steps through. */
  open: (task: DownloadTask, list: DownloadTask[]) => void;
  reveal: (task: DownloadTask) => void;
  copy: (task: DownloadTask) => void;
  remove: (tasks: DownloadTask[]) => void;
}

const Tile = memo(function Tile({ task, onOpen, actions }: { task: DownloadTask; onOpen: (task: DownloadTask) => void; actions: LibraryActions }) {
  const name = displayName(task);
  return <div className="tile">
    <button className="tile-open" aria-label={`打开 ${name}`} onClick={() => onOpen(task)}><Thumb task={task}/>{["视频", "音频"].includes(kindOf(task.fileName)) && <span className="tile-play"><Play size={20}/></span>}</button>
    <div className="tile-text"><div className="row-text"><strong title={name}>{name}</strong><span title={task.source}>{task.source} · {describe(task)}</span></div>
      <Menu label={`${name} 的更多操作`} items={[
        { label: "打开所在位置", icon: <FolderOpen size={17}/>, run: () => actions.reveal(task) },
        { label: "复制链接", icon: <Copy size={17}/>, run: () => actions.copy(task) },
        { label: "删除", icon: <Trash2 size={17}/>, danger: true, run: () => actions.remove([task]) },
      ]}/></div>
  </div>;
});

export function LibraryPage({ tasks, actions }: { tasks: DownloadTask[]; actions: LibraryActions }) {
  const [filter, setFilter] = useState<LibraryFilter>({ query: "", kind: "", source: "", sort: "new" });
  const set = (patch: Partial<LibraryFilter>) => setFilter(old => ({ ...old, ...patch }));
  const files = useMemo(() => tasks.filter(task => task.status === "completed" && !task.discovery), [tasks]);
  const hits = useMemo(() => files.filter(task => matches(task, filter)), [files, filter.query, filter.kind]);
  const sources = useMemo(() => {
    const counts = new Map(files.map(task => [sourceKey(task), { task, count: 0 }]));
    for (const task of hits) counts.get(sourceKey(task))!.count++;
    return [...counts].map(([key, value]) => ({ key, ...value })).sort((a, b) => b.count - a.count || byName.compare(a.task.source, b.task.source));
  }, [files, hits]);
  const source = sources.some(item => item.key === filter.source) ? filter.source : "";
  const list = useMemo(() => sorted(source ? hits.filter(task => sourceKey(task) === source) : hits, filter.sort), [hits, source, filter.sort]);
  const open = useMemo(() => (task: DownloadTask) => actions.open(task, list), [actions, list]);
  return <>
    <div className="library-tools">
      <label className="search"><Search size={18} strokeWidth={1.7} aria-hidden="true"/><input type="search" aria-label="搜索媒体库" placeholder="搜索文件名、频道、作者或话题" value={filter.query} onChange={event => set({ query: event.target.value })}/></label>
      <Select label="类型" value={filter.kind} onChange={kind => set({ kind })} options={[["", "全部类型"], ...["视频", "图片", "音频", "文件"].map(kind => [kind, kind] as const)]}/>
      <Select label="排序" value={filter.sort} onChange={sort => set({ sort })} options={[["new", "最近下载"], ["name", "文件名"], ["size", "文件大小"]]}/>
    </div>
    <div className="library-body">
      <div className="sources" role="group" aria-label="频道与作者">
        <button aria-pressed={!source} onClick={() => set({ source: "" })}><span>全部来源</span><small>{hits.length}</small></button>
        {sources.map(item => <button key={item.key} aria-pressed={source === item.key} onClick={() => set({ source: item.key })} title={item.task.source}><PlatformIcon id={item.task.platform} size={15}/><span>{item.task.source}</span><small>{item.count}</small></button>)}
      </div>
      {list.length ? <Virtual key={`${source}|${filter.kind}|${filter.query}|${filter.sort}`} label="文件" items={list} minWidth={190} gap={16} rowHeight={width => width * 10 / 16 + 74} render={task => <Tile key={task.id} task={task} onOpen={open} actions={actions}/>}/>
        : <p className="empty"><strong>{files.length ? "没有符合条件的文件" : "媒体库还是空的"}</strong>{files.length ? "换个关键词或来源试试" : "下载完成的文件会出现在这里"}</p>}
    </div>
  </>;
}
