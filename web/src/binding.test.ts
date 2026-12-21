import { ChangeSet, EditorState } from "@codemirror/state";
import { LoroDoc } from "loro-crdt";
import { describe, expect, it } from "vitest";
import { applyChanges, deltaToChanges } from "./binding.ts";

/** A small fixed sequence of numbers, so each run makes the same edits. */
function numbers(seed: number): () => number {
  let s = seed;
  return () => {
    s = (s * 1103515245 + 12345) % 2147483648;
    return s;
  };
}

/** A character outside the first plane: two UTF-16 code units. */
const WIDE = String.fromCodePoint(0x1f600);

const pieces = ["a", "bc", WIDE, "\n", "Ü", " word ", ""];

/** Moves a position off the middle of a surrogate pair, as the editor does. */
function whole(doc: string, at: number): number {
  const code = doc.charCodeAt(at);
  return code >= 0xdc00 && code <= 0xdfff ? at - 1 : at;
}

describe("binding", () => {
  it("applies the changes of the editor to the Loro text", () => {
    for (let seed = 1; seed < 60; seed++) {
      const next = numbers(seed);
      const doc = new LoroDoc();
      const text = doc.getText("body");
      text.insert(0, `Start ${WIDE} text.`);
      let state = EditorState.create({ doc: text.toString() });
      for (let round = 0; round < 8; round++) {
        const length = state.doc.length;
        const specs = [];
        let at = 0;
        for (let k = 0; k < 3 && at <= length; k++) {
          const doc = state.doc.toString();
          const from = whole(doc, Math.min(at + (next() % 4), length));
          const to = Math.max(from, whole(doc, Math.min(from + (next() % 3), length)));
          specs.push({ from, to, insert: pieces[next() % pieces.length] ?? "" });
          at = to + 1;
        }
        const changes = ChangeSet.of(specs, length);
        state = state.update({ changes }).state;
        applyChanges(text, changes);
        doc.commit();
        expect(text.toString()).toBe(state.doc.toString());
      }
    }
  });

  it("turns the changes of another editor into editor changes", () => {
    for (let seed = 1; seed < 40; seed++) {
      const next = numbers(seed);
      const mine = new LoroDoc();
      mine.getText("body").insert(0, `One ${WIDE} two three.`);
      mine.commit();
      const theirs = new LoroDoc();
      theirs.import(mine.export({ mode: "update" }));
      let state = EditorState.create({ doc: mine.getText("body").toString() });
      mine.subscribe((batch) => {
        for (const event of batch.events) {
          if (event.diff.type === "text") {
            state = state.update({ changes: deltaToChanges(event.diff.diff) }).state;
          }
        }
      });
      const before = mine.oplogVersion();
      const other = theirs.getText("body");
      for (let k = 0; k < 4; k++) {
        const at = next() % (other.length + 1);
        if (next() % 2 === 0 && at < other.length - 2) {
          // Delete whole characters only: an emoji is two code units.
          const piece = other.toString().slice(at, at + 1);
          if (piece >= "\ud800" && piece <= "\udfff") {
            continue;
          }
          other.delete(at, 1);
        } else {
          const prev = other.toString().charCodeAt(at - 1);
          if (prev >= 0xd800 && prev <= 0xdbff) {
            continue;
          }
          other.insert(at, pieces[next() % pieces.length] ?? "");
        }
      }
      theirs.commit();
      mine.import(theirs.export({ mode: "update", from: before }));
      expect(state.doc.toString()).toBe(other.toString());
    }
  });
});
