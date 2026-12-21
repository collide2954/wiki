import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { prefixLines, wordCount, wrap } from "./format.ts";

function state(doc: string, from: number, to = from): EditorState {
  return EditorState.create({
    doc,
    selection: EditorSelection.range(from, to),
    extensions: EditorState.allowMultipleSelections.of(true),
  });
}

function apply(s: EditorState, spec: ReturnType<typeof wrap>) {
  const next = s.update(spec).state;
  const r = next.selection.main;
  return { doc: next.doc.toString(), selected: next.sliceDoc(r.from, r.to) };
}

describe("toolbar commands", () => {
  it("wraps the selection and keeps it selected", () => {
    const s = state("make bold here", 5, 9);
    expect(apply(s, wrap(s, "**", "**", "text"))).toEqual({
      doc: "make **bold** here",
      selected: "bold",
    });
  });

  it("wraps a placeholder when nothing is selected", () => {
    const s = state("link: ", 6);
    expect(apply(s, wrap(s, "[[", "]]", "Page"))).toEqual({
      doc: "link: [[Page]]",
      selected: "Page",
    });
  });

  it("adds a prefix to each selected line and takes it away again", () => {
    const s = state("one\ntwo\nthree", 1, 5);
    const once = s.update(prefixLines(s, "- ")).state;
    expect(once.doc.toString()).toBe("- one\n- two\nthree");
    const twice = once.update(prefixLines(once, "- ")).state;
    expect(twice.doc.toString()).toBe("one\ntwo\nthree");
  });

  it("replaces a heading of another level", () => {
    const s = state("### Title", 5);
    expect(s.update(prefixLines(s, "## ")).state.doc.toString()).toBe("## Title");
    const plain = state("Title", 0);
    expect(plain.update(prefixLines(plain, "## ")).state.doc.toString()).toBe("## Title");
  });

  it("adds a prefix once to a line with two selections", () => {
    const s = EditorState.create({
      doc: "a b",
      selection: EditorSelection.create([EditorSelection.cursor(0), EditorSelection.cursor(2)]),
      extensions: EditorState.allowMultipleSelections.of(true),
    });
    expect(s.update(prefixLines(s, "- ")).state.doc.toString()).toBe("- a b");
  });
});

describe("wordCount", () => {
  it("counts words and leaves out marks", () => {
    expect(wordCount("")).toBe(0);
    expect(wordCount("  One two\nthree  ")).toBe(3);
    expect(wordCount("# Title - with *marks* 42")).toBe(4);
    expect(wordCount("Größe und Ünïcode")).toBe(3);
  });
});
