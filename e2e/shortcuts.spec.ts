import { expect, test, type Page } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

async function pressPrintShortcut(page: Page) {
  return page.evaluate(() => {
    const event = new KeyboardEvent("keydown", { key: "p", ctrlKey: true, bubbles: true, cancelable: true });
    (document.activeElement ?? window).dispatchEvent(event);
    return event.defaultPrevented;
  });
}

for (const theme of ["apple", "light", "dark"] as const) {
  test(`Ctrl+P mirrors quick launch without printing (${theme})`, async ({ page }) => {
    await pinLabSettings(page, { theme, locale: "en" });
    await openLabScene(page, "changes", ".summary-input");
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);

    await page.keyboard.press("Control+k");
    await expect(page.locator(".palette-input")).toBeFocused();
    expect(await pressPrintShortcut(page)).toBe(true);
    await expect(page.locator(".palette")).toHaveCount(0);

    const summary = page.locator(".summary-input");
    await summary.fill("draft");
    expect(await pressPrintShortcut(page)).toBe(true);
    await expect(page.locator(".palette-input")).toBeFocused();
    await expect(summary).toHaveValue("draft");

    await page.keyboard.press("Escape");
    await expect(page.locator(".palette")).toHaveCount(0);
    await page.locator(".chrome").click({ position: { x: 5, y: 5 } });
    await page.keyboard.press("Control+,");
    await expect(page.locator('[data-dialog="prefs"]')).toBeVisible();
    expect(await pressPrintShortcut(page)).toBe(true);
    await expect(page.locator(".palette")).toHaveCount(0);
    await expect(page.locator('[data-dialog="prefs"]')).toBeVisible();
  });

  test(`shortcut settings show all actions (${theme})`, async ({ page }) => {
    await pinLabSettings(page, { theme, locale: "en" });
    await openLabScene(page, "prefs-shortcuts", '[data-pref-tab="shortcuts"]');
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    await expect(page.locator('[data-shortcut="launch"] .shortcut-key')).toHaveText(["Ctrl+K", "Ctrl+P"]);
    await expect(page.locator('[data-shortcut="performance"] .shortcut-key')).toHaveText("Ctrl+Alt+P");
    await expect(page.locator('[data-shortcut="commit"] .shortcut-key')).toHaveText("Ctrl+Enter");
    await expect(page.locator('[data-shortcut="dialogConfirm"] .shortcut-key')).toHaveText("Ctrl+Enter");
    await expect(page.locator('[data-shortcut="dialogBrowse"] .shortcut-key')).toHaveText("Ctrl+O");
    await expect(page.locator(".shortcut-row")).toHaveCount(53);
  });

  test(`search follows the active panel and history shortcuts advance matches (${theme})`, async ({ page }) => {
    await pinLabSettings(page, { theme, locale: "en", shortcuts: {} });
    await openLabScene(page, "changes", ".summary-input");
    await page.locator(".summary-input").fill("draft");
    await page.keyboard.press("Control+f");
    const fileSearch = page.locator('[data-panel-search="file"]');
    await expect(fileSearch).toBeFocused();
    await fileSearch.fill("readme");
    await page.keyboard.press("Escape");
    await expect(fileSearch).toHaveCount(0);
    await expect(page.locator(".summary-input")).toHaveValue("draft");

    await page.locator(".sidebar button").first().focus();
    await page.keyboard.press("Control+f");
    await expect(page.getByRole("textbox", { name: "Filter sidebar" })).toBeFocused();

    await page.keyboard.press("Control+Shift+2");
    const commitSearch = page.locator('[data-panel-search="commit"]');
    await expect(commitSearch).toBeFocused();
    await commitSearch.fill("a");
    await expect(page.locator(".match-count")).toHaveAttribute("data-match-count", /^[2-9]$|^\d{2,}$/);
    const before = await page.locator(".match-count").innerText();
    await page.keyboard.press("F3");
    await expect(page.locator(".match-count")).not.toHaveText(before);
    await page.keyboard.press("Shift+F3");
    await expect(page.locator(".match-count")).toHaveText(before);

    await page.locator('.detail [data-tab="changes"]').click();
    await page.keyboard.press("Control+f");
    await expect(page.locator('[data-panel-search="detail"]')).toBeFocused();
  });

  test(`scoped dialog keys respect the confirmation and search fields (${theme})`, async ({ page }) => {
    await pinLabSettings(page, { theme, locale: "en", shortcuts: { dialogBrowse: ["Ctrl+Alt+U"] } });
    await openLabScene(page, "dialog-reset", '[data-dialog="reset"]');
    await page.keyboard.press("Control+Enter");
    const confirm = page.getByRole("alertdialog");
    await expect(confirm).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(confirm).toHaveCount(0);
    await expect(page.locator('[data-dialog="reset"]')).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-dialog="reset"]')).toHaveCount(0);

    await openLabScene(page, "dialog-patch", '[data-dialog="patch"]');
    const pickFile = page.waitForResponse((response) => {
      if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
      const { cmd, args } = response.request().postDataJSON();
      return cmd === "pick_file" && args?.kind === "patch";
    });
    await page.keyboard.press("Control+Alt+u");
    await pickFile;
    await expect(page.locator('[data-dialog="open"]')).toHaveCount(0);

    await openLabScene(page, "prefs-shortcuts", '[data-pref-tab="shortcuts"]');
    const search = page.locator("[data-dialog-search]");
    await page.locator(".pref-nav-item.on").focus();
    await page.keyboard.press("Control+f");
    await expect(search).toBeFocused();
    await search.fill("confirm");
    await page.keyboard.press("Escape");
    await expect(search).toHaveValue("");
    await page.keyboard.press("Control+Tab");
    await expect(page.locator('[data-pref-tab="commit"]')).toBeVisible();
    await page.keyboard.press("Control+Enter");
    await expect(page.locator('[data-dialog="prefs"]')).toHaveCount(0);
  });

  test(`keyboard opens and navigates the repository manager and command history (${theme})`, async ({ page }) => {
    await pinLabSettings(page, { theme, locale: "en", shortcuts: {} });
    await openLabScene(page, "changes", ".summary-input");
    await page.keyboard.press("Control+Shift+o");
    const picker = page.locator('[data-layer="repos"]');
    await expect(picker).toBeVisible();
    await page.keyboard.press("Control+f");
    const filter = picker.getByRole("searchbox");
    await expect(filter).toBeFocused();
    await filter.fill("no-matching-repo-42");
    await expect(picker.locator(".repo-row")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(filter).toHaveValue("");
    await page.keyboard.press("ArrowDown");
    await expect(picker.locator(".repo-row").first()).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(picker).toHaveCount(0);
    await page.keyboard.press("Control+Shift+j");
    await expect(page.locator('[data-layer="commands"]')).toBeVisible();
    await page.keyboard.press("Control+Shift+j");
    await expect(page.locator('[data-layer="commands"]')).toHaveCount(0);
  });

  test(`clipboard clone appears once per URL until the app restarts (${theme})`, async ({ page }) => {
    const firstUrl = "https://github.com/example/clipboard-demo";
    const secondUrl = "git@example.invalid:team/another.git";
    let clipboard = firstUrl;
    let reads = 0;
    let clones = 0;
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "clipboard_text") {
        await route.fulfill({ json: { ok: true, value: clipboard } });
        reads++;
        return;
      }
      if (cmd === "mutate" && args?.request?.action === "clone") {
        clones++;
        await route.fulfill({ json: { ok: false, error: "Unexpected clone" } });
        return;
      }
      await route.fallback();
    });
    await pinLabSettings(page, { theme, locale: "en", shortcuts: {} });

    const clone = page.locator('[data-dialog="clone"]');
    const address = clone.getByRole("textbox", { name: "URL", exact: true });
    await openLabScene(page, "clipboard-clone", "[data-clipboard-clone]");
    await expect(address).toHaveValue(firstUrl);
    await expect(address).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(clone).toHaveCount(0);

    for (const text of [`git clone --depth 1 "${firstUrl}"`, `${firstUrl}/issues/42`]) {
      clipboard = text;
      const before = reads;
      await expect.poll(() => reads).toBeGreaterThan(before);
      await expect(clone).toHaveCount(0);
    }

    await page.keyboard.press("Control+,");
    const prefs = page.locator('[data-dialog="prefs"]');
    await expect(prefs).toBeVisible();
    clipboard = secondUrl;
    await page.keyboard.press("Escape");
    await expect(address).toHaveValue(secondUrl);
    await page.keyboard.press("Escape");
    await expect(clone).toHaveCount(0);
    clipboard = firstUrl;
    await page.reload();
    await expect(address).toHaveValue(firstUrl);
    expect(clones).toBe(0);
  });
}

