import { expect, test } from "@playwright/test";
import { openLabScene, pinLabSettings } from "./helpers";

const suggestion = { summary: "fix: 保留生成的提交说明", description: "状态刷新后仍可填入标题和正文。" };

for (const theme of ["apple", "light", "dark"] as const) {
  test(`AI commit message survives a workspace refresh (${theme})`, async ({ page }) => {
    await pinLabSettings(page, { shortcuts: {}, aiReasoningEffort: "medium" });
    const response = Promise.withResolvers<void>();
    const refreshPath = "ai-refresh.txt";
    let requests = 0;
    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd === "suggest_commit_message") {
        expect(args.style).toBe("long");
        expect(args.reasoningEffort).toBe("medium");
        requests += 1;
        await response.promise;
        return route.fulfill({ json: { ok: true, value: suggestion } });
      }
      if (cmd === "workspace_status" && requests > 0) {
        const original = await route.fetch();
        const payload = await original.json();
        payload.value.unstaged.unshift({ path: refreshPath, kind: "untracked", previousPath: null });
        return route.fulfill({ response: original, json: payload });
      }
      return route.fallback();
    });

    try {
      await openLabScene(page, "suggest-commit-message", ".composer", { theme, locale: "zh" });
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
      const button = page.locator(".suggest-message");
      const request = page.waitForRequest((request) =>
        request.url().endsWith("/__lab/invoke") && request.postDataJSON()?.cmd === "suggest_commit_message");
      await button.click();
      await request;
      await expect(button).toBeDisabled();
      await expect(button).toHaveText("正在生成…");
      await expect(button).toHaveAttribute("aria-busy", "true");
      await page.locator(".composer .more").click();
      const menuItem = page.locator('[data-layer="menu"]').getByRole("menuitem", { name: "正在生成…", exact: true });
      await expect(menuItem).toBeDisabled();
      await page.keyboard.press("Escape");
      await page.keyboard.press("F5");
      await expect(page.locator(`.unstaged-pane .file-select[title="${refreshPath}"]`)).toBeVisible();
      response.resolve();
      await expect(button).toBeEnabled();
      await expect(page.locator(".summary-input")).toHaveValue("保留生成的提交说明", { timeout: 3_000 });
      await expect(page.locator(".composer-desc")).toHaveValue(suggestion.description);
      expect(requests).toBe(1);
    } finally {
      response.resolve();
    }
  });

  test(`AI reasoning effort defaults to medium and saves (${theme})`, async ({ page }) => {
    const locale = theme === "dark" ? "en" : "zh";
    await pinLabSettings(page, { aiReasoningEffort: undefined });
    await openLabScene(page, "prefs-ai", '[data-ai-field="reasoningEffort"]', { theme, locale });
    const setting = page.getByRole("combobox", { name: locale === "en" ? "Reasoning effort" : "推理强度", exact: true });
    await expect(setting).toHaveValue("medium");
    await expect(setting.locator("option:checked")).toHaveText(locale === "en" ? "Medium" : "中等");
    await setting.selectOption("high");
    const saved = page.waitForResponse((response) => {
      if (!response.url().endsWith("/__lab/invoke") || response.request().method() !== "POST") return false;
      const { cmd, args } = response.request().postDataJSON();
      return cmd === "save_settings" && args.values.aiReasoningEffort === "high";
    });
    await page.locator('[data-dialog="prefs"] .commit').click();
    expect((await (await saved).json()).value.aiReasoningEffort).toBe("high");

    await page.route("**/__lab/invoke", async (route) => {
      const { cmd, args } = route.request().postDataJSON();
      if (cmd !== "suggest_commit_message") return route.fallback();
      expect(args.reasoningEffort).toBe("high");
      return route.fulfill({ json: { ok: true, value: suggestion } });
    });
    await openLabScene(page, "suggest-commit-message", ".composer", { theme, locale });
    await page.locator(".suggest-message").click();
    await expect(page.locator(".composer-desc")).toHaveValue(suggestion.description);
  });
}

test("AI commit message shows a changed-index error and can be retried", async ({ page }) => {
  let requests = 0;
  await pinLabSettings(page, {});
  await page.route("**/__lab/invoke", (route) => {
    if (route.request().postDataJSON().cmd !== "suggest_commit_message") return route.fallback();
    requests += 1;
    return route.fulfill({ json: requests === 1
      ? { ok: false, error: "The staged changes changed during generation. Generate a new message." }
      : { ok: true, value: suggestion } });
  });
  await openLabScene(page, "suggest-commit-message", ".composer", { locale: "zh" });
  const button = page.locator(".suggest-message");
  const summary = page.locator(".summary-input");
  await summary.fill("已有的草稿");
  await button.click();
  await expect(page.locator('.identity-floor[data-layer="error"]')).toContainText("暂存内容已变化，请重新生成提交说明。");
  await expect(summary).toHaveValue("已有的草稿");
  await expect(button).toBeEnabled();
  await button.click();
  await expect(summary).toHaveValue("保留生成的提交说明");
});
