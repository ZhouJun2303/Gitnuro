import { expect, test, type Locator, type Page } from "@playwright/test";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { openLabScene, pinLabSettings } from "./helpers";

const themes = [
  { theme: "apple", locale: "zh" },
  { theme: "light", locale: "zh" },
  { theme: "dark", locale: "en" },
] as const;

function hold() {
  let release!: () => void;
  const wait = new Promise<void>((resolve) => { release = resolve; });
  return { wait, release };
}

async function observe(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(() => {
    const tasks: number[] = [];
    Object.assign(window, { aiLongTasks: tasks });
    Object.defineProperty(navigator, "clipboard", { value: {
      writeText: async (text: string) => { Object.assign(window, { copiedPrompt: text }); },
    } });
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) tasks.push(entry.duration);
    }).observe({ type: "longtask", buffered: true });
  });
  return errors;
}

function copiedPrompt(page: Page) {
  return page.evaluate(() => (window as Window & { copiedPrompt?: string }).copiedPrompt ?? "");
}

async function fullyClickable(locator: Locator) {
  await expect.poll(() => locator.evaluate((node) => {
    const { left, top, right, bottom, width, height } = node.getBoundingClientRect();
    const hit = document.elementFromPoint(left + width / 2, top + height / 2);
    return left >= 0 && top >= 0 && right <= innerWidth && bottom <= innerHeight && node.contains(hit);
  })).toBe(true);
}

async function record(page: Page, theme: string, surface: string, details: Record<string, number>) {
  const directory = ".lab/ui-audit/" + (process.env.AWEGIT_UI_AUDIT_RUN || "current") + "/ai-volume";
  mkdirSync(directory, { recursive: true });
  const path = directory + "/" + theme + "-" + surface;
  await page.screenshot({ path: path + ".png" });
  const pageMetrics = await page.evaluate(() => ({
    nodes: document.querySelectorAll(".dialog *").length,
    longTasks: (window as Window & { aiLongTasks?: number[] }).aiLongTasks ?? [],
  }));
  writeFileSync(path + ".json", JSON.stringify({ ...details, ...pageMetrics }, null, 2));
}

test.use({ viewport: { width: 960, height: 640 } });

