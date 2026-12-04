import { expect, test } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

test("panes maximize from their header buttons and restore", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  await expect(page.locator(".sidebar")).toHaveCount(1);
  await expect(page.locator(".history-head")).toHaveCount(1);
  await expect(page.locator(".detail")).toHaveCount(1);

  await page.locator(".history-head .pane-max").click();
  await expect(page.locator(".history-head .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".sidebar")).toHaveCount(0);
  await expect(page.locator(".detail")).toHaveCount(0);
  await page.locator(".history-head .pane-max").click();
  await expect(page.locator(".sidebar")).toHaveCount(1);
  await expect(page.locator(".detail")).toHaveCount(1);

  await page.locator(".detail-tabs .pane-max").click();
  await expect(page.locator(".detail-tabs .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".history-head")).toHaveCount(0);
  await expect(page.locator(".sidebar")).toHaveCount(0);
  const detail = await page.locator(".detail").boundingBox();
  expect(detail!.height).toBeGreaterThan(300);
  await page.locator(".detail-tabs .pane-max").click();
  await expect(page.locator(".history-head")).toHaveCount(1);

  await page.locator(".side-brand .pane-max").click();
  await expect(page.locator(".side-brand .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".history-stage")).toHaveCount(0);
  const sidebar = await page.locator(".sidebar").boundingBox();
  expect(sidebar!.width).toBeGreaterThan(600);
  await page.locator(".side-brand .pane-max").click();
  await expect(page.locator(".history-stage")).toHaveCount(1);
});

test("Ctrl+M toggles the pane the pointer last touched", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  await page.locator(".history .commit-row").first().click();
  await page.keyboard.press("Control+m");
  await expect(page.locator(".history-head .pane-max")).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".sidebar")).toHaveCount(0);
  await page.keyboard.press("Control+m");
  await expect(page.locator(".history-head .pane-max")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator(".sidebar")).toHaveCount(1);
});

test("the commit list and detail open in their own windows and dock back", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  const detailHeight = async () => (await page.locator(".detail").boundingBox())!.height;
  const docked = await detailHeight();

  const openedCommits = page.waitForResponse((response) => {
    if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
    const body = response.request().postDataJSON();
    return body.cmd === "open_window" && body.args?.view === "commits" && !!body.args?.repo;
  });
  await page.locator(".history-head .pane-float").click();
  await openedCommits;
  await expect(page.locator('.history-stage[data-detached="history"]')).toHaveCount(1);
  await expect(page.locator(".history-panel")).toHaveCount(0);
  await expect(page.locator(".history-stage .split-handle")).toHaveCount(0);
  expect(await detailHeight()).toBeGreaterThan(docked + 40);

  await page.locator('.detached-note[role="status"] .text-button').click();
  await expect(page.locator(".history-stage[data-detached]")).toHaveCount(0);
  await expect(page.locator(".history-head")).toHaveCount(1);
  expect(await detailHeight()).toBeLessThan(docked + 2);

  const openedCommit = page.waitForResponse((response) => {
    if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
    const body = response.request().postDataJSON();
    return body.cmd === "open_window" && body.args?.view === "commit" && !!body.args?.rev;
  });
  await page.locator(".detail-tabs .pane-float").click();
  await openedCommit;
  await expect(page.locator('.history-stage[data-detached="detail"]')).toHaveCount(1);
  await expect(page.locator(".detail")).toHaveCount(0);
  const history = await page.locator(".history").boundingBox();
  expect(history!.height).toBeGreaterThan(300);

  await page.locator(".detached-note.bottom .text-button").click();
  await expect(page.locator(".history-stage[data-detached]")).toHaveCount(0);
  await expect(page.locator(".detail")).toHaveCount(1);
  expect(await detailHeight()).toBeLessThan(320);

  // Leaving the history section docks a detached window instead of resurrecting it.
  await page.locator(".detail-tabs .pane-float").click();
  await expect(page.locator('.history-stage[data-detached="detail"]')).toHaveCount(1);
  await page.locator('.side.nav[data-section="changes"]').click();
  await page.locator('.side.nav[data-section="history"]').click();
  await expect(page.locator(".history-stage[data-detached]")).toHaveCount(0);
  await expect(page.locator(".detail-tabs .pane-float")).toHaveAttribute("aria-pressed", "false");
});

test("the cumulative diff opens in its own window and leaves the detail tabs", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  const opened = page.waitForResponse((response) => {
    if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
    const body = response.request().postDataJSON();
    return body.cmd === "open_window" && body.args?.view === "baseline" && !!body.args?.base;
  });
  await page.locator(".history .commit-row").nth(1).click({ button: "right" });
  await page.locator('[data-layer="menu"]').getByText("查看后续累计差异").click();
  const body = (await opened).request().postDataJSON();
  expect(body.args.base).toMatch(/^[0-9a-f]{40}$/);
  expect(body.args.rev).toBe(body.args.base);
  await expect(page.locator('.detail-tabs [data-tab="commit"]')).toBeVisible();
  await expect(page.locator(".baseline-bar")).toHaveCount(0);
});

