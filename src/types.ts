import type { PlatformId } from "./platforms";
export type TaskStatus =
  "queued" | "resolving" | "downloading" | "paused" | "completed" | "failed" | "canceled";
export interface DownloadTask {
  storage?: {base: string; workId: string; directory: string | null} | null;
  xiaohongshu?: {kind: string; imageIndex?: number | null} | null;
  topics?: string[];
  discovery?: {kind:string;source:string;cursor:string;seen:string[];pages:number;done:boolean} | null;
  batch?: {id: string; title: string} | null;
  id: string;
  platform: PlatformId;
  url: string;
  title: string;
  fileName: string;
  thumbnail?: string | null;
  totalBytes: number;
  downloadedBytes: number;
  speed: number;
  status: TaskStatus;
  outputPath: string;
  createdAt: number;
  updatedAt?: number;
  error: string | null;
  source: string;
}
export interface Settings {
  downloadDir: string;
  concurrency: number;
  apiId: string;
  apiHash: string;
  proxyUrl: string;
  resumeOnStart: boolean;
  notifyFinished: boolean;
  watchClipboard: boolean;
  keepRunning: boolean;
}
export interface Account {
  connected: boolean;
  name: string;
  username: string;
}
export interface Snapshot {
  /** Number of the last change included; pushes continue from here. */
  rev?: number;
  settings: Settings;
  account: Account;
  tasks: DownloadTask[];
}
export interface MediaPreview {
  topics?: string[];
  url: string;
  title: string;
  fileName: string;
  thumbnail?: string | null;
  size: number;
  source: string;
  kind: string;
}
export interface AuthResult {
  step: "code" | "password" | "connected";
  hint: string;
  account: Account | null;
}
export interface QrLoginResult {
  step: "qr" | "password" | "connected";
  url: string | null;
  expiresAt: number;
  hint: string;
  account: Account | null;
}


/** What happened to one added link. `duplicate`: downloaded before and the file still exists. */
export interface AddResult {
  url: string;
  status: "added" | "duplicate" | "active" | "error";
  taskId: string | null;
  message: string | null;
}
