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

test("Excel merge hover links the conflict across panes and versions", async ({ page }) => {
  await openLabScene(page, "excel-merge", ".excel-merge-panel");
  const panel = page.locator(".excel-merge-panel");
  const conflict = panel.locator(".excel-merge-decision.conflict").first();
  await conflict.hover();
  await expect(panel.locator(".excel-merge-focus-status")).toContainText(/当前定位|Focused region/);
  await expect(panel.locator(".excel-merge-focus-target")).toHaveCount(3);
  await conflict.locator(".excel-merge-decision-actions button").nth(1).hover();
  await expect(panel.locator(".excel-merge-source-section.current")).toHaveClass(/excel-merge-pane-focused/);
  await expect(panel.locator(".excel-merge-source-section.incoming")).not.toHaveClass(/excel-merge-pane-focused/);
  await expect(panel.locator(".excel-merge-result-section")).not.toHaveClass(/excel-merge-pane-focused/);
  await panel.locator(".merge-panel-title").hover();
  await expect(panel.locator(".excel-merge-source-section.current")).not.toHaveClass(/excel-merge-pane-focused/);
  await expect(panel.locator(".excel-merge-focus-status")).toContainText(/悬停单元格|Hover a cell/);
});

test("Excel merge keeps source panes editable and supports full-cell and batch selection", async ({ page }) => {
  await openLabScene(page, "excel-merge", ".excel-merge-panel");
  await expect(page.locator(".excel-merge-source-grid input").first()).toBeEditable();
  await page.locator(".excel-merge-source-grid input").first().click();
  await expect(page.locator(".excel-merge-panel .pane-chip").filter({ hasText: /查看完整|View full/ })).toBeEnabled();
  await page.locator(".excel-merge-panel .pane-chip").filter({ hasText: /查看完整|View full/ }).click();
  await expect(page.locator(".excel-merge-details")).toBeVisible();
  await page.locator(".excel-merge-details header button").click();
  await page.locator(".excel-merge-result-grid .excel-gutter").nth(1).click();
  await page.locator(".excel-merge-result-grid .excel-gutter").nth(2).click({ modifiers: ["Shift"] });
  await expect(page.locator(".excel-merge-selection-tools")).toBeVisible();
  await expect(page.locator(".excel-merge-result-grid .excel-gutter.selected")).toHaveCount(2);
});

for (const theme of ["apple", "light", "dark"] as const) {
  test(`Excel merge protects edits on reload and baseline switch (${theme})`, async ({ page }) => {
    await openLabScene(page, "excel-merge", ".excel-merge-panel", { theme, locale: theme === "light" ? "en" : "zh" });
    const panel = page.locator(".excel-merge-panel");
    const input = panel.locator(".excel-merge-result-cell.excel-merge-conflict input").first();
    await input.click();
    await expect(panel.locator(".excel-merge-details")).toBeVisible();
    await expect(panel.locator(".merge-count")).toHaveText("0/1");
    await expect(panel.locator(".excel-merge-source-actions")).toHaveCount(0);
    const result = panel.locator('.excel-merge-result-grid [aria-label="Data!B2"]');
    await result.fill("manual edit");
    await panel.locator(".excel-merge-details header button").click();
    for (const button of [panel.locator(".excel-merge-controls .pane-chip").first(), panel.locator(".excel-group button").last()]) {
      await button.click();
      await expect(page.locator("[data-confirm]")).toBeVisible();
      await page.locator("[data-dialog-cancel]").click();
      await expect(result).toHaveValue("manual edit");
      await expect(panel.locator(".merge-count")).toHaveText("1/1");
    }
    await panel.locator(".excel-group button").last().click();
    await page.locator("[data-confirm] .commit").click();
    await expect(panel.locator(".merge-count")).toHaveText("0/1");
    await expect(result).toHaveValue("10");
    await expect(panel.locator('.current [aria-label="Data!B2"]')).toHaveValue("20");
    await expect(panel.locator('.incoming [aria-label="Data!B2"]')).toHaveValue("10");
  });
}

