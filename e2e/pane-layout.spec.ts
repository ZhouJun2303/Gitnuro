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
