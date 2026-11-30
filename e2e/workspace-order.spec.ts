import { expect, test, type Locator, type Page } from "@playwright/test";
import { openLabScene } from "./helpers";

async function grabWorkspace(page: Page, row: Locator) {
  const handle = row.locator(".workspace-drag");
  await handle.scrollIntoViewIfNeeded();
  const box = (await handle.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
}

async function pointAtRow(page: Page, row: Locator, after: boolean) {
  const box = (await row.boundingBox())!;
  await page.mouse.move(box.x + 16, box.y + box.height * (after ? 0.75 : 0.25), { steps: 8 });
}

for (const theme of ["apple", "light", "dark"] as const) {
  test(`${theme} workspace order supports arrows and dragging and saves the result`, async ({ page }) => {
    const locale = theme === "dark" ? "en" : "zh";
    const recent = locale === "en" ? "Recent workspace" : "最近工作区";
    await openLabScene(page, "dialog-workspace", '[data-dialog="workspace"]', { theme, locale });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);

    const dialog = page.locator('[data-dialog="workspace"]');
    const list = dialog.locator(".workspace-list");
    const first = list.locator(".workspace-row").first();
    const row = (id: string) => list.locator(`[data-workspace-id="lab-${id}"]`);
    const up = (id: string) => row(id).getByRole("button", { name: /上移|^Move .* up$/ });
    const down = (id: string) => row(id).getByRole("button", { name: /下移|^Move .* down$/ });
    const order = () => list.locator(".workspace-row input").evaluateAll((inputs) => inputs.map((input) => (input as HTMLInputElement).value));
    const tail = ["Frontend", "Backend", "Docs", "Tools", "Archive"];

    await expect(first.locator(".workspace-name-fixed")).toHaveText(recent);
    await expect(first.locator(".workspace-drag, .workspace-order")).toHaveCount(0);
    await expect(up("team")).toBeDisabled();
    await expect(down("archive")).toBeDisabled();
    await down("team").press("Enter");
    await expect.poll(order).toEqual(["Design", "Lab Team", "Releases", ...tail]);
    await up("team").click();
    await expect.poll(order).toEqual(["Lab Team", "Design", "Releases", ...tail]);

    await grabWorkspace(page, row("releases"));
    await pointAtRow(page, row("team"), false);
    await expect(row("team")).toHaveClass(/drop-before/);
    await page.mouse.up();
    await expect.poll(order).toEqual(["Releases", "Lab Team", "Design", ...tail]);

    await grabWorkspace(page, row("design"));
    await pointAtRow(page, first, false);
    await page.mouse.up();
    await expect.poll(order).toEqual(["Releases", "Lab Team", "Design", ...tail]);

    await grabWorkspace(page, row("releases"));
    const box = (await list.boundingBox())!;
    await page.mouse.move(box.x + 18, box.y + box.height - 12, { steps: 10 });
    await expect.poll(() => list.evaluate((node) => node.scrollHeight - node.clientHeight - node.scrollTop)).toBeLessThan(2);
    await pointAtRow(page, row("archive"), true);
    await expect(row("archive")).toHaveClass(/drop-after/);
    const saved = page.waitForResponse((response) => {
      if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
      const { cmd, args } = response.request().postDataJSON();
      return cmd === "save_settings" && args.values.workspaces.at(-1)?.id === "lab-releases";
    });
    await page.mouse.up();
    expect(await (await saved).json()).toMatchObject({ ok: true });
    const expected = ["Lab Team", "Design", ...tail, "Releases"];
    await expect.poll(order).toEqual(expected);
    await expect(down("releases")).toBeDisabled();

    await dialog.locator(".dialog-close").click();
    await page.locator(".workspace-chip").click();
    const menu = page.locator('[data-layer="menu"]');
    await expect(menu.getByRole("menuitemradio")).toHaveText([recent, ...expected]);
    await menu.getByRole("menuitem", { name: /配置|Configure/ }).click();
    await expect.poll(order).toEqual(expected);
  });
}
