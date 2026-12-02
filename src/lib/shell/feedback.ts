import { openUrl } from "@tauri-apps/plugin-opener";
import { flushClientLog, invoke } from "../perf";
import type { ShellState } from "./state.svelte";

/** Public tracker. Search it before opening a new issue. */
export const issuesUrl = "https://github.com/ZhouJun2303/Gitnuro/issues";

/** Windows hands the URL to the browser through a fixed buffer, so keep it short. */
const urlBudget = 1_800;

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

/** Environment already fills the header, so only the slow stats and log tail go in the report. */
function splitDiagnostics(text: string) {
  const marker = "\nslow:\n";
  const rest = text.includes(marker) ? text.slice(text.indexOf(marker) + marker.length) : text;
  const divider = "---- issue log ----";
  const at = rest.indexOf(divider);
  const clean = (part: string) =>
    part
      .split("\n")
      .map((line) => line.trimEnd())
      .filter(Boolean)
      .map((line) => (line.length > 300 ? `${line.slice(0, 299)}…` : line));
  return {
    slow: clean(at >= 0 ? rest.slice(0, at) : rest),
    log: clean(at >= 0 ? rest.slice(at + divider.length) : ""),
  };
}

/** Open GitHub's new-issue form with the environment, session health and recent log lines filled in. */
export async function openFeedbackIssue(shell: ShellState) {
  try {
    const [snap, text] = await Promise.all([
      invoke<PerfSnapshot>("perf_snapshot").catch(() => null),
      flushClientLog().then(() => invoke<string>("diagnostics")).catch(() => ""),
    ]);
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
    const { slow, log } = splitDiagnostics(text);
    let slowLines = slow;
    let logLines = log;
    let link = "";
    // Drop the oldest log lines first, then the smallest slow stat, until the URL fits.
    for (;;) {
      const diagnostics = [...slowLines, ...(logLines.length ? ["---- issue log ----", ...logLines] : [])].join("\n");
      const body = shell.tr("dialog.feedbackTemplate", { ...vars, diagnostics: diagnostics || "—" });
      link = `${issuesUrl}/new?title=${encodeURIComponent(title)}&body=${encodeURIComponent(body)}`;
      if (link.length <= urlBudget || (slowLines.length === 0 && logLines.length === 0)) break;
      if (logLines.length) logLines = logLines.slice(1);
      else slowLines = slowLines.slice(0, -1);
    }
    await openExternal(shell, link);
  } catch (error) {
    shell.actionError = shell.message(error);
  }
}
