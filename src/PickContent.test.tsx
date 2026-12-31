// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { api } from "./bridge";
import { PickContent } from "./PickContent";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });
const video = "https://www.bilibili.com/video/BV1xx411c7mD", note = "https://www.xiaohongshu.com/explore/1";
const added = { url: "", status: "added" as const, taskId: "1", message: null };
const bilibili = () => vi.spyOn(api, "bilibiliPreview").mockResolvedValue({ url: video, title: "示例视频", thumbnail: "https://i0.hdslb.com/a.jpg", formats: [{ id: "80", label: "1080P" }, { id: "64", label: "720P" }], hasAudio: true, author: "作者" });
// The button stays disabled until every shown link has reported what it would download.
const submit = async () => {
  const button = await screen.findByRole("button", { name: "下载所选内容" });
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(button);
};

it("submits the chosen quality with a cover and the chosen pictures together", async () => {
  bilibili();
  vi.spyOn(api, "xiaohongshuPreview").mockResolvedValue({ url: note, title: "露营", thumbnail: null, formats: [], hasAudio: false, images: ["https://a/1", "https://a/2", "https://a/3"] });
  const clip = vi.spyOn(api, "enqueueBilibili").mockResolvedValue(added), pictures = vi.spyOn(api, "enqueueXiaohongshu").mockResolvedValue(added), done = vi.fn();
  render(<PickContent links={[video, note]} douyin={false} onClose={vi.fn()} onDone={done}/>);
  fireEvent.click(await screen.findByRole("button", { name: "720P" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "同时下载封面" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "图片 2" }));
  await submit();
  await waitFor(() => expect(done).toHaveBeenCalledWith("已加入 2 个作品"));
  expect(clip).toHaveBeenCalledWith(video, { kind: "video", format: "64" }, true, false);
  expect(pictures).toHaveBeenCalledWith(note, { kind: "images", format: null }, [0, 2], false);
});
it.each([["audio", "仅音频"], ["cover", "仅封面"]])("sends no video format for %s", async (kind, name) => {
  bilibili();
  const enqueue = vi.spyOn(api, "enqueueBilibili").mockResolvedValue(added);
  render(<PickContent links={[video]} douyin={false} onClose={vi.fn()} onDone={vi.fn()}/>);
  fireEvent.click(await screen.findByRole("button", { name }));
  expect(screen.queryByRole("checkbox")).toBeNull();
  await submit();
  await waitFor(() => expect(enqueue).toHaveBeenCalledWith(video, { kind, format: null }, false, false));
});
it("asks before downloading existing content again", async () => {
  bilibili();
  const enqueue = vi.spyOn(api, "enqueueBilibili").mockResolvedValueOnce({ ...added, status: "duplicate" }).mockResolvedValue(added), done = vi.fn();
  render(<PickContent links={[video]} douyin={false} onClose={vi.fn()} onDone={done}/>);
  await screen.findByText("示例视频"); await submit();
  fireEvent.click(await screen.findByRole("button", { name: "重新下载" }));
  await waitFor(() => expect(done).toHaveBeenCalledOnce());
  expect(enqueue.mock.calls.map(call => call[3])).toEqual([false, true]);
});
it("shows an unreadable link without blocking the others", async () => {
  bilibili().mockRejectedValue("登录已失效");
  vi.spyOn(api, "preview").mockResolvedValue({ url: "", title: "", fileName: "a.mp4", size: 1024, source: "频道", kind: "video" });
  const enqueue = vi.spyOn(api, "enqueue").mockResolvedValue([added]);
  render(<PickContent links={[video, "https://t.me/a/1"]} douyin={false} onClose={vi.fn()} onDone={vi.fn()}/>);
  await screen.findByText("登录已失效"); await screen.findByText("a.mp4"); await submit();
  await waitFor(() => expect(enqueue).toHaveBeenCalledWith(["https://t.me/a/1"], false));
});
it("opens the Douyin account only when it is connected", async () => {
  const library = vi.spyOn(api, "douyinLibrary").mockResolvedValue({ items: [], cursor: "0", hasMore: false });
  const view = render(<PickContent links={[]} douyin={false} onClose={vi.fn()} onDone={vi.fn()}/>);
  expect(screen.queryByRole("button", { name: "我的抖音" })).toBeNull();
  view.unmount();
  render(<PickContent links={[]} douyin onClose={vi.fn()} onDone={vi.fn()}/>);
  await waitFor(() => expect(library).toHaveBeenCalledWith("likes", "0", undefined));
});
it("opens a dropdown when there are many or long format names", async () => {
  bilibili().mockResolvedValue({ url: video, title: "示例视频", thumbnail: null, formats: ["1080P 60 帧 高码率", "1080P 高清", "720P 准高清"].map((label, id) => ({ id: String(id), label })), hasAudio: false, author: null });
  const enqueue = vi.spyOn(api, "enqueueBilibili").mockResolvedValue(added), close = vi.fn();
  render(<PickContent links={[video]} douyin={false} onClose={close} onDone={vi.fn()}/>);
  const field = await screen.findByRole("combobox", { name: "内容" });
  fireEvent.click(field);
  expect(document.activeElement?.textContent).toBe("1080P 60 帧 高码率");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(screen.queryByRole("listbox")).toBeNull();
  expect(close).not.toHaveBeenCalled();
  fireEvent.click(field);
  fireEvent.click(screen.getByRole("option", { name: "720P 准高清" }));
  await submit();
  await waitFor(() => expect(enqueue).toHaveBeenCalledWith(video, { kind: "video", format: "2" }, false, false));
});
