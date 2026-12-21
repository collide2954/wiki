import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DELAY_MS, suggester, titlesOf } from "./titles.ts";

describe("titlesOf", () => {
  it("keeps the texts of a list and nothing else", () => {
    expect(titlesOf(["A", 3, "B"])).toEqual(["A", "B"]);
    expect(titlesOf({ a: 1 })).toEqual([]);
    expect(titlesOf(null)).toEqual([]);
  });
});

describe("suggester", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("asks once after a pause in typing", async () => {
    const ask = vi.fn(async (p: string) => [`${p} one`]);
    const shown: string[][] = [];
    const input = suggester(ask, (t) => shown.push(t));
    input("se");
    input("ser ");
    await vi.advanceTimersByTimeAsync(DELAY_MS);
    expect(ask.mock.calls).toEqual([["ser"]]);
    expect(shown).toEqual([["ser one"]]);
  });

  it("clears the list for an empty box", async () => {
    const ask = vi.fn(async () => ["x"]);
    const shown: string[][] = [];
    const input = suggester(ask, (t) => shown.push(t));
    input("x");
    input("  ");
    await vi.advanceTimersByTimeAsync(DELAY_MS);
    expect(ask).not.toHaveBeenCalled();
    expect(shown).toEqual([[]]);
  });

  it("drops an old answer and shows nothing for a failed one", async () => {
    let finish: (t: string[]) => void = () => {};
    const ask = vi
      .fn<(p: string) => Promise<string[]>>()
      .mockImplementationOnce(() => new Promise((ok) => (finish = ok)))
      .mockImplementationOnce(async () => ["new"])
      .mockImplementationOnce(() => Promise.reject(new Error("offline")));
    const shown: string[][] = [];
    const input = suggester(ask, (t) => shown.push(t));
    input("old");
    await vi.advanceTimersByTimeAsync(DELAY_MS);
    input("new");
    await vi.advanceTimersByTimeAsync(DELAY_MS);
    finish(["old"]);
    await vi.advanceTimersByTimeAsync(0);
    expect(shown).toEqual([["new"]]);
    input("fail");
    await vi.advanceTimersByTimeAsync(DELAY_MS);
    expect(shown).toEqual([["new"], []]);
  });
});
