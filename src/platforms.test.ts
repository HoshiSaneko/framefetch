import { describe, expect, it } from "vitest";
import { detectPlatform } from "./platforms";
describe("platform routing", () => {
  it("recognizes canonical and short links", () => {
    expect(detectPlatform("https://b23.tv/abc")?.id).toBe("bilibili");
    expect(detectPlatform("https://v.douyin.com/abc")?.id).toBe("douyin");
    expect(detectPlatform(" https://t.me/channel/42 ")?.id).toBe("telegram");
  });
  it("rejects credentials, spoof domains and non-web schemes", () => {
    for (const url of [
      "https://t.me.evil.test/a",
      "https://user@t.me/a/1",
      "ftp://t.me/a/1",
      "https://t.me:99/a/1",
    ])
      expect(detectPlatform(url)).toBeNull();
  });
  it("finds the link inside shared text", () => {
    expect(detectPlatform("分享 https://v.douyin.com/abc/ 文案")?.id).toBe("douyin");
  });
});
