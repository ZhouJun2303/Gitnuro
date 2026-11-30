import { expect, test, type Page } from "@playwright/test";

import { openLabScene } from "./helpers";

async function manyHunkTotal(page: Page) {
  const text = (await page.locator(".merge-count").innerText()).trim();
  const total = Number(text.split("/")[1]);
  expect(total).toBeGreaterThanOrEqual(10);
  return total;
}

test("merge panel splits one file into many separate hunks", async ({ page }) => {
  await openLabScene(page, "text-merge-many", ".merge-panel");
  const total = await manyHunkTotal(page);
  await expect(page.locator(".merge-count")).toHaveText(`0/${total}`);
  const first = page.locator(".merge-side.left .merge-cell.hunk").first();
  await expect(first).toContainText('project = "topic"');
  await expect(page.locator(".merge-side.right .merge-cell.hunk").first()).toContainText('project = "main"');
  await expect(page.locator(".merge-conflict-mark").first()).toBeVisible();
  await expect(page.locator(".merge-side.left .merge-cell.context").first()).toBeVisible();
  await expect(page.locator(".merge-side.left .merge-row.removed")).toContainText("const retries = 1;");
  await expect(page.locator(".merge-side.right .merge-row.add-ours").filter({ hasText: "const retries = 3;" })).toBeVisible();
  await expect(page.locator(".merge-result-scroll .merge-row.add-ours").filter({ hasText: "const retries = 3;" })).toBeVisible();
});

test("merge panel keeps empty sides and blank lines inside a hunk", async ({ page }) => {
  await openLabScene(page, "text-merge-many", ".merge-panel");
  for (const side of ["left", "right"]) {
    await expect(page.locator(".merge-side." + side + " .merge-code.empty").first()).toBeVisible();
  }
  const next = page.locator(".merge-nav-btn").last();
  for (let index = 0; index < 6; index++) await next.click();
  const blankHunk = page.locator(".merge-side.left .merge-cell.hunk").filter({ hasText: "blankA" });
  const lines = blankHunk.locator(".merge-row.theirs .merge-code");
  await expect(lines).toHaveText(['const blankA = "topic";', "", 'const blankB = "topic";']);
  await expect(blankHunk.locator(".merge-line-pick")).toHaveCount(3);
});

test("merge panel resolves every hunk with the header checkboxes", async ({ page }) => {
  await openLabScene(page, "text-merge-many", ".merge-panel");
  const total = await manyHunkTotal(page);
  const boxes = page.locator(".merge-party input[type=checkbox]");
  const resolve = page.locator(".merge-panel .commit");
  await expect(resolve).toBeDisabled();
  await boxes.first().check();
  await expect(page.locator(".merge-count")).toHaveText(`${total}/${total}`);
  await expect(page.locator(".merge-conflict-mark")).toHaveCount(0);
  await expect(resolve).toBeEnabled();
  const first = page.locator(".merge-result-hunk").first();
  await expect(first).toContainText("topic");
  await expect(first).not.toContainText("main");
  await boxes.nth(1).check();
  await expect(page.locator(".merge-count")).toHaveText(`${total}/${total}`);
  await expect(first).toContainText("main");
  await expect(first).not.toContainText("topic");
  await expect(boxes.first()).not.toBeChecked();
  await boxes.last().uncheck();
  await expect(page.locator(".merge-count")).toHaveText(`0/${total}`);
});

test("merge panel selects one hunk without touching the rest", async ({ page }) => {
  await openLabScene(page, "text-merge-many", ".merge-panel");
  const total = await manyHunkTotal(page);
  const hunk = page.locator(".merge-side.left .merge-cell.hunk").first();
  await hunk.hover();
  await hunk.locator(".merge-hover-btn").click();
  await expect(page.locator(".merge-count")).toHaveText(`1/${total}`);
  await expect(page.locator(".merge-result-hunk")).toHaveCount(1);
  await expect(page.locator(".merge-conflict-mark").first()).toBeVisible();
  await expect(page.locator(".merge-panel .commit")).toBeDisabled();
});

test("merge panel distinguishes source colors and marks the picked line numbers", async ({ page }) => {
  await openLabScene(page, "text-merge-many", ".merge-panel");
  const left = page.locator(".merge-side.left .merge-cell.hunk").first();
  const right = page.locator(".merge-side.right .merge-cell.hunk").first();
  const color = (locator: typeof left) => locator.evaluate((node) => getComputedStyle(node).backgroundColor);
  const leftRow = left.locator(".merge-row.theirs").first();
  const rightRow = right.locator(".merge-row.ours").first();
  expect(await color(leftRow)).not.toBe(await color(rightRow));
  const leftNumber = leftRow.locator(".merge-line-pick");
  const rightNumber = rightRow.locator(".merge-line-pick");
  const pending = await color(leftNumber);
  await left.hover();
  await left.locator(".merge-hover-btn").click();
  const pickedLeft = await color(leftNumber);
  expect(pickedLeft).not.toBe(pending);
  await right.hover();
  await right.locator(".merge-hover-btn").click();
  const pickedRight = await color(rightNumber);
  expect(pickedRight).not.toBe(pending);
  expect(pickedRight).toBe(pickedLeft);
});

test("merge panel keeps both sides scrolled together", async ({ page }) => {
  await openLabScene(page, "text-merge-many", ".merge-panel");
  const left = page.locator(".merge-side.left");
  const right = page.locator(".merge-side.right");
  await left.evaluate((node) => {
    node.scrollTop = 200;
    node.dispatchEvent(new Event("scroll"));
  });
  await expect.poll(() => right.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
  const [leftTop, rightTop] = await Promise.all([
    left.evaluate((node) => node.scrollTop),
    right.evaluate((node) => node.scrollTop),
  ]);
  expect(Math.abs(leftTop - rightTop)).toBeLessThanOrEqual(1);
});

test("merge navigation aligns the result with the picked hunk", async ({ page }) => {
  await openLabScene(page, "text-merge-many", ".merge-panel");
  const resultPane = page.locator(".merge-result-scroll");
  const next = page.locator(".merge-nav-btn").last();
  for (let index = 0; index < 9; index++) await next.click();
  const target = page.locator(".merge-side.left .merge-cell.hunk").filter({ hasText: "spaced" });
  await target.hover();
  await target.locator(".merge-hover-btn").click();
  const mark = page.locator(".merge-result-hunk").filter({ hasText: "spaced" });
  await expect(mark.locator(".merge-row.theirs")).toBeVisible();
  await expect.poll(() => resultPane.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
  const paneBox = await resultPane.boundingBox();
  const markBox = await mark.boundingBox();
  expect(paneBox).not.toBeNull();
  expect(markBox).not.toBeNull();
  expect(markBox!.y).toBeGreaterThanOrEqual(paneBox!.y - 1);
  expect(markBox!.y + markBox!.height).toBeLessThanOrEqual(paneBox!.y + paneBox!.height + 1);
});
