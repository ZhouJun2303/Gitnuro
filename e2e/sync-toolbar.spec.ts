import { execFileSync } from "node:child_process";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

for (const theme of ["apple", "light", "dark"] as const) {
  test(`push accepts a full remote destination (${theme})`, async ({ page, request }) => {
    test.setTimeout(90_000);
    const restored = await request.post("/__lab/invoke", { data: { cmd: "lab_restore", args: { name: "pull-noop" } } });
    expect((await restored.json()).ok).toBe(true);
    await pinLabSettings(page, { theme, locale: "en", fetchAutomatically: false, pushAllTags: false, killerPush: true });
    await openLabScene(page, "pull-noop", ".unstaged-pane", { theme, locale: "en" });
    await page.locator(".chrome-left").getByRole("button", { name: "Push", exact: true }).click();
    const dialog = page.locator('[data-dialog="push"]');
    await dialog.getByRole("combobox", { name: "Remote branch" }).selectOption({ label: "Custom destination…" });
    const submit = dialog.getByRole("button", { name: "Push", exact: true });
    await expect(submit).toBeDisabled();
    await dialog.getByRole("textbox", { name: "Branch name or full ref" }).fill("refs/for/review");
    const response = page.waitForResponse((item) => item.url().includes("/__lab/invoke") && item.request().method() === "POST"
      && item.request().postDataJSON().args?.request?.remoteRef === "refs/for/review");
    await submit.click();
    const pushed = await response;
    expect(pushed.request().postDataJSON().args.request).toMatchObject({ action: "pushRef", setUpstream: false, killerPush: false });
    const result = await pushed.json();
    expect(result.ok, result.error).toBe(true);
    expect(result.value.outcome, result.value.error).toBe("completed");
    expect(result.value.log).toContain("refs/heads/main:refs/for/review");
  });

  test(`push as accepts a different branch name (${theme})`, async ({ page, request }) => {
    const restored = await request.post("/__lab/invoke", { data: { cmd: "lab_restore", args: { name: "pull-noop" } } });
    expect((await restored.json()).ok).toBe(true);
    execFileSync("git", ["branch", "review-source"], { cwd: resolve(".lab/repos/pull-noop") });
    await pinLabSettings(page, { fetchAutomatically: false });
    await openLabScene(page, "pull-noop", ".unstaged-pane", { theme, locale: "en" });
    await page.locator('.sidebar .file-select[title^="review-source"]').click({ button: "right" });
    await page.getByRole("menuitem", { name: "Push to 'origin'…", exact: true }).click();
    const dialog = page.locator('[data-dialog="pushAs"]');
    await dialog.getByRole("textbox", { name: "Branch name or full ref" }).fill("published-review");
    const response = page.waitForResponse((item) => item.url().includes("/__lab/invoke") && item.request().method() === "POST"
      && item.request().postDataJSON().args?.request?.remoteBranch === "published-review");
    await dialog.getByRole("button", { name: "Push", exact: true }).click();
    const result = await (await response).json();
    expect(result.ok, result.error).toBe(true);
    expect(result.value.outcome, result.value.error).toBe("completed");
    expect(result.value.log).toContain("refs/heads/review-source:refs/heads/published-review");
  });
}

for (const theme of ["apple", "light", "dark"] as const) {
  test(`busy toolbar sweep keeps its 300ms duration across motion preferences (${theme})`, async ({ page }) => {
    await pinLabSettings(page, { theme, locale: "zh", fetchAutomatically: false });
    await page.goto(`/?scene=sync-busy&theme=${theme}&locale=zh`);
    await expect(page.locator('[data-lab-scene="sync-busy"]')).toBeVisible();
    const sweep = page.locator(".identity-sweep");
    await expect(sweep).toBeVisible();

    for (const reducedMotion of ["no-preference", "reduce", "no-preference"] as const) {
      await page.emulateMedia({ reducedMotion });
      const timing = await sweep.evaluate((node) => {
        const style = getComputedStyle(node, "::before");
        const animation = node.getAnimations({ subtree: true }).find((item) => item instanceof CSSAnimation && item.animationName === "busy-flow");
        return {
          reducedMotion: matchMedia("(prefers-reduced-motion: reduce)").matches,
          duration: style.animationDuration,
          activeDuration: animation?.effect?.getTiming().duration,
          playState: animation?.playState,
        };
      });
      expect(timing.reducedMotion).toBe(reducedMotion === "reduce");
      expect(timing.duration, `${theme}: ${reducedMotion}`).toBe("0.3s");
      expect(timing.activeDuration).toBe(300);
      expect(timing.playState).toBe("running");
    }

    await page.screenshot({ path: `.lab/sweep-duration-${theme}.png` });
  });
}