test("Excel merge keeps logical addresses across deletion and tracks pending sheets", async ({ page }) => {
  const grid = (name: string, rows: string[][]) => ({ name, startCol: 0, startRow: 0, cols: rows[0].length, rows });
  const data = (b: string, c: string) => grid("Data", [["Key", "Name", "Note"], ["a", b, c]]);
  const drop = (rows: string[][]) => grid("Drop", [["Key", "Value"], ...rows]);
  const book = (...sheets: ReturnType<typeof grid>[]) => ({ sheets, truncated: false });
  const base = book(data("A", "B"), drop([["1", "one"], ["2", "two"], ["3", "three"]]));
  const current = book(data("left", "B"), drop([["2", "two"], ["3", "three"]]));
  const incoming = book(data("A", "right"), drop([["1", "edited"], ["2", "two"], ["3", "three"]]));
  const axis = (n: number) => Array.from({ length: n }, (_, i) => [i, i, i]);
  await page.route("**/__lab/invoke", async (route) => {
    if (route.request().postDataJSON()?.cmd !== "excel_merge_preview") return route.fallback();
    await route.fulfill({ json: { ok: true, value: {
      sessionId: "test", baseSide: "ours", base, current, incoming, truncated: false,
      result: book(data("left", "right"), incoming.sheets[1]),
      mappings: {
        Data: { rows: axis(2), cols: axis(3) },
        Drop: { rows: [[0, 0, 0], [1, null, 1], [2, 1, 2], [3, 2, 3]], cols: axis(2) },
      },
      operations: [{ id: "op-0", kind: "rowDeleted", row: 1, sheet: "Drop", key: "1", required: true }],
      conflicts: [1, 2].map((col) => ({
        sheet: "Data", row: 1, col, kind: "row", base: base.sheets[0].rows[1][col],
        current: current.sheets[0].rows[1][col], incoming: incoming.sheets[0].rows[1][col],
      })),
    } } });
  });
  await openLabScene(page, "excel-merge", ".excel-merge-panel", { locale: "zh" });
  const panel = page.locator(".excel-merge-panel");
  const result = panel.locator(".excel-merge-result-grid");
  await expect(panel.locator(".excel-merge-badge")).toHaveText(["2", "1"]);
  await panel.locator(".keep-compatible").click();
  await expect(panel.locator(".merge-count")).toHaveText("2/3");
  await expect(result.locator("input")).toHaveCount(6);
  await expect(result.locator('[aria-label="Data!B2"]')).toHaveValue("left");
  await expect(result.locator('[aria-label="Data!C2"]')).toHaveValue("right");
  await panel.getByText("下一处未处理", { exact: true }).click();
  await expect(panel.locator(".current .excel-merge-absent")).toHaveCount(2);
  await result.locator('[aria-label="Drop!B3"]').fill("manual");
  await panel.locator(".operation").getByText("删除", { exact: true }).click();
  await expect(result.locator(".excel-row")).toHaveCount(3);
  await expect(result.locator('[aria-label="Drop!B2"]')).toHaveValue("manual");
  await expect(result.locator('[aria-label="Drop!B3"]')).toHaveValue("three");
  await expect(panel.locator(".merge-count")).toHaveText("3/3");
  await expect(panel.locator(".excel-merge-footer .commit")).toBeEnabled();
  await panel.locator(".operation").getByText("重置", { exact: true }).click();
  await expect(result.locator('[aria-label="Drop!B3"]')).toHaveValue("manual");
  await expect(panel.locator(".merge-count")).toHaveText("2/3");
});

test("Excel merge accepts merged result and resets added rows on BASE selection", async ({ page }) => {
  const grid = (rows: string[][]) => ({ name: "Data", startCol: 0, startRow: 0, cols: rows[0].length, rows });
  const base = { sheets: [grid([["Key", "Name"], ["1", "base"]])], truncated: false };
  const current = { sheets: [grid([["Key", "Name"], ["1", "left"]])], truncated: false };
  const incoming = { sheets: [grid([["Key", "Name"], ["1", "right"], ["2", "added"]])], truncated: false };
  const result = { sheets: [grid([["Key", "Name"], ["1", "left"], ["2", "added"]])], truncated: false };
  await page.route("**/__lab/invoke", async (route) => {
    if (route.request().postDataJSON()?.cmd !== "excel_merge_preview") return route.fallback();
    await route.fulfill({ json: { ok: true, value: {
      sessionId: "test", baseSide: "ours", base, current, incoming,
      result, truncated: false,
      mappings: {
        Data: { rows: [[0, 0, 0], [1, 1, 1], [null, null, 2]], cols: [[0, 0, 0], [1, 1, 1]] },
      },
      operations: [{ id: "op-0", kind: "rowAdded", row: 2, sheet: "Data", key: "2", required: false, detail: "row" }],
      conflicts: [{
        sheet: "Data", row: 1, col: 1, kind: "cell",
        base: "base", current: "left", incoming: "right",
      }],
    } } });
  });
  await openLabScene(page, "excel-merge", ".excel-merge-panel", { locale: "zh" });
  const panel = page.locator(".excel-merge-panel");
  const resultGrid = panel.locator(".excel-merge-result-grid");
  await expect(panel.locator(".excel-merge-badge")).toHaveText(["1"]);
  await resultGrid.locator(".excel-gutter").nth(2).click();
  await expect(panel.locator(".excel-merge-selection-tools")).toBeVisible();
  await panel.locator(".excel-merge-selection-tools").getByRole("button", { name: "BASE", exact: true }).click();
  await expect(resultGrid.locator(".excel-row")).toHaveCount(3);
  await expect(panel.locator(".merge-count")).toHaveText("0/1");
  await panel.getByRole("button", { name: "全部采用合并结果", exact: true }).click();
  await expect(panel.locator(".merge-count")).toHaveText("1/1");
  await expect(resultGrid.locator('[aria-label="Data!B2"]')).toHaveValue("left");
  await expect(panel.locator(".excel-merge-footer .commit")).toBeEnabled();
});

