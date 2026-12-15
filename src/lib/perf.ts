import { invoke as rawInvoke } from "@tauri-apps/api/core";
import { runTask } from "./tasks";
import { invalidateReads, scheduleRead, setReadCanceller } from "./read-scheduler";
import { repositoryWrites } from "./operation-policy";
import { subscribeUpdate } from "./update-loop";

type Args = Parameters<typeof rawInvoke>[1];
type Options = Parameters<typeof rawInvoke>[2];

type Entry = { level: "info" | "slow" | "warn" | "error"; kind: string; name: string; ms?: number; detail?: string; at?: number; trace?: string };

export type ClientStat = { name: string; count: number; totalMs: number; maxMs: number; lastMs: number; failed: number };

const SLOW_INVOKE_MS = 150;
const LONG_TASK_MS = 100;
const fileDiffReads = ["file_diff", "file_preview", "revision_preview", "conflict_view", "conflict_sides"];

const live = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const queue: Entry[] = [];
const stats = new Map<string, ClientStat>();
const tracePrefix = `web-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
let traceSequence = 0;
export const frame = { longTasks: 0, longTaskMs: 0, longTaskMax: 0 };

/** Related invocations retain this prefix while each call has its own id. */
export function traceOperation() {
  return `${tracePrefix}-${++traceSequence}`;
}

function push(entry: Entry) {
  if (typeof window === "undefined") return;
  queue.push({ at: Date.now(), ...entry });
  if (queue.length > 500) queue.splice(0, queue.length - 500);
}

function record(name: string, ms: number, ok: boolean) {
  const stat = stats.get(name) ?? { name, count: 0, totalMs: 0, maxMs: 0, lastMs: 0, failed: 0 };
  stat.count += 1;
  stat.totalMs += ms;
  stat.maxMs = Math.max(stat.maxMs, ms);
  stat.lastMs = ms;
  if (!ok) stat.failed += 1;
  stats.set(name, stat);
}

export function clientStats() {
  return [...stats.values()].sort((a, b) => b.totalMs - a.totalMs);
}

export function logClient(level: Entry["level"], kind: string, name: string, detail?: string, ms?: number) {
  push({ level, kind, name, detail, ms });
}

async function call<T>(cmd: string, args?: Args, options?: Options, signal?: AbortSignal): Promise<T> {
  if (!import.meta.env.DEV || live) return rawInvoke<T>(cmd, args, options);
  let response: Response;
  try {
    response = await fetch("/__lab/invoke", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ cmd, args: args ?? {} }),
      signal,
    });
  } catch {
    throw new Error("试验台未启动，请运行 pnpm dev");
  }
  let payload: { ok?: boolean; value?: T; error?: string };
  try {
    payload = await response.json();
  } catch {
    throw new Error(response.ok ? `lab invoke ${cmd} failed` : "试验台未启动，请运行 pnpm dev");
  }
  if (!payload.ok) throw new Error(payload.error || `lab invoke ${cmd} failed`);
  return payload.value as T;
}

setReadCanceller((path) => call("cancel_reads", { path }).then(() => undefined));

/** Desktop calls Tauri. The browser lab posts the same command to `/__lab`. */
export async function invoke<T>(cmd: string, args?: Args, options?: Options, operation?: string): Promise<T> {
  const start = performance.now();
  const at = Date.now();
  const trace = operation ? `${operation}-${++traceSequence}` : traceOperation();
  const tracedArgs = { ...args, __perf: trace };
  const writeArgs = repositoryWrites.has(cmd) ? tracedArgs as Record<string, unknown> : null;
  const writePath = writeArgs ? String(writeArgs.path ?? "") : null;
  const fetching = cmd === "mutate" && (writeArgs?.request as { action?: string } | undefined)?.action === "fetch"
    && typeof writeArgs?.__pushCommit !== "string";
  const keep = fetching ? fileDiffReads : undefined;
  if (writePath !== null) invalidateReads(writePath, keep);
  try {
    const value = await runTask<T>(cmd, tracedArgs, trace, (taskArgs) => scheduleRead(cmd, taskArgs, (signal) => call<T>(cmd, taskArgs, options, signal)));
    const ms = performance.now() - start;
    record(cmd, ms, true);
    if (ms >= SLOW_INVOKE_MS || ["mutate", "workspace_status", "repository_refs", "commit_log", "operation_flow", "conflict_view"].includes(cmd)) push({ level: ms >= SLOW_INVOKE_MS ? "slow" : "info", kind: "invoke", name: cmd, ms, at, trace });
    return value;
  } catch (error) {
    const ms = performance.now() - start;
    record(cmd, ms, false);
    push({ level: "error", kind: "invoke", name: cmd, ms, detail: String(error), at, trace });
    throw error;
  } finally {
    if (writePath !== null) invalidateReads(writePath, keep);
  }
}

/** Only stable local objects may be speculatively loaded by callers. */
export function prefetch(cmd: string, args: Record<string, unknown>) {
  if (!["commit_detail", "commit_files", "show_commit_file", "blob_view", "revision_preview"].includes(cmd)) return;
  void invoke(cmd, { ...args, __prefetch: true }).catch(() => {});
}

let flushChain: Promise<void> = Promise.resolve();

/** Write queued webview entries before a diagnostics copy reads the issue log. */
export function flushClientLog(): Promise<void> {
  const run = flushChain.then(async () => {
    if (!queue.length) return;
    const entries = queue.splice(0, queue.length);
    await call("log_client", { entries }).catch(() => {});
  });
  flushChain = run.catch(() => {});
  return run;
}

function flush() {
  void flushClientLog();
}

function observe(type: string, handle: (entry: PerformanceEntry) => void) {
  try {
    new PerformanceObserver((list) => list.getEntries().forEach(handle)).observe({ type, buffered: true });
  } catch {
    /* WKWebView lacks some entry types */
  }
}

if (typeof window !== "undefined") {
  observe("longtask", (entry) => {
    frame.longTasks += 1;
    frame.longTaskMs += entry.duration;
    frame.longTaskMax = Math.max(frame.longTaskMax, entry.duration);
    if (entry.duration >= LONG_TASK_MS) push({ level: "slow", kind: "longtask", name: entry.name, ms: entry.duration });
  });
  observe("paint", (entry) => push({ level: "info", kind: "paint", name: entry.name, ms: entry.startTime }));
  window.addEventListener("load", () => {
    const nav = performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming | undefined;
    if (!nav) return;
    push({ level: "info", kind: "page", name: "domContentLoaded", ms: nav.domContentLoadedEventEnd });
    push({ level: "info", kind: "page", name: "load", ms: nav.loadEventEnd || performance.now() });
  });
  window.addEventListener("error", (event) => push({ level: "error", kind: "error", name: event.message, detail: `${event.filename}:${event.lineno}` }));
  window.addEventListener("unhandledrejection", (event) => push({ level: "error", kind: "rejection", name: String(event.reason) }));
  subscribeUpdate(flush, 2000);
  window.addEventListener("beforeunload", flush);
}
