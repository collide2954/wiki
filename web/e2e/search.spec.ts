// D16, D224, D383: a saved page is in the search results within 5 seconds,
// and the search box is on each page.
import { expect, test } from "@playwright/test";

test(
  "a saved page is found from the search box within 5 seconds",
  { tag: ["@D16", "@D224", "@D383"] },
  async ({ page }, info) => {
    const word = `zx${info.project.name}${Date.now()}`;
    const path = `/wiki/Search_${word}`;
    await page.goto(`${path}/edit`);
    await expect(page.locator(".cm-content")).toBeVisible();
    await page.getByLabel("Text").fill(`A page with the rare word ${word} in it.`);
    await page.getByRole("button", { name: "Save" }).click();
    await expect(page).toHaveURL(path);
    await expect(async () => {
      await page.getByRole("searchbox", { name: "Search the wiki" }).fill(word);
      await page.getByRole("searchbox", { name: "Search the wiki" }).press("Enter");
      await expect(page.getByRole("link", { name: `Search ${word}` })).toBeVisible({
        timeout: 500,
      });
    }).toPass({ timeout: 5000 });
    await expect(page.locator("ol.results b")).toHaveText(word);
  },
);
