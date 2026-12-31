import { expect, it } from "vitest";
import { formatBytes } from "./utils";
it("formats zero and large byte counts without invalid values", () => {
  expect(formatBytes(0)).toBe("0 B");
  expect(formatBytes(1536 * 1024)).toBe("1.5 MB");
});
