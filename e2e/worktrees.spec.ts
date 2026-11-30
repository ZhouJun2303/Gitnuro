import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test, type APIRequestContext, type Page } from "@playwright/test";
import type { TerminalCli } from "../src/lib/status";
import { openLabScene, pinLabSettings } from "./helpers";

const main = resolve(".lab/repos/worktree");
const checkouts = resolve(".lab/repos/worktree-checkouts");
const git = (path: string, ...args: string[]) => execFileSync("git", args, {
  cwd: path, encoding: "utf8",
  env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: resolve(".lab/gitconfig") },
}).trim();
const row = (page: Page, name: string) => page.locator(`[data-worktree-path$="/${name}"]`);
const dialog = (page: Page) => page.locator('[data-dialog="worktree"]');
const button = (page: Page, name: string) => dialog(page).getByRole("button", { name, exact: true });

async function worktreeAction(page: Page, name: string, action: string) {
  await row(page, name).click({ button: "right" });
  await page.getByRole("menuitem", { name: action, exact: true }).click();
}

function tabCount(page: Page, suffix: string) {
  return page.locator(".tab[data-repo]").evaluateAll((tabs, name) => tabs.filter((tab) =>
    tab.getAttribute("data-repo")?.replaceAll("\\", "/").replace(/\/+$/, "").endsWith("/" + name),
  ).length, suffix);
}

async function restoreWorktree(request: APIRequestContext, name: string) {
  // A background Git read from the previous page can briefly hold a Windows directory handle.
  await expect.poll(async () => {
    const response = await request.post("/__lab/invoke", {
      data: { cmd: "lab_restore", args: { name } },
    });
    return response.json();
  }).toMatchObject({ ok: true });
}

test.beforeEach(async ({ request }) => restoreWorktree(request, "worktree"));

