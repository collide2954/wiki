// S6: the live editor. Two browsers edit one page (D4, D144), the preview
// hides the marks away from the cursor (D22), the toolbar and the names
// of the editors are there (D578), and the keystroke budgets hold (D34).
// The edit screen is inside its own weight (D707).
import { readFileSync } from "node:fs";
import { type Browser, expect, type Page, test } from "@playwright/test";

function budget(name: string): number {
  const file = readFileSync(new URL("../../budgets.toml", import.meta.url), "utf8");
  const block = file.split("[[budget]]").find((b) => b.includes(`name = "${name}"`));
  const value = block?.match(/^value = ([0-9.]+)$/m)?.[1];
  if (value === undefined) throw new Error(`no budget ${name}`);
  return Number(value);
}

/** The 99th percentile of a list of times. */
function p99(times: number[]): number {
  const sorted = [...times].sort((a, b) => a - b);
  return sorted[Math.ceil(sorted.length * 0.99) - 1] ?? Number.POSITIVE_INFINITY;
}

async function openEditor(browser: Browser, path: string): Promise<Page> {
  const page = await (await browser.newContext()).newPage();
  await page.goto(`${path}/edit`);
  await expect(page.locator(".cm-content")).toBeVisible();
  await expect(page.locator(".connection")).toContainText("Connected as Editor");
  return page;
}

const editor = (page: Page) => page.locator(".cm-content");

test(
  "two editors type in one page and see each other",
  { tag: ["@D4", "@D23", "@D144", "@D578"] },
  async ({ browser }, info) => {
    const path = `/wiki/Live_${info.project.name}_${Date.now()}`;
    const a = await openEditor(browser, path);
    const b = await openEditor(browser, path);
    await editor(a).click();
    await a.keyboard.type("Typed by A.");
    await expect(editor(b)).toHaveText("Typed by A.");
    await editor(b).click();
    await b.keyboard.press("End");
    await b.keyboard.type(" And by B.");
    await expect(editor(a)).toHaveText("Typed by A. And by B.");
    await expect(a.locator(".present li")).toHaveText([/^Editor \d+$/]);
    await expect(a.locator(".cm-remote-caret")).toHaveAttribute("data-name", /^Editor \d+$/);
    await expect(b.locator(".words")).toHaveText("6 words");
    await b.getByLabel("Summary of the change").fill("Written by two");
    await b.getByRole("button", { name: "Save" }).click();
    await expect(b).toHaveURL(path);
    await expect(b.locator("main")).toContainText("Typed by A. And by B.");
    await expect(a.locator(".connection")).toHaveText("Another editor saved the page");
    await b.goto(`${path}/history`);
    await expect(b.locator("main")).toContainText("Written by two");
  },
);

test(
  "the preview hides marks away from the cursor, and the source shows them",
  { tag: ["@D22", "@D578"] },
  async ({ browser }, info) => {
    const path = `/wiki/Preview_${info.project.name}_${Date.now()}`;
    const a = await openEditor(browser, path);
    await editor(a).click();
    await a.getByRole("button", { name: "Bold" }).click();
    await a.keyboard.press("End");
    await a.keyboard.press("Enter");
    await a.keyboard.type("Next line");
    await expect(a.locator(".cm-strong")).toHaveText("bold text");
    await expect(editor(a)).toHaveText("bold textNext line");
    await a.getByRole("button", { name: "Source" }).click();
    await expect(a.getByRole("button", { name: "Source" })).toHaveAttribute("aria-pressed", "true");
    await expect(editor(a)).toHaveText("**bold text**Next line");
  },
);

test(
  "a keystroke shows at once and reaches another editor inside its budget",
  // A time budget runs alone, after the other tests (just e2e).
  { tag: ["@D34", "@timing"] },
  async ({ browser }, info) => {
    const path = `/wiki/Keys_${info.project.name}_${Date.now()}`;
    const a = await openEditor(browser, path);
    const b = await openEditor(browser, path);
    const watch = (page: Page) =>
      page.evaluate(() => {
        const w = window as unknown as { seen: number[]; keys: number[] };
        w.seen = [];
        w.keys = [];
        const now = () => performance.timeOrigin + performance.now();
        const content = document.querySelector(".cm-content");
        let length = content?.textContent?.length ?? 0;
        document.addEventListener("keydown", () => w.keys.push(now()), true);
        new MutationObserver(() => {
          const next = content?.textContent?.length ?? 0;
          for (; length < next; length++) w.seen.push(now());
        }).observe(content as Node, { childList: true, subtree: true, characterData: true });
      });
    await watch(a);
    await watch(b);
    await editor(a).click();
    const keys = 120;
    await a.keyboard.type("x".repeat(keys), { delay: 25 });
    await expect(editor(b)).toHaveText("x".repeat(keys));
    const read = (page: Page) =>
      page.evaluate(() => {
        const w = window as unknown as { seen: number[]; keys: number[] };
        return { seen: w.seen, keys: w.keys };
      });
    const at = await read(a);
    const there = await read(b);
    const local = at.keys.map((k, i) => (at.seen[i] ?? Number.POSITIVE_INFINITY) - k);
    const remote = at.keys.map((k, i) => (there.seen[i] ?? Number.POSITIVE_INFINITY) - k);
    info.annotations.push(
      { type: "local p99 ms", description: p99(local).toFixed(1) },
      { type: "remote p99 ms", description: p99(remote).toFixed(1) },
    );
    expect(p99(local)).toBeLessThanOrEqual(budget("local_keystroke"));
    expect(p99(remote)).toBeLessThanOrEqual(budget("remote_keystroke"));
  },
);

test("the edit screen is inside its weight", { tag: ["@D707"] }, async ({ page }, info) => {
  let bytes = 0;
  page.on("requestfinished", async (r) => {
    const type = (await r.response())?.headers()["content-type"] ?? "";
    // The budget counts the bytes sent, before fonts.
    if (type !== "font/woff2") bytes += (await r.sizes()).responseBodySize;
  });
  await page.goto(`/wiki/Weight_${info.project.name}_${Date.now()}/edit`);
  await expect(page.locator(".cm-content")).toBeVisible();
  await page.waitForLoadState("networkidle");
  info.annotations.push({ type: "edit screen KB", description: (bytes / 1024).toFixed(0) });
  expect(bytes / 1024).toBeLessThanOrEqual(budget("editor_weight"));
});
