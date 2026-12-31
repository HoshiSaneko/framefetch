import type { Account, DownloadTask, Settings, Snapshot } from "./types";

type Progress = Pick<DownloadTask, "id" | "downloadedBytes" | "totalBytes" | "speed" | "updatedAt">;
/** One numbered change pushed by the desktop side. */
export interface Delta {
  rev: number;
  progress?: Progress[];
  upserts?: DownloadTask[];
  /** Present only when downloads were added, removed or moved. */
  order?: string[];
  account?: Account;
  settings?: Settings;
}

/** Unchanged downloads keep their object identity so their rows need not render again. */
export function applyDelta(state: Snapshot, delta: Delta): Snapshot {
  const { progress = [], upserts = [], order } = delta;
  let tasks = state.tasks;
  if (progress.length || upserts.length || order) {
    const updates = new Map<string, DownloadTask>(upserts.map(task => [task.id, task]));
    const moving = new Map(progress.map(item => [item.id, item]));
    const next = tasks.map(task => updates.get(task.id) ?? (moving.has(task.id) ? { ...task, ...moving.get(task.id) } : task));
    if (order) {
      const known = new Map([...next, ...upserts].map(task => [task.id, task]));
      tasks = order.flatMap(id => known.get(id) ?? []);
    } else tasks = next;
  }
  return { ...state, rev: delta.rev, tasks, account: delta.account ?? state.account, settings: delta.settings ?? state.settings };
}

/** Load once, then follow changes. A missing number means a lost push, so load again; a failed load is tried again. */
export async function follow(
  load: () => Promise<Snapshot>,
  listen: (onDelta: (delta: Delta) => void) => Promise<() => void>,
  onData: (data: Snapshot) => void,
  onError: (error: unknown) => void,
) {
  let state: Snapshot | null = null;
  let waiting: Delta[] = [];
  let loading = false;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  const reload = async () => {
    if (loading || stopped) return;
    clearTimeout(retry);
    loading = true;
    try {
      state = await load();
      const missed = waiting; waiting = [];
      for (const delta of missed) if (delta.rev > (state.rev ?? 0)) state = applyDelta(state, delta);
      onData(state);
    } catch (error) { onError(error); if (!stopped) retry = setTimeout(() => void reload(), 2000); }
    finally { loading = false; }
  };
  const stop = await listen(delta => {
    if (loading || !state) { waiting.push(delta); return; }
    const rev = state.rev ?? 0;
    if (delta.rev <= rev) return;
    if (delta.rev !== rev + 1) { void reload(); return; }
    state = applyDelta(state, delta);
    onData(state);
  });
  await reload();
  return () => { stopped = true; clearTimeout(retry); stop(); };
}
