import type { DownloadTask, TaskStatus } from "./types";
import { formatBytes } from "./utils";

export type MediaKind = "视频" | "图片" | "音频" | "文件";
export type Group = "run" | "wait" | "pause" | "fail" | "done";

const groups: Record<TaskStatus, Group> = {
  downloading: "run", resolving: "run", queued: "wait", paused: "pause", failed: "fail", canceled: "fail", completed: "done",
};
export const groupOf = (task: DownloadTask) => groups[task.status];

export function kindOf(name: string): MediaKind {
  if (/\.(mp4|mkv|mov|webm|m4v|avi)$/i.test(name)) return "视频";
  if (/\.(jpe?g|png|webp|gif|bmp|avif)$/i.test(name)) return "图片";
  if (/\.(mp3|m4a|flac|wav|ogg|opus|aac)$/i.test(name)) return "音频";
  return "文件";
}

/** Gallery files are only numbered on disk, so show which work they belong to. */
export function displayName(task: DownloadTask) {
  if (!task.fileName) return task.title;
  return /^\d+\.\w+$/.test(task.fileName) ? `${task.title.replace(/ · \d+$/, "")} ${task.fileName}` : task.fileName;
}

/** Every link in pasted text, once, without the punctuation that follows it. */
export function splitLinks(text: string) {
  return [...new Set(text.match(/https?:\/\/[^\s，。）)」】]+/g) ?? [])];
}

export function remaining(task: DownloadTask) {
  if (!task.speed || !task.totalBytes) return "";
  const seconds = Math.ceil((task.totalBytes - task.downloadedBytes) / task.speed);
  return seconds > 5400 ? `还剩 ${(seconds / 3600).toFixed(1)} 小时` : seconds > 90 ? `还剩 ${Math.round(seconds / 60)} 分钟` : `还剩 ${seconds} 秒`;
}

/** Running first, then the queue in the order it will start, then what needs attention. */
export function downloadRows(tasks: DownloadTask[], since: number) {
  const rank: Record<Group, number> = { run: 0, wait: 1, fail: 2, pause: 3, done: 4 };
  return tasks
    .filter(task => task.status !== "completed" || (task.updatedAt ?? task.createdAt) >= since)
    .map((task, index) => ({ task, index, rank: rank[groupOf(task)] }))
    .sort((a, b) => a.rank - b.rank || (a.rank === 1 ? a.task.createdAt - b.task.createdAt : 0) || a.index - b.index)
    .map(row => row.task);
}

export interface LibraryFilter { query: string; kind: string; source: string; sort: string }
export const sourceKey = (task: DownloadTask) => `${task.platform}:${task.source}`;
export function matches(task: DownloadTask, { query, kind }: LibraryFilter) {
  if (kind && kindOf(task.fileName) !== kind) return false;
  const words = query.trim().toLowerCase();
  return !words || [task.title, task.fileName, task.source, ...(task.topics ?? [])].join(" ").toLowerCase().includes(words);
}
export const byName = new Intl.Collator("zh-CN", { numeric: true });
export function sorted(tasks: DownloadTask[], sort: string) {
  return [...tasks].sort((a, b) =>
    sort === "name" ? byName.compare(displayName(a), displayName(b))
      : sort === "size" ? b.totalBytes - a.totalBytes
        : (b.updatedAt ?? b.createdAt) - (a.updatedAt ?? a.createdAt));
}
export const describe = (task: DownloadTask) => [kindOf(task.fileName), task.totalBytes ? formatBytes(task.totalBytes) : ""].filter(Boolean).join(" · ");
export const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);
