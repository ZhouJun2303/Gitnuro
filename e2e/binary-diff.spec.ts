import { expect, test } from "@playwright/test";
import { openLabScene } from "./helpers";

for (const theme of ["apple", "light", "dark"] as const) {
  test(`${theme}: equal-sized Python bytecode shows changed bytes`, async ({ page }) => {
    await openLabScene(page, "diff-python-bytecode", ".binary-diff", { locale: "en", theme });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    await page.getByRole("button", { name: "Compare bytes" }).click();
    const table = page.getByRole("table", { name: "Compare bytes" });
    await expect(table.getByRole("rowheader")).toHaveText("00000010");
    await expect(table.locator(".del")).toHaveText("01");
    await expect(table.locator(".add")).toHaveText("02");
  });
}
