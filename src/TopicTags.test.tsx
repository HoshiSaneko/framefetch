// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { TopicTags } from "./TopicTags";

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
it("recalculates overflow when space changes and opens every full topic", () => {
  let width = 240;
  let resized = () => {};
  vi.stubGlobal("ResizeObserver", class { constructor(callback: () => void) { resized = callback; } observe() {} disconnect() {} });
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function(this: HTMLElement) {
    return {width: this.classList.contains("topic-tags-inline") ? width : 90} as DOMRect;
  });
  const topics = Array.from({length:10}, (_,i)=>`话题${i}`);
  render(<TopicTags topics={topics}/>);
  const trigger = screen.getByRole("button", {name:"查看全部 10 个话题"});
  expect(trigger.textContent).toBe("+8");
  width = 140;
  act(() => resized());
  expect(trigger.textContent).toBe("+9");
  fireEvent.click(trigger);
  const dialog = screen.getByRole("dialog", {name:"全部话题 · 10"});
  topics.forEach(topic => expect(within(dialog).getByText(`#${topic}`)).toBeTruthy());
  fireEvent.keyDown(document, {key:"Escape"});
  expect(screen.queryByRole("dialog")).toBeNull();
});
