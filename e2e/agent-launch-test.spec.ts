import { expect, test, type Page } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const themes = [
  { theme: "apple", locale: "zh" },
  { theme: "light", locale: "zh" },
  { theme: "dark", locale: "en" },
] as const;

type Theme = (typeof themes)[number];
type Launch = { path?: string; testLaunch?: boolean; prompt?: string; cli?: { id: string }; app?: { id: string }; found?: string };

async function interceptAgents(page: Page, debug: boolean) {
  await pinLabSettings(page, {
    terminalCliFound: { codex: "C:/lab/codex.exe", grok: "C:/lab/grok.exe" },
    agentDesktopFound: { cursor: "url:C:/lab/Cursor.exe", "claude-desktop": "url:claude://" },
  });
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  const launches: Launch[] = [];
  await page.route("**/__lab/invoke", async (route) => {
    const { cmd, args } = route.request().postDataJSON() as { cmd: string; args: Launch };
    if (cmd === "app_info") {
      const response = await route.fetch();
      const payload = await response.json();
      return route.fulfill({ json: { ...payload, value: { ...payload.value, debug } } });
    }
    if (!["open_terminal", "open_agent_desktop", "launch_conflict_agent"].includes(cmd)) return route.fallback();
    launches.push(args);
    if (args.cli?.id === "codex") return route.fulfill({ json: { ok: false, error: "fixture launch error" } });
    return route.fulfill({ json: { ok: true, value: cmd === "open_terminal" ? null : { prefilled: args.app?.id !== "cursor" } } });
  });
  return launches;
}

async function openAgentDialog(page: Page, kind: "aiMerge" | "conflictAgent", theme: Theme) {
  const dialog = page.locator(`[data-dialog="${kind}"]`);
  if (kind === "aiMerge") {
    await openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', theme);
  } else {
    await openLabScene(page, "conflict", ".conflict-pane", theme);
    await page.locator(".pick-bar .conflict-agent-btn").click();
  }
  await expect(dialog.locator("[data-agent-prompt]")).not.toHaveValue("");
  return dialog;
}

for (const theme of themes) {
  test(`debug agent launch test opens detected tools with 你好 outside the current repository (${theme.theme})`, async ({ page }) => {
    test.setTimeout(150_000);
    const launches = await interceptAgents(page, true);
    for (const kind of ["aiMerge", "conflictAgent"] as const) {
      const dialog = await openAgentDialog(page, kind, theme);
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme.theme);
      const prompt = dialog.locator("[data-agent-prompt]");
      await prompt.fill("reviewed task draft");
      const button = dialog.locator("[data-agent-launch-test]");
      const start = launches.length;
      if (kind === "conflictAgent") await expect(dialog.locator("[data-conflict-confirm]")).toBeDisabled();
      await button.click();
      const result = dialog.locator("[data-agent-test-result]");
      await expect(result).toContainText(/3\/4|3 of 4/);
      await expect(result).toContainText("fixture launch error");
      await expect(button).toBeEnabled();
      const batch = launches.slice(start);
      expect(batch.map((args) => args.cli?.id ?? args.app?.id).sort()).toEqual(["claude-desktop", "codex", "cursor", "grok"]);
      expect(batch.every((args) => args.prompt === "你好" && args.testLaunch === true && args.path === undefined)).toBe(true);
      expect(batch.find((args) => args.app?.id === "cursor")?.found).toBe("url:C:/lab/Cursor.exe");
      await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("你好");
      await expect(prompt).toHaveValue("reviewed task draft");
    }
  });
}

test("release builds hide the agent launch test in both dialogs", async ({ page }) => {
  test.setTimeout(150_000);
  const launches = await interceptAgents(page, false);
  for (const kind of ["aiMerge", "conflictAgent"] as const) {
    const appInfo = page.waitForResponse((response) => response.url().endsWith("/__lab/invoke")
      && response.request().postDataJSON()?.cmd === "app_info");
    const dialog = await openAgentDialog(page, kind, themes[0]);
    await expect((await (await appInfo).json()).value.debug).toBe(false);
    await expect(dialog.locator("[data-agent-launch-test]")).toHaveCount(0);
  }
  expect(launches).toEqual([]);
});
