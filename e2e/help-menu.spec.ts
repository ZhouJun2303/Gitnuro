import { expect, test } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const discussionsUrl = "https://github.com/ZhouJun2303/Gitnuro/discussions";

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

    test("help menu opens the discussions page", async ({ page }) => {
      await page.addInitScript(() => {
        (window as unknown as { __opened: string[] }).__opened = [];
        window.open = ((url?: string | URL) => {
          (window as unknown as { __opened: string[] }).__opened.push(String(url));
          return null;
        }) as typeof window.open;
      });
      await openLabScene(page, "changes", ".file-list", { locale: variant.locale });
      await expect(page.locator("html")).toHaveAttribute("data-theme", variant.theme);
      await page.getByRole("button", { name: variant.locale === "zh" ? "帮助" : "Help", exact: true }).click();
      const item = page.getByRole("menuitem", { name: variant.locale === "zh" ? "社区讨论" : "Discussions", exact: true });
      await expect(item).toBeVisible();
      await item.click();
      await expect.poll(() => page.evaluate(() => (window as unknown as { __opened: string[] }).__opened)).toEqual([discussionsUrl]);
    });
  });
}
