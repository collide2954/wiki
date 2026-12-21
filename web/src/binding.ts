/**
 * Moves changes between the CodeMirror text and the Loro text of a live
 * session (D4, D121). Both count positions in UTF-16 code units.
 */
import type { ChangeSet, ChangeSpec } from "@codemirror/state";
import type { Delta, LoroText } from "loro-crdt";

/** The CodeMirror changes for a Loro text delta from another editor. */
export function deltaToChanges(delta: readonly Delta<string>[]): ChangeSpec[] {
  const changes: ChangeSpec[] = [];
  let at = 0;
  for (const part of delta) {
    if (part.retain !== undefined) {
      at += part.retain;
    } else if (part.delete !== undefined) {
      changes.push({ from: at, to: at + part.delete });
      at += part.delete;
    } else {
      changes.push({ from: at, insert: part.insert });
    }
  }
  return changes;
}

/** Applies the changes of a CodeMirror transaction to a Loro text. */
export function applyChanges(text: LoroText, changes: ChangeSet): void {
  changes.iterChanges((fromA, toA, fromB, _toB, inserted) => {
    // fromB is where the change starts once the changes before it are in.
    if (toA > fromA) {
      text.delete(fromB, toA - fromA);
    }
    if (inserted.length > 0) {
      text.insert(fromB, inserted.toString());
    }
  });
}