for (const theme of ["apple", "light", "dark"] as const) {
  test(`worktree sidebar shows file status for each checkout (${theme})`, async ({ page }) => {
    test.setTimeout(90_000);
    const locale = theme === "dark" ? "en" : "zh";
    const clean = locale === "zh" ? "干净" : "Clean";
    const status = (name: string) => row(page, name).locator("[data-worktree-status]");
    const fileState = (name: string, state: string) => row(page, name).locator(`[data-worktree-file-state="${state}"]`);
    const scanned: string[] = [];
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "worktree_statuses") scanned.push(...args.targets);
      await route.fallback();
    });
    await openLabScene(page, "worktree-tabs", '[data-worktree-path$="/detached"]', { theme, locale });
    await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
    await expect(status("worktree")).toHaveText(clean);
    await expect(fileState("topic", "modified")).toBeVisible();
    await expect(fileState("topic", "untracked")).toBeVisible();
    await expect(status("detached")).toHaveText(clean);
    await expect(status("missing")).toHaveCount(0);
    await expect(fileState("missing", "missing")).toBeVisible();
    expect(scanned.every((path) => /\/(detached|topic)$/.test(path))).toBe(true);

    const referencedCheckout = resolve(checkouts, "detached");
    const loose = resolve(referencedCheckout, "new.txt");
    writeFileSync(loose, "untracked change\n");
    await expect(fileState("detached", "untracked")).toBeVisible();
    git(referencedCheckout, "add", "new.txt");
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(fileState("detached", "staged")).toBeVisible();
    await expect(fileState("detached", "untracked")).toHaveCount(0);
    git(referencedCheckout, "reset", "HEAD", "--", "new.txt");
    unlinkSync(loose);
    writeFileSync(resolve(referencedCheckout, "ignored.txt"), "ignored by Git\n");
    await expect(status("detached")).toHaveText(clean, { timeout: 20_000 });
  });

  test(`worktree sidebar shows and refreshes integration status (${theme})`, async ({ page, request }) => {
    test.setTimeout(90_000);
    await restoreWorktree(request, "worktree-status");
    const repo = resolve(".lab/repos/worktree-status");
    const locale = theme === "dark" ? "en" : "zh";
    const history = (name: string, state: string) => row(page, name).locator(`[data-worktree-integration="${state}"]`);
    let release!: () => void;
    const gate = new Promise<void>((done) => { release = done; });
    const calls: { base: string; heads: string[] }[] = [];
    await page.setViewportSize({ width: 1440, height: 1000 });
    await pinLabSettings(page, { theme, locale, fetchAutomatically: false, statusInterval: 0 });
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "worktree_integrations") {
        calls.push(args);
        await gate;
      }
      await route.fallback();
    });
    try {
      await page.goto(`/?scene=worktree-status&theme=${theme}&locale=${locale}`, { waitUntil: "domcontentloaded" });
      await expect(history("detached", "loading")).toBeVisible();
      await expect(row(page, "detached").locator('[data-worktree-status="clean"]')).toBeVisible();
      await expect(history("aligned/checkout", "same")).toBeVisible();
      await expect(row(page, "aligned/checkout").locator(".worktree-title .name")).toHaveText("aligned/checkout");
      await expect(row(page, "integrated/checkout").locator(".worktree-title .name")).toHaveText("integrated/checkout");
      await row(page, "detached").click();
      await expect(row(page, "detached").locator("..")).toHaveClass(/\bselected\b/);
      release();

      await expect(history("picked", "cherryPicked")).toHaveText(locale === "zh" ? "已全部拣选" : "All picked");
      await expect(history("integrated/checkout", "merged")).toBeVisible();
      await expect(history("detached", "pending")).toHaveText(locale === "zh" ? "待纳入 1" : "1 pending");
      await expect(row(page, "topic").locator('[data-worktree-file-state="untracked"]')).toBeVisible();
      await page.locator(".sidebar").screenshot({ path: `.lab/worktree-status/${theme}.png` });
      const firstBase = git(repo, "rev-parse", "HEAD");
      const detached = resolve(".lab/repos/worktree-status-checkouts/detached");
      const firstTip = git(detached, "rev-parse", "HEAD");
      writeFileSync(resolve(detached, "extra.txt"), "not picked yet\n");
      git(detached, "add", "extra.txt");
      git(detached, "commit", "-m", "test: extra worktree commit");
      git(repo, "cherry-pick", firstTip);
      await page.keyboard.press("F5");
      await expect(history("detached", "partial")).toBeVisible();
      const secondBase = git(repo, "rev-parse", "HEAD");
      await page.keyboard.press("F5");
      await expect(history("detached", "partial")).toBeVisible();
      const tip = git(detached, "rev-parse", "HEAD");
      await worktreeAction(page, "detached", locale === "zh" ? "合并到 main" : "Merge into main");
      await expect(history("detached", "merged")).toBeVisible();
      expect(calls.filter(({ base, heads }) => base === firstBase && heads.includes(firstTip))).toHaveLength(1);
      expect(calls.filter(({ base, heads }) => base === secondBase && heads.includes(tip))).toHaveLength(1);
    } finally {
      release();
    }
  });

  test(`one-click worktree merge reuses tabs (${theme})`, async ({ page }) => {
    test.setTimeout(90_000);
    await openLabScene(page, "worktree-tabs", '[data-worktree-path$="/detached"]', { theme, locale: "zh" });
    const detached = resolve(checkouts, "detached");
    const tip = git(detached, "rev-parse", "HEAD");
    const base = git(main, "rev-parse", "HEAD");
    const action = "合并到 main";
    await worktreeAction(page, "topic", action);
    await expect(page.locator('.identity-floor[data-layer="error"]')).toContainText("请先提交源工作树的改动");
    expect(git(main, "rev-parse", "HEAD")).toBe(base);

    // The registry and status responses may spell the same checkout path differently.
    let openReads = 0;
    await page.route("**/__lab/invoke", async (route) => {
      const body = route.request().postDataJSON();
      if (body.cmd !== "workspace_status" || !body.args?.path?.replaceAll("\\", "/").endsWith("/detached")) return route.fallback();
      const response = await route.fetch();
      const payload = await response.json();
      if (payload.ok) {
        openReads += 1;
        payload.value.path = detached + "/";
      }
      await route.fulfill({ response, json: payload });
    });
    await row(page, "detached").dblclick();
    await expect(row(page, "detached")).toHaveAttribute("aria-current", "true");
    await expect.poll(() => openReads).toBeGreaterThan(0);
    await expect.poll(() => tabCount(page, "detached")).toBe(1);

    await worktreeAction(page, "detached", action);
    await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
    await expect.poll(() => git(main, "rev-parse", "HEAD")).not.toBe(base);
    expect(git(main, "show", "HEAD:detached.txt")).toBe("detached history");
    expect(git(detached, "rev-parse", "HEAD")).toBe(tip);
    await expect.poll(() => tabCount(page, "worktree")).toBe(1);

    await expect(row(page, "detached").locator(".reference-pending")).toHaveCount(0);
    await worktreeAction(page, "detached", "打开工作树");
    await expect(row(page, "detached")).toHaveAttribute("aria-current", "true");
    await expect.poll(() => tabCount(page, "detached")).toBe(1);
    await page.getByRole("button", { name: "关闭 detached", exact: true }).click();
    await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
    await expect.poll(() => tabCount(page, "detached")).toBe(0);
    await worktreeAction(page, "detached", "打开工作树");
    await expect(row(page, "detached")).toHaveAttribute("aria-current", "true");
    await expect.poll(() => tabCount(page, "detached")).toBe(1);
  });

  test(`worktree tab badges (${theme})`, async ({ page }) => {
    const locale = theme === "dark" ? "en" : "zh";
    const badge = locale === "zh" ? "工作树" : "Worktree";
    await openLabScene(page, "worktree-tabs", ".tab-worktree", { theme, locale });
    const mainTab = page.locator('.tab[data-repo$="worktree"]');
    const topicTab = page.locator('.tab[data-repo$="/topic"]');
    const detachedTab = page.locator('.tab[data-repo$="/detached"]');

    await expect(mainTab).toHaveClass(/\bactive\b/);
    await expect(mainTab.locator(".tab-worktree")).toHaveCount(0);
    await expect(topicTab.locator(".tab-worktree-full")).toHaveText(badge);
    await expect(topicTab.locator(".tab-worktree-full")).toBeVisible();
    await expect(detachedTab.getByRole("img", { name: badge, exact: true })).toBeVisible();

    await topicTab.locator(".file-select").click();
    await expect(topicTab).toHaveClass(/\bactive\b/);
    await expect(topicTab.locator(".tab-worktree-full")).toBeVisible();
    await expect(detachedTab.locator(".tab-worktree-full")).toBeVisible();

    await page.setViewportSize({ width: 360, height: 800 });
    await expect(topicTab.locator(".tab-worktree-short")).toBeVisible();
    await expect(topicTab.getByRole("img", { name: badge, exact: true })).toBeVisible();
    await expect(topicTab.locator(".tab-name")).toBeVisible();
  });

  test(`worktree creation, branch switching and removal (${theme})`, async ({ page }) => {
    test.setTimeout(90_000);
    await openLabScene(page, "worktree", '[data-worktree-path$="/topic"]', { theme, locale: "zh" });
    await page.locator(".sidebar").getByRole("button", { name: "新增工作树", exact: true }).click();
    const branch = await dialog(page).getByLabel("分支", { exact: true }).inputValue();
    expect(branch).toMatch(/^wt-/);
    await dialog(page).getByLabel("工作树目录", { exact: true }).fill("../worktree-checkouts/created");
    await button(page, "创建").click();
    await expect(row(page, "created")).toHaveAttribute("aria-current", "true");
    await expect(page.locator('.tab[data-repo$="created"] .tab-worktree')).toBeVisible();
    expect(git(resolve(checkouts, "created"), "branch", "--show-current")).toBe(branch);

    await worktreeAction(page, "created", "删除工作树");
    const deleteBranch = dialog(page).getByRole("checkbox", { name: `同时删除本地分支「${branch}」`, exact: true });
    await expect(deleteBranch).toBeChecked();
    await deleteBranch.uncheck();
    await button(page, "删除工作树").click();
    await expect.poll(() => existsSync(resolve(checkouts, "created"))).toBe(false);
    await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
    await expect(row(page, "created")).toHaveCount(0);
    await expect(page.locator('.tab[data-repo$="created"]')).toHaveCount(0);
    expect(git(main, "show-ref", "--verify", `refs/heads/${branch}`)).toContain(`refs/heads/${branch}`);

    const topicBranch = page.locator('.sidebar .file-select[title^="topic"]');
    await topicBranch.click({ button: "right" });
    await page.getByRole("menuitem", { name: "打开工作树", exact: true }).click();
    await expect(row(page, "topic")).toHaveAttribute("aria-current", "true");
    await expect(page.locator(".unstaged-pane")).toContainText("local.txt");

    await row(page, "worktree").dblclick();
    await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
    const remotes = page.locator('[data-section="remotes"] .file-select');
    if (await remotes.getAttribute("aria-expanded") === "false") await remotes.click();
    const origin = page.locator(".sidebar").getByRole("button", { name: "origin", exact: true });
    if (await origin.getAttribute("aria-expanded") === "false") await origin.click();
    await page.locator('.sidebar .file-select[title="origin/topic"]').click({ button: "right" });
    await page.getByRole("menuitem", { name: "打开工作树", exact: true }).click();
    await expect(row(page, "topic")).toHaveAttribute("aria-current", "true");
    expect(git(main, "branch", "--show-current")).toBe("main");
  });

  test(`worktree branch deletion is checked by default (${theme})`, async ({ page }) => {
    const locale = theme === "dark" ? "en" : "zh";
    await openLabScene(page, "worktree-remove-branch", "[data-delete-worktree-branch]", { theme, locale });
    const label = locale === "zh" ? "同时删除本地分支「missing」" : "Also delete local branch “missing”";
    const confirm = locale === "zh" ? "删除工作树和分支" : "Remove Worktree and Branch";
    const checkbox = dialog(page).getByRole("checkbox", { name: label, exact: true });
    await expect(checkbox).toBeVisible();
    await expect(checkbox).toBeChecked();
    await button(page, confirm).click();
    await expect(row(page, "missing")).toHaveCount(0);
    await expect.poll(() => git(main, "for-each-ref", "--format=%(refname)", "refs/heads/missing")).toBe("");
  });

  test(`worktree history and detached commit protection (${theme})`, async ({ page }) => {
    test.setTimeout(90_000);
    await openLabScene(page, "worktree", '[data-worktree-path$="/detached"]', { theme, locale: "zh" });
    await worktreeAction(page, "detached", "查看工作树提交");
    await expect(page.locator(".commit-row").filter({ hasText: "worktree detached commit" })).toBeVisible();
    await expect(page.locator(".commit-row").filter({ hasText: "worktree main commit" })).toHaveCount(0);
    await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
    const history = page.locator(".worktree-history-bar");
    await history.getByRole("button", { name: "比较", exact: true }).click();
    await expect(history).toContainText("领先 1 · 落后 1");
    await expect(page.locator(".commit-row")).toHaveCount(1);
    await history.getByRole("button", { name: "比较文件", exact: true }).click();
    await expect(page.locator(".detail")).toContainText("detached.txt");
    await history.getByRole("button", { name: "清除过滤", exact: true }).click();
    await expect(page.locator(".commit-row").filter({ hasText: "worktree detached commit" })).toBeVisible();
    await expect(page.locator(".commit-row").filter({ hasText: "worktree main commit" })).toBeVisible();

    await worktreeAction(page, "detached", "删除工作树");
    await expect(button(page, "保存为分支")).toBeVisible();
    await expect(dialog(page).locator("[data-delete-worktree-branch]")).toHaveCount(0);
    await expect(button(page, "删除工作树")).toBeDisabled();
    const saved = "saved-detached";
    await dialog(page).getByLabel("分支", { exact: true }).fill(saved);
    const tip = git(resolve(checkouts, "detached"), "rev-parse", "HEAD");
    await button(page, "保存为分支").click();
    await expect(button(page, "删除工作树")).toBeEnabled();
    await button(page, "删除工作树").click();
    await expect(row(page, "detached")).toHaveCount(0);
    expect(git(main, "rev-parse", saved)).toBe(tip);
  });
}

