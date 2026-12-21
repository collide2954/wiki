// D403, D610: the history of a page lists each revision with its summary,
// and two revisions compare as a word diff.
import { expect, test } from "@playwright/test";

test(
  "two saves show in the history, and compare as a word diff",
  { tag: ["@D403", "@D610", "@D70"] },
  async ({ page }, info) => {
    const path = `/wiki/History_${info.project.name}_${Date.now()}`;
    const saves: [string, string][] = [
      ["The short allele lowers transcription.", "First text"],
      ["The long allele lowers transcription.", "Correct the allele"],
    ];
    for (const [text, summary] of saves) {
      await page.goto(`${path}/edit`);
      await expect(page.locator(".cm-content")).toBeVisible();
      await page.getByLabel("Text").fill(text);
      await page.getByLabel("Summary of the change").fill(summary);
      await page.getByRole("button", { name: "Save" }).click();
      await expect(page).toHaveURL(path);
    }
    await page.getByRole("link", { name: "History" }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(/^History of /);
    await expect(page.getByRole("img", { name: /2 revisions/ })).toBeVisible();
    const rows = page.locator("form.history tbody tr");
    await expect(rows).toHaveCount(2);
    await expect(rows.first()).toContainText("Correct the allele");
    await expect(rows.last()).toContainText("First text");
    await page.getByRole("button", { name: "Compare" }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(/^Changes to /);
    await expect(page.locator("pre.diff del")).toHaveText("short");
    await expect(page.locator("pre.diff ins")).toHaveText("long");
  },
);
