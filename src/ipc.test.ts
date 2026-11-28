import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), convertFileSrc: (p: string) => p }));

import { errMsg } from "./ipc";

describe("errMsg", () => {
  it("字符串直接返回", () => {
    expect(errMsg("权限不足")).toBe("权限不足");
  });
  it("Tauri 错误对象取 message", () => {
    expect(errMsg({ code: "ocr", message: "识别失败" })).toBe("识别失败");
  });
  it("未知输入给兜底文案", () => {
    expect(errMsg(undefined)).toBe("操作失败");
    expect(errMsg(42)).toBe("操作失败");
    expect(errMsg(null)).toBe("操作失败");
  });
});
