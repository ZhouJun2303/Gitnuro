import { openUrl } from "@tauri-apps/plugin-opener";
import { invoke } from "../perf";
import type { ShellState } from "./state.svelte";

/** Public tracker. Search it before opening a new issue. */
export const issuesUrl = "https://github.com/ZhouJun2303/Gitnuro/issues";

type PerfSnapshot = {
  uptimeMs: number;
  logFile: string;
  stalls: number;
  stallMaxMs: number;
  stallTotalMs: number;
};

function duration(ms: number) {
  if (ms < 1_000) return `${Math.round(ms)}ms`;
  if (ms < 60_000) return `${(ms / 1_000).toFixed(1)}s`;
  const minutes = Math.round(ms / 60_000);
  return minutes >= 60 ? `${Math.floor(minutes / 60)}h ${minutes % 60}m` : `${minutes}m`;
}

function openExternal(shell: ShellState, url: string) {
  return shell.inApp() ? openUrl(url) : Promise.resolve(window.open(url, "_blank", "noopener"));
}

export function openIssuesPage(shell: ShellState) {
  return openExternal(shell, issuesUrl).catch((error) => (shell.actionError = shell.message(error)));
}

/** Open GitHub's new-issue form with the environment and session health filled in. */
export async function openFeedbackIssue(shell: ShellState) {
  try {
    const snap = await invoke<PerfSnapshot>("perf_snapshot").catch(() => null);
    const vars = {
      version: shell.appVersion,
      build: shell.tr(shell.appInfo?.debug ? "dialog.aboutProfileDebug" : "dialog.aboutProfileRelease"),
      platform: shell.appInfo?.platform ?? "—",
      arch: shell.appInfo?.arch ?? "—",
      tauri: shell.appInfo?.tauri ?? "—",
      git: shell.gitRuntime?.version || "—",
      uptime: snap ? duration(snap.uptimeMs) : "—",
      stalls: String(snap?.stalls ?? 0),
      max: duration(snap?.stallMaxMs ?? 0),
      log: snap?.logFile ?? "—",
    };
    const title = shell.tr("dialog.feedbackTitle", vars);
    const body = shell.tr("dialog.feedbackTemplate", vars);
    await openExternal(shell, `${issuesUrl}/new?title=${encodeURIComponent(title)}&body=${encodeURIComponent(body)}`);
  } catch (error) {
    shell.actionError = shell.message(error);
  }
}
