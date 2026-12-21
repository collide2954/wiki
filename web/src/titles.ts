/**
 * Titles as you type in the search box (D54, D709). The script is small and
 * optional: without it the search box is a plain form.
 */

/** The wait after a keystroke before the titles are asked for. */
export const DELAY_MS = 80;

/** The titles in an answer of `/api/titles`, or none if it is not a list of texts. */
export function titlesOf(answer: unknown): string[] {
  return Array.isArray(answer) ? answer.filter((t): t is string => typeof t === "string") : [];
}

/**
 * Asks for the titles that start with the text of the box, after a short
 * pause in typing. An answer that comes after a newer question is dropped.
 */
export function suggester(
  ask: (prefix: string) => Promise<string[]>,
  show: (titles: string[]) => void,
): (value: string) => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let latest = 0;
  return (value: string) => {
    clearTimeout(timer);
    const prefix = value.trim();
    if (prefix === "") {
      latest++;
      show([]);
      return;
    }
    timer = setTimeout(async () => {
      const mine = ++latest;
      const titles = await ask(prefix).catch(() => []);
      if (mine === latest) {
        show(titles);
      }
    }, DELAY_MS);
  };
}
