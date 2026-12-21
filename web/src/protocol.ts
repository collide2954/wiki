/**
 * The messages of the live session (D144). This module has the same format
 * as `crates/sync/src/protocol.rs`: the first byte is the kind, a count is
 * 4 bytes little-endian, and a text is a count of bytes and then UTF-8.
 */

export type ClientMessage =
  | { readonly kind: "join"; readonly version: Uint8Array }
  | { readonly kind: "update"; readonly update: Uint8Array }
  | { readonly kind: "presence"; readonly body: Uint8Array }
  | { readonly kind: "save"; readonly summary: string };

export type ServerMessage =
  | { readonly kind: "welcome"; readonly peer: number; readonly name: string }
  | { readonly kind: "update"; readonly update: Uint8Array }
  | {
      readonly kind: "presence";
      readonly peer: number;
      readonly name: string;
      readonly body: Uint8Array;
    }
  | { readonly kind: "left"; readonly peer: number }
  | { readonly kind: "saved"; readonly revision: string }
  | { readonly kind: "refused"; readonly reason: string };

const JOIN = 1;
const UPDATE = 2;
const PRESENCE = 3;
const SAVE = 4;
const WELCOME = 101;
const SERVER_UPDATE = 102;
const SERVER_PRESENCE = 103;
const LEFT = 104;
const SAVED = 105;
const REFUSED = 106;

const utf8 = new TextEncoder();
const fromUtf8 = new TextDecoder("utf-8", { fatal: true });

function frame(kind: number, ...parts: readonly Uint8Array[]): Uint8Array<ArrayBuffer> {
  const size = parts.reduce((n, p) => n + p.length, 1);
  const out = new Uint8Array(size);
  out[0] = kind;
  let at = 1;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

function count(n: number): Uint8Array {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, n, true);
  return out;
}

function text(s: string): Uint8Array[] {
  const bytes = utf8.encode(s);
  return [count(bytes.length), bytes];
}

/** Writes a client message as a frame. */
export function encodeClient(m: ClientMessage): Uint8Array<ArrayBuffer> {
  switch (m.kind) {
    case "join":
      return frame(JOIN, m.version);
    case "update":
      return frame(UPDATE, m.update);
    case "presence":
      return frame(PRESENCE, m.body);
    case "save":
      return frame(SAVE, ...text(m.summary));
  }
}

/** Writes a server message as a frame. The browser needs it only in tests. */
export function encodeServer(m: ServerMessage): Uint8Array {
  switch (m.kind) {
    case "welcome":
      return frame(WELCOME, count(m.peer), ...text(m.name));
    case "update":
      return frame(SERVER_UPDATE, m.update);
    case "presence":
      return frame(SERVER_PRESENCE, count(m.peer), ...text(m.name), m.body);
    case "left":
      return frame(LEFT, count(m.peer));
    case "saved":
      return frame(SAVED, ...text(m.revision));
    case "refused":
      return frame(REFUSED, ...text(m.reason));
  }
}

/** A frame that is not a whole server message. */
export class ProtocolError extends Error {
  override readonly name = "ProtocolError";
}

class Reader {
  private at = 1;
  constructor(private readonly bytes: Uint8Array) {}

  u32(): number {
    if (this.at + 4 > this.bytes.length) {
      throw new ProtocolError("message ends too soon");
    }
    const n = new DataView(this.bytes.buffer, this.bytes.byteOffset + this.at, 4).getUint32(
      0,
      true,
    );
    this.at += 4;
    return n;
  }

  text(): string {
    const n = this.u32();
    if (this.at + n > this.bytes.length) {
      throw new ProtocolError("message ends too soon");
    }
    const part = this.bytes.subarray(this.at, this.at + n);
    this.at += n;
    try {
      return fromUtf8.decode(part);
    } catch {
      throw new ProtocolError("text is not UTF-8");
    }
  }

  rest(): Uint8Array {
    const part = this.bytes.slice(this.at);
    this.at = this.bytes.length;
    return part;
  }

  end(): void {
    if (this.at !== this.bytes.length) {
      throw new ProtocolError("bytes after the end of the message");
    }
  }
}

/** Reads a server message from a frame. */
export function decodeServer(bytes: Uint8Array): ServerMessage {
  const kind = bytes[0];
  if (kind === undefined) {
    throw new ProtocolError("empty message");
  }
  const r = new Reader(bytes);
  let m: ServerMessage;
  switch (kind) {
    case WELCOME:
      m = { kind: "welcome", peer: r.u32(), name: r.text() };
      break;
    case SERVER_UPDATE:
      m = { kind: "update", update: r.rest() };
      break;
    case SERVER_PRESENCE:
      m = { kind: "presence", peer: r.u32(), name: r.text(), body: r.rest() };
      break;
    case LEFT:
      m = { kind: "left", peer: r.u32() };
      break;
    case SAVED:
      m = { kind: "saved", revision: r.text() };
      break;
    case REFUSED:
      m = { kind: "refused", reason: r.text() };
      break;
    default:
      throw new ProtocolError(`unknown kind ${kind}`);
  }
  r.end();
  return m;
}
