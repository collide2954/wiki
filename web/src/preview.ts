/**
 * The inline live preview of the editor (D22). The text looks rendered
 * while the author types: the Markdown marks are hidden on each line that
 * holds no part of the selection. A key switches to the raw source; `view.ts`
 * joins this module to the editor.
 */

import { defineLanguageFacet, ensureSyntaxTree, Language, syntaxTree } from "@codemirror/language";
import { type EditorState, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet } from "@codemirror/view";
import { GFM, parser } from "@lezer/markdown";

/** Markdown with the tables and struck text of GitHub, for the syntax tree. */
export const markdown = new Language(
  defineLanguageFacet({}),
  parser.configure([GFM]),
  [],
  "markdown",
);

export interface Mark {
  readonly from: number;
  readonly to: number;
  readonly cls: string;
}

/** The parts of the preview: hidden ranges, styled ranges and styled lines. */
export interface Parts {
  readonly hidden: [number, number][];
  readonly marks: Mark[];
  /** The start of each styled line, with its class. */
  readonly lines: Mark[];
}

const STYLE: Readonly<Record<string, string>> = {
  Emphasis: "cm-em",
  StrongEmphasis: "cm-strong",
  InlineCode: "cm-code",
  Strikethrough: "cm-strike",
  Link: "cm-link",
};

const MARKS = new Set(["EmphasisMark", "StrikethroughMark", "LinkMark", "LinkTitle"]);

/** A wiki link: `[[Target]]` or `[[Target|text]]`. */
const WIKI_LINK = /\[\[([^\]|\n]+)(\|[^\]\n]*)?\]\]/g;

/** The numbers of the lines that hold a part of the selection. */
function activeLines(state: EditorState): Set<number> {
  const active = new Set<number>();
  for (const range of state.selection.ranges) {
    const last = state.doc.lineAt(range.to).number;
    for (let n = state.doc.lineAt(range.from).number; n <= last; n++) {
      active.add(n);
    }
  }
  return active;
}

/** The parts of the preview of a text with its selection. */
export function previewParts(state: EditorState): Parts {
  const parts: Parts = { hidden: [], marks: [], lines: [] };
  const active = activeLines(state);
  const shown = (at: number) => active.has(state.doc.lineAt(at).number);
  const tree = ensureSyntaxTree(state, state.doc.length, 200) ?? syntaxTree(state);
  tree.iterate({
    enter(node) {
      const name = node.name;
      const parent = node.node.parent?.name ?? "";
      const heading = /^ATXHeading([1-6])$/.exec(name);
      if (heading) {
        parts.lines.push({ from: node.from, to: node.from, cls: `cm-h${heading[1]}` });
        return;
      }
      const cls = STYLE[name];
      if (cls !== undefined) {
        parts.marks.push({ from: node.from, to: node.to, cls });
        return;
      }
      if (shown(node.from)) {
        return;
      }
      if (name === "HeaderMark" && parent.startsWith("ATXHeading")) {
        // An opening mark hides with the space after it.
        const space = state.doc.sliceString(node.to, node.to + 1) === " " ? 1 : 0;
        parts.hidden.push([node.from, node.to + space]);
      } else if (MARKS.has(name) || (name === "CodeMark" && parent === "InlineCode")) {
        parts.hidden.push([node.from, node.to]);
      } else if (name === "URL" && parent === "Link") {
        parts.hidden.push([node.from, node.to]);
      }
    },
  });
  for (let n = 1; n <= state.doc.lines; n++) {
    const line = state.doc.line(n);
    for (const m of line.text.matchAll(WIKI_LINK)) {
      const from = line.from + m.index;
      const to = from + m[0].length;
      if (active.has(n)) {
        parts.marks.push({ from, to, cls: "cm-wikilink" });
        continue;
      }
      // [[Target|text]] shows "text"; [[Target]] shows "Target".
      const textFrom = m[2] === undefined ? from + 2 : from + m[0].indexOf("|") + 1;
      parts.hidden.push([from, textFrom], [to - 2, to]);
      parts.marks.push({ from: textFrom, to: to - 2, cls: "cm-wikilink" });
    }
  }
  return parts;
}

/** Turns the preview off and shows the raw source, or back on. */
export const setSource = StateEffect.define<boolean>();

/** Whether the editor shows the raw source. */
export const sourceMode = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const e of tr.effects) {
      if (e.is(setSource)) {
        return e.value;
      }
    }
    return value;
  },
});

const hide = Decoration.replace({});

/** The decorations of the preview, or none in source mode. */
export function previewDecorations(state: EditorState): DecorationSet {
  if (state.field(sourceMode, false)) {
    return Decoration.none;
  }
  const parts = previewParts(state);
  return Decoration.set(
    [
      ...parts.lines.map((l) => Decoration.line({ class: l.cls }).range(l.from)),
      ...parts.marks
        .filter((m) => m.to > m.from)
        .map((m) => Decoration.mark({ class: m.cls }).range(m.from, m.to)),
      ...parts.hidden.filter(([a, b]) => b > a).map(([a, b]) => hide.range(a, b)),
    ],
    true,
  );
}
