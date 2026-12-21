/**
 * The commands of the editor toolbar (D578) and the word count of its
 * status line. Each command gives the change for the present selection.
 */
import { EditorSelection, type EditorState, type TransactionSpec } from "@codemirror/state";

/** Puts `mark` on both sides of each selection, or around a placeholder. */
export function wrap(
  state: EditorState,
  before: string,
  after: string,
  empty: string,
): TransactionSpec {
  return state.changeByRange((range) => {
    const inner = range.empty ? empty : state.sliceDoc(range.from, range.to);
    const insert = before + inner + after;
    return {
      changes: { from: range.from, to: range.to, insert },
      range: EditorSelection.range(
        range.from + before.length,
        range.from + before.length + inner.length,
      ),
    };
  });
}

/** The start of each line that holds a part of the selection, once each. */
function lineStarts(state: EditorState): number[] {
  const starts = new Set<number>();
  for (const range of state.selection.ranges) {
    const last = state.doc.lineAt(range.to).number;
    for (let n = state.doc.lineAt(range.from).number; n <= last; n++) {
      starts.add(state.doc.line(n).from);
    }
  }
  return [...starts].sort((a, b) => a - b);
}

/**
 * Puts `prefix` at the start of each selected line, or takes it away when
 * all of them have it. A heading mark of another level is replaced.
 */
export function prefixLines(state: EditorState, prefix: string): TransactionSpec {
  const starts = lineStarts(state);
  const has = (from: number) => state.sliceDoc(from, from + prefix.length) === prefix;
  if (starts.every(has)) {
    return { changes: starts.map((from) => ({ from, to: from + prefix.length })) };
  }
  return {
    changes: starts.map((from) => {
      const heading = /^#{1,6} /.exec(state.doc.lineAt(from).text);
      const to = prefix.startsWith("#") && heading ? from + heading[0].length : from;
      return { from, to, insert: prefix };
    }),
  };
}

/** The number of words in a text. */
export function wordCount(text: string): number {
  return text.split(/\s+/u).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
}
