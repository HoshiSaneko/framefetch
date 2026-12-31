// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import App from "./App";
import { api } from "./bridge";
import { designFixture } from "./designFixture";
import type { Snapshot } from "./types";

let push: (data: Snapshot) => void;
const show = (data: Snapshot) => {
  vi.spyOn(api, "watch").mockImplementation(async onData => { push = onData; onData(data); return () => {}; });
  render(<App/>);
};
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
beforeEach(() => localStorage.clear());
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("gives every unfinished file its own row and filters by state", async () => {
  show(designFixture());
  await screen.findByText("山间日出.mp4");
  const list = () => within(screen.getByRole("region", { name: "下载列表" }));
  expect(list().getAllByRole("checkbox")).toHaveLength(5);
  press(/^失败 1/);
  expect(list().getAllByRole("checkbox")).toHaveLength(1);
  expect(screen.getByText(/连接中断，请重试（演示状态）/)).toBeTruthy();
});
it("pauses and resumes everything or a selection with one request", async () => {
  const control = vi.spyOn(api, "control").mockResolvedValue(); show(designFixture());
  await screen.findByText("山间日出.mp4");
  press("全部暂停"); expect(control).toHaveBeenLastCalledWith(["demo-0", "demo-1", "demo-5"], "pause");
  press(/^已暂停 1/); press("全部继续"); expect(control).toHaveBeenLastCalledWith(["demo-2"], "resume");
  press(/^失败 1/); press("全部继续"); expect(control).toHaveBeenLastCalledWith(["demo-6"], "resume");
  press(/^全部 5/);
  fireEvent.click(screen.getByRole("checkbox", { name: "选择 城市漫游.mp4" }));
  press("暂停"); expect(control).toHaveBeenLastCalledWith(["demo-1"], "pause");
});
it("confirms before removing and keeps the dialog open when it fails", async () => {
  const remove = vi.spyOn(api, "remove").mockRejectedValueOnce(new Error("文件正在使用")).mockResolvedValue(); show(designFixture());
  await screen.findByText("山间日出.mp4");
  press("选择"); press("全选"); press("移除");
  const dialog = within(screen.getByRole("dialog", { name: "移除 5 项？" }));
  expect(remove).not.toHaveBeenCalled();
  expect(dialog.queryByRole("button", { name: "删除文件" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "移除" }));
  await screen.findByText("文件正在使用");
  fireEvent.click(dialog.getByRole("button", { name: "移除" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(remove.mock.calls[1][0]).toHaveLength(5);
});
it("separates finished files into a searchable library and asks what to delete", async () => {
  const remove = vi.spyOn(api, "remove").mockResolvedValue(); show(designFixture());
  press(/媒体库/);
  expect(await screen.findByRole("button", { name: "打开 旅行照片.jpg" })).toBeTruthy();
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "采访" } });
  expect(screen.queryByRole("button", { name: "打开 旅行照片.jpg" })).toBeNull();
  press("采访录音.mp3 的更多操作");
  fireEvent.click(screen.getByRole("menuitem", { name: "删除" }));
  press("删除文件");
  await waitFor(() => expect(remove).toHaveBeenCalledWith(["demo-4"], true));
});
it("opens documents in the system app and media in the viewer", async () => {
  const data = designFixture(); data.tasks[5].status = "completed";
  const open = vi.spyOn(api, "openFile").mockResolvedValue(); vi.spyOn(api, "playbackPath").mockResolvedValue("a.jpg");
  show(data); press(/媒体库/);
  fireEvent.click(await screen.findByRole("button", { name: "打开 素材归档.zip" }));
  expect(open).toHaveBeenCalledWith("demo-5");
  expect(screen.queryByRole("dialog")).toBeNull();
  press("打开 旅行照片.jpg");
  expect(screen.getByRole("dialog", { name: "旅行照片.jpg" })).toBeTruthy();
  expect(screen.getByText("1 / 2")).toBeTruthy();
});
it("draws only visible rows of a very long list", async () => {
  const data = designFixture(), [first] = data.tasks;
  data.tasks = Array.from({ length: 5000 }, (_, index) => ({ ...first, id: `n${index}` }));
  show(data);
  await screen.findByRole("button", { name: "全部 5000" });
  expect(screen.getAllByRole("progressbar").length).toBeLessThan(40);
});
it("explains why Telegram downloads wait and stops once connected", async () => {
  const data = designFixture(); show(data);
  await screen.findByText(/登录 Telegram 后，1 个等待中的下载会继续/);
  push({ ...data, account: { connected: true, name: "A", username: "" } });
  await waitFor(() => expect(screen.queryByText(/登录 Telegram 后/)).toBeNull());
});
it("saves settings at once and remembers the theme", async () => {
  const save = vi.spyOn(api, "saveSettings").mockImplementation(async settings => settings); show(designFixture());
  press("设置");
  fireEvent.click(await screen.findByRole("switch", { name: /识别剪贴板链接/ }));
  expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ watchClipboard: false, concurrency: 4 }));
  vi.spyOn(api, "pickFolder").mockResolvedValueOnce(null).mockResolvedValueOnce("D:\\我的下载");
  press("更改"); press("更改");
  await waitFor(() => expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ downloadDir: "D:\\我的下载" })));
  expect(save).toHaveBeenCalledTimes(2);
  save.mockRejectedValueOnce("代理地址格式无效");
  const proxy = screen.getByRole("textbox", { name: "Telegram 代理" });
  fireEvent.change(proxy, { target: { value: "x" } }); fireEvent.blur(proxy);
  await screen.findByText("代理地址格式无效");
  press("深色");
  expect(document.documentElement.dataset.theme).toBe("dark");
  expect(localStorage.getItem("framefetch.theme")).toBe("dark");
});
it("keeps a half-written link while visiting another page", async () => {
  show(designFixture());
  const box = () => screen.getByRole("textbox", { name: "链接" }) as HTMLTextAreaElement;
  fireEvent.change(box(), { target: { value: "https://t.me/a/1" } });
  press(/媒体库/); press(/^下载 ?5$/);
  expect(box().value).toBe("https://t.me/a/1");
});
it("switches the number of parallel downloads and shows it in the footer", async () => {
  const save = vi.spyOn(api, "saveSettings").mockImplementation(async settings => settings); show(designFixture());
  press("设置");
  fireEvent.click(await screen.findByRole("button", { name: "2" }));
  expect(save).toHaveBeenLastCalledWith(expect.objectContaining({ concurrency: 2 }));
  expect(screen.getByText("同时下载 4")).toBeTruthy();
});
