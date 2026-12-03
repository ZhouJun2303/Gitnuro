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

    test("diff line menu copies the hunk location or its details", async ({ page, context }) => {
      await context.grantPermissions(["clipboard-read", "clipboard-write"]);
      await openLabScene(page, "diff-line-menu", '[data-layer="menu"]', { locale: variant.locale });
      await expect(page.locator("html")).toHaveAttribute("data-theme", variant.theme);
      const infoLabel = variant.locale === "zh" ? "复制修改信息" : "Copy change info";
      const detailsLabel = variant.locale === "zh" ? "复制修改详情" : "Copy change details";
      const menu = page.locator('[data-layer="menu"]');
      await expect(menu.getByRole("menuitem", { name: infoLabel, exact: true })).toBeVisible();
      await expect(menu.getByRole("menuitem", { name: detailsLabel, exact: true })).toBeVisible();
      const screenshot = `.lab/screenshots/diff-line-menu-${variant.theme}.png`;
      await page.screenshot({ path: screenshot });

      await page.keyboard.press("Escape");
      await expect(menu).toHaveCount(0);
      const line = page.locator(".diff-body .virtual-row.add, .diff-body .split-code.add").first();
      await line.click({ button: "right" });
      await menu.getByRole("menuitem", { name: infoLabel, exact: true }).click();
      const info = await page.evaluate(() => navigator.clipboard.readText());
      expect(info).toMatch(/^README\.md:\d+(?:-\d+)?\r?\n?$/);

      await line.click({ button: "right" });
      await menu.getByRole("menuitem", { name: detailsLabel, exact: true }).click();
      const details = await page.evaluate(() => navigator.clipboard.readText());
      expect(details).toMatch(/^README\.md:\d+(?:-\d+)?\r?\n@@ -/);
      expect(details).toContain("\n+");
      expect(details).not.toContain("diff --git");
    });
  });
}
