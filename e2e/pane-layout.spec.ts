import { expect, test } from "@playwright/test";
import { openLabScene } from "./helpers";

test("panes maximize from their header buttons and restore", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  await expect(page.locator(".sidebar")).toHaveCount(1);
  await expect(page.locator(".history-head")).toHaveCount(1);
  await expect(page.locator(".detail")).toHaveCount(1);

  await page.locator(".history-head .pane-max").click();
  await expect(page.locator(".history-head .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".sidebar")).toHaveCount(0);
  await expect(page.locator(".detail")).toHaveCount(0);
  await page.locator(".history-head .pane-max").click();
  await expect(page.locator(".sidebar")).toHaveCount(1);
  await expect(page.locator(".detail")).toHaveCount(1);

  await page.locator(".detail-tabs .pane-max").click();
  await expect(page.locator(".detail-tabs .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".history-head")).toHaveCount(0);
  await expect(page.locator(".sidebar")).toHaveCount(0);
  const detail = await page.locator(".detail").boundingBox();
  expect(detail!.height).toBeGreaterThan(300);
  await page.locator(".detail-tabs .pane-max").click();
  await expect(page.locator(".history-head")).toHaveCount(1);

  await page.locator(".side-brand .pane-max").click();
  await expect(page.locator(".side-brand .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".history-stage")).toHaveCount(0);
  const sidebar = await page.locator(".sidebar").boundingBox();
  expect(sidebar!.width).toBeGreaterThan(600);
  await page.locator(".side-brand .pane-max").click();
  await expect(page.locator(".history-stage")).toHaveCount(1);
});

test("Ctrl+M toggles the pane the pointer last touched", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  await page.locator(".history .commit-row").first().click();
  await page.keyboard.press("Control+m");
  await expect(page.locator(".history-head .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".sidebar")).toHaveCount(0);
  await page.keyboard.press("Control+m");
  await expect(page.locator(".history-head .pane-max")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator(".sidebar")).toHaveCount(1);
});

test("the commit list and detail float out of the split and dock back", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  const detailHeight = async () => (await page.locator(".detail").boundingBox())!.height;
  const docked = await detailHeight();

  await page.locator(".history-head .pane-float").click();
  await expect(page.locator(".history-panel.floating")).toHaveCount(1);
  await expect(page.locator(".history-head .pane-float")).toHaveAttribute("aria-pressed", "true");
  expect(await page.locator(".history-panel.floating").evaluate((node) => getComputedStyle(node).position)).toBe("fixed");
  await expect(page.locator(".history-stage .split-handle")).toHaveCount(0);
  expect(await detailHeight()).toBeGreaterThan(docked + 40);

  await page.locator(".history-panel.floating .pane-float").click();
  await expect(page.locator(".history-panel.floating")).toHaveCount(0);
  expect(await detailHeight()).toBeLessThan(docked + 2);

  await page.locator(".detail-tabs .pane-float").click();
  await expect(page.locator(".detail.floating")).toHaveCount(1);
  await expect(page.locator(".detail.floating .pane-float")).toHaveAttribute("aria-pressed", "true");
  expect(await page.locator(".detail.floating").evaluate((node) => getComputedStyle(node).position)).toBe("fixed");
  const history = await page.locator(".history").boundingBox();
  expect(history!.height).toBeGreaterThan(300);

  await page.locator(".detail.floating .pane-float").click();
  await expect(page.locator(".detail.floating")).toHaveCount(0);
  expect(await detailHeight()).toBeLessThan(320);

  // Leaving the history section docks a floating pane instead of resurrecting it.
  await page.locator(".detail-tabs .pane-float").click();
  await expect(page.locator(".detail.floating")).toHaveCount(1);
  await page.locator('.side.nav[data-section="changes"]').click();
  await page.locator('.side.nav[data-section="history"]').click();
  await expect(page.locator(".detail.floating")).toHaveCount(0);
  await expect(page.locator(".detail-tabs .pane-float")).toHaveAttribute("aria-pressed", "false");
});

test("a floating pane moves, resizes, and docks through reset layout", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  await page.locator(".history-head .pane-float").click();
  const panel = page.locator(".history-panel.floating");
  await expect(panel).toHaveCount(1);
  const start = (await panel.boundingBox())!;

  const grip = await page.locator(".history-panel.floating .float-grip").boundingBox();
  await page.mouse.move(grip!.x + grip!.width / 2, grip!.y + grip!.height / 2);
  await page.mouse.down();
  await page.mouse.move(grip!.x + grip!.width / 2 - 240, grip!.y + grip!.height / 2 - 20, { steps: 6 });
  await page.mouse.up();
  const moved = (await panel.boundingBox())!;
  expect(moved.x).toBeLessThan(start.x - 200);
  expect(moved.y).toBeLessThan(start.y - 10);
  // A fixed pane must paint above the sidebar, including its glass stacking context.
  const covered = await page.evaluate(() => {
    const node = document.querySelector(".history-panel.floating")!;
    const box = node.getBoundingClientRect();
    const hit = document.elementFromPoint(160, box.top + 40)?.closest(".history-panel.floating");
    return { overSidebar: box.left < 160 && box.top + 40 < box.bottom, hit: hit === node };
  });
  expect(covered.overSidebar).toBe(true);
  expect(covered.hit).toBe(true);

  const handle = await page.locator(".history-panel.floating .float-resize").boundingBox();
  await page.mouse.move(handle!.x + handle!.width / 2, handle!.y + handle!.height / 2);
  await page.mouse.down();
  await page.mouse.move(handle!.x + handle!.width / 2 + 60, handle!.y + handle!.height / 2 + 40, { steps: 6 });
  await page.mouse.up();
  const resized = (await panel.boundingBox())!;
  expect(resized.width).toBeGreaterThan(moved.width + 30);
  expect(resized.height).toBeGreaterThan(moved.height + 20);

  await page.locator(".chrome-right .tool-btn", { hasText: "外观" }).click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await expect(page.locator(".history-panel.floating")).toHaveCount(0);
  await expect(page.locator(".history-head .pane-float")).toHaveAttribute("aria-pressed", "false");
});

test("the commit detail keeps the last tab when switching commits and after reload", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  const rows = page.locator(".history .commit-row");
  await rows.first().click();
  await page.locator('.detail-tabs [data-tab="changes"]').click();
  await expect(page.locator('.detail-tabs [data-tab="changes"]')).toHaveAttribute("aria-selected", "true");
  await rows.nth(1).click();
  await expect(page.locator('.detail-tabs [data-tab="changes"]')).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".detail-pane")).toBeVisible();

  await page.reload();
  await expect(page.locator('[data-lab-scene="history"]')).toBeVisible();
  await rows.nth(2).click();
  await expect(page.locator('.detail-tabs [data-tab="changes"]')).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".detail-pane")).toBeVisible();
});

test("the appearance menu resets a stretched layout", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("awegit.layout.settings", JSON.stringify({ sidebarWidth: 400, historyDetailHeight: 500, historyTab: "commit" }));
  });
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  const sidebarWidth = async () => (await page.locator(".sidebar").boundingBox())!.width;
  expect(await sidebarWidth()).toBeGreaterThan(380);

  await page.locator(".chrome-right .tool-btn", { hasText: "外观" }).click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await expect.poll(sidebarWidth).toBeLessThan(260);
  const detail = await page.locator(".detail").boundingBox();
  expect(detail!.height).toBeLessThan(320);
});
