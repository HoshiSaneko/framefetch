import { expect, it } from "vitest";
import { designFixture } from "./designFixture";
import { displayName, downloadRows, kindOf, matches, remaining, sorted, splitLinks } from "./media";

const task = designFixture().tasks[0];
const filter = { query: "", kind: "", source: "", sort: "new" };

it("finds every link in shared text once", () => {
  expect(splitLinks("看 https://t.me/a/1，还有 https://b23.tv/x\nhttps://t.me/a/1 https://v.douyin.com/abc/ 复制打开")).toEqual(["https://t.me/a/1", "https://b23.tv/x", "https://v.douyin.com/abc/"]);
  expect(splitLinks("没有链接")).toEqual([]);
});
it("names numbered gallery files after their work", () => {
  expect(displayName({ ...task, title: "京都三日 · 2", fileName: "02.jpg" })).toBe("京都三日 02.jpg");
  expect(displayName({ ...task, title: "标题", fileName: "山间.mp4" })).toBe("山间.mp4");
});
it("lists running files first, then the queue in starting order, then the rest", () => {
  const make = (id: string, status: typeof task.status, createdAt: number, updatedAt = 0) => ({ ...task, id, status, createdAt, updatedAt });
  const rows = downloadRows([make("later", "queued", 9), make("old-done", "completed", 1, 50), make("done", "completed", 1, 200), make("paused", "paused", 1), make("sooner", "queued", 2), make("failed", "failed", 1), make("run", "downloading", 5)], 100);
  expect(rows.map(row => row.id)).toEqual(["run", "sooner", "later", "failed", "paused", "done"]);
});
it("searches names, authors and topics and sorts naturally", () => {
  expect(matches({ ...task, topics: ["旅行"] }, { ...filter, query: "旅行" })).toBe(true);
  expect(matches(task, { ...filter, kind: "图片" })).toBe(false);
  const names = sorted(["10.mp4 a", "2.mp4 a"].map((fileName, i) => ({ ...task, id: String(i), fileName })), "name").map(item => item.fileName);
  expect(names).toEqual(["2.mp4 a", "10.mp4 a"]);
  expect(["a.MP4", "a.webp", "a.m4a", "a.zip"].map(kindOf)).toEqual(["视频", "图片", "音频", "文件"]);
});
it("estimates the time left only while data arrives", () => {
  expect(remaining({ ...task, totalBytes: 1000, downloadedBytes: 0, speed: 100 })).toBe("还剩 10 秒");
  expect(remaining({ ...task, speed: 0 })).toBe("");
});
