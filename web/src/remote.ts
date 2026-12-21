/**
 * The selections of the other editors in a session (D23). This module
 * gives their ranges; `view.ts` draws them.
 */
import type { EditorState } from "@codemirror/state";

export interface Remote {
  readonly peer: number;
  readonly name: string;
  readonly anchor: number;
  readonly head: number;
}

/** The number of colors for other editors in the stylesheet. */
export const COLORS = 4;

/** What to draw for one other editor: a selection, if any, and a caret. */
export interface RemoteRange {
  readonly name: string;
  readonly color: number;
  readonly from: number;
  readonly to: number;
  readonly head: number;
}

const clamp = (n: number, length: number) => Math.min(Math.max(n, 0), length);

/** The ranges of the other editors, clamped to the text. */
export function remoteRanges(state: EditorState, remotes: readonly Remote[]): RemoteRange[] {
  const length = state.doc.length;
  return remotes.map((r) => {
    const head = clamp(r.head, length);
    const anchor = clamp(r.anchor, length);
    return {
      name: r.name,
      color: r.peer % COLORS,
      from: Math.min(anchor, head),
      to: Math.max(anchor, head),
      head,
    };
  });
}