test("the cumulative diff window keeps its own bar and no detail tabs", async ({ page }) => {
  await openLabScene(page, "history-baseline-window", ".baseline-bar", { locale: "zh" });
  await expect(page.locator(".detail.standalone")).toHaveCount(1);
  await expect(page.locator(".detail-tabs [role=\"tab\"]")).toHaveCount(0);
  await expect(page.locator(".baseline-filter")).toBeVisible();
  await expect(page.locator(".detail-tabs .pane-float")).toHaveCount(0);
  await expect(page.locator(".detail-tabs .pane-max")).toHaveCount(0);
  await expect(page.locator(".detail-tree")).toBeVisible();
  await expect(page.locator(".detail-pane .diff-body")).toBeVisible();
});

for (const theme of ["apple", "light", "dark"] as const) {
  test(`commit detail and the cumulative diff keep independent previews (${theme})`, async ({ page, context }) => {
    const diffStyle = theme === "light" ? "unified" : "split";
    await openLabScene(page, "commit-changes-long", ".detail-pane .diff-body", { theme, diffStyle });
    const commitFile = page.locator(".detail-pane .history-file-head");
    await expect(commitFile).toHaveText("notes/wrap.txt");

    const baseline = await context.newPage();
    await openLabScene(baseline, "history-baseline-window", ".detail-pane .diff-body", { theme, diffStyle });
    await baseline.locator(".detail-tree .tree-row .name").filter({ hasText: /^README\.md$/ }).click();
    const baselineFile = baseline.locator(".detail-pane .history-file-head");
    await expect(baselineFile).toHaveText("README.md");
    await expect(commitFile).toHaveText("notes/wrap.txt");

    await page.locator('.detail-tabs [data-tab="tree"]').click();
    await expect(page.locator(".detail-pane .blob-tab")).toBeVisible();
    await expect(baselineFile).toHaveText("README.md");
    await expect(baseline.locator(".detail-pane .diff-body")).toBeVisible();

    await baseline.close();
    await page.locator('.detail-tabs [data-tab="changes"]').click();
    await expect(commitFile).toHaveText("notes/wrap.txt");
    await expect(page.locator(".detail-pane .diff-body")).toBeVisible();
  });

  test(`swapped status panes keep their own actions and lists (${theme})`, async ({ page }) => {
    await page.setViewportSize({ width: 1200, height: 640 });
    await pinLabSettings(page, { swapPanes: true });
    await openLabScene(page, "changes", ".staged-pane .file", { theme, locale: "en" });
    await expect(page.locator(".changes-column > .status-pane").first()).toHaveClass(/\bstaged-pane\b/);
    const staged = page.locator(".staged-pane");
    const unstaged = page.locator(".unstaged-pane");
    await expect(staged.getByRole("button", { name: "Unstage all", exact: true })).toBeEnabled();
    await expect(unstaged.getByRole("button", { name: "Stage all", exact: true })).toBeEnabled();

    const stagedList = staged.locator(".file-list");
    const unstagedList = unstaged.locator(".file-list");
    await stagedList.evaluate((node) => { node.scrollTop = 80; });
    await expect.poll(() => stagedList.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
    const stagedTop = await stagedList.evaluate((node) => node.scrollTop);
    await unstagedList.evaluate((node) => { node.scrollTop = 140; });
    await expect.poll(() => unstagedList.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
    expect(await stagedList.evaluate((node) => node.scrollTop)).toBe(stagedTop);

    const stagedFile = staged.locator(".file-select").first();
    await stagedFile.click();
    await expect(staged.locator(".file.selected")).toBeVisible();

    await unstaged.getByRole("button", { name: "Filter files", exact: true }).click();
    await unstaged.locator(".pane-filter").fill("README.md");
    await expect(unstaged.locator(".file")).toHaveCount(1);
    await expect(staged.locator(".file")).toHaveCount(0);
    await unstaged.locator('.file-select[title="README.md"]').click();
    await expect(unstaged.locator(".file.selected")).toBeVisible();
    await unstaged.locator(".pane-filter").fill("");
    await expect(stagedFile).toBeVisible();
    await expect(unstaged.locator(".file.selected")).toBeVisible();
  });
}

test("the cumulative diff filters by extension, remembers and clears it", async ({ page }) => {
  await openLabScene(page, "history-baseline", ".baseline-bar", { locale: "zh" });
  await page.locator(".baseline-filter .filter-toggle").click();
  await expect(page.locator(".baseline-filter-menu")).toBeVisible();

  const option = page.locator(".baseline-filter-menu .filter-options .filter-check")
    .filter({ has: page.locator(".filter-ext", { hasText: /^\./ }) })
    .first();
  const label = ((await option.locator(".filter-ext").textContent()) ?? "").trim();
  expect(label.startsWith(".")).toBe(true);
  await option.locator("input").check();

  const files = page.locator(".detail-tree .tree-row:has(.tree-icon.type) .name");
  await expect.poll(async () => files.count()).toBeGreaterThan(0);
  const visible = await files.allTextContents();
  expect(visible.every((name) => name.endsWith(label))).toBe(true);
  await expect(page.locator(".baseline-filter .filter-toggle")).toHaveClass(/\bon\b/);
  expect(await page.evaluate(() => localStorage.getItem("awegit.baseline.filters") ?? "")).toContain(`"${label.slice(1)}"`);

  await page.locator(".filter-clear").click();
  await page.keyboard.press("Escape");
  await expect(page.locator(".baseline-filter .filter-toggle")).not.toHaveClass(/\bon\b/);
  expect(await page.evaluate(() => localStorage.getItem("awegit.baseline.filters") ?? "")).not.toContain(`"${label.slice(1)}"`);
});

test("the cumulative diff can drop fakeignored files", async ({ page }) => {
  await openLabScene(page, "history-baseline", ".baseline-bar", { locale: "zh" });
  const refreshed = page.waitForResponse((response) => {
    if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
    const body = response.request().postDataJSON();
    return body.cmd === "baseline_files" && body.args?.fakeIgnore === true;
  });
  await page.locator(".baseline-filter .filter-toggle").click();
  await page.locator(".baseline-filter-menu .filter-check").first().locator("input").check();
  await refreshed;
});

test("Ctrl+D toggles the detached window and reset layout docks it", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  await page.locator(".history .commit-row").first().click();
  const opened = page.waitForResponse((response) => {
    if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
    const body = response.request().postDataJSON();
    return body.cmd === "open_window" && body.args?.view === "commits";
  });
  await page.keyboard.press("Control+d");
  await opened;
  await expect(page.locator('.history-stage[data-detached="history"]')).toHaveCount(1);
  await page.keyboard.press("Control+d");
  await expect(page.locator(".history-stage[data-detached]")).toHaveCount(0);
  await expect(page.locator(".history-head")).toHaveCount(1);

  await page.locator(".detail-tabs .pane-float").click();
  await expect(page.locator('.history-stage[data-detached="detail"]')).toHaveCount(1);
  await page.locator(".chrome-right .tool-btn", { hasText: "外观" }).click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await expect(page.locator(".history-stage[data-detached]")).toHaveCount(0);
  await expect(page.locator(".detail-tabs .pane-float")).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator(".detail")).toHaveCount(1);
});

