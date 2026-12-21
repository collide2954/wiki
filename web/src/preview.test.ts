import { EditorSelection, EditorState, StateEffect } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { markdown, previewDecorations, previewParts, setSource, sourceMode } from "./preview.ts";

function at(doc: string, cursor: number): EditorState {
  return EditorState.create({
    doc,
    selection: EditorSelection.cursor(cursor),
    extensions: [markdown, sourceMode],
  });
}

/** The text that stays visible. */
function visible(state: EditorState): string {
  const doc = state.doc.toString();
  const hidden = [...previewParts(state).hidden].sort((a, b) => a[0] - b[0]);
  let out = "";
  let pos = 0;
  for (const [from, to] of hidden) {
    out += doc.slice(pos, Math.max(pos, from));
    pos = Math.max(pos, to);
  }
  return out + doc.slice(pos);
}

const text = [
  "# Serotonin",
  "",
  "Some *em*, **strong**, ~~old~~ and `code`.",
  "A [link](https://example.org) and [[Gene|a gene]] and [[SLC6A4]].",
  "",
].join("\n");

describe("preview", () => {
  it("hides the marks on lines away from the cursor", () => {
    const state = at(text, text.length);
    expect(visible(state)).toBe(
      ["Serotonin", "", "Some em, strong, old and code.", "A link and a gene and SLC6A4.", ""].join(
        "\n",
      ),
    );
  });

  it("shows the marks on the line of the cursor", () => {
    const state = at(text, 2);
    expect(visible(state).split("\n")[0]).toBe("# Serotonin");
    const onLink = at(text, text.indexOf("[[Gene"));
    expect(visible(onLink).split("\n")[3]).toBe(
      "A [link](https://example.org) and [[Gene|a gene]] and [[SLC6A4]].",
    );
  });

  it("styles headings, emphasis and links", () => {
    const parts = previewParts(at(text, text.length));
    expect(parts.lines).toEqual([{ from: 0, to: 0, cls: "cm-h1" }]);
    const classes = parts.marks.map((m) => m.cls);
    for (const c of ["cm-em", "cm-strong", "cm-strike", "cm-code", "cm-link", "cm-wikilink"]) {
      expect(classes).toContain(c);
    }
    const gene = parts.marks.find((m) => m.cls === "cm-wikilink");
    expect(gene && text.slice(gene.from, gene.to)).toBe("a gene");
  });

  it("hides an empty heading mark", () => {
    const doc = "#\nend";
    expect(visible(at(doc, doc.length))).toBe("\nend");
  });

  it("finds wiki links in a text with no Markdown tree", () => {
    const doc = "See [[Page]].\nend";
    const plain = EditorState.create({ doc, selection: EditorSelection.cursor(doc.length) });
    expect(visible(plain)).toBe("See Page.\nend");
  });

  it("keeps fences of code blocks visible", () => {
    const code = "```\nlet x = 1;\n```\n\nend";
    expect(visible(at(code, code.length))).toBe(code);
  });

  it("has no decorations in source mode", () => {
    const state = at(text, text.length);
    expect(previewDecorations(state).size).toBeGreaterThan(0);
    const source = state.update({ effects: setSource.of(true) }).state;
    expect(source.field(sourceMode)).toBe(true);
    expect(previewDecorations(source).size).toBe(0);
    const other = StateEffect.define<number>();
    const typed = source.update({ changes: { from: 0, insert: "x" }, effects: other.of(1) }).state;
    expect(typed.field(sourceMode)).toBe(true);
    const back = typed.update({ effects: setSource.of(false) }).state;
    expect(previewDecorations(back).size).toBeGreaterThan(0);
  });
});
