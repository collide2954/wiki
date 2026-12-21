import { expect, test } from "@playwright/test";

test("a saved page reads back", { tag: ["@D9", "@D648"] }, async ({ page }, info) => {
  const title = `Test page ${info.project.name} ${Date.now()}`;
  const path = `/wiki/${title.replaceAll(" ", "_")}`;

  await page.goto(path);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(title);
  await page.getByRole("link", { name: "Create the page" }).click();

  await page.getByLabel("Text").fill("First paragraph <b>.\n\nSecond paragraph.");
  await page.getByRole("button", { name: "Save" }).click();

  await expect(page).toHaveURL(path);
  await expect(page.locator("main p")).toHaveText(["First paragraph <b>.", "Second paragraph."]);

  await page.getByRole("link", { name: "Edit" }).click();
  await expect(page.getByLabel("Text")).toHaveValue("First paragraph <b>.\n\nSecond paragraph.");
});
