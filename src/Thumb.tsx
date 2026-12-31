import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { api, desktop } from "./bridge";
import { kindOf } from "./media";
import type { DownloadTask } from "./types";

/** The saved preview, else the picture itself, else the file format. */
export function Thumb({ task }: { task: DownloadTask }) {
  const [failed, setFailed] = useState<string[]>([]);
  const [own, setOwn] = useState<string | null>(null);
  const saved = task.thumbnail && !failed.includes(task.thumbnail) ? task.thumbnail : null;
  const needsOwn = !saved && desktop && kindOf(task.fileName) === "图片" && task.status === "completed";
  useEffect(() => {
    if (!needsOwn) return;
    let alive = true;
    void api.playbackPath(task.id).then(path => { if (alive) setOwn(convertFileSrc(path)); }).catch(() => {});
    return () => { alive = false; };
  }, [needsOwn, task.id]);
  const src = saved ?? (own && !failed.includes(own) ? own : null);
  const format = /\.(\w{1,5})$/.exec(task.fileName)?.[1].toUpperCase();
  return <span className="thumb">
    {src ? <img src={src} alt="" loading="lazy" decoding="async" referrerPolicy="no-referrer" onError={() => setFailed(list => [...list, src])}/> : <span aria-hidden="true">{format ?? "···"}</span>}
  </span>;
}
