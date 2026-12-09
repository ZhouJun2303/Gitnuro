import { expect, test } from "@playwright/test";
import type { ExcelDiffData } from "../src/lib/excel";
import { openLabScene } from "./helpers";

for (const [theme, view] of [["apple", "Change list"], ["light", "Split view"], ["dark", "File view"]] as const) {
  test(`${theme}: remembers ${view} after reloading a workbook diff`, async ({ page }) => {
    await openLabScene(page, "diff-excel", ".excel-diff", { locale: "en", theme });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    const button = page.getByRole("button", { name: view, exact: true });
    await expect(page.locator(".excel-tab").first()).toBeVisible();
    await button.click();
    await expect(button).toHaveAttribute("aria-pressed", "true");
    await page.reload();
    await expect(page.locator(view === "File view" ? ".excel-single .excel-pane" : ".excel-tab").first()).toBeVisible();
    await expect(button).toHaveAttribute("aria-pressed", "true");
  });
}

test("excel diff shows changed cells, switches sheets, and toggles the file view", async ({ page }) => {
  await openLabScene(page, "diff-excel", ".excel-diff", { locale: "en" });

  const tabs = page.locator(".excel-tabs .excel-tab");
  await expect(tabs).toHaveCount(3);
  await expect(tabs.filter({ hasText: "Summary" })).toHaveClass(/modified/);
  await expect(tabs.filter({ hasText: "Notes" })).toHaveClass(/equal/);
  await expect(tabs.filter({ hasText: "Plan" })).toHaveClass(/inserted/);
  await page.getByRole("button", { name: "Split view", exact: true }).click();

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
  await page.getByRole("button", { name: "Split view", exact: true }).click();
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
  await page.getByRole("button", { name: "Split view", exact: true }).click();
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
  await page.getByRole("button", { name: "Split view", exact: true }).click();
  const panes = page.locator(".excel-split .excel-side");
  await expect(panes).toHaveCount(2);
  await expect(panes.nth(0).getByText("980", { exact: true })).toBeVisible();
  await expect(panes.nth(1).getByText("1030", { exact: true })).toBeVisible();
  await expect(page.locator(".excel-tabs .excel-tab").filter({ hasText: "Notes" })).toHaveClass(/modified/);
});

test("a large sheet renders only the visible rows and jumps to a far changed cell", async ({ page }) => {
  await openLabScene(page, "diff-excel-large", ".excel-diff", { locale: "en" });
  await page.getByRole("button", { name: "Split view", exact: true }).click();
  await expect(page.locator(".excel-cell.selected").nth(1)).toHaveText("9999");
  const rendered = await page.locator(".excel-split .excel-row").count();
  expect(rendered).toBeGreaterThan(0);
  expect(rendered).toBeLessThan(400);
  await expect(page.locator(".excel-split .excel-cell.modified")).toHaveCount(2);
  await page.getByRole("button", { name: "Previous changed cell" }).click();
  await expect(page.locator(".excel-cell.selected").nth(1)).toHaveText("9999");

  await page.getByRole("button", { name: "File view", exact: true }).click();
  const filePane = page.locator(".excel-single .excel-pane");
  await filePane.evaluate((pane) => pane.scrollTo(pane.scrollWidth, pane.scrollHeight));
  await expect(filePane.getByRole("gridcell", { name: "note 1200", exact: true })).toBeInViewport();
});

