import { expect, test } from "@playwright/test";
import { openLabScene } from "./helpers";

test("Excel merge opens a three-way editable preview", async ({ page }) => {
  await openLabScene(page, "excel-merge", ".excel-merge-panel");
  await expect(page.locator(".excel-merge-panel")).toBeVisible();
  await expect(page.locator(".excel-merge-source-section")).toHaveCount(2);
  await expect(page.locator(".excel-merge-result-section")).toBeVisible();
  await expect(page.locator(".excel-merge-result-grid input").first()).toBeEditable();
  await expect(page.locator(".excel-merge-footer .commit")).toBeDisabled();
  await expect(page.locator(".excel-merge-top:not(.columns)")).toBeVisible();
  await expect(page.locator(".excel-merge-decision.conflict").first()).toBeVisible();
  await page.locator(".excel-merge-decision.conflict").first().locator(".excel-merge-decision-actions button").nth(1).click();
  await expect(page.locator(".excel-merge-result-cell.excel-merge-resolved").first()).toBeVisible();
  await expect(page.locator(".excel-merge-footer .commit")).toBeEnabled();
});
