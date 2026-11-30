import { expect, test } from "@playwright/test";
import { scenes } from "../src/lib/lab/scenes";
import { openScene } from "./helpers";
import { mkdirSync, writeFileSync } from "node:fs";
import type { BranchRow, CommitRow, StatusFile } from "../src/lib/status";

const stress = process.env.AWEGIT_UI_AUDIT_STRESS === "1";
const changeRows: StatusFile[] = Array.from({ length: 2_000 }, (_, index) => ({
  path: "zz-audit/folder-" + Math.floor(index / 100) + "/fixture-" + index + ".txt",
  kind: "modified", previousPath: null,
}));
const branchRows: BranchRow[] = Array.from({ length: 2_000 }, (_, index) => ({
  name: "zz-audit/branch-" + String(index).padStart(4, "0"),
  upstream: null, ahead: 0, behind: 0, current: false,
}));

function extendHistory(rows: CommitRow[]): CommitRow[] {
  const last = rows.at(-1);
  if (!last || rows.length >= 2_000) return rows;
  const extra = 2_000 - rows.length;
  const id = (index: number) => "f" + index.toString(16).padStart(39, "0");
  return [...rows.slice(0, -1), { ...last, parents: [id(0)] },
    ...Array.from({ length: extra }, (_, index) => ({
      id: id(index), shortId: "audit-" + index, summary: "Audit commit " + index,
      author: last.author, when: last.when, at: last.at - index - 1, refs: [], lane: 0,
      parents: index + 1 < extra ? [id(index + 1)] : [],
    }))];
}

for (const variant of [
  { name: "zh-apple", width: 1440, height: 900, locale: "zh", theme: "apple" },
  { name: "zh-light", width: 1440, height: 900, locale: "zh", theme: "light" },
  { name: "en-dark-compact", width: 960, height: 640, locale: "en", theme: "dark" },
]) {
  test.describe(variant.name, () => {
    test.use({ viewport: stress ? { width: 960, height: 640 } : { width: variant.width, height: variant.height } });
    for (const scene of scenes) test(`scene ${scene.id}`, async ({ page, request }, info) => {
      test.setTimeout(100_000);
      if (scene.id === "unstage-initial") {
        // Functional staging tests intentionally empty this disposable index.
        // Reusing .lab must still capture the staged-before-first-commit scene.
        const restored = await request.post("/__lab/invoke", {
          data: { cmd: "lab_restore", args: { name: "unstage-initial" } },
        });
        expect(await restored.json()).toMatchObject({ ok: true });
      }
      const errors: string[] = [];
      const volume: Record<string, number> = {};
      const reads: { command: string; startMs: number; ms: number }[] = [];
      page.on("pageerror", (error) => errors.push(error.message));
      page.on("requestfinished", (request) => {
        if (!request.url().endsWith("/__lab/invoke")) return;
        const body = request.postDataJSON();
        const timing = request.timing();
        reads.push({ command: body.cmd, startMs: timing.startTime, ms: timing.responseEnd });
      });
      // Preferences fixtures can autosave while being initialized. Keep each audit case isolated.
      let settings: Record<string, unknown> | undefined;
      await page.route("**/__lab/invoke", async (route) => {
        const { cmd, args } = route.request().postDataJSON();
        if (cmd === "load_settings") {
          if (!settings) {
            const response = await route.fetch({ maxRetries: 1 });
            const payload = await response.json();
            settings = { ...payload.value, flowAutoClose: false };
          }
          return route.fulfill({ json: { ok: true, value: settings } });
        }
        if (cmd === "save_settings") {
          settings = args.values;
          return route.fulfill({ json: { ok: true, value: settings } });
        }
        // Preserve each scene's sample rows and empty states. The two AI stress
        // scenes already use real Git repositories with larger data sets.
        if (stress && !scene.id.startsWith("ai-") && ["workspace_status", "repository_refs", "commit_log"].includes(cmd)) {
          const response = await route.fetch({ maxRetries: 1 });
          const payload = await response.json();
          if (!payload.ok || !payload.value) return route.fulfill({ response });
          const value = payload.value;
          if (cmd === "workspace_status") {
            if (value.unstaged.length > 0 && value.unstaged.length < changeRows.length) {
              value.unstaged = [...value.unstaged, ...changeRows];
            }
            volume.unstaged = value.unstaged.length;
          } else if (cmd === "repository_refs") {
            if (value.branches.length > 0 && value.branches.length < branchRows.length) {
              value.branches = [...value.branches, ...branchRows];
            }
            volume.branches = value.branches.length;
          } else {
            payload.value = extendHistory(value);
            volume.history = payload.value.length;
          }
          return route.fulfill({ json: payload });
        }
        return route.continue();
      });
      await page.addInitScript(() => {
        const metrics = { longTasks: 0, maxTaskMs: 0, longTaskMs: 0, tasks: [] as { startMs: number; ms: number }[] };
        (window as any).__uiAuditMetrics = metrics;
        new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) {
            metrics.longTasks++; metrics.maxTaskMs = Math.max(metrics.maxTaskMs, entry.duration);
            metrics.longTaskMs += entry.duration;
            metrics.tasks.push({ startMs: entry.startTime, ms: entry.duration });
          }
        }).observe({ type: "longtask", buffered: true });
      });
      await openScene(page, scene, `&locale=${variant.locale}&theme=${variant.theme}`);
      const readyMs = await page.evaluate(() => performance.now());
      await expect(page.locator("html")).toHaveAttribute("lang", variant.locale === "zh" ? "zh-CN" : "en");
      await expect(page.locator("html")).toHaveAttribute("data-theme", variant.theme);
      await page.evaluate(() => Promise.allSettled(document.getAnimations()
        .filter((animation) => animation.effect?.getTiming().iterations !== Infinity).map((animation) => animation.finished)));
      const layout = await page.evaluate(() => {
        const surfaces = [...document.querySelectorAll<HTMLElement>(".dialog, .merge-panel, .flow-window")];
        return { overflow: document.documentElement.scrollWidth - innerWidth,
          outside: surfaces.filter((node) => {
            const box = node.getBoundingClientRect();
            return box.width > 0 && box.height > 0 && (box.left < -1 || box.right > innerWidth + 1 || box.top < -1 || box.bottom > innerHeight + 1);
          }).map((node) => node.className) };
      });
      const directory = `.lab/ui-audit/${process.env.AWEGIT_UI_AUDIT_RUN || "current"}/${variant.name}`;
      mkdirSync(directory, { recursive: true });
      const screenshot = `${directory}/${scene.id}.png`;
      await page.screenshot({ path: screenshot });
      await info.attach("interface", { path: screenshot, contentType: "image/png" });
      const metrics = await page.evaluate(() => ({ nodes: document.querySelectorAll("*").length,
        timeOrigin: performance.timeOrigin, loadMs: performance.now(), ...((window as any).__uiAuditMetrics ?? {}),
      }));
      writeFileSync(`${directory}/${scene.id}.json`, JSON.stringify({ scene: scene.id, title: scene.title, theme: variant.theme, readyMs, volume, ...metrics,
        reads: reads.map((read) => ({ ...read, startMs: read.startMs - metrics.timeOrigin })),
      }, null, 2));
      await page.unrouteAll({ behavior: "ignoreErrors" });
      expect(errors).toEqual([]);
      expect(layout.overflow).toBeLessThanOrEqual(1);
      expect(layout.outside).toEqual([]);
    });
  });
}
