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

test(
  "a page in Markdown shows links, red links and a table",
  { tag: ["@D120", "@D237"] },
  async ({ page }, info) => {
    const stamp = `${info.project.name} ${Date.now()}`;
    const target = `Linked ${stamp}`;
    const toPath = (t: string) => `/wiki/${t.replaceAll(" ", "_")}`;

    await page.goto(`${toPath(target)}/edit`);

    await expect(page.locator(".cm-content")).toBeVisible();
    await page.getByLabel("Text").fill("Here.");
    await page.getByRole("button", { name: "Save" }).click();
    await expect(page).toHaveURL(toPath(target));

    const title = `Markdown ${stamp}`;
    await page.goto(`${toPath(title)}/edit`);
    await expect(page.locator(".cm-content")).toBeVisible();
    await page
      .getByLabel("Text")
      .fill(
        `**Bold** to [[${target}]] and [[Gone ${stamp}|gone]].\n\n| A | B |\n|---|---|\n| 1 | 2 |`,
      );
    await page.getByRole("button", { name: "Save" }).click();

    await expect(page).toHaveURL(toPath(title));
    await expect(page.locator("main strong")).toHaveText("Bold");
    await expect(page.getByRole("link", { name: "gone", exact: true })).toHaveClass("new");
    await expect(page.locator("main td")).toHaveText(["1", "2"]);
    const link = page.getByRole("link", { name: target, exact: true });
    await expect(link).not.toHaveClass("new");
    await link.click();
    await expect(page).toHaveURL(toPath(target));
  },
);

test("the edit form works without JavaScript", { tag: ["@D6"] }, async ({ browser }, info) => {
  const page = await (await browser.newContext({ javaScriptEnabled: false })).newPage();
  const path = `/wiki/Plain_form_${info.project.name}_${Date.now()}`;
  await page.goto(`${path}/edit`);
  await expect(page.locator(".cm-content")).toHaveCount(0);
  await page.getByLabel("Text").fill("Saved by the plain form.");
  await page.getByLabel("Summary of the change").fill("No script");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page).toHaveURL(path);
  await expect(page.locator("main")).toContainText("Saved by the plain form.");
});
