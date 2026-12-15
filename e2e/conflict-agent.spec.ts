import { expect, test, type Page } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const themes = [
  { theme: "apple", locale: "zh" },
  { theme: "light", locale: "zh" },
  { theme: "dark", locale: "en" },
] as const;

type LaunchArgs = { prompt?: string; kind?: string; cli?: { id?: string } };

async function openConflict(page: Page, theme: (typeof themes)[number], launches: LaunchArgs[]) {
  await pinLabSettings(page, {
    locale: theme.locale,
    theme: theme.theme,
    terminalCliFound: { grok: "C:\\lab\\grok.exe" },
    agentDesktopFound: { cursor: "C:\\lab\\Cursor.exe" },
  });
  await page.route("**/__lab/invoke", async (route) => {
    let body: { cmd?: string; args?: LaunchArgs } | null = null;
    try {
      body = route.request().postDataJSON();
    } catch {
      return route.fallback();
    }
    if (body?.cmd !== "launch_conflict_agent") return route.fallback();
    launches.push(body.args ?? {});
    return route.fulfill({
      json: { ok: true, value: { briefPath: "awegit/conflict-agent.md", instruction: "", opened: "Grok Build" } },
    });
  });
  await openLabScene(page, "conflict", ".conflict-pane", theme);
}

for (const theme of themes) {
  test(`conflict AI resolve hands off directly from the review (${theme.theme})`, async ({ page }) => {
    test.setTimeout(150_000);
    const launches: LaunchArgs[] = [];
    await openConflict(page, theme, launches);
    const phrase = theme.locale === "zh" ? "不要提交" : "Do not commit";
    const label = theme.locale === "zh" ? "AI 解决" : "AI resolve";

    await expect(page.locator("html")).toHaveAttribute("data-theme", theme.theme);
    const button = page.locator(".pick-bar .conflict-agent-btn").filter({ hasText: label });
    await expect(button).toBeVisible();
    await button.click();

    const dialog = page.locator('[data-dialog="conflictAgent"]');
    await expect(dialog).toBeVisible();
    expect(launches).toEqual([]);
    await expect.poll(() => page.evaluate(() => document.activeElement?.matches("[data-conflict-cancel]") ?? false)).toBe(true);
    const confirm = dialog.locator("[data-conflict-confirm]");
    await expect(dialog.locator("[data-conflict-task]").filter({ hasText: "src/both-sides.ts" }).first()).toBeVisible({ timeout: 60_000 });
    const promptBox = dialog.locator("[data-agent-prompt]");
    await expect(promptBox).toHaveValue(new RegExp(phrase), { timeout: 60_000 });

    await expect(dialog.getByRole("checkbox")).toHaveCount(0);
    await expect(confirm).toBeEnabled();
    expect(launches).toEqual([]);
    const prompt = await promptBox.inputValue();
    expect(prompt).toContain(theme.locale === "zh" ? "分发兼容性" : "Distribution compatibility");
    expect(prompt).toContain("git ls-files -u");
    expect(prompt).toContain("git diff --cached --check");
    expect(prompt).not.toMatch(/\{(directory|git|branch|operation|tasks|fakeignore)\}/);
    await confirm.click();
    await expect.poll(() => launches.length).toBe(1);
    expect(launches[0]?.kind).toBe("cli");
    expect(launches[0]?.cli?.id).toBe("grok");
    expect(launches[0]?.prompt).toBe(prompt);
    await expect(dialog).toBeVisible();
  });
}