test("shortcut editor detects collisions and persists overrides across reloads", async ({ page }) => {
  await pinLabSettings(page, { locale: "en", theme: "light" });
  await openLabScene(page, "prefs-shortcuts", '[data-pref-tab="shortcuts"]');
  const search = page.getByRole("searchbox", { name: "Search commands or keys" });
  await search.fill("quick launch");
  const launch = page.locator('[data-shortcut="launch"]');
  await expect(page.locator(".shortcut-row")).toHaveCount(1);
  await launch.locator(".shortcut-key").first().click();
  await page.keyboard.press("Control+f");
  await expect(launch.getByRole("alert")).toContainText("Search current panel");
  const saved = page.waitForResponse((response) => {
    if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
    const body = response.request().postDataJSON();
    return body.cmd === "save_settings" && body.args?.values?.shortcuts?.launch?.includes("Ctrl+J");
  });
  await page.keyboard.press("Control+j");
  await expect(launch.locator(".shortcut-key")).toHaveText(["Ctrl+J", "Ctrl+P"]);
  await saved;
  await page.reload();
  await expect(page.locator('[data-shortcut="launch"] .shortcut-key')).toHaveText(["Ctrl+J", "Ctrl+P"]);
  await expect(page.locator(".chrome-tools .tool-btn.stack").first()).toHaveAttribute("title", /Ctrl\+J/);
  await page.locator(".dialog-close").click();
  await page.keyboard.press("Control+j");
  await expect(page.locator(".palette-input")).toBeFocused();
  await page.keyboard.press("Escape");
  await openLabScene(page, "prefs-shortcuts", '[data-pref-tab="shortcuts"]');
  await page.getByRole("button", { name: "Restore all defaults" }).click();
  await expect(page.locator('[data-shortcut="launch"] .shortcut-key')).toHaveText(["Ctrl+K", "Ctrl+P"]);
  const resetLaunch = page.locator('[data-shortcut="launch"]');
  await resetLaunch.getByRole("button", { name: "Add shortcut: Quick launch" }).click();
  await page.keyboard.press("Control+i");
  await expect(resetLaunch.locator(".shortcut-key")).toHaveText(["Ctrl+K", "Ctrl+P", "Ctrl+I"]);
  await resetLaunch.getByRole("button", { name: "Clear shortcut: Quick launch Ctrl+P" }).click();
  await expect(resetLaunch.locator(".shortcut-key")).toHaveText(["Ctrl+K", "Ctrl+I"]);
  await page.locator(".dialog-close").click();
  expect(await pressPrintShortcut(page)).toBe(true);
  await expect(page.locator(".palette")).toHaveCount(0);
  await page.keyboard.press("Control+i");
  await expect(page.locator(".palette-input")).toBeFocused();
});

test("performance shortcut stays available while preferences are open", async ({ page }) => {
  await openLabScene(page, "prefs-shortcuts", '[data-pref-tab="shortcuts"]');
  await page.keyboard.press("Control+Alt+p");
  await expect(page.locator('[data-layer="perf"]')).toBeVisible();
  await page.keyboard.press("Control+Alt+p");
  await expect(page.locator('[data-layer="perf"]')).toHaveCount(0);
});
