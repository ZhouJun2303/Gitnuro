import { expect, test } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

for (const variant of [
  { theme: "apple", locale: "zh" },
  { theme: "light", locale: "zh" },
  { theme: "dark", locale: "en" },
] as const) {
  test.describe(variant.theme, () => {
    test.setTimeout(60_000);
    test.beforeEach(async ({ page }) => {
      await pinLabSettings(page, { ...variant, fetchAutomatically: false, statusInterval: 0 });
    });

    test("editor menu offers the project window and a separate window", async ({ page }) => {
      await openLabScene(page, "editor-menu", '[data-layer="submenu"]', { locale: variant.locale });
      await expect(page.locator("html")).toHaveAttribute("data-theme", variant.theme);
      const separateLabel = variant.locale === "zh" ? "Cursor（独立窗口）" : "Cursor (separate window)";
      const menu = page.locator('[data-layer="submenu"]');
      await expect(menu.getByRole("menuitem", { name: /^✓ Cursor/ })).toBeVisible();
      await expect(menu.getByRole("menuitem", { name: separateLabel, exact: true })).toBeVisible();
      await page.screenshot({ path: `.lab/screenshots/editor-menu-${variant.theme}.png` });
    });
  });
}
