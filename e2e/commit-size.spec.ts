import { expect, test } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const themes = [
  { theme: "apple" as const, locale: "zh" as const },
  { theme: "light" as const, locale: "zh" as const },
  { theme: "dark" as const, locale: "en" as const },
];

for (const item of themes) {
  test(`staged header shows the commit size (${item.theme})`, async ({ page }) => {
    test.setTimeout(90_000);
    await openLabScene(page, "changes", ".staged-pane .file-list", item);
    const size = page.locator(".staged-pane .commit-size");
    await expect(size).toBeVisible();
    await expect.poll(async () => (await size.textContent()) ?? "").toMatch(/\d+(?:\.\d+)? (?:B|KB|MB|GB)/);
    await expect(page.locator(".staged-pane .size-warn")).toHaveCount(0);
  });
}

test("size warnings open a detail bubble and close on an outside click", async ({ page }) => {
  test.setTimeout(90_000);
  // The seeded staged files are tiny, so sub-kilobyte limits make the warning deterministic.
  await pinLabSettings(page, { theme: "apple", locale: "zh", sizeWarningTotalMb: 0.0001, sizeWarningFileMb: 0.0001 });
  await openLabScene(page, "changes", ".staged-pane .size-warn");
  const warn = page.locator(".staged-pane .size-warn");
  await expect(warn).toHaveAttribute("aria-expanded", "false");
  await warn.click();
  await expect(warn).toHaveAttribute("aria-expanded", "true");
  const tip = page.locator("#staged-size-tip");
  await expect(tip).toBeVisible();
  await expect(tip).toContainText("总大小提醒");
  await page.locator(".staged-pane .file-list").click({ position: { x: 8, y: 8 } });
  await expect(tip).toHaveCount(0);
});

test("preferences expose the commit size warning limits", async ({ page }) => {
  test.setTimeout(90_000);
  await openLabScene(page, "prefs-commit", '[data-pref="size-warning-total"]', { theme: "apple", locale: "zh" });
  await expect(page.locator('[data-pref="size-warning-total"]')).toHaveValue("10");
  await expect(page.locator('[data-pref="size-warning-file"]')).toHaveValue("5");
});
