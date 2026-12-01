import { expect, test } from "@playwright/test";
import { openLabScene } from "./helpers";

test("excel diff shows changed cells, switches sheets, and toggles the file view", async ({ page }) => {
  await openLabScene(page, "diff-excel", ".excel-diff", { locale: "en" });

  const tabs = page.locator(".excel-tabs .excel-tab");
  await expect(tabs).toHaveCount(3);
  await expect(tabs.filter({ hasText: "Summary" })).toHaveClass(/modified/);
  await expect(tabs.filter({ hasText: "Notes" })).toHaveClass(/equal/);
  await expect(tabs.filter({ hasText: "Plan" })).toHaveClass(/inserted/);

  const panes = page.locator(".excel-split .excel-side");
  await expect(panes).toHaveCount(2);
  await expect(panes.nth(0).getByText("1200", { exact: true })).toBeVisible();
  await expect(panes.nth(1).getByText("1250", { exact: true })).toBeVisible();

  await expect(panes.nth(0).locator(".excel-cell.modified")).toHaveCount(2);
  await expect(panes.nth(1).locator(".excel-cell.modified")).toHaveCount(2);
  await expect(panes.nth(1).locator(".excel-cell.removed")).toHaveCount(0);

  const count = page.locator(".excel-nav .excel-count");
  await expect(count.nth(0)).toHaveText("1/2");
  await expect(count.nth(1)).toHaveText("1/2");
  const selected = page.locator(".excel-cell.selected");
  await expect(selected).toHaveCount(2);
  await expect(selected.nth(1)).toHaveText("1250");

  await page.getByRole("button", { name: "Next changed cell" }).click();
  await expect(selected.nth(1)).toHaveText("closed");
  await expect(count.nth(1)).toHaveText("2/2");

  await page.getByRole("button", { name: "Cell change" }).first().click();
  const details = page.locator(".excel-details");
  await expect(details).toBeVisible();
  await expect(details).toContainText("open");
  await expect(details).toContainText("closed");

  await page.getByRole("button", { name: "File view" }).click();
  await expect(page.locator(".excel-split")).toHaveCount(0);
  await expect(page.locator(".excel-single .excel-pane")).toBeVisible();
  await expect(page.locator(".excel-single")).toContainText("1250");

  await page.getByRole("button", { name: "Split view" }).click();
  await expect(panes).toHaveCount(2);

  await tabs.filter({ hasText: "Plan" }).click();
  await expect(panes.nth(0).locator(".excel-missing")).toBeVisible();
  await expect(panes.nth(1).getByText("review", { exact: true })).toBeVisible();
});

test("excel diff in a commit compares the parent and shows added rows", async ({ page }) => {
  await openLabScene(page, "commit-excel", ".excel-diff", { locale: "en" });
  const tabs = page.locator(".excel-tabs .excel-tab");
  await expect(tabs.filter({ hasText: "Summary" })).toHaveClass(/modified/);
  await expect(tabs.filter({ hasText: "Notes" })).toHaveClass(/modified/);
  const panes = page.locator(".excel-split .excel-side");
  await expect(panes.nth(0).getByText("980", { exact: true })).toBeVisible();
  await expect(panes.nth(1).getByText("1030", { exact: true })).toBeVisible();
  await expect(panes.nth(1).getByText("Delta", { exact: true })).toBeVisible();
  await expect(panes.nth(1).locator(".excel-cell.added")).toHaveCount(4);
  await tabs.filter({ hasText: "Notes" }).click();
  await expect(panes.nth(0).getByText("no", { exact: true })).toBeVisible();
  await expect(panes.nth(1).getByText("yes", { exact: true })).toBeVisible();
});

test("an expanded workbook in the commit list keeps room for its grid", async ({ page }) => {
  await openLabScene(page, "commit-excel-inline", ".commit-patch.spreadsheet .excel-diff", { locale: "en" });
  const patch = page.locator(".commit-patch.spreadsheet").first();
  const patchBox = await patch.boundingBox();
  expect(patchBox?.height ?? 0).toBeGreaterThanOrEqual(260);
  const pane = page.locator(".commit-patch.spreadsheet .excel-pane").first();
  const paneBox = await pane.boundingBox();
  expect(paneBox?.height ?? 0).toBeGreaterThanOrEqual(160);
  await expect(pane.getByText("980", { exact: true })).toBeVisible();
  await expect(page.locator(".commit-patch.spreadsheet .excel-pane").nth(1).getByText("1030", { exact: true })).toBeVisible();
});

test("an added spreadsheet opens as a single file view", async ({ page }) => {
  await openLabScene(page, "diff-excel-added", ".excel-diff", { locale: "en" });
  await expect(page.locator(".excel-single .excel-pane")).toBeVisible();
  await expect(page.locator(".excel-side")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Split view" })).toBeDisabled();
  await expect(page.locator(".excel-single")).toContainText("Alpha");
  await expect(page.locator(".excel-tabs .excel-tab").filter({ hasText: "Summary" })).toHaveClass(/inserted/);
});

test("excel diff in file history compares a revision with its parent", async ({ page }) => {
  await openLabScene(page, "file-history-excel-diff", ".excel-diff", { locale: "en" });
  const panes = page.locator(".excel-split .excel-side");
  await expect(panes).toHaveCount(2);
  await expect(panes.nth(0).getByText("980", { exact: true })).toBeVisible();
  await expect(panes.nth(1).getByText("1030", { exact: true })).toBeVisible();
  await expect(page.locator(".excel-tabs .excel-tab").filter({ hasText: "Notes" })).toHaveClass(/modified/);
});

test("a large sheet renders only the visible rows and jumps to a far changed cell", async ({ page }) => {
  await openLabScene(page, "diff-excel-large", ".excel-diff", { locale: "en" });
  await expect(page.locator(".excel-cell.selected").nth(1)).toHaveText("9999");
  const rendered = await page.locator(".excel-split .excel-row").count();
  expect(rendered).toBeGreaterThan(0);
  expect(rendered).toBeLessThan(400);
  await expect(page.locator(".excel-split .excel-cell.modified")).toHaveCount(2);
  await page.getByRole("button", { name: "Previous changed cell" }).click();
  await expect(page.locator(".excel-cell.selected").nth(1)).toHaveText("9999");
});
