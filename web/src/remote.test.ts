import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { remoteRanges } from "./remote.ts";

describe("remote selections", () => {
  it("gives the selection and the caret of each editor", () => {
    const state = EditorState.create({ doc: "Hello world" });
    expect(
      remoteRanges(state, [
        { peer: 5, name: "Editor 5", anchor: 11, head: 6 },
        { peer: 2, name: "Editor 2", anchor: 3, head: 3 },
      ]),
    ).toEqual([
      { name: "Editor 5", color: 1, from: 6, to: 11, head: 6 },
      { name: "Editor 2", color: 2, from: 3, to: 3, head: 3 },
    ]);
  });

  it("clamps positions to the text", () => {
    const state = EditorState.create({ doc: "abc" });
    expect(remoteRanges(state, [{ peer: 4, name: "E", anchor: 99, head: -4 }])).toEqual([
      { name: "E", color: 0, from: 0, to: 3, head: 0 },
    ]);
  });
});
