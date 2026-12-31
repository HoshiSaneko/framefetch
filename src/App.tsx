import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Download, Images, LogIn, SlidersHorizontal } from "lucide-react";
import { AddBar } from "./AddBar";
import { api, defaultSettings, desktop } from "./bridge";
import { DownloadsPage, type RowActions } from "./DownloadsPage";
import { LibraryPage, type LibraryActions } from "./LibraryPage";
import { LoginModal } from "./LoginModal";
import { errorText, groupOf, kindOf } from "./media";
import { Notice, type NoticeKind } from "./Notice";
import { RemoveDialog } from "./RemoveDialog";
import { SettingsPage } from "./SettingsPage";
import { useTheme } from "./theme";
import type { DownloadTask, Snapshot } from "./types";
import { formatBytes } from "./utils";
import { VideoPlayer } from "./VideoPlayer";
import { mac, WindowBar } from "./WindowBar";

const pages = [["downloads", "下载", Download], ["library", "媒体库", Images], ["settings", "设置", SlidersHorizontal]] as const;
type Page = (typeof pages)[number][0];
const empty: Snapshot = { settings: defaultSettings, account: { connected: false, name: "", username: "" }, tasks: [] };

export default function App() {
  const [data, setData] = useState<Snapshot>(empty);
  const loaded = data !== empty;
  const [page, setPage] = useState<Page>("downloads");
  const [theme, setTheme] = useTheme();
  const [restoring, setRestoring] = useState(desktop);
  const [douyin, setDouyin] = useState(false);
  const [login, setLogin] = useState(false);
  const [removing, setRemoving] = useState<DownloadTask[]>([]);
  const [viewing, setViewing] = useState<{ id: string; list: string[] } | null>(null);
  const [notices, setNotices] = useState<{ id: number; message: string; kind: NoticeKind }[]>([]);
  const nextNotice = useRef(0);
  // Files finished before this belong to the library only.
  const [since] = useState(() => Date.now());

  const notice = useCallback((message: string, kind: NoticeKind = "success") => {
    const id = ++nextNotice.current;
    setNotices(list => [...list.filter(item => item.message !== message), { id, message, kind }].slice(-3));
  }, []);
  const fail = useCallback((error: unknown) => notice(errorText(error), "error"), [notice]);

  useEffect(() => {
    let alive = true;
    let stop: (() => void) | undefined;
    let retry: ReturnType<typeof setTimeout> | undefined;
    void api.watch(next => { if (alive) setData(next); }, error => { if (alive) fail(error); })
      .then(unsubscribe => { if (alive) stop = unsubscribe; else unsubscribe(); });
    // Queued Telegram downloads continue by themselves, so keep trying after an offline start.
    const restore = (first: boolean) => {
      void api.restore().catch(error => {
        if (!alive) return;
        if (first) fail(error);
        retry = setTimeout(() => restore(false), 30_000);
      }).finally(() => { if (alive) setRestoring(false); });
    };
    if (desktop) {
      restore(true);
      void api.douyinStatus().then(status => { if (alive) setDouyin(status.sessionPresent); }).catch(() => {});
    }
    return () => { alive = false; clearTimeout(retry); stop?.(); };
  }, []);

  const actions = useMemo<RowActions & LibraryActions>(() => {
    const copy = (task: DownloadTask) => void navigator.clipboard.writeText(task.url).then(() => notice("链接已复制"), fail);
    return {
      copy, remove: setRemoving,
      control: (ids, action) => void api.control(ids, action).catch(fail),
      reveal: task => void api.reveal(task.id).catch(fail),
      open: (task: DownloadTask, list: DownloadTask[] = [task]) => {
        // Archives and documents belong to the system's own apps.
        if (kindOf(task.fileName) === "文件") void api.openFile(task.id).catch(fail);
        else setViewing({ id: task.id, list: list.filter(item => kindOf(item.fileName) !== "文件").map(item => item.id) });
      },
    };
  }, []);

  const byId = useMemo(() => new Map(data.tasks.map(task => [task.id, task])), [data.tasks]);
  const viewed = viewing && byId.get(viewing.id);
  const viewList = viewing ? viewing.list.flatMap(id => byId.get(id) ?? []) : [];
  const running = data.tasks.filter(task => groupOf(task) === "run"), waiting = data.tasks.filter(task => task.status === "queued");
  const speed = running.reduce((sum, task) => sum + task.speed, 0);
  const files = data.tasks.filter(task => task.status === "completed" && !task.discovery).length;
  const unfinished = data.tasks.filter(task => task.status !== "completed").length;
  const stuck = !data.account.connected && !restoring ? waiting.filter(task => task.platform === "telegram").length : 0;
  const counts: Record<Page, number> = { downloads: unfinished, library: files, settings: 0 };

  return <div className={mac ? "app mac" : "app"}>
    <WindowBar/>
    <nav className="app-sidebar" aria-label="主导航">
      <p className="brand" data-tauri-drag-region>拾帧</p>
      <div className="nav"><i style={{ transform: `translateY(${pages.findIndex(([id]) => id === page) * 42}px)` }}/>
        {pages.map(([id, label, Icon]) => <button key={id} aria-current={page === id ? "page" : undefined} onClick={() => setPage(id)}><Icon size={18} strokeWidth={1.7} aria-hidden="true"/><span>{label}</span>{counts[id] > 0 && <small>{counts[id]}</small>}</button>)}</div>
      <div className="activity"><strong>{speed ? `${formatBytes(speed)}/s` : running.length ? "准备中" : "空闲"}</strong><span>{running.length} 个下载中，{waiting.length} 个等待</span></div>
    </nav>
    <main className="app-body">
      <h1 data-tauri-drag-region>{pages.find(([id]) => id === page)![1]}</h1>
      {/* Kept mounted so a half-written link survives a visit to another page. */}
      <div className="page" hidden={page !== "downloads"}>
        <AddBar douyin={douyin} onLogin={() => setLogin(true)} onDone={notice} onOpen={id => { const task = byId.get(id); if (task) actions.open(task, [task]); }}/>
        {stuck > 0 && <div className="strip" role="status"><LogIn size={18} strokeWidth={1.7}/><span>登录 Telegram 后，{stuck} 个等待中的下载会继续</span><button className="button" onClick={() => setLogin(true)}>登录 Telegram</button></div>}
        {page === "downloads" && loaded && <DownloadsPage tasks={data.tasks} since={since} actions={actions}/>}
      </div>
      {page === "library" && loaded && <div className="page"><LibraryPage tasks={data.tasks} actions={actions}/></div>}
      {page === "settings" && loaded && <SettingsPage settings={data.settings} account={data.account} theme={theme} onTheme={setTheme} onLogin={() => setLogin(true)} onDouyin={setDouyin} onError={fail}/>}
      {loaded && <footer className="app-foot mono"><span title={data.settings.downloadDir}>{data.settings.downloadDir}</span><span>同时下载 {data.settings.concurrency}</span></footer>}
    </main>
    {viewed && <VideoPlayer task={viewed} items={viewList} onSelect={id => setViewing(old => old && { ...old, id })} onClose={() => setViewing(null)}
      onReveal={() => actions.reveal(viewed)} onRemove={() => setRemoving([viewed])}/>}
    {removing.length > 0 && <RemoveDialog tasks={removing} onClose={() => setRemoving([])} onRemove={async deleteFiles => {
      await api.remove(removing.map(task => task.id), deleteFiles);
      if (viewed && removing.includes(viewed)) setViewing(null);
      setRemoving([]);
      notice(deleteFiles ? "已删除文件和记录" : "已移除");
    }}/>}
    {login && <LoginModal settings={data.settings} onClose={() => setLogin(false)} onConnected={account => notice(`已登录 ${account.name}`)}/>}
    {notices.map(item => <Notice key={item.id} kind={item.kind} message={item.message} onClose={() => setNotices(list => list.filter(other => other.id !== item.id))}/>)}
  </div>;
}
