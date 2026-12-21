// D24: a link opens its page, and that page lists the pages that link to it.
import { expect, test } from "@playwright/test";

test(
  "a link opens its page, and that page lists the link",
  { tag: ["@D24"] },
  async ({ page }, info) => {
    const stamp = `${info.project.name}-${Date.now()}`;
    const target = `Target ${stamp}`;
    const source = `/wiki/Source_${stamp}`;
    await page.goto(`${source}/edit`);
    await expect(page.locator(".cm-content")).toBeVisible();
    await page.getByLabel("Text").fill(`See [[${target}]].`);
    await page.getByRole("button", { name: "Save" }).click();
    await expect(page).toHaveURL(source);
    await page.getByRole("link", { name: target }).click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(target);
    await page.getByRole("link", { name: "Links here" }).click();
    await expect(page.getByRole("listitem")).toHaveText(`Source ${stamp}`);
    await page.getByRole("link", { name: `Source ${stamp}` }).click();
    await expect(page).toHaveURL(source);
  },
);
