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

test("returning from a file's commits keeps the tree scroll", async ({ page }) => {
  await openLabScene(page, "history-baseline", ".baseline-bar", { locale: "zh" });
  const tree = page.locator(".detail-tree");
  const files = tree.locator(".tree-row:has(.tree-mark), .tree-row:has(.tree-icon.status)");
  await expect(files.first()).toBeVisible();
  const count = await files.count();
  const target = files.nth(count - 1);
  await target.scrollIntoViewIfNeeded();
  const scrolled = await tree.evaluate((node) => node.scrollTop);
  test.skip(scrolled < 1, "the lab tree is too short to scroll");
  await target.click({ button: "right" });
  await page.locator('[data-layer="menu"]').getByText("查看该文件的后续提交").click();
  await expect(page.locator(".baseline-history")).toBeVisible();
  await page.locator(".baseline-back").click();
  await expect(tree.locator(".tree-row.selected")).toBeInViewport();
  expect(await tree.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
});

test("the cumulative split diff selects the clicked column", async ({ page }) => {
  await openLabScene(page, "history-baseline", ".detail-pane .diff-body.split", { diffStyle: "split" });
  const body = page.locator(".detail-pane .diff-body.split");
  const right = body.locator('.split-code[data-side="right"]').filter({ hasText: /\S/ }).first();
  await expect(right).toBeVisible();
  const selectable = () => right.evaluate((node) => getComputedStyle(node).userSelect !== "none");
  expect(await selectable()).toBe(false);
  await right.click();
  await expect(body).toHaveClass(/pick-right/);
  await expect.poll(selectable).toBe(true);
});

test("the cumulative diff line menu opens the configured editor", async ({ page }) => {
  const calls: { file?: string; line?: number; tool?: string }[] = [];
  await page.route("**/__lab/invoke", async (route) => {
    const body = route.request().postDataJSON() as { cmd?: string; args?: { file?: string; line?: number; tool?: string } };
    if (body.cmd === "open_editor") {
      calls.push(body.args ?? {});
      return route.fulfill({ json: { ok: true, value: null } });
    }
    return route.fallback();
  });
  await openLabScene(page, "history-baseline-line-menu", '[data-layer="submenu"]', { locale: "zh" });
  await page.locator('[data-layer="submenu"] button:not(:disabled)').first().click();
  await expect.poll(() => calls.length).toBe(1);
  expect(calls[0]?.file).toBeTruthy();
  expect(calls[0]?.line).toBeGreaterThan(0);
  expect(calls[0]?.tool).toContain("Cursor");
});
