import { expect, it, vi } from "vitest";
import { applyDelta, follow, type Delta } from "./downloads";
import { designFixture } from "./designFixture";
import type { Snapshot } from "./types";

const base = (): Snapshot => ({ ...designFixture(), rev: 1 });

it("applies progress without touching other rows", () => {
  const before = base();
  const after = applyDelta(before, { rev: 2, progress: [{ id: "demo-0", downloadedBytes: 9, totalBytes: 10, speed: 3, updatedAt: 5 }] });
  expect(after.tasks[0]).toMatchObject({ downloadedBytes: 9, speed: 3, title: before.tasks[0].title });
  expect(after.tasks[1]).toBe(before.tasks[1]);
  expect(before.tasks[0].downloadedBytes).not.toBe(9);
});

it("adds, removes and reorders by the given order", () => {
  const before = base();
  const added = { ...before.tasks[0], id: "new" };
  const after = applyDelta(before, { rev: 2, upserts: [added], order: ["new", "demo-2", "demo-0"] });
  expect(after.tasks.map(task => task.id)).toEqual(["new", "demo-2", "demo-0"]);
});

it("keeps changes that arrive while loading, ignores old ones and reloads after a gap", async () => {
  let push!: (delta: Delta) => void;
  let finish!: (data: Snapshot) => void;
  const load = vi.fn().mockReturnValueOnce(new Promise<Snapshot>(resolve => { finish = resolve; })).mockResolvedValue({ ...base(), rev: 9 });
  const seen: Snapshot[] = [];
  const done = follow(load, async handler => { push = handler; return () => {}; }, data => seen.push(data), vi.fn());
  await Promise.resolve();
  const progress = (rev: number, downloadedBytes: number): Delta => ({ rev, progress: [{ id: "demo-0", downloadedBytes, totalBytes: 10, speed: 0, updatedAt: 1 }] });
  push(progress(3, 3)); push(progress(4, 4));
  finish({ ...base(), rev: 3 });
  await done;
  expect(seen.at(-1)).toMatchObject({ rev: 4 });
  expect(seen.at(-1)!.tasks[0].downloadedBytes).toBe(4);
  push(progress(4, 1));
  expect(seen.at(-1)!.tasks[0].downloadedBytes).toBe(4);
  push(progress(8, 8));
  await vi.waitFor(() => expect(seen.at(-1)!.rev).toBe(9));
  expect(load).toHaveBeenCalledTimes(2);
});

it("tries again after a failed load until it is stopped", async () => {
  vi.useFakeTimers();
  try {
    const load = vi.fn().mockRejectedValueOnce("还没准备好").mockResolvedValue(base()), data = vi.fn(), failed = vi.fn();
    const stop = await follow(load, async () => () => {}, data, failed);
    expect(failed).toHaveBeenCalledWith("还没准备好");
    await vi.advanceTimersByTimeAsync(2000);
    expect(data).toHaveBeenCalledOnce();
    load.mockRejectedValue("失败");
    stop();
    await vi.advanceTimersByTimeAsync(9000);
    expect(load).toHaveBeenCalledTimes(2);
  } finally { vi.useRealTimers(); }
});