for (const appearance of themes) {
  test(appearance.theme + ": AI merge handles 12,000 refs and holds launch for the full prompt", async ({ page }) => {
    test.setTimeout(120_000);
    const errors = await observe(page);
    const tools = Array.from({ length: 120 }, (_, i) => ({
      id: "volume-cli-" + i, name: "Terminal CLI " + i + " " + "LongName".repeat(18), path: "fixture-cli",
    }));
    await pinLabSettings(page, {
      ...appearance, terminalClis: tools, fakeIgnore: true,
      terminalCliFound: Object.fromEntries(tools.map((cli) => [cli.id, "C:/lab/fixture-cli.exe"])),
    });
    const ruleGate = hold();
    let ruleCalls = 0;
    let received = "";
    let launchCalls = 0;
    let desktopFile = "";
    const extraRules = Array.from({ length: 14_000 }, (_, i) => `local/audit-cache-${i}/keep-the-local-test-outputs/**`).join("\n");
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "fakeignore_prompt") {
        ruleCalls++;
        if (ruleCalls === 1) await ruleGate.wait;
        const response = await route.fetch();
        const data = await response.json();
        expect(data.ok).toBe(true);
        return route.fulfill({ json: { ok: true, value: data.value + "\n" + extraRules } });
      }
      if (cmd === "open_agent_desktop") {
        const response = await route.fetch();
        desktopFile = (await response.json()).value?.promptFile ?? "";
        return route.fulfill({ response });
      }
      if (cmd !== "open_terminal") return route.fallback();
      launchCalls++;
      received = args.prompt;
      return route.fulfill({ json: launchCalls === 1
        ? { ok: false, error: "fixture launch error" }
        : { ok: true, value: null } });
    });

    const dialog = page.locator('[data-dialog="aiMerge"]');
    const launch = dialog.locator("[data-ai-merge-launch]");
    try {
      await openLabScene(page, "ai-merge-many", '[data-dialog="aiMerge"]', appearance);
      await expect.poll(() => ruleCalls).toBe(1);
      await expect(launch).toBeDisabled();
      await fullyClickable(dialog.locator(".dialog-close"));
      const language = dialog.getByRole("combobox", { name: /提示词语言|Prompt language/ });
      const promptLocale = appearance.locale === "zh" ? "en" : "zh";
      await language.selectOption(promptLocale);
      await expect(launch).toBeEnabled();
      ruleGate.release();
      const source = dialog.locator("[data-ai-merge-source]");
      const target = dialog.locator("[data-ai-merge-target]");
      const prompt = dialog.locator("[data-agent-prompt]");
      await expect(source).toHaveValue("topic");
      await expect(target).toHaveValue("main");
      await source.click();
      const list = dialog.getByRole("listbox");
      await expect(list.getByRole("option").first()).toHaveAttribute("aria-setsize", "12002");
      expect(await list.getByRole("option").count()).toBeLessThanOrEqual(48);
      await list.evaluate((node) => { node.scrollTop = node.scrollHeight; });
      await expect(list.getByRole("option", { name: "origin/review/branch-5999", exact: true })).toBeVisible();
      await source.fill("origin/review/branch-5999");
      await source.press("ArrowDown");
      await source.press("Enter");
      await expect(source).toHaveValue("origin/review/branch-5999");
      await expect(prompt).toHaveValue(/origin\/review\/branch-5999/);
      await target.fill("review/branch-5998");
      await list.getByRole("option", { name: "review/branch-5998", exact: true }).click();
      await expect(target).toHaveValue("review/branch-5998");
      const pages = dialog.locator("[data-agent-prompt-page]");
      const copy = dialog.locator("[data-agent-prompt-copy]");
      const count = await pages.locator("option").count();
      expect(count).toBeGreaterThan(50);
      await copy.click();
      const complete = await copiedPrompt(page);
      expect(complete).toContain(promptLocale === "en" ? "Content conflicts" : "内容冲突");
      expect(complete).toContain(promptLocale === "en" ? "Local-only files (.fakeignore)" : "本地测试文件（.fakeignore）");
      expect(complete).toContain("local/generated-fixture-1999");
      expect(complete).toContain("local/audit-cache-13999");
      expect(complete.length).toBeGreaterThan(800_000);
      await dialog.locator('[data-agent-id="volume-cli-119"]').check();
      const first = await prompt.inputValue();
      expect(first.length).toBeLessThanOrEqual(12_000);
      expect(complete.startsWith(first)).toBe(true);
      await prompt.press("ControlOrMeta+Home");
      const firstEdit = "Review these notes.\n";
      await page.keyboard.insertText(firstEdit);
      await pages.selectOption(String(count - 1));
      const last = await prompt.inputValue();
      expect(complete.endsWith(last)).toBe(true);
      await prompt.press("ControlOrMeta+End");
      const lastEdit = "\nVerify this edited instruction.\n";
      await page.keyboard.insertText(lastEdit);
      const edited = firstEdit + complete + lastEdit;
      await copy.click();
      expect(await copiedPrompt(page)).toBe(edited);
      await fullyClickable(prompt);
      await fullyClickable(launch);
      await record(page, appearance.theme, "merge", { refs: 12_002, promptLength: complete.length, agents: tools.length, pages: count });
      const longestTask = await page.evaluate(() => Math.max(0, ...((window as Window & { aiLongTasks?: number[] }).aiLongTasks ?? [])));
      expect(longestTask).toBeLessThan(350);
      await launch.click();
      await expect(dialog.getByRole("alert")).toHaveText("fixture launch error");
      await expect(prompt).toHaveValue(last + lastEdit);
      await pages.selectOption("0");
      await expect(prompt).toHaveValue(firstEdit + first);
      await dialog.getByRole("tab", { name: /Agent 桌面|Agent desktops/ }).click();
      await expect(dialog.getByRole("radio", { checked: true })).toBeVisible();
      await launch.click();
      await expect.poll(() => desktopFile).toMatch(/\.md$/);
      await expect(dialog.locator("[data-ai-merge-prompt-file]")).toHaveText(desktopFile);
      await expect.poll(() => copiedPrompt(page)).toBe(desktopFile);
      expect(readFileSync(desktopFile, "utf8")).toBe(edited);
      await prompt.press("ControlOrMeta+End");
      await page.keyboard.insertText(" ");
      await expect(dialog.locator("[data-ai-merge-prompt-file]")).toHaveCount(0);
      await prompt.press("Backspace");
      await dialog.getByRole("tab", { name: /终端 CLI|Terminal CLIs/ }).click();
      await expect(dialog.locator('[data-agent-id="volume-cli-119"]')).toBeChecked();
      await launch.click();
      await expect(dialog).toHaveCount(0);
      expect(launchCalls).toBe(2);
      expect(received).toBe(edited);
      expect(errors).toEqual([]);
    } finally { ruleGate.release(); }
  });

  test(appearance.theme + ": AI resolve reviews and hands off 4,000 mixed conflicts", async ({ page }) => {
    test.setTimeout(150_000);
    const errors = await observe(page);
    const gate = hold();
    let requests = 0;
    let planMs = 0;
    let planTasks = 0;
    let planPrompt = "";
    let brief = "";
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd } = route.request().postDataJSON();
      if (cmd === "conflict_agent_plan") {
        requests++;
        await gate.wait;
        const started = performance.now();
        const response = await route.fetch();
        const result = await response.json();
        planMs = performance.now() - started;
        planTasks = result.value?.tasks.length ?? 0;
        planPrompt = result.value?.prompt ?? "";
        return route.fulfill({ response });
      }
      if (cmd === "launch_conflict_agent") {
        const response = await route.fetch();
        brief = (await response.json()).value?.briefPath ?? "";
        return route.fulfill({ response });
      }
      return route.fallback();
    });
    const dialog = page.locator('[data-dialog="conflictAgent"]');
    const prompt = dialog.locator("[data-agent-prompt]");
    const confirm = dialog.locator("[data-conflict-confirm]");
    try {
      await openLabScene(page, "ai-conflict-many", '[data-dialog="conflictAgent"]', appearance);
      await expect.poll(() => requests).toBe(1);
      await dialog.locator("[data-conflict-accept]").check();
      await prompt.fill("Early draft");
      await expect(confirm).toBeDisabled();
      await page.keyboard.press("Escape");
      await expect(dialog).toHaveCount(0);
      gate.release();

      await openLabScene(page, "ai-conflict-many", '[data-dialog="conflictAgent"]', appearance);
      const list = dialog.getByRole("list");
      const rows = list.locator("[data-conflict-task]");
      await expect(rows.first()).toBeVisible();
      expect(planTasks).toBe(4_000);
      expect(await rows.count()).toBeLessThanOrEqual(72);
      await list.evaluate((node) => { node.scrollTop = node.scrollHeight; });
      const finalRow = rows.filter({ hasText: /last\.txt/ });
      await expect(finalRow).toHaveAttribute("aria-posinset", "4000");
      await expect(finalRow.locator("[title]")).toHaveAttribute("title", /last\.txt$/);
      const text = planPrompt;
      const promptBytes = Buffer.byteLength(text, "utf8");
      expect(promptBytes).toBeGreaterThan(500_000);
      expect(text).toContain("tasks/data.bin");
      expect(text).toContain("tasks/modified-here.txt");
      expect(text).toContain("last.txt");
      const pages = dialog.locator("[data-agent-prompt-page]");
      const count = await pages.locator("option").count();
      expect(count).toBeGreaterThan(20);
      const firstPage = await prompt.inputValue();
      expect(firstPage.length).toBeLessThanOrEqual(12_000);
      expect(text.startsWith(firstPage)).toBe(true);
      await prompt.press("ControlOrMeta+Home");
      const firstEdit = "Retain these review notes.\n";
      await page.keyboard.insertText(firstEdit);
      await pages.selectOption(String(count - 1));
      const lastPage = await prompt.inputValue();
      expect(text.endsWith(lastPage)).toBe(true);
      await prompt.press("ControlOrMeta+End");
      const lastEdit = "\nPreserve the reviewed text.\n";
      await page.keyboard.insertText(lastEdit);
      expect(await prompt.inputValue()).toBe(lastPage + lastEdit);
      await pages.selectOption("0");
      expect(await prompt.inputValue()).toBe(firstEdit + firstPage);
      const reviewed = firstEdit + text + lastEdit;
      await dialog.locator("[data-agent-prompt-copy]").click();
      expect(await copiedPrompt(page)).toBe(reviewed);
      await prompt.scrollIntoViewIfNeeded();
      await fullyClickable(prompt);
      await fullyClickable(dialog.locator("[data-conflict-cancel]"));
      await record(page, appearance.theme, "conflict", { tasks: planTasks, promptBytes, planMs, mounted: await rows.count() });
      const longestTask = await page.evaluate(() => Math.max(0, ...((window as Window & { aiLongTasks?: number[] }).aiLongTasks ?? [])));
      expect(longestTask).toBeLessThan(350);
      await expect(confirm).toBeDisabled();
      await dialog.locator("[data-conflict-accept]").check();
      await dialog.getByRole("tab", { name: /Agent 桌面|Agent desktops/ }).click();
      await expect(dialog.getByRole("radio", { checked: true })).toBeVisible();
      await confirm.click();
      await expect(dialog.locator(".conflict-agent-launched")).toBeVisible();
      expect(readFileSync(brief, "utf8")).toBe(reviewed);
      await expect.poll(() => copiedPrompt(page)).toBe(brief);
      await dialog.locator("[data-agent-copy-file]").click();
      expect(await copiedPrompt(page)).toBe(brief);
      await expect(confirm).toBeDisabled();
      expect(errors).toEqual([]);
    } finally { gate.release(); }
  });
}
