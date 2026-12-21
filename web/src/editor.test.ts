import { describe, expect, it } from "vitest";
import { clampRange } from "./editor.ts";

describe("clampRange", () => {
  it("keeps a range that fits", () => {
    expect(clampRange({ from: 2, to: 5 }, 10)).toEqual({ from: 2, to: 5 });
  });

  it("moves a range into the text", () => {
    expect(clampRange({ from: -3, to: 40 }, 10)).toEqual({ from: 0, to: 10 });
  });

  it("makes a reversed range empty at its start", () => {
    expect(clampRange({ from: 6, to: 2 }, 10)).toEqual({ from: 6, to: 6 });
  });
});
