/**
 * The editor module (D6). Step S6 adds the editor itself. This file holds
 * the helpers that the editor needs first.
 */

/** A half-open range of UTF-16 code units in the text of the editor. */
export interface Range {
  readonly from: number;
  readonly to: number;
}

/**
 * Clamps a range to a text of `length` code units. A range with its end
 * before its start becomes empty at its start.
 */
export function clampRange(range: Range, length: number): Range {
  const from = Math.min(Math.max(range.from, 0), length);
  const to = Math.min(Math.max(range.to, from), length);
  return { from, to };
}