for (const theme of ["apple", "light", "dark"] as const) {
  test(`copies the selected cell and the sheet name (${theme})`, async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await openLabScene(page, "diff-excel", ".excel-diff", { locale: "en", theme });
    await page.getByRole("button", { name: "Split view", exact: true }).click();
    const panes = page.locator(".excel-split .excel-side");

    await panes.nth(1).getByText("1250", { exact: true }).click();
    await page.keyboard.press("Control+c");
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("1250");

    await panes.nth(0).getByText("1200", { exact: true }).click();
    await page.keyboard.press("Control+c");
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("1200");

    const menu = page.locator('[data-layer="menu"]');
    await page.locator(".excel-tabs .excel-tab").filter({ hasText: "Summary" }).click({ button: "right" });
    await menu.getByRole("menuitem", { name: "Copy sheet name", exact: true }).click();
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("Summary");

    await panes.nth(1).getByText("1250", { exact: true }).click({ button: "right" });
    await menu.getByRole("menuitem", { name: "Copy cell", exact: true }).click();
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("1250");

    await page.getByRole("button", { name: "File view", exact: true }).click();
    await page.locator(".excel-single").getByText("1250", { exact: true }).click();
    await page.keyboard.press("Control+c");
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("1250");
  });
}

for (const theme of ["apple", "light", "dark"] as const) {
  test(`wide Excel changes fit the diff pane (${theme})`, async ({ page }) => {
    if (theme === "dark") await page.setViewportSize({ width: 960, height: 640 });
    const name = "Campaigns";
    const longValue = "CampaignFallback".repeat(24);
    const oldRows = Array.from({ length: 52 }, (_, row) => [...Array<string>(8).fill(""), `Old ${row + 1}`]);
    const newRows = Array.from({ length: 53 }, (_, row) => [...Array<string>(8).fill(""), row === 0 ? longValue : `New ${row + 1}`]);
    const data: ExcelDiffData = {
      old: { sheets: [{ name, startRow: 0, startCol: 0, cols: 9, rows: oldRows }], truncated: false },
      new: { sheets: [{ name, startRow: 0, startCol: 0, cols: 9, rows: newRows }], truncated: false },
      sheets: [{
        name, status: "modified", oldIndex: 0, newIndex: 0, addedRows: 1, removedRows: 0, modifiedRows: 52,
        changes: newRows.map((_, row) => row < oldRows.length
          ? { status: 3, oldRow: row, oldCol: 8, newRow: row, newCol: 8 }
          : { status: 1, newRow: row, newCol: 8 }),
      }],
      changedCells: 53,
      changedSheets: 1,
      truncated: false,
      tooLarge: false,
    };
    await page.route("**/__lab/invoke", (route) => route.request().postDataJSON()?.cmd === "excel_diff"
      ? route.fulfill({ json: { ok: true, value: data } })
      : route.fallback());

    await openLabScene(page, "diff-excel", ".excel-change-list", { theme, locale: "en" });
    const listButton = page.getByRole("button", { name: "Change list", exact: true });
    const list = page.locator(".excel-change-list");
    const rows = list.locator(".excel-change");
    await expect(listButton).toHaveAttribute("aria-pressed", "true");
    await expect(rows).toHaveCount(50);
    await expect(rows.first().getByText("I1", { exact: true })).toHaveCount(2);
    await expect(rows.first().getByText("Old 1", { exact: true })).toBeInViewport();
    await expect(rows.first().getByText(longValue, { exact: true })).toBeInViewport();
    await expect.poll(() => list.evaluate((element) => element.scrollWidth - element.clientWidth)).toBe(0);

    await list.evaluate((element) => { element.scrollTop = element.scrollHeight; });
    await expect(rows.last().getByText("New 50", { exact: true })).toBeInViewport();
    await page.getByRole("button", { name: "Next page of changes" }).click();
    await expect(rows).toHaveCount(3);
    await expect(rows.last().locator(".excel-change-ref")).toHaveText("I53");
    await expect(rows.last().getByText("New 53", { exact: true })).toBeInViewport();
    await expect(page.getByRole("button", { name: "Next page of changes" })).toBeDisabled();

    await page.setViewportSize({ width: 3200, height: 900 });
    const splitButton = page.getByRole("button", { name: "Split view", exact: true });
    await expect(splitButton).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator(".excel-split .excel-cell.selected").last()).toHaveText(longValue);
    await listButton.click();
    await expect(listButton).toHaveAttribute("aria-pressed", "true");
    await expect(rows.last().locator(".excel-change-ref")).toHaveText("I53");
  });
}
