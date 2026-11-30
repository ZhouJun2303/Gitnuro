import { expect, test, type Locator, type Page } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const themes = [
  { name: "apple", locale: "zh" },
  { name: "light", locale: "zh" },
  { name: "dark", locale: "en" },
] as const;

const phraseFor = (locale: "zh" | "en") => (locale === "zh" ? "内容冲突" : "Content conflicts");

type Launch = { kind: "terminal" | "desktop"; path: string; id: string; prompt: string };

async function optionValues(select: Locator) {
  return select.locator("option").evaluateAll((nodes) => nodes
    .map((node) => (node as HTMLOptionElement).value)
    .filter((value) => value.length > 0));
}

async function interceptLaunches(page: Page) {
  const launches: Launch[] = [];
  await page.route("**/__lab/invoke", async (route) => {
    const { cmd, args } = route.request().postDataJSON() as {
      cmd?: string;
      args?: { path?: string; prompt?: string; cli?: { id?: string }; app?: { id?: string } };
    };
    if (cmd === "open_terminal") {
      launches.push({ kind: "terminal", path: args?.path ?? "", id: args?.cli?.id ?? "", prompt: args?.prompt ?? "" });
      return route.fulfill({ json: { ok: true, value: null } });
    }
    if (cmd === "open_agent_desktop") {
      launches.push({ kind: "desktop", path: args?.path ?? "", id: args?.app?.id ?? "", prompt: args?.prompt ?? "" });
      return route.fulfill({ json: { ok: true, value: true } });
    }
    return route.fallback();
  });
  return launches;
}

for (const theme of themes) {
  test(`${theme.name}: AI merge prompt follows the target until it is edited`, async ({ page }) => {
    test.setTimeout(60_000);
    const phrase = phraseFor(theme.locale);
    await openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', { theme: theme.name, locale: theme.locale });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme.name);

    const dialog = page.locator('[data-dialog="aiMerge"]');
    const source = dialog.locator("select[data-ai-merge-source]");
    const target = dialog.locator("select[data-ai-merge-target]");
    const prompt = dialog.locator("textarea[data-agent-prompt]");
    const language = dialog.getByRole("combobox", { name: /提示词语言|Prompt language/ });
    const launch = dialog.locator("button[data-ai-merge-launch]");
    await expect(language).toHaveValue(theme.locale);
    await expect(source).toHaveValue("topic");
    const initialTarget = await target.inputValue();
    expect(initialTarget.length).toBeGreaterThan(0);
    await expect.poll(async () => prompt.inputValue()).toContain("topic");
    await expect.poll(async () => prompt.inputValue()).toContain(initialTarget);
    await expect.poll(async () => prompt.inputValue()).toContain(phrase);

    const nextTarget = (await optionValues(target)).find((value) => value !== initialTarget);
    expect(nextTarget, "target select needs another branch").toBeTruthy();
    const before = await prompt.inputValue();
    await target.selectOption(nextTarget!);
    await expect(source).toHaveValue("topic");
    await expect.poll(async () => prompt.inputValue()).not.toBe(before);
    await expect.poll(async () => prompt.inputValue()).toContain(nextTarget!);
    await expect.poll(async () => prompt.inputValue()).toContain(phrase);

    const marker = "typed-ai-merge-prompt";
    await prompt.fill(marker);
    const otherLocale = theme.locale === "zh" ? "en" : "zh";
    await language.selectOption(otherLocale);
    await expect(prompt).toHaveValue(new RegExp(phraseFor(otherLocale)));
    await expect(dialog.getByRole("heading", { name: theme.locale === "zh" ? "AI 合并" : "AI merge" })).toBeVisible();
    await language.selectOption(theme.locale);
    await expect(prompt).toHaveValue(marker);

    const otherSource = (await optionValues(source)).find((value) => value !== "topic");
    expect(otherSource, "source select needs another branch").toBeTruthy();
    await source.selectOption(otherSource!);
    await expect(source).toHaveValue(otherSource!);
    await expect(prompt).toHaveValue(marker);

    await dialog.getByRole("button", { name: /重新生成提示词|Regenerate prompt/ }).click();
    const sourceNow = await source.inputValue();
    expect(sourceNow.length).toBeGreaterThan(0);
    await expect.poll(async () => prompt.inputValue()).toContain(sourceNow);
    await expect.poll(async () => prompt.inputValue()).toContain(phrase);
    await expect.poll(async () => prompt.inputValue()).not.toContain(marker);

    const targetNow = await target.inputValue();
    expect(await optionValues(source)).toContain(targetNow);
    await source.selectOption(targetNow);
    await expect(source).toHaveValue(targetNow);
    await expect(target).toHaveValue(targetNow);
    await expect(launch).toBeDisabled();
  });

  test(`${theme.name}: AI merge launches a CLI terminal and a desktop agent`, async ({ page }) => {
    test.setTimeout(60_000);
    const promptLocale = theme.locale === "zh" ? "en" : "zh";
    await pinLabSettings(page, { theme: theme.name, locale: theme.locale, terminalCliFound: null, agentDesktopFound: null });
    const launches = await interceptLaunches(page);
    await openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', { theme: theme.name, locale: theme.locale });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme.name);

    const cli = page.locator('[data-ai-merge-agent][data-agent-kind="cli"]');
    await expect(cli.first()).toBeVisible();
    await cli.first().check();
    await page.getByRole("combobox", { name: /提示词语言|Prompt language/ }).selectOption(promptLocale);
    await page.locator("button[data-ai-merge-launch]").click();
    await expect.poll(() => launches.map((item) => item.kind)).toEqual(["terminal"]);
    expect(launches[0].path.length).toBeGreaterThan(0);
    expect(launches[0].id.length).toBeGreaterThan(0);
    expect(launches[0].prompt.length).toBeGreaterThan(0);
    expect(launches[0].prompt).toContain(phraseFor(promptLocale));
    await expect(page.locator('[data-dialog="aiMerge"]')).toHaveCount(0);

    await openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', { theme: theme.name, locale: theme.locale });
    await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
    const desktop = page.locator('[data-ai-merge-agent][data-agent-kind="desktop"]');
    await expect(desktop.first()).toBeVisible();
    await desktop.first().check();
    const promptBox = page.locator("[data-agent-prompt]");
    await promptBox.fill((await promptBox.inputValue()) + "\n\nComplete this last line: 修复 fixbug。\n");
    const desktopPrompt = await promptBox.inputValue();
    await page.locator("button[data-ai-merge-launch]").click();
    await expect.poll(() => launches.map((item) => item.kind)).toEqual(["terminal", "desktop"]);
    expect(launches[1].path.length).toBeGreaterThan(0);
    expect(launches[1].id.length).toBeGreaterThan(0);
    expect(launches[1].prompt).toBe(desktopPrompt);
    await expect.poll(async () => (await page.evaluate(() => navigator.clipboard.readText())).replace(/\r\n/g, "\n")).toBe(desktopPrompt);
  });
}

