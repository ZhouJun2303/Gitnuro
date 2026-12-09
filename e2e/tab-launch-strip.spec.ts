import { expect, test } from "@playwright/test";
import { repositoryKey } from "../src/lib/operation-policy";
import { openLabScene, pinLabSettings } from "./helpers";

const themes = [
  { name: "apple", locale: "zh" },
  { name: "light", locale: "zh" },
  { name: "dark", locale: "en" },
] as const;

const desktop = { id: "claude-desktop", name: "Claude Desktop", url: "claude://code/new?folder={path}" };
const codex = { id: "codex", name: "codex", path: "codex" };
const grok = { id: "grok", name: "grok", path: "grok" };

type Launch = { cmd: string; path: string; id?: string; found?: string };

for (const theme of themes) {
  test(`${theme.name}: tab launch strip uses the last used AgentGUI and CLI`, async ({ page }) => {
    test.setTimeout(60_000);
    await pinLabSettings(page, {
      agentDesktops: [desktop],
      agentDesktopFound: { "claude-desktop": "url:claude://" },
      terminalClis: [codex, grok],
      terminalCliFound: { codex: "C:/bin/codex.cmd", grok: "C:/bin/grok.cmd" },
    });
    let layout: { even: string } | undefined;
    const launches: Launch[] = [];
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "open_agent_desktop") {
        launches.push({ cmd, path: args.path, id: args.app?.id, found: args.found });
        return route.fulfill({ json: { ok: true, value: null } });
      }
      if (cmd === "open_terminal") {
        launches.push({ cmd, path: args.path, id: args.cli?.id });
        return route.fulfill({ json: { ok: true, value: null } });
      }
      if (cmd === "lab_layout") {
        const response = await route.fetch();
        const payload = await response.json();
        layout = payload.value;
        return route.fulfill({ json: payload });
      }
      return route.fallback();
    });

    await openLabScene(page, "tab-copy-path", ".chrome-tabs", { theme: theme.name, locale: theme.locale });
    const tab = page.locator(".chrome-tabs .tab", { hasText: "MyTest" });
    const strip = page.locator(".tab-launch-strip");
    const agentButton = strip.getByRole("button", { name: /AgentGUI/ });
    const cliButton = strip.getByRole("button", { name: /^(终端|Terminal) · / });

    await tab.hover();
    await expect(strip).toBeVisible();
    await expect(strip.getByRole("button")).toHaveCount(2);
    await expect(agentButton).toHaveAttribute("title", /^AgentGUI · Claude Desktop$/);
    await expect(cliButton).toHaveAttribute("title", / · codex$/);
    await expect(agentButton.locator(".agent-icon-desktop img")).toHaveCount(1);
    await expect(cliButton.locator(".agent-icon-cli img")).toHaveCount(1);
    await expect.poll(() => agentButton.locator("img").evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);
    await expect.poll(() => cliButton.locator("img").evaluate((img) => (img as HTMLImageElement).naturalWidth)).toBeGreaterThan(0);
    await expect.poll(async () => {
      const tabBox = await tab.boundingBox();
      const stripBox = await strip.boundingBox();
      return tabBox && stripBox ? Math.round(Math.abs(stripBox.x + stripBox.width / 2 - (tabBox.x + tabBox.width / 2))) : null;
    }).toBeLessThanOrEqual(1);

    await agentButton.click();
    await expect.poll(() => launches[0]).toEqual({ cmd: "open_agent_desktop", path: layout!.even, id: "claude-desktop", found: "url:claude://" });
    await expect(strip).toHaveCount(0);

    await tab.hover();
    await expect(strip).toBeVisible();
    await cliButton.click();
    await expect.poll(() => launches[1]).toEqual({ cmd: "open_terminal", path: layout!.even, id: "codex" });

    // Choosing another CLI from the right-click menu updates the strip memory.
    await tab.click({ button: "right" });
    const menu = page.locator('[data-layer="menu"]');
    const submenu = page.locator('[data-layer="submenu"]');
    await menu.getByRole("menuitem", { name: /^(终端|Terminal)( ›)?$/ }).hover();
    await submenu.getByRole("menuitem", { name: "grok" }).click();
    await expect.poll(() => launches[2]).toEqual({ cmd: "open_terminal", path: layout!.even, id: "grok" });

    await tab.hover();
    await expect(strip).toBeVisible();
    await expect(cliButton).toHaveAttribute("title", / · grok$/);

    // A stale memory falls back to the first enabled and detected entry.
    await page.evaluate((key) => {
      localStorage.setItem(key, JSON.stringify({ desktop: "gone", cli: "gone" }));
    }, `awegit.launch-last.${repositoryKey(layout!.even)}`);
    await page.mouse.move(10, 400);
    await expect(strip).toHaveCount(0);
    await tab.hover();
    await expect(strip).toBeVisible();
    await expect(agentButton).toHaveAttribute("title", / · Claude Desktop$/);
    await expect(cliButton).toHaveAttribute("title", / · codex$/);
  });

  test(`${theme.name}: tab launch strip follows availability, vertical tabs and drag`, async ({ page }) => {
    test.setTimeout(60_000);
    await pinLabSettings(page, {
      agentDesktops: [desktop],
      agentDesktopFound: {},
      terminalClis: [codex],
      terminalCliFound: {},
    });
    await openLabScene(page, "tab-copy-path", ".chrome-tabs", { theme: theme.name, locale: theme.locale });
    const tab = page.locator(".chrome-tabs .tab", { hasText: "MyTest" });
    const strip = page.locator(".tab-launch-strip");
    await tab.hover();
    await page.waitForTimeout(400);
    await expect(strip).toHaveCount(0);

    // Vertical tabs place the strip to the right of the tab.
    await pinLabSettings(page, {
      agentDesktopFound: { "claude-desktop": "url:claude://" },
      terminalCliFound: { codex: "C:/bin/codex.cmd" },
    });
    await openLabScene(page, "vertical-tabs", ".vertical-tabs", { theme: theme.name, locale: theme.locale });
    const verticalTab = page.locator(".vertical-tabs .tab").first();
    await verticalTab.hover();
    await expect(strip).toBeVisible();
    await expect.poll(async () => {
      const tabBox = await verticalTab.boundingBox();
      const stripBox = await strip.boundingBox();
      return tabBox && stripBox ? stripBox.x - (tabBox.x + tabBox.width) : null;
    }).toBeGreaterThan(0);
    await expect.poll(async () => {
      const tabBox = await verticalTab.boundingBox();
      const stripBox = await strip.boundingBox();
      return tabBox && stripBox ? Math.round(Math.abs(stripBox.y + stripBox.height / 2 - (tabBox.y + tabBox.height / 2))) : null;
    }).toBeLessThanOrEqual(1);

    // Pressing a tab to drag hides the strip.
    const box = (await verticalTab.boundingBox())!;
    await page.mouse.move(box.x + 20, box.y + 10);
    await expect(strip).toBeVisible();
    await page.mouse.down();
    await page.mouse.move(box.x + 300, box.y + 10, { steps: 4 });
    await expect(strip).toHaveCount(0);
    await page.mouse.up();
  });
}
