import { describe, expect, test } from "bun:test";
import { dateLocale, syncLanguage, translate, translateApiError } from "../src/lib/i18n-core.js";

describe("i18n core", () => {
  test("returns Chinese source strings unchanged with interpolation", () => {
    expect(translate("zh", "已复制链接")).toBe("已复制链接");
    expect(translate("zh", "评论 · {count}", { count: 3 })).toBe("评论 · 3");
    expect(translate("zh", "未知文案")).toBe("未知文案");
  });

  test("translates to English and interpolates named parameters", () => {
    expect(translate("en", "链接已复制")).toBe("Link copied");
    expect(translate("en", "评论 · {count}", { count: 4 })).toBe("Comments · 4");
    expect(translate("en", "已配对为 /{slug} 的 Owner 设备", { slug: "demo" })).toContain("/demo");
    expect(translate("en", "已导入 {name}", { name: "demo.md" })).toBe("Imported demo.md");
  });

  test("supports contextual overrides and fallback for unknown strings", () => {
    expect(translate("en", "评论", undefined, "role")).toBe("Comment");
    expect(translate("en", "评论")).toBe("Comments");
    expect(translate("en", "只存在于中文的未知文案")).toBe("只存在于中文的未知文案");
  });

  test("active language helpers drive t() and date locale", () => {
    syncLanguage("en");
    expect(translate("en", "保存中…")).toBe("Saving…");
    syncLanguage("zh");
    expect(dateLocale()).toBe("zh-CN");
    syncLanguage("en");
    expect(dateLocale()).toBe("en-US");
    syncLanguage("zh");
  });

  test("API error messages are localized from error codes", () => {
    syncLanguage("zh");
    expect(translateApiError("slug_taken", "that URL is already taken")).toBe("这个 URL 已经被使用");
    expect(translateApiError("unknown_code", "raw server error")).toBe("raw server error");
    syncLanguage("en");
    expect(translateApiError("slug_taken", "that URL is already taken")).toBe("that URL is already taken");
    syncLanguage("zh");
  });
});
