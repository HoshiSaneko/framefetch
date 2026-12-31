// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { Menu } from "./Menu";
afterEach(cleanup);
it("works by keyboard and returns the focus", () => {
  const copy = vi.fn(), remove = vi.fn();
  render(<Menu label="更多操作" items={[{ label: "复制链接", run: copy }, { label: "移除", run: remove }]}/>);
  const trigger = screen.getByRole("button", { name: "更多操作" });
  fireEvent.click(trigger);
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "复制链接" }));
  fireEvent.keyDown(document.activeElement!, { key: "End" });
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "移除" }));
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(trigger);
  fireEvent.click(trigger);
  fireEvent.click(screen.getByRole("menuitem", { name: "移除" }));
  expect(remove).toHaveBeenCalledOnce();
  expect(copy).not.toHaveBeenCalled();
});
