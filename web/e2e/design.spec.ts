// D505: the browser checks of the design. Links are underlined, body text
// is 18 px, a line holds about 66 characters, nothing moves when the
// reader asks for less motion, and the page asks nothing of another
// origin. D34: the page weighs less than its budget before fonts.
import { readFileSync } from "node:fs";
import { expect, type Page, test } from "@playwright/test";

const prose =
  "The transporter moves serotonin from the synaptic cleft back into the presynaptic neuron. " +
  "Each cycle couples serotonin to sodium and chloride ions that move in, and to potassium that moves out. " +
  "The promoter holds a length polymorphism with short and long alleles, and the short allele was linked " +
  "to lower transcription in cell lines. Later studies of larger groups did not always find the same link, " +
  "so the effect of the polymorphism on behavior is still a question of research.";

const text = [
  "# Structure",
  "",
  `${prose} See [[Main page]] and [[Gone page|a page that does not exist]].[^a]`,
  "",
  "## Function",
  "",
  `${prose} A link to [another site](https://example.org/).`,
  "",
  "## Genetics",
  "",
  "| Allele | Length |",
  "|:--|--:|",
  "| Short | 14 repeats |",
  "",
  "[^a]: A note with a [[Main page]] link.",
].join("\n");

/** The budget of the given name, from budgets.toml. */
function budget(name: string): number {
  const file = readFileSync(new URL("../../budgets.toml", import.meta.url), "utf8");
  const block = file.split("[[budget]]").find((b) => b.includes(`name = "${name}"`));
  const value = block?.match(/^value = ([0-9.]+)$/m)?.[1];
  if (value === undefined) throw new Error(`no budget ${name}`);
  return Number(value);
}

/** Saves the sample page and returns its address. */
async function samplePage(page: Page, name: string): Promise<string> {
  const path = `/wiki/Design_${name}_${Date.now()}`;
  await page.goto(`${path}/edit`);
  await expect(page.locator(".cm-content")).toBeVisible();
  await page.getByLabel("Text").fill(text);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page).toHaveURL(path);
  return path;
}

test(
  "links are underlined and body text is 18 px",
  { tag: ["@D505", "@D214"] },
  async ({ page }, info) => {
    await samplePage(page, info.project.name);
    const links = await page
      .locator("main a")
      .evaluateAll((all) =>
        all.map((a) => ({ text: a.textContent, line: getComputedStyle(a).textDecorationLine })),
      );
    expect(links.length).toBeGreaterThan(5);
    for (const link of links) expect(link.line, link.text ?? "").toContain("underline");
    const sizes = await page
      .locator(".text p")
      .evaluateAll((all) => all.map((p) => getComputedStyle(p).fontSize));
    expect(new Set(sizes)).toEqual(new Set(["18px"]));
  },
);

test("a line holds about 66 characters", { tag: ["@D505"] }, async ({ page }, info) => {
  await samplePage(page, info.project.name);
  // Counts the characters on each full line of the first paragraph.
  const perLine = await page
    .locator(".text p")
    .first()
    .evaluate((p) => {
      const node = p.firstChild;
      if (node === null || node.nodeType !== Node.TEXT_NODE) return [];
      const range = document.createRange();
      const counts = new Map<number, number>();
      const length = node.textContent?.length ?? 0;
      for (let i = 0; i < length; i++) {
        range.setStart(node, i);
        range.setEnd(node, i + 1);
        const top = Math.round(range.getBoundingClientRect().top);
        counts.set(top, (counts.get(top) ?? 0) + 1);
      }
      return [...counts.values()].slice(0, -1);
    });
  expect(perLine.length).toBeGreaterThan(3);
  const mean = perLine.reduce((a, b) => a + b, 0) / perLine.length;
  info.annotations.push({ type: "characters per line", description: mean.toFixed(1) });
  expect(mean).toBeGreaterThanOrEqual(58);
  expect(mean).toBeLessThanOrEqual(72);
});

test(
  "nothing moves when the reader asks for less motion",
  { tag: ["@D505"] },
  async ({ page }, info) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await samplePage(page, info.project.name);
    const moving = await page.evaluate(() => {
      const found: string[] = [];
      if (getComputedStyle(document.documentElement).scrollBehavior !== "auto")
        found.push("html scroll-behavior");
      for (const el of document.querySelectorAll("*")) {
        const s = getComputedStyle(el);
        if (s.animationName !== "none") found.push(`${el.tagName} animation`);
        if (s.transitionDuration.split(",").some((d) => Number.parseFloat(d) > 0))
          found.push(`${el.tagName} transition`);
      }
      return found;
    });
    expect(moving).toEqual([]);
  },
);

test(
  "no request goes to another origin, and the page is inside its weight",
  { tag: ["@D505", "@D34"] },
  async ({ page, baseURL }, info) => {
    const path = await samplePage(page, info.project.name);
    const origin = new URL(baseURL ?? "").origin;
    const urls: string[] = [];
    let bytes = 0;
    let fonts = 0;
    page.on("request", (r) => urls.push(r.url()));
    page.on("response", async (r) => {
      const size = (await r.body().catch(() => Buffer.alloc(0))).length;
      // The budget of D34 is the weight before fonts.
      if (r.headers()["content-type"] === "font/woff2") fonts += size;
      else bytes += size;
    });
    await page.goto(path, { waitUntil: "networkidle" });
    // The edit screen has its own weight (D707), in live.spec.ts.
    const reading = bytes;
    await page.goto(`${path}/edit`, { waitUntil: "networkidle" });
    expect(urls.length).toBeGreaterThan(0);
    for (const url of urls) expect(new URL(url).origin, url).toBe(origin);
    expect(reading / 1024).toBeLessThanOrEqual(budget("page_weight"));
    info.annotations.push({ type: "font bytes", description: String(fonts) });
  },
);

test("the page uses the fonts of the wiki", { tag: ["@D29"] }, async ({ page }, info) => {
  await samplePage(page, info.project.name);
  const loaded = await page.evaluate(async () => {
    await document.fonts.ready;
    // Firefox and WebKit keep the quotes of the family name.
    return [...document.fonts]
      .filter((f) => f.status === "loaded")
      .map((f) => f.family.replaceAll('"', ""));
  });
  expect(new Set(loaded)).toEqual(new Set(["Source Serif 4", "Source Sans 3"]));
});