test("apple: AI merge can switch between the configured template and both built-in languages", async ({ page }) => {
  test.setTimeout(60_000);
  await pinLabSettings(page, { aiMergePrompt: "Review {source} before merging into {target}." });
  await openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', { theme: "apple", locale: "zh" });
  const dialog = page.locator('[data-dialog="aiMerge"]');
  const language = dialog.getByRole("combobox", { name: "提示词语言" });
  const prompt = dialog.locator("[data-agent-prompt]");
  await expect(language).toHaveValue("custom");
  await expect(prompt).toHaveValue(/^Review topic before merging into /);
  for (const locale of ["en", "zh"] as const) {
    await language.selectOption(locale);
    await expect(prompt).toHaveValue(new RegExp(phraseFor(locale)));
  }
  await language.selectOption("custom");
  await expect(prompt).toHaveValue(/^Review topic before merging into /);
});

test("apple: branch and worktree menus offer AI merge", async ({ page }) => {
  test.setTimeout(60_000);
  await openLabScene(page, "worktree", "[data-worktree-path]", { theme: "apple", locale: "zh" });
  const menu = page.locator('[data-layer="menu"]');
  const local = page.locator(".sidebar .side.nested:not(.current):not(.deep):has(.branch-switches) > .file-select");
  const localBranch = (await local.count()) > 0
    ? local.first()
    : page.locator(".sidebar .side.nested:not(.deep):has(.branch-switches) > .file-select").first();
  await localBranch.click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: /AI 合并/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);

  // The worktree scene starts with remotes collapsed. A missing origin/ row does not fail the test.
  const remoteBranch = page.locator('.sidebar .file-select[title^="origin/"]');
  if (await remoteBranch.count() === 0) {
    const section = page.locator('[data-section="remotes"] .file-select').first();
    if (await section.count() > 0 && await section.getAttribute("aria-expanded") !== "true") await section.click();
    const origin = page.locator(".sidebar").getByRole("button", { name: "origin", exact: true });
    const originVisible = await origin.waitFor({ state: "visible", timeout: 5_000 }).then(() => true, () => false);
    if (originVisible && await origin.getAttribute("aria-expanded") !== "true") await origin.click();
    await remoteBranch.first().waitFor({ state: "visible", timeout: 5_000 }).catch(() => {});
  }
  if (await remoteBranch.count() > 0) {
    await remoteBranch.first().click({ button: "right" });
    await expect(menu.getByRole("menuitem", { name: /拉取到/ })).toBeVisible();
    await expect(menu.getByRole("menuitem", { name: /AI 合并/ })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
  }

  await page.locator("[data-worktree-path]").first().click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: /AI 合并/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
});
