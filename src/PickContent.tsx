import { useEffect, useState } from "react";
import { api } from "./bridge";
import { DouyinLibrary } from "./DouyinLibrary";
import { errorText } from "./media";
import { Select } from "./Menu";
import { Modal } from "./Modal";
import { detectPlatform } from "./platforms";
import { Segments } from "./Segments";
import type { AddResult } from "./types";
import { formatBytes } from "./utils";

type Submit = (force: boolean) => Promise<AddResult>;
type Report = (link: string, submit: Submit | null) => void;
interface Loaded {
  title: string;
  note: string;
  formats?: { id: string; label: string }[];
  hasAudio?: boolean;
  thumbnail?: string | null;
  images?: string[];
}

// Each preview starts a parser, so read them one after another.
let queue: Promise<unknown> = Promise.resolve();
const inTurn = <T,>(work: () => Promise<T>) => { const next = queue.then(work); queue = next.catch(() => {}); return next; };

async function load(link: string): Promise<Loaded> {
  const platform = detectPlatform(link);
  const by = (author?: string | null) => [platform!.name, author].filter(Boolean).join(" · ");
  if (platform?.id === "bilibili") { const p = await api.bilibiliPreview(link); return { ...p, note: by(p.author) }; }
  if (platform?.id === "xiaohongshu") { const p = await api.xiaohongshuPreview(link); return { ...p, note: by(p.author) }; }
  if (platform?.id === "telegram") { const p = await api.preview(link); return { title: p.fileName, note: `${by(p.source)} · ${formatBytes(p.size)}` }; }
  if (platform?.id === "douyin") return { title: "抖音作品", note: "会下载作品的全部内容" };
  throw new Error("暂不支持这个平台");
}

export function LinkChoice({ link, report }: { link: string; report: Report }) {
  const [data, setData] = useState<Loaded | null>(null);
  const [error, setError] = useState("");
  const [choice, setChoice] = useState("");
  const [cover, setCover] = useState(false);
  const [images, setImages] = useState<number[]>([]);
  useEffect(() => {
    let alive = true;
    void inTurn(async () => alive ? load(link) : null).then(loaded => {
      if (!alive || !loaded) return;
      setData(loaded);
      setChoice(loaded.formats?.[0]?.id ?? (loaded.hasAudio ? "audio" : "cover"));
      setImages(loaded.images?.map((_, index) => index) ?? []);
    }).catch(reason => { if (alive) setError(errorText(reason)); });
    return () => { alive = false; };
  }, [link]);
  const platform = detectPlatform(link)?.id;
  const gallery = !!data?.images?.length;
  const formats: [string, string][] = [...(data?.formats ?? []).map(format => [format.id, format.label] as [string, string]), ...(data?.hasAudio ? [["audio", "仅音频"] as [string, string]] : []), ...(data?.thumbnail ? [["cover", "仅封面"] as [string, string]] : [])];
  // A few short names fit side by side; longer lists open as a dropdown.
  const short = formats.length <= 6 && formats.reduce((sum, [, name]) => sum + name.length, 0) <= 28;
  const video = !["audio", "cover"].includes(choice);
  useEffect(() => {
    if (!data || (gallery && !images.length)) { report(link, null); return; }
    const selection = { kind: video ? "video" as const : choice as "audio" | "cover", format: video ? choice : null };
    report(link, platform === "bilibili" ? force => api.enqueueBilibili(link, selection, video && cover, force)
      : platform === "xiaohongshu" ? force => api.enqueueXiaohongshu(link, gallery ? { kind: "images", format: null } : selection, gallery ? images : [], force)
        : async force => (await api.enqueue([link], force))[0]);
  }, [data, choice, cover, images, link]);
  return <section className="pick-item" aria-label={data?.title ?? link}>
    <div className="pick-head"><strong>{data?.title ?? link}</strong>{gallery && <span>已选 {images.length} / {data!.images!.length} 张</span>}</div>
    {error ? <p className="inline-error" role="alert">{error}</p> : <span className="muted">{data?.note ?? "正在读取…"}</span>}
    {data?.formats && !gallery && (short ? <Segments label="内容" value={choice} options={formats} onChange={setChoice}/> : <Select label="内容" value={choice} options={formats} onChange={setChoice}/>)}
    {platform === "bilibili" && data?.thumbnail && video && <label className="check"><input type="checkbox" checked={cover} onChange={event => setCover(event.target.checked)}/>同时下载封面</label>}
    {gallery && <><button type="button" className="text-button" onClick={() => setImages(images.length === data!.images!.length ? [] : data!.images!.map((_, index) => index))}>{images.length === data!.images!.length ? "取消全选" : "全选"}</button>
      <div className="pick-images">{data!.images!.map((src, index) => <label key={index} data-selected={images.includes(index)}>
        <img src={src} alt="" loading="lazy" referrerPolicy="no-referrer"/>
        <input type="checkbox" aria-label={`图片 ${index + 1}`} checked={images.includes(index)} onChange={() => setImages(list => list.includes(index) ? list.filter(item => item !== index) : [...list, index].sort((a, b) => a - b))}/>
      </label>)}</div></>}
  </section>;
}