test("worktree sidebar reads the viewport and reuses comparisons while scrolling", async ({ page }) => {
  const scanned = new Set<string>();
  const compared: string[] = [];
  let detachedHead = "";
  await page.route("**/__lab/invoke", async (route) => {
    const { cmd, args } = route.request().postDataJSON();
    if (cmd === "repository_refs") {
      const response = await route.fetch();
      const payload = await response.json();
      const rows = payload.value?.worktrees ?? [];
      const checkout = rows.find((row: { detached: boolean }) => row.detached);
      if (checkout) {
        detachedHead = checkout.head;
        for (let index = 0; index < 80; index++) rows.push({ ...checkout, path: `${checkout.path}/offscreen-${index}` });
      }
      return route.fulfill({ response, json: payload });
    }
    if (cmd === "worktree_statuses") {
      for (const target of args.targets) scanned.add(target);
      if (args.targets.every((path: string) => path.includes("/offscreen-"))) {
        return route.fulfill({ json: { ok: true, value: {} } });
      }
    }
    if (cmd === "worktree_integrations") compared.push(...args.heads);
    return route.fallback();
  });
  await openLabScene(page, "worktree", "[data-worktree-integration='pending']", { theme: "apple" });
  await expect(row(page, "detached").locator("[data-worktree-integration='pending']")).toBeVisible();
  expect([...scanned]).toEqual(expect.not.arrayContaining([expect.stringMatching(/\/offscreen-79$/)]));
  await page.locator(".side-scroll").evaluate((element) => { element.scrollTop = element.scrollHeight; });
  await expect(row(page, "offscreen-79").locator("[data-worktree-file-state='unavailable']")).toBeVisible();
  expect([...scanned].some((path) => path.endsWith("/offscreen-79"))).toBe(true);
  expect([...scanned].some((path) => path.endsWith("/offscreen-40"))).toBe(false);
  expect(compared.filter((head) => head === detachedHead)).toHaveLength(1);
});