for (const scene of ["rebase-progress", "sync-stash-conflict", "sync-busy"]) {
  test(`sync toolbar respects ${scene} in buttons, menus and shortcuts`, async ({ page }) => {
    const mutations: string[] = [];
    page.on("request", (request) => {
      if (!request.url().includes("/__lab/invoke") || request.method() !== "POST") return;
      const body = request.postDataJSON();
      if (body.cmd === "mutate") mutations.push(body.args.request.action);
    });
    await page.goto(`/?scene=${scene}`);
    await expect(page.locator(`[data-lab-scene="${scene}"]`)).toBeVisible();
    const toolbar = page.locator(".chrome-left");
    const fetch = toolbar.getByTitle(/^(获取|Fetch)$/);
    const pull = toolbar.getByTitle(/^(拉取|Pull)$/);
    const push = toolbar.getByTitle(/^(推送|Push)$/);
    const busy = scene === "sync-busy";
    await expect(fetch).toBeEnabled();
    if (busy) {
      // A task's activity indicator does not lock unrelated controls or browsing.
      await expect(pull).toBeEnabled();
      await expect(push).toBeEnabled();
      await pull.click();
      await expect(page.locator('[data-dialog="pull"]')).toBeVisible();
      await page.keyboard.press("Escape");
      await push.click();
      await expect(page.locator('[data-dialog="push"]')).toBeVisible();
      await page.keyboard.press("Escape");
      expect(mutations).toEqual([]);
      return;
    }
    await expect(pull).toBeDisabled();
    await expect(push).toBeDisabled();

    await page.locator(".menubar").getByRole("button", { name: /^(仓库|Repository)$/ }).click();
    const menu = page.locator('[data-layer="menu"]');
    await expect(menu.getByRole("menuitem", { name: /^(拉取|Pull)$/ })).toBeDisabled();
    await expect(menu.getByRole("menuitem", { name: /^(推送|Push)$/ })).toBeDisabled();
    await page.keyboard.press("Escape");
    await page.keyboard.press("Control+Shift+L");
    await page.keyboard.press("Control+Shift+P");
    await page.keyboard.press("Control+Alt+Shift+L");
    await page.keyboard.press("Control+Alt+Shift+P");
    if (busy) await page.keyboard.press("Control+Shift+F");
    // Let any accidentally queued shortcut invoke reach the request listener.
    await page.waitForTimeout(150);
    expect(mutations).toEqual([]);
    await expect(page.locator('[data-dialog="pull"], [data-dialog="push"]')).toHaveCount(0);

    if (!busy) {
      await fetch.click();
      await expect(page.locator('[data-dialog="fetch"]')).toBeVisible();
      await page.keyboard.press("Escape");
    }
    await page.screenshot({ path: `.lab/${scene}-sync-toolbar.png` });
  });
}

test("sync toolbar enables all actions when the repository has no unfinished operation", async ({ page }) => {
  await page.goto("/?scene=clean");
  await expect(page.locator('[data-lab-scene="clean"]')).toBeVisible();
  for (const [kind, label] of [["fetch", /^(获取|Fetch)$/], ["pull", /^(拉取|Pull)$/], ["push", /^(推送|Push)$/]] as const) {
    const button = page.locator(".chrome-left").getByTitle(label);
    await expect(button).toBeEnabled();
    await button.click();
    await expect(page.locator(`[data-dialog="${kind}"]`)).toBeVisible();
    await page.keyboard.press("Escape");
  }
});

