// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { AddBar } from "./AddBar";
import { api } from "./bridge";
import { allAdded } from "./designFixture";
import type { AddResult } from "./types";

vi.mock("./bridge", async original => ({ ...await original<typeof import("./bridge")>(), desktop: true }));
beforeEach(() => { vi.spyOn(api, "clipboardLinks").mockResolvedValue([]); });
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const box = () => screen.getByRole("textbox", { name: "链接" }) as HTMLTextAreaElement;
const paste = (value: string) => fireEvent.change(box(), { target: { value } });
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const setup = () => { const props = { douyin: false, onLogin: vi.fn(), onOpen: vi.fn(), onDone: vi.fn() }; render(<AddBar {...props}/>); return props; };
const result = (url: string, status: AddResult["status"], message: string | null = null): AddResult => ({ url, status, taskId: "7", message });

it("adds links from several platforms at once and clears the box", async () => {
  const enqueue = vi.spyOn(api, "enqueue").mockImplementation(allAdded), props = setup();
  paste("https://t.me/a/1\nhttps://b23.tv/x"); press("下载");
  await waitFor(() => expect(props.onDone).toHaveBeenCalledWith("已加入 2 个下载"));
  expect(enqueue).toHaveBeenCalledWith(["https://t.me/a/1", "https://b23.tv/x"], false);
  expect(box().value).toBe("");
});
it("asks before downloading one link again", async () => {
  const enqueue = vi.spyOn(api, "enqueue").mockResolvedValueOnce([result("https://t.me/a/1", "duplicate")]).mockImplementation(allAdded), props = setup();
  paste("https://t.me/a/1"); press("下载");
  await screen.findByText("这个链接下载过，文件还在");
  expect(props.onDone).not.toHaveBeenCalled();
  press("重新下载");
  await waitFor(() => expect(props.onDone).toHaveBeenCalled());
  expect(enqueue).toHaveBeenLastCalledWith(["https://t.me/a/1"], true);
});
it("skips known links in a batch and keeps only failed ones for another try", async () => {
  vi.spyOn(api, "enqueue").mockResolvedValue([result("https://t.me/a/1", "added"), result("https://t.me/a/2", "duplicate"), result("https://x.com/3", "error", "暂不支持此链接的平台")]);
  const props = setup();
  paste("https://t.me/a/1 https://t.me/a/2 https://x.com/3"); press("下载");
  await screen.findByText("暂不支持此链接的平台");
  expect(props.onDone).toHaveBeenCalledWith("已加入 1 个下载，跳过 1 个已有的");
  expect(box().value).toBe("https://x.com/3");
});
it("offers the login when Telegram is missing and keeps the text after a failure", async () => {
  vi.spyOn(api, "enqueue").mockResolvedValueOnce([result("https://t.me/a/1", "error", "请先连接 Telegram")]).mockRejectedValue(new Error("磁盘不可用"));
  const props = setup();
  paste("https://t.me/a/1"); press("下载");
  fireEvent.click(await screen.findByRole("button", { name: "登录 Telegram" }));
  expect(props.onLogin).toHaveBeenCalledOnce();
  press("下载");
  await screen.findByText("磁盘不可用");
  expect(box().value).toBe("https://t.me/a/1");
});
it("says so when pasted text holds no link", () => {
  const enqueue = vi.spyOn(api, "enqueue"); setup();
  paste("随便写点"); press("下载");
  expect(screen.getByRole("alert").textContent).toContain("没有找到可以下载的链接");
  expect(enqueue).not.toHaveBeenCalled();
});
it("only suggests copied links and stays quiet about ignored ones", async () => {
  vi.mocked(api.clipboardLinks).mockResolvedValue(["https://t.me/a/1", "https://t.me/a/2"]);
  const enqueue = vi.spyOn(api, "enqueue").mockImplementation(allAdded); setup();
  await screen.findByText("剪贴板里有 2 个链接");
  expect(enqueue).not.toHaveBeenCalled();
  press("忽略");
  fireEvent.focus(window);
  await waitFor(() => expect(api.clipboardLinks).toHaveBeenCalledTimes(2));
  expect(screen.queryByText("剪贴板里有 2 个链接")).toBeNull();
  vi.mocked(api.clipboardLinks).mockResolvedValue(["https://t.me/a/3"]);
  fireEvent.focus(window);
  fireEvent.click(await screen.findByRole("button", { name: "加入下载" }));
  await waitFor(() => expect(enqueue).toHaveBeenCalledWith(["https://t.me/a/3"], false));
});

it.each(["关闭", "取消", "Escape"])("keeps the empty picker interactive and dismisses it via %s", async action => {
  render(<main className="app-body"><AddBar douyin={false} onLogin={vi.fn()} onOpen={vi.fn()} onDone={vi.fn()}/></main>);
  press("选择内容");
  const dialog = await screen.findByRole("dialog", { name: "选择内容" });
  expect(screen.getByRole("main").hasAttribute("inert")).toBe(true);
  expect(dialog.closest("[inert]")).toBeNull();
  if (action === "Escape") fireEvent.keyDown(document, { key: action });
  else press(action);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("main").hasAttribute("inert")).toBe(false);
});