for (const theme of ["apple", "light", "dark"] as const) {
  test(`worktree terminal menu launches in the selected checkout (${theme})`, async ({ page }) => {
    const locale = theme === "dark" ? "en" : "zh";
    const openTerminal = locale === "zh" ? "打开终端" : "Open terminal";
    const cli = { id: "codex", name: "Codex CLI", path: "codex" };
    const disabled = { id: "grok", name: "Grok CLI", path: "grok", disabled: true };
    await pinLabSettings(page, {
      terminalClis: [cli, disabled, { id: "claude", name: "Claude CLI", path: "claude" }],
      terminalCliFound: { codex: "C:/lab/codex.cmd", grok: "C:/lab/grok.cmd" },
    });
    const launches: { path: string; cli?: TerminalCli }[] = [];
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd !== "open_terminal") return route.fallback();
      launches.push({ path: args.path, cli: args.cli });
      return route.fulfill({ json: { ok: true, value: null } });
    });

    const menu = page.locator('[data-layer="menu"]');
    const terminal = menu.getByRole("menuitem", { name: /^(终端|Terminal)( ›)?$/ });
    const submenu = page.locator('[data-layer="submenu"]');
    await openLabScene(page, "worktree", '[data-worktree-path$="/detached"]', { theme, locale });
    await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
    const detached = row(page, "detached");
    const path = await detached.getAttribute("data-worktree-path");

    await detached.click({ button: "right" });
    await terminal.hover();
    await expect(submenu.getByRole("menuitem")).toHaveText([openTerminal, cli.name]);
    await submenu.getByRole("menuitem", { name: cli.name }).click();
    await expect.poll(() => launches).toEqual([{ path, cli }]);

    await row(page, "missing").click({ button: "right" });
    await expect(terminal).toBeDisabled();
    await expect(submenu).toHaveCount(0);

    await openLabScene(page, "worktree-manage", ".checkout-list-row.active", { theme, locale });
    await dialog(page).locator('.checkout-list-row[title$="/detached"]').click({ button: "right" });
    await terminal.press("ArrowRight");
    await expect(submenu.getByRole("menuitem")).toHaveText([openTerminal, cli.name]);
    await submenu.getByRole("menuitem", { name: openTerminal }).click();
    await expect.poll(() => launches).toEqual([{ path, cli }, { path, cli: undefined }]);
  });

  test(`worktree dialog context menu stays above the dialog (${theme})`, async ({ page }) => {
    await openLabScene(page, "worktree-manage", ".checkout-list-row.active", { theme, locale: "zh" });
    await dialog(page).locator(".checkout-list-row").filter({ hasText: "游离 HEAD" }).click({ button: "right" });
    await page.getByRole("menuitem", { name: "管理工作树", exact: true }).click();
    await expect(dialog(page).locator(".checkout-list-row.active")).toContainText("游离 HEAD");
  });
}

