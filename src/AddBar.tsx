import { useEffect, useRef, useState, type FormEvent } from "react";
import { ClipboardList, Info, ListChecks, LoaderCircle } from "lucide-react";
import { api, desktop } from "./bridge";
import { errorText, splitLinks } from "./media";
import { PickContent } from "./PickContent";
import type { AddResult } from "./types";

const LIMIT = 500;
export async function addLinks(links: string[], force = false) {
  const results: AddResult[] = [];
  for (let start = 0; start < links.length; start += LIMIT) results.push(...await api.enqueue(links.slice(start, start + LIMIT), force));
  return results;
}

type Prompt = { text: string; kind: "duplicate"; link: string; id: string } | { text: string; kind: "login" | "error" };

/** The one place where downloads are added. */
export function AddBar({ douyin, onLogin, onOpen, onDone }: {
  douyin: boolean;
  onLogin: () => void;
  onOpen: (id: string) => void;
  onDone: (message: string) => void;
}) {
  const input = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [prompt, setPrompt] = useState<Prompt | null>(null);
  const [picking, setPicking] = useState(false);
  const [copied, setCopied] = useState<string[]>([]);
  const ignored = useRef("");

  useEffect(() => {
    const focus = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "n") { event.preventDefault(); input.current?.focus(); }
    };
    window.addEventListener("keydown", focus);
    return () => window.removeEventListener("keydown", focus);
  }, []);
  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    const look = () => void api.clipboardLinks().then(links => { if (alive) setCopied(links.join() === ignored.current ? [] : links); }).catch(() => {});
    look();
    window.addEventListener("focus", look);
    return () => { alive = false; window.removeEventListener("focus", look); };
  }, []);

  const add = async (links: string[], force = false) => {
    setBusy(true); setPrompt(null);
    try {
      const results = await addLinks(links, force);
      const of = (status: AddResult["status"]) => results.filter(result => result.status === status);
      const added = of("added").length, failed = of("error"), duplicate = of("duplicate"), skipped = duplicate.length + of("active").length;
      // Only what still needs attention stays in the box.
      setText(failed.map(result => result.url).join("\n"));
      if (results.length === 1 && duplicate.length) {
        setPrompt({ kind: "duplicate", text: "这个链接下载过，文件还在", link: links[0], id: duplicate[0].taskId! });
      } else if (failed.length) {
        const reason = failed[0].message ?? "加入失败，请重试";
        setPrompt({ kind: reason.includes("连接 Telegram") ? "login" : "error", text: failed.length > 1 ? `${failed.length} 个链接没有加入：${reason}` : reason });
      }
      if (added || (skipped && !(results.length === 1 && duplicate.length)))
        onDone([added ? `已加入 ${added} 个下载` : "", skipped ? `跳过 ${skipped} 个已有的` : ""].filter(Boolean).join("，"));
    } catch (error) { setPrompt({ kind: "error", text: errorText(error) }); }
    finally { setBusy(false); }
  };
  const submit = (event?: FormEvent) => {
    event?.preventDefault();
    if (busy) return;
    const links = splitLinks(text);
    if (links.length) void add(links);
    else { setPrompt(text.trim() ? { kind: "error", text: "没有找到可以下载的链接" } : null); input.current?.focus(); }
  };
  return <>
    <form className="add-bar" onSubmit={submit}>
      <textarea ref={input} aria-label="链接" placeholder="粘贴链接，可以一次粘贴多条、混合平台" value={text} disabled={busy}
        rows={Math.min(6, Math.max(1, text.split("\n").length))} onChange={event => { setText(event.target.value); setPrompt(null); }}
        onKeyDown={event => { if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); submit(); } }}/>
      <button type="button" className="button quiet" disabled={busy} onClick={() => setPicking(true)}><ListChecks/>选择内容</button>
      <button className="button primary" disabled={busy}>{busy ? <><LoaderCircle className="spin"/>正在加入…</> : "下载"}</button>
    </form>
    {prompt && <div className="strip" role="alert"><Info size={18} strokeWidth={1.7}/><span>{prompt.text}</span>
      {prompt.kind === "duplicate" && <><button className="button" onClick={() => { setPrompt(null); onOpen(prompt.id); }}>打开文件</button><button className="button" onClick={() => void add([prompt.link], true)}>重新下载</button></>}
      {prompt.kind === "login" && <button className="button" onClick={onLogin}>登录 Telegram</button>}
      <button className="button quiet" onClick={() => setPrompt(null)}>关闭</button></div>}
    {copied.length > 0 && !prompt && <div className="strip" role="status"><ClipboardList size={18} strokeWidth={1.7}/><span>剪贴板里有 {copied.length} 个链接</span>
      <button className="button quiet" onClick={() => { ignored.current = copied.join(); setCopied([]); }}>忽略</button>
      <button className="button" disabled={busy} onClick={() => { setCopied([]); void add(copied); }}>加入下载</button></div>}
    {picking && <PickContent links={splitLinks(text)} douyin={douyin} onClose={() => setPicking(false)} onDone={message => { setPicking(false); setText(""); onDone(message); }}/>}
  </>;
}
