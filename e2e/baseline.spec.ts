import { expect, test } from "@playwright/test";
import { openLabScene } from "./helpers";

test("commit menu exposes the cumulative diff", async ({ page }) => {
  await openLabScene(page, "history-baseline-menu", '[data-layer="menu"]', { locale: "zh" });
  await expect(page.getByText("查看后续累计差异")).toBeVisible();
});

test("file detail switches commits and returns to the tree", async ({ page }) => {
  await openLabScene(page, "history-baseline-details", ".baseline-history", { locale: "zh" });
  const entries = page.locator(".baseline-history .baseline-entry");
  await expect(entries.first()).toBeVisible();
  if (await entries.count() > 2) {
    await entries.nth(2).click();
    await expect(page.locator(".baseline-entry-head")).toBeVisible();
  }
  await page.locator(".baseline-back").click();
  await expect(page.locator(".detail-tree")).toBeVisible();
});