test("worktree unlock, stale removal review, move, repair and prune", async ({ page }) => {
  test.setTimeout(90_000);
  await openLabScene(page, "worktree-manage", ".checkout-list-row.active", { theme: "dark", locale: "zh" });
  await expect(dialog(page)).toContainText("external disk");
  await button(page, "打开工作树").click();
  await expect(row(page, "topic")).toHaveAttribute("aria-current", "true");
  await row(page, "worktree").dblclick();
  await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
  await worktreeAction(page, "topic", "管理工作树");
  await expect(button(page, "删除工作树")).toBeDisabled();
  await button(page, "解锁工作树").click();
  await button(page, "删除工作树").click();
  await expect(dialog(page).getByText("ignored.txt", { exact: true })).toBeVisible();
  const force = dialog(page).getByRole("checkbox", { name: "强制删除并丢弃本地内容" });
  await force.check();
  writeFileSync(resolve(checkouts, "topic/ignored.txt"), "changed since preview\n");
  await button(page, "强制删除工作树和分支").click();
  await expect(dialog(page).getByRole("alert")).toContainText("请刷新并核对工作树状态后删除");
  await expect(force).not.toBeChecked();
  expect(existsSync(resolve(checkouts, "topic/ignored.txt"))).toBe(true);
  expect(git(main, "show-ref", "--verify", "refs/heads/topic")).toContain("refs/heads/topic");

  await button(page, "取消").click();
  await button(page, "移动工作树").click();
  const parent = resolve(checkouts, "new-parent");
  mkdirSync(parent);
  await dialog(page).getByLabel("工作树目录", { exact: true }).fill(parent);
  await button(page, "移动工作树").click();
  await expect(page.locator('[data-worktree-path$="/new-parent/topic"]')).toBeVisible();
  await expect.poll(async () => (await page.locator(".tab[data-repo]").evaluateAll((tabs) =>
    tabs.map((tab) => tab.getAttribute("data-repo")?.replaceAll("\\", "/"))))
    .find((path) => path?.endsWith("/topic"))).toContain("/new-parent/topic");
  expect(existsSync(resolve(parent, "topic/local.txt"))).toBe(true);

  const relocated = resolve(checkouts, "relocated");
  renameSync(resolve(parent, "topic"), relocated);
  await button(page, "刷新").click();
  await expect(row(page, "topic")).toContainText("可清理");
  await button(page, "关闭").click();
  await worktreeAction(page, "topic", "修复工作树");
  await dialog(page).getByLabel("搬迁后的工作树目录", { exact: true }).fill(relocated);
  await button(page, "修复工作树").click();
  await expect(row(page, "relocated")).toBeVisible();
  await button(page, "清理失效记录").click();
  await expect(dialog(page).locator(".checkout-prune")).toContainText("worktrees/missing");
  await button(page, "清理记录").click();
  await expect(row(page, "missing")).toHaveCount(0);
  expect(git(main, "show-ref", "--verify", "refs/heads/missing")).toContain("refs/heads/missing");
});

