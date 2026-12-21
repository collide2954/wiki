import { describe, expect, it } from "vitest";
import {
  type ClientMessage,
  decodeServer,
  encodeClient,
  encodeServer,
  ProtocolError,
  type ServerMessage,
} from "./protocol.ts";

const bytes = (...b: number[]) => new Uint8Array(b);

describe("protocol", () => {
  it("writes the same bytes as the server for a save", () => {
    // The Rust test a_save_has_a_counted_summary checks the same frame.
    expect(encodeClient({ kind: "save", summary: "Fix a typo" })).toEqual(
      bytes(4, 10, 0, 0, 0, ...new TextEncoder().encode("Fix a typo")),
    );
  });

  it("writes each client message with its kind first", () => {
    const cases: [ClientMessage, number][] = [
      [{ kind: "join", version: bytes(7) }, 1],
      [{ kind: "update", update: bytes(8, 9) }, 2],
      [{ kind: "presence", body: bytes() }, 3],
    ];
    for (const [m, kind] of cases) {
      expect(encodeClient(m)[0]).toBe(kind);
    }
    expect(encodeClient({ kind: "update", update: bytes(8, 9) })).toEqual(bytes(2, 8, 9));
  });

  it("reads back each server message", () => {
    const cases: ServerMessage[] = [
      { kind: "welcome", peer: 7, name: "Editor 7" },
      { kind: "update", update: bytes(1, 2, 3) },
      { kind: "presence", peer: 70000, name: "Écrivain", body: bytes(4, 5) },
      { kind: "left", peer: 2 },
      { kind: "saved", revision: "06abc" },
      { kind: "refused", reason: "No." },
    ];
    for (const m of cases) {
      expect(decodeServer(encodeServer(m))).toEqual(m);
    }
  });

  it("refuses a frame that is not a whole message", () => {
    for (const frame of [
      bytes(),
      bytes(9),
      bytes(104, 1, 0, 0),
      bytes(105, 2, 0, 0, 0, 97),
      bytes(105, 1, 0, 0, 0, 0xff),
      bytes(104, 1, 0, 0, 0, 0),
    ]) {
      expect(() => decodeServer(frame)).toThrow(ProtocolError);
    }
  });
});
