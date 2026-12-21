import { LoroDoc } from "loro-crdt";
import { describe, expect, it } from "vitest";
import { cursorBytes, decodePresence, encodePresence } from "./presence.ts";

describe("presence", () => {
  it("keeps a selection in place when another editor types before it", () => {
    const doc = new LoroDoc();
    const text = doc.getText("body");
    text.insert(0, "The cat sat.");
    doc.commit();
    const body = encodePresence(text, { anchor: 4, head: 7 });
    text.insert(0, "See: ");
    doc.commit();
    expect(decodePresence(doc, body)).toEqual({ anchor: 9, head: 12 });
  });

  it("reads the start of an empty text", () => {
    const doc = new LoroDoc();
    const text = doc.getText("body");
    expect(decodePresence(doc, encodePresence(text, { anchor: 0, head: 0 }))).toEqual({
      anchor: 0,
      head: 0,
    });
  });

  it("reads a record with no cursors as the start", () => {
    const doc = new LoroDoc();
    expect(decodePresence(doc, new Uint8Array([0, 0, 0, 0]))).toEqual({ anchor: 0, head: 0 });
  });

  it("writes no bytes for no cursor", () => {
    expect(cursorBytes(undefined)).toEqual(new Uint8Array());
  });

  it("gives null for a cursor of another document", () => {
    const other = new LoroDoc();
    const text = other.getText("body");
    text.insert(0, "zzz");
    other.commit();
    expect(decodePresence(new LoroDoc(), encodePresence(text, { anchor: 1, head: 2 }))).toBeNull();
  });

  it("gives null for a record that cannot be read", () => {
    const doc = new LoroDoc();
    expect(decodePresence(doc, new Uint8Array([1, 0]))).toBeNull();
    expect(decodePresence(doc, new Uint8Array([9, 0, 0, 0, 1]))).toBeNull();
    expect(decodePresence(doc, new Uint8Array([1, 0, 0, 0, 7, 7]))).toBeNull();
  });
});