test("one-click worktree merge opens the conflict dialog in the main checkout", async ({ page }) => {
  const detached = resolve(checkouts, "detached");
  const tip = git(detached, "rev-parse", "HEAD");
  writeFileSync(resolve(main, "detached.txt"), "different on main\n");
  git(main, "add", "detached.txt");
  git(main, "commit", "-m", "test: conflicting addition");
  await openLabScene(page, "worktree", '[data-worktree-path$="/detached"]', { theme: "dark", locale: "zh" });
  await row(page, "detached").dblclick();
  await expect(row(page, "detached")).toHaveAttribute("aria-current", "true");

  await worktreeAction(page, "detached", "合并到 main");
  await expect(page.locator('[data-dialog="mergeConflict"]')).toContainText("detached.txt");
  await expect(row(page, "worktree")).toHaveAttribute("aria-current", "true");
  expect(git(main, "rev-parse", "MERGE_HEAD")).toBe(tip);
  expect(git(detached, "status", "--porcelain")).toBe("");
});

test("worktree creation opens a checkout from a bare repository", async ({ page }) => {
  test.setTimeout(90_000);
  await openLabScene(page, "worktree-bare", "[data-worktree-path]", { theme: "apple", locale: "zh" });
  await expect(row(page, "worktree-bare.git")).toContainText("裸仓库");
  await page.locator('.sidebar .file-select[title^="main"]').click({ button: "right" });
  await page.getByRole("menuitem", { name: "检出", exact: true }).click();
  await expect(dialog(page).getByLabel("检出方式")).toHaveValue("existing");
  await expect(dialog(page).getByLabel("分支", { exact: true })).toHaveValue("main");
  await dialog(page).getByLabel("工作树目录", { exact: true }).fill("../worktree-checkouts/from-bare");
  await button(page, "创建").click();
  await expect(row(page, "from-bare")).toHaveAttribute("aria-current", "true");
  expect(git(resolve(checkouts, "from-bare"), "branch", "--show-current")).toBe("main");
});

test("checking out a commit in a bare repository creates a detached worktree", async ({ page }) => {
  test.setTimeout(90_000);
  const bare = resolve(".lab/repos/worktree-bare.git");
  const head = git(bare, "rev-parse", "HEAD");
  await openLabScene(page, "worktree-bare", "[data-worktree-path]", { theme: "light", locale: "zh" });
  await page.locator(".sidebar").getByRole("button", { name: "全部提交", exact: true }).click();
  await page.locator(".commit-row").filter({ hasText: "worktree main commit" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "检出", exact: true }).click();
  await expect(dialog(page).getByLabel("检出方式")).toHaveValue("detached");
  await expect(dialog(page).getByLabel("起点", { exact: true })).toHaveValue(head);
  await dialog(page).getByLabel("工作树目录", { exact: true }).fill("../worktree-checkouts/detached-from-bare");
  await button(page, "创建").click();
  await expect(row(page, "detached-from-bare")).toHaveAttribute("aria-current", "true");
  const checkout = resolve(checkouts, "detached-from-bare");
  expect(git(checkout, "branch", "--show-current")).toBe("");
  expect(git(checkout, "rev-parse", "HEAD")).toBe(head);
});
