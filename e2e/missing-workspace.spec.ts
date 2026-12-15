import { expect, test, type Page } from "@playwright/test";
import { openLabScene } from "./helpers";

const themes = [
  { name: "apple", locale: "zh" },
  { name: "light", locale: "zh" },
  { name: "dark", locale: "en" },
] as const;

const missing = "D:\\MyGit\\TestNewR";

function labels(locale: "zh" | "en") {
  return locale === "zh"
    ? { file: "文件", repository: "仓库", items: ["克隆", "打开", "新建仓库"], terminal: "终端", error: `打不开仓库：${missing}` }
    : { file: "File", repository: "Repository", items: ["Clone", "Open", "New repository"], terminal: "Terminal", error: `Could not open repository: ${missing}` };
}

async function openMissing(page: Page, theme: (typeof themes)[number]) {
  await openLabScene(page, "missing-workspace", ".chrome-tabs .tab .file-select", { locale: theme.locale, theme: theme.name });
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme.name);
}

for (const theme of themes) {
  test(theme.name + ": large clone passes the chosen mode and destination", async ({ page }) => {
    const url = "https://github.com/heygen-com/hyperframes.git";
    const requests: Record<string, unknown>[] = [];
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd !== "mutate" || args?.request?.action !== "clone") return route.fallback();
      requests.push(args.request);
      await route.fulfill({ json: { ok: true, value: { outcome: "failed", error: "Test interruption" } } });
    });
    await openLabScene(page, "dialog-clone", '[data-dialog="clone"]', { locale: theme.locale, theme: theme.name });
    const dialog = page.locator('[data-dialog="clone"]');
    const mode = dialog.getByRole("checkbox", { name: theme.locale === "zh" ? "大仓库模式" : "Large repository mode" });
    await expect(mode).not.toBeChecked();
    await dialog.getByRole("textbox").first().fill(url);
    await dialog.locator(".clone-root").first().click();
    await mode.check();
    await dialog.getByRole("button", { name: labels(theme.locale).items[0], exact: true }).click();
    await expect.poll(() => requests).toEqual([{
      action: "clone", url, largeRepo: true, destination: expect.stringMatching(/[\\/]hyperframes$/),
    }]);
  });

  test(`${theme.name}: file menu holds clone, open and new repository`, async ({ page }) => {
    const text = labels(theme.locale);
    await openMissing(page, theme);
    const bar = page.locator(".menubar");
    const menu = page.locator('[data-layer="menu"]');
    await bar.getByRole("button", { name: text.file, exact: true }).click();
    await expect(menu.getByRole("menuitem").locator(".menu-main")).toHaveText(text.items);
    await menu.getByRole("menuitem", { name: text.items[0], exact: true }).click();
    await expect(page.locator('[data-dialog="clone"] h2')).toHaveText(text.items[0]);
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-dialog="clone"]')).toHaveCount(0);

    await bar.getByRole("button", { name: text.file, exact: true }).click();
    await menu.getByRole("menuitem", { name: text.items[1], exact: true }).click();
    await expect(page.locator('[data-dialog="open"]')).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-dialog="open"]')).toHaveCount(0);

    await bar.getByRole("button", { name: text.file, exact: true }).click();
    await menu.getByRole("menuitem", { name: text.items[2], exact: true }).click();
    await expect(page.locator('[data-dialog="clone"] h2')).toHaveText(text.items[2]);
    await expect(page.locator('[data-dialog="clone"] input[type="checkbox"]')).toHaveCount(0);
    await page.keyboard.press("Escape");

    await bar.getByRole("button", { name: text.repository, exact: true }).click();
    const repoLabels = (await menu.getByRole("menuitem").allTextContents()).map((item) => item.trim());
    for (const name of text.items) expect(repoLabels).not.toContain(name);
    await expect(menu.getByRole("menuitem", { name: text.terminal, exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
  });

  test(`${theme.name}: a missing repository drops out and another workspace stays selectable`, async ({ page }) => {
    await openMissing(page, theme);
    const gone = page.locator(".chrome-tabs .tab", { hasText: "TestNewR" });
    await expect(gone).toHaveCount(1);
    await gone.locator(".file-select").click();
    await expect(gone).toHaveCount(0);
    await expect(page.locator(".workspace-name")).toHaveText("缺失");
    await expect(page.locator(".welcome-error")).toHaveCount(0);
    await expect(page.locator(".chrome-tabs .tab .file-select").first()).toBeVisible();

    await page.locator(".workspace-chip").click();
    const menu = page.locator('[data-layer="menu"]');
    const intact = menu.getByRole("menuitemradio", { name: "完好", exact: true });
    await expect(intact).toBeEnabled();
    await intact.click();
    await expect(page.locator(".workspace-name")).toHaveText("完好", { timeout: 20_000 });
    await expect(page.locator(".chrome-tabs .tab", { hasText: "TestNewR" })).toHaveCount(0);
    await expect(page.locator(".welcome-view")).toHaveCount(0);
  });

  test(`${theme.name}: opening a workspace whose repository is missing still allows a switch`, async ({ page }) => {
    const text = labels(theme.locale);
    await openMissing(page, theme);
    await page.locator(".workspace-chip").click();
    const menu = page.locator('[data-layer="menu"]');
    await menu.getByRole("menuitemradio", { name: "仅缺失", exact: true }).click();
    await expect(page.locator(".welcome-error")).toHaveText(text.error, { timeout: 20_000 });
    await expect(page.locator(".welcome-error")).not.toContainText(": missing");
    await expect(page.locator(".workspace-name")).toHaveText("仅缺失");
    await page.locator(".workspace-chip").click();
    const intact = menu.getByRole("menuitemradio", { name: "完好", exact: true });
    await expect(intact).toBeEnabled();
    await expect(menu.getByRole("menuitemradio", { name: "缺失", exact: true })).toBeEnabled();
    await intact.click();
    await expect(page.locator(".workspace-name")).toHaveText("完好", { timeout: 20_000 });
    await expect(page.locator(".welcome-view")).toHaveCount(0);
    await expect(page.locator(".chrome-tabs .tab .file-select").first()).toBeVisible();
  });
}