for (const theme of ["apple", "light", "dark"] as const) {
  test(`sync lightning toggles the dialog setting and switches filled to hollow (${theme})`, async ({ page, request }) => {
    test.setTimeout(90_000);
    const restored = await request.post("/__lab/invoke", { data: { cmd: "lab_restore", args: { name: "pull-noop" } } });
    expect((await restored.json()).ok).toBe(true);
    await pinLabSettings(page, { theme, locale: "en", fetchAutomatically: false, fetchDialogs: true, pullDialogs: true, pushDialogs: true });
    await openLabScene(page, "pull-noop", ".unstaged-pane", { theme, locale: "en" });
    const toolbar = page.locator(".chrome-left");
    const toggles = toolbar.locator(".sync-toggle");
    await expect(toggles).toHaveCount(3);
    await expect(toggles.first()).toHaveAttribute("aria-pressed", "false");
    await expect(toolbar.locator(".sync-toggle-solid")).toHaveCount(3);
    let mutations = 0;
    page.on("request", (item) => {
      if (!item.url().includes("/__lab/invoke") || item.method() !== "POST") return;
      if (item.postDataJSON().cmd === "mutate") mutations += 1;
    });
    const saved = page.waitForResponse((response) => {
      if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
      const body = response.request().postDataJSON();
      return body.cmd === "save_settings" && body.args.values.fetchDialogs === false;
    });
    await toggles.first().click();
    expect((await (await saved).json()).ok).toBe(true);
    await expect(toggles.first()).toHaveAttribute("aria-pressed", "true");
    await expect(toggles.nth(1)).toHaveAttribute("aria-pressed", "false");
    await expect(toggles.nth(2)).toHaveAttribute("aria-pressed", "false");
    await expect(toolbar.locator(".sync-toggle-hollow")).toHaveCount(1);
    await expect(toolbar.locator(".sync-toggle-solid")).toHaveCount(2);
    await expect(page.locator('[data-dialog="fetch"], [data-dialog="pull"], [data-dialog="push"]')).toHaveCount(0);
    await page.waitForTimeout(150);
    expect(mutations).toBe(0);
    await page.screenshot({ path: `.lab/sync-toggle-${theme}.png` });
  });
}

for (const theme of ["apple", "light", "dark"] as const) {
  test(`sync toolbar runs directly and marks its icons when the dialog is off (${theme})`, async ({ page, request }) => {
    test.setTimeout(90_000);
    const restored = await request.post("/__lab/invoke", { data: { cmd: "lab_restore", args: { name: "pull-noop" } } });
    expect((await restored.json()).ok).toBe(true);
    await pinLabSettings(page, { theme, locale: "en", fetchAutomatically: false, fetchDialogs: false, pullDialogs: false, pushDialogs: false });
    await openLabScene(page, "pull-noop", ".unstaged-pane", { theme, locale: "en" });
    const toolbar = page.locator(".chrome-left");
    await expect(toolbar.locator('.sync-toggle[aria-pressed="true"]')).toHaveCount(3);
    let syncRequests = 0;
    page.on("request", (item) => {
      if (!item.url().includes("/__lab/invoke") || item.method() !== "POST") return;
      if (item.postDataJSON().cmd === "mutate") syncRequests += 1;
    });
    for (const label of [/^Fetch · /, /^Pull · /, /^Push · /]) {
      const expected = syncRequests + 1;
      await toolbar.getByTitle(label).click();
      await expect.poll(() => syncRequests).toBeGreaterThanOrEqual(expected);
      await expect(page.locator('[data-dialog="fetch"], [data-dialog="pull"], [data-dialog="push"]')).toHaveCount(0);
    }
    await page.screenshot({ path: `.lab/sync-direct-${theme}.png` });
  });
}
