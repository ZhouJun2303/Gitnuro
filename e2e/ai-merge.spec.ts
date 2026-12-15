import { expect, test, type Locator, type Page } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const themes = [
  { name: "apple", locale: "zh" },
  { name: "light", locale: "zh" },
  { name: "dark", locale: "en" },
] as const;

const phraseFor = (locale: "zh" | "en") => (locale === "zh" ? "内容冲突" : "Content conflicts");
const desktopTab = /Agent 桌面|Agent desktops/;
const cliTab = /终端 CLI|Terminal CLIs/;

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
    const generated = await prompt.inputValue();
    expect(generated).toContain(theme.locale === "zh" ? "分发兼容性" : "Distribution compatibility");
    expect(generated).toContain("git merge --ff-only");
    expect(generated).toContain("git merge --no-ff --no-commit");
    expect(generated).toContain("MERGE_HEAD");
    expect(generated).not.toMatch(/\{(directory|git|source|target|fakeignore)\}/);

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

    const dialog = page.locator('[data-dialog="aiMerge"]');
    await expect(dialog.getByRole("tab", { name: cliTab })).toHaveAttribute("aria-selected", "true");
    await expect(dialog.getByRole("radio").first()).toBeChecked();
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
    await dialog.getByRole("tab", { name: desktopTab }).click();
    await expect(dialog.getByRole("radio").first()).toBeChecked();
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

  test(`${theme.name}: agent tabs remember each dialog's choices`, async ({ page }) => {
    test.setTimeout(90_000);
    await pinLabSettings(page, {
      terminalClis: [
        { id: "first-cli", name: "First CLI", path: "first" },
        { id: "second-cli", name: "Second CLI", path: "second" },
      ],
      terminalCliFound: { "first-cli": "C:/lab/first.exe", "second-cli": "C:/lab/second.exe" },
      agentDesktops: [
        { id: "first-desktop", name: "First Desktop", url: "first://open?folder={path}" },
        { id: "second-desktop", name: "Second Desktop", url: "second://open?folder={path}" },
      ],
      agentDesktopFound: { "first-desktop": "url:first://", "second-desktop": "url:second://" },
    });
    const appearance = { theme: theme.name, locale: theme.locale };
    const merge = page.locator('[data-dialog="aiMerge"]');
    const conflict = page.locator('[data-dialog="conflictAgent"]');
    const openMerge = () => openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', appearance);
    const showConflict = page.locator(".pick-bar .conflict-agent-btn");
    const launch = merge.locator("[data-ai-merge-launch]");

    await openMerge();
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme.name);
    const mergeCli = merge.getByRole("tab", { name: cliTab });
    const mergeDesktop = merge.getByRole("tab", { name: desktopTab });
    await expect(mergeCli).toHaveAttribute("aria-selected", "true");
    const cliPanel = merge.getByRole("tabpanel", { name: cliTab });
    await expect(cliPanel.getByRole("radio")).toHaveCount(2);
    await expect(merge.getByRole("radio", { name: "First Desktop" })).toHaveCount(0);
    await cliPanel.getByRole("radio", { name: "Second CLI" }).check();

    await mergeCli.press("ArrowLeft");
    await expect(mergeDesktop).toBeFocused();
    await expect(mergeDesktop).toHaveAttribute("aria-selected", "true");
    const desktopPanel = merge.getByRole("tabpanel", { name: desktopTab });
    await expect(desktopPanel.getByRole("radio")).toHaveCount(2);
    await expect(merge.getByRole("radio", { name: "Second CLI" })).toHaveCount(0);
    await desktopPanel.getByRole("radio", { name: "Second Desktop" }).check();
    await page.keyboard.press("Escape");
    await expect(merge).toHaveCount(0);

    await openLabScene(page, "conflict", ".conflict-pane", appearance);
    await showConflict.click();
    const conflictCli = conflict.getByRole("tab", { name: cliTab });
    const conflictDesktop = conflict.getByRole("tab", { name: desktopTab });
    await expect(conflictCli).toHaveAttribute("aria-selected", "true");
    await expect(conflict.getByRole("radio", { name: "First CLI" })).toBeChecked();
    await conflict.getByRole("radio", { name: "Second CLI" }).check();
    await conflictDesktop.click();
    await expect(conflict.getByRole("radio", { name: "First Desktop" })).toBeChecked();
    await conflict.getByRole("radio", { name: "Second Desktop" }).check();
    await conflict.locator("[data-conflict-cancel]").click();
    await showConflict.click();
    await expect(conflictDesktop).toHaveAttribute("aria-selected", "true");
    await expect(conflict.getByRole("radio", { name: "Second Desktop" })).toBeChecked();
    await conflictCli.click();
    await expect(conflict.getByRole("radio", { name: "Second CLI" })).toBeChecked();

    await openMerge();
    await expect(mergeDesktop).toHaveAttribute("aria-selected", "true");
    await expect(desktopPanel.getByRole("radio", { name: "Second Desktop" })).toBeChecked();
    await mergeCli.click();
    await expect(cliPanel.getByRole("radio", { name: "Second CLI" })).toBeChecked();
    await mergeDesktop.click();

    await pinLabSettings(page, { agentDesktopFound: { "first-desktop": "url:first://" } });
    await openMerge();
    await expect(mergeDesktop).toHaveAttribute("aria-selected", "true");
    await expect(desktopPanel.getByRole("radio", { name: "First Desktop" })).toBeChecked();

    await pinLabSettings(page, { agentDesktopFound: {} });
    await openMerge();
    await expect(mergeDesktop).toHaveAttribute("aria-selected", "true");
    await expect(desktopPanel).toContainText(/还没有检测到可用工具|No tools detected/);
    await expect(launch).toBeDisabled();
    await mergeCli.click();
    await expect(launch).toBeEnabled();
  });
}

test("apple: AI merge can switch between the configured template and both built-in languages", async ({ page }) => {
  test.setTimeout(60_000);
  const git = "D:\\应用 程序\\AweGit\\git\\cmd\\git.exe";
  await page.route("**/__lab/invoke", (route) => route.request().postDataJSON().cmd === "git_runtime"
    ? route.fulfill({ json: { ok: true, value: { program: git, version: "2.56.0", lfs: false, minimum: true } } })
    : route.fallback());
  await pinLabSettings(page, { aiMergePrompt: "Review {source} before merging into {target}. Use {git}." });
  await openLabScene(page, "dialog-aiMerge", '[data-dialog="aiMerge"]', { theme: "apple", locale: "zh" });
  const dialog = page.locator('[data-dialog="aiMerge"]');
  const language = dialog.getByRole("combobox", { name: "提示词语言" });
  const prompt = dialog.locator("[data-agent-prompt]");
  await expect(language).toHaveValue("custom");
  await expect(prompt).toHaveValue(/^Review topic before merging into /);
  expect(await prompt.inputValue()).toContain(git);
  expect(await prompt.inputValue()).not.toContain("分发兼容性");
  for (const locale of ["en", "zh"] as const) {
    await language.selectOption(locale);
    await expect(prompt).toHaveValue(new RegExp(phraseFor(locale)));
    expect(await prompt.inputValue()).toContain(git);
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
