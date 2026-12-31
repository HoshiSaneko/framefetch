// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { Virtual } from "./Virtual";
afterEach(cleanup);
it("places rows of different heights and draws the ones scrolled to", () => {
  const items = Array.from({ length: 5000 }, (_, index) => index);
  render(<Virtual label="列表" items={items} rowHeight={(_, item) => item < 4 ? 112 : 70} render={item => <p key={item}>第 {item} 行</p>}/>);
  const list = screen.getByRole("region");
  expect((list.firstChild as HTMLElement).style.height).toBe(`${4 * 112 + 4996 * 70}px`);
  expect(screen.getByText("第 0 行")).toBeTruthy();
  Object.defineProperty(list, "scrollTop", { value: 4 * 112 + 96 * 70 });
  fireEvent.scroll(list);
  expect(screen.getByText("第 100 行")).toBeTruthy();
  expect(screen.queryByText("第 0 行")).toBeNull();
  expect(((screen.getByText("第 100 行").parentElement) as HTMLElement).style.top).toBe(`${4 * 112 + 93 * 70}px`);
  expect(list.querySelectorAll("p").length).toBeLessThan(30);
});