test("the commit detail keeps the last tab when switching commits and after reload", async ({ page }) => {
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  const rows = page.locator(".history .commit-row");
  await rows.first().click();
  await page.locator('.detail-tabs [data-tab="changes"]').click();
  await expect(page.locator('.detail-tabs [data-tab="changes"]')).toHaveAttribute("aria-selected", "true");
  await rows.nth(1).click();
  await expect(page.locator('.detail-tabs [data-tab="changes"]')).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".detail-pane")).toBeVisible();

  await page.reload();
  await expect(page.locator('[data-lab-scene="history"]')).toBeVisible();
  await rows.nth(2).click();
  await expect(page.locator('.detail-tabs [data-tab="changes"]')).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".detail-pane")).toBeVisible();
});

test("the appearance menu resets a stretched layout", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("awegit.layout.settings", JSON.stringify({ sidebarWidth: 400, historyDetailHeight: 500, historyTab: "commit" }));
  });
  await openLabScene(page, "history", ".commit-row", { locale: "zh" });
  const sidebarWidth = async () => (await page.locator(".sidebar").boundingBox())!.width;
  expect(await sidebarWidth()).toBeGreaterThan(380);

  await page.locator(".chrome-right .tool-btn", { hasText: "外观" }).click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await expect.poll(sidebarWidth).toBeLessThan(260);
  const detail = await page.locator(".detail").boundingBox();
  expect(detail!.height).toBeLessThan(320);
});
