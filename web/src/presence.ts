/**
 * The presence record of an editor: the start and the end of the
 * selection, as Loro cursors, so they stay in place when others type
 * before them (D23).
 */
import { Cursor, type LoroDoc, type LoroText } from "loro-crdt";

export interface Selection {
  readonly anchor: number;
  readonly head: number;
}

/** The bytes of a cursor; none for no cursor, which reads as the start. */
export function cursorBytes(cursor: Cursor | undefined): Uint8Array {
  return cursor?.encode() ?? new Uint8Array();
}

/** The record of a selection in `text`. */
export function encodePresence(text: LoroText, selection: Selection): Uint8Array {
  const anchor = cursorBytes(text.getCursor(selection.anchor));
  const head = cursorBytes(text.getCursor(selection.head));
  const out = new Uint8Array(4 + anchor.length + head.length);
  new DataView(out.buffer).setUint32(0, anchor.length, true);
  out.set(anchor, 4);
  out.set(head, 4 + anchor.length);
  return out;
}

function position(doc: LoroDoc, bytes: Uint8Array): number | null {
  if (bytes.length === 0) {
    return 0;
  }
  try {
    return doc.getCursorPos(Cursor.decode(bytes))?.offset ?? null;
  } catch {
    return null;
  }
}

/** The selection of a record in the present text, or null if it cannot be read. */
export function decodePresence(doc: LoroDoc, body: Uint8Array): Selection | null {
  if (body.length < 4) {
    return null;
  }
  const n = new DataView(body.buffer, body.byteOffset, 4).getUint32(0, true);
  if (4 + n > body.length) {
    return null;
  }
  const anchor = position(doc, body.subarray(4, 4 + n));
  const head = position(doc, body.subarray(4 + n));
  if (anchor === null || head === null) {
    return null;
  }
  return { anchor, head };
}