/** Choose quality, cover or single pictures, or browse the Douyin account. */
export function PickContent({ links, douyin, onClose, onDone }: { links: string[]; douyin: boolean; onClose: () => void; onDone: (message: string) => void }) {
  const [tab, setTab] = useState<"links" | "douyin">(!links.length && douyin ? "douyin" : "links");
  const [pending, setPending] = useState(links);
  const [ready, setReady] = useState<Record<string, Submit | null>>({});
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const [again, setAgain] = useState(false);
  const report: Report = (link, submit) => { setAgain(false); setReady(list => ({ ...list, [link]: submit })); };
  const chosen = pending.filter(link => ready[link]);
  const download = async () => {
    setBusy(true); setProblem("");
    const left: string[] = [], errors: string[] = [];
    let added = 0, duplicate = 0;
    for (const link of chosen) {
      try {
        const result = await ready[link]!(again);
        if (result.status === "added") added++;
        else if (result.status === "duplicate") { duplicate++; left.push(link); }
        else if (result.status === "error") { errors.push(result.message ?? "加入失败"); left.push(link); }
      } catch (error) { errors.push(errorText(error)); left.push(link); }
    }
    setBusy(false);
    if (!left.length) { onDone(added ? `已加入 ${added} 个作品` : "这些内容已在下载列表中"); return; }
    setPending(left);
    setAgain(duplicate > 0 && !errors.length);
    setProblem([added ? `已加入 ${added} 个作品` : "", duplicate ? `${duplicate} 个下载过，文件还在` : "", ...errors].filter(Boolean).join("；"));
  };
  return <Modal title="选择内容" className="pick-modal" onClose={onClose} busy={busy}>
    {douyin && <Segments label="来源" value={tab} disabled={busy} options={[["links", "粘贴的链接"], ["douyin", "我的抖音"]] as const} onChange={setTab}/>}
    {tab === "douyin" ? <DouyinLibrary onBusyChange={setBusy} onAdded={async () => {}} onQueued={() => onDone("已开始读取抖音作品")}/>
      : <><div className="pick-list">{pending.length ? pending.map(link => <LinkChoice key={link} link={link} report={report}/>) : <p className="muted">先把作品链接粘贴到输入框，再来选择清晰度、封面或图片。</p>}</div>
        {problem && <p className="inline-error" role="alert">{problem}</p>}
        <div className="modal-actions"><button className="button quiet" disabled={busy} onClick={onClose}>取消</button><button className="button primary" disabled={busy || !chosen.length} onClick={() => void download()}>{busy ? "正在加入…" : again ? "重新下载" : "下载所选内容"}</button></div></>}
  </Modal>;
}
