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

    test("diff line menu copies the current hunk with its file and line range", async ({ page, context }) => {
      await context.grantPermissions(["clipboard-read", "clipboard-write"]);
      await openLabScene(page, "diff-line-menu", '[data-layer="menu"]', { locale: variant.locale });
      await expect(page.locator("html")).toHaveAttribute("data-theme", variant.theme);
      const label = variant.locale === "zh" ? "复制修改信息" : "Copy change info";
      const menu = page.locator('[data-layer="menu"]');
      await expect(menu.getByRole("menuitem", { name: label, exact: true })).toBeVisible();
      const screenshot = `.lab/screenshots/diff-line-menu-${variant.theme}.png`;
      await page.screenshot({ path: screenshot });

      await page.keyboard.press("Escape");
      await expect(menu).toHaveCount(0);
      await page.locator(".diff-body .virtual-row.add, .diff-body .split-code.add").first().click({ button: "right" });
      await menu.getByRole("menuitem", { name: label, exact: true }).click();

      const copied = await page.evaluate(() => navigator.clipboard.readText());
      expect(copied).toMatch(/^README\.md:\d+(?:-\d+)?\r?\n@@ -/);
      expect(copied).toContain("\n+");
      expect(copied).not.toContain("diff --git");
    });
  });
}