test("Excel merge exposes whole-column conflicts in a dedicated batch tab", async ({ page }) => {
  const grid = (rows: string[][]) => ({ name: "Data", startCol: 0, startRow: 0, cols: rows[0].length, rows });
  const rows = (left: string, right: string) => [["Key", "Name", "Value"], ["1", left, right], ["2", left, right]];
  const base = { sheets: [grid(rows("base", "base"))], truncated: false };
  const current = { sheets: [grid(rows("left", "current"))], truncated: false };
  const incoming = { sheets: [grid(rows("right", "incoming"))], truncated: false };
  const axis = (n: number) => Array.from({ length: n }, (_, index) => [index, index, index]);
  await page.route("**/__lab/invoke", async (route) => {
    if (route.request().postDataJSON()?.cmd !== "excel_merge_preview") return route.fallback();
    await route.fulfill({ json: { ok: true, value: {
      sessionId: "column-tab", baseSide: "ours", base, current, incoming,
      result: current, truncated: false,
      mappings: { Data: { rows: axis(3), cols: axis(3) } },
      operations: [],
      conflicts: [1, 2].map((row) => ({ sheet: "Data", row, col: 2, kind: "column", base: "base", current: "current", incoming: "incoming" })),
    } } });
  });
  await openLabScene(page, "excel-merge", ".excel-merge-panel", { locale: "zh" });
  const panel = page.locator(".excel-merge-panel");
  const tab = panel.getByRole("tab", { name: /整列批量|Whole-column batch/ });
  await expect(tab).toBeVisible();
  await tab.click();
  const batch = panel.locator(".excel-merge-decision.batch");
  await expect(batch).toContainText(/整列 C|Whole column C/);
  await batch.getByRole("button", { name: /当前版本|Current/ }).click();
  await expect(panel.locator(".merge-count")).toHaveText("2/2");
});

test("Excel merge focuses large sheets on conflict columns and header context", async ({ page }) => {
  const rowCount = 220;
  const colCount = 300;
  const makeRows = (side: string) => Array.from({ length: rowCount }, (_, row) =>
    Array.from({ length: colCount }, (_, col) => row === 20 && col === 299 ? side : `${row}-${col}`));
  const makeGrid = (side: string) => ({ name: "Data", startCol: 0, startRow: 0, cols: colCount, rows: makeRows(side) });
  const base = { sheets: [makeGrid("base")], truncated: false };
  const current = { sheets: [makeGrid("current")], truncated: false };
  const incoming = { sheets: [makeGrid("incoming")], truncated: false };
  const axis = (n: number) => Array.from({ length: n }, (_, index) => [index, index, index]);
  await page.route("**/__lab/invoke", async (route) => {
    if (route.request().postDataJSON()?.cmd !== "excel_merge_preview") return route.fallback();
    await route.fulfill({ json: { ok: true, value: {
      sessionId: "compact-grid", baseSide: "ours", base, current, incoming,
      result: current, truncated: false,
      mappings: { Data: { rows: axis(rowCount), cols: axis(colCount) } },
      operations: [],
      conflicts: [{ sheet: "Data", row: 20, col: 299, kind: "column", base: "base", current: "current", incoming: "incoming" }],
    } } });
  });
  await openLabScene(page, "excel-merge", ".excel-merge-panel", { locale: "en" });
  const panel = page.locator(".excel-merge-panel");
  const result = panel.locator(".excel-merge-result-grid");
  await expect(panel.locator(".excel-merge-focus-mode")).toBeVisible();
  await expect(result.locator(".excel-col-head")).toHaveCount(5);
  await expect(result.locator(".excel-row")).toHaveCount(6);
});
