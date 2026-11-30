import { onDestroy } from "svelte";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { invoke } from "../perf";
import type { InProgress, StatusSnapshot, WorktreeRow } from "../status";
import type { ShellState } from "./state.svelte";

export type CheckoutStatus = {
  staged: boolean;
  modified: boolean;
  untracked: boolean;
  conflicted: boolean;
  progress: InProgress | null;
};

export type WorktreeIntegration =
  | { state: "same" | "merged" | "cherryPicked" | "limited" | "shallow" }
  | { state: "pending"; ahead: number; behind: number; picked: number };

const checkInterval = 8000;
const retryInterval = 30000;
const cacheSize = 256;

function remember<T>(cache: SvelteMap<string, T>, key: string, value: T) {
  if (!cache.has(key) && cache.size >= cacheSize) cache.delete(cache.keys().next().value!);
  cache.set(key, value);
}

function activeCheckout(snapshot: StatusSnapshot, progress: InProgress | null): CheckoutStatus {
  let staged = false, modified = false, untracked = false, conflicted = false;
  for (const file of snapshot.staged) {
    if (file.kind === "conflict") conflicted = true;
    else staged = true;
    if (staged && conflicted) break;
  }
  for (const file of snapshot.unstaged) {
    if (file.kind === "conflict") conflicted = true;
    else if (file.kind === "untracked") untracked = true;
    else modified = true;
    if (modified && untracked && conflicted) break;
  }
  return { staged, modified, untracked, conflicted, progress };
}

export function createWorktreeStatus(shell: ShellState) {
  const visible = new SvelteSet<string>();
  const local = new SvelteMap<string, CheckoutStatus | null>();
  const history = new SvelteMap<string, WorktreeIntegration | null>();
  const checkedAt = new Map<string, number>();
  const retryAfter = new Map<string, number>();
  const rows = $derived(new Map(shell.refs?.worktrees.map((row) => [row.path, row])));
  const main = $derived(shell.refs?.worktrees.find((row) => row.main));
  const current = $derived(shell.snapshot && activeCheckout(shell.snapshot, shell.progress));
  const scope = $derived.by(() => {
    const repo = shell.repoPath();
    if (!repo || shell.mode !== "live" || shell.sideView !== "refs" ||
      !shell.settings.showWorktrees || !shell.sideOpen("worktrees")) return null;
    const shown: WorktreeRow[] = [];
    for (const path of visible) {
      const row = rows.get(path);
      if (row && !row.bare && !row.missing) shown.push(row);
    }
    return shown.length ? { repo, shown, main, revision: shell.contextRevision } : null;
  });

  const localKey = (row: WorktreeRow) => `${row.path}\0${row.head ?? ""}`;
  const historyKey = (base: WorktreeRow, head: string) => `${base.path}\0${base.head}\0${head}`;
  let observer: IntersectionObserver | undefined;

  function observe(node: HTMLButtonElement, path: string) {
    observer ??= new IntersectionObserver((entries) => {
      for (const entry of entries) {
        const target = entry.target.getAttribute("data-worktree-path");
        if (!target || !entry.target.isConnected) continue;
        if (entry.isIntersecting) visible.add(target);
        else visible.delete(target);
      }
    });
    observer.observe(node);
    return { destroy() { observer?.unobserve(node); visible.delete(path); } };
  }

  onDestroy(() => observer?.disconnect());

  let localBusy = false;
  let historyBusy = false;
  let localAgain = false;
  let historyAgain = false;

  async function readLocal(force = false) {
    if (!scope || document.hidden) return;
    if (localBusy) { localAgain ||= force; return; }
    const { repo, shown } = scope;
    const now = Date.now();
    const targets = shown.filter((row) => !shell.viewing(row.path) &&
      now - (checkedAt.get(localKey(row)) ?? 0) >= (force ? 400 : checkInterval - 1000));
    if (!targets.length) return;
    localBusy = true;
    try {
      // Small batches bound the work queued before the user scrolls or switches repositories.
      for (let start = 0; start < targets.length; start += 3) {
        if (scope?.repo !== repo || document.hidden) break;
        const batch = targets.slice(start, start + 3).filter((row) =>
          visible.has(row.path) && rows.get(row.path)?.head === row.head && !shell.viewing(row.path));
        if (!batch.length) continue;
        const statuses = await invoke<Record<string, CheckoutStatus>>("worktree_statuses", {
          path: repo, targets: batch.map((row) => row.path),
        }).catch(() => ({} as Record<string, CheckoutStatus>));
        for (const row of batch) {
          const key = localKey(row);
          if (!checkedAt.has(key) && checkedAt.size >= cacheSize) checkedAt.delete(checkedAt.keys().next().value!);
          checkedAt.set(key, now);
          const value = statuses[row.path] ?? null;
          if (!local.has(key) || !shell.same(local.get(key), value)) remember(local, key, value);
        }
      }
    } finally {
      localBusy = false;
      const again = localAgain;
      localAgain = false;
      if (again || scope?.shown !== shown) void readLocal(again);
    }
  }

  async function readHistory() {
    const baseHead = scope?.main?.head;
    if (!baseHead || !scope?.main || document.hidden) return;
    if (historyBusy) { historyAgain = true; return; }
    const { repo, shown, main: base } = scope;
    const now = Date.now();
    const heads = [...new Set(shown.flatMap((row) => row.head && row.head !== baseHead && !row.main ? [row.head] : []))]
      .filter((head) => {
        const key = historyKey(base, head);
        return !history.has(key) || (retryAfter.get(key) ?? Infinity) <= now;
      });
    if (!heads.length) return;
    historyBusy = true;
    try {
      for (let start = 0; start < heads.length; start += 3) {
        if (scope?.repo !== repo || scope.main?.head !== baseHead || document.hidden) break;
        const batch = heads.slice(start, start + 3).filter((head) => scope?.shown.some((row) => row.head === head));
        if (!batch.length) continue;
        const states = await invoke<Record<string, WorktreeIntegration>>("worktree_integrations", {
          path: repo, base: baseHead, heads: batch,
        }).catch(() => ({} as Record<string, WorktreeIntegration>));
        for (const head of batch) {
          const key = historyKey(base, head);
          const value = states[head] ?? null;
          if (!value || value.state === "shallow") {
            if (!retryAfter.has(key) && retryAfter.size >= cacheSize) retryAfter.delete(retryAfter.keys().next().value!);
            retryAfter.set(key, Date.now() + retryInterval);
          } else retryAfter.delete(key);
          if (!history.has(key) || !shell.same(history.get(key), value)) remember(history, key, value);
        }
      }
    } finally {
      historyBusy = false;
      const again = historyAgain;
      historyAgain = false;
      if (again) void readHistory();
    }
  }

  let previousRepo: string | undefined;
  let previousRevision = 0;
  $effect(() => {
    const active = scope;
    if (!active) return;
    const force = active.repo === previousRepo && active.revision !== previousRevision;
    previousRepo = active.repo;
    previousRevision = active.revision;
    const first = window.setTimeout(() => { void readLocal(force); void readHistory(); }, 100);
    const timer = window.setInterval(() => { void readLocal(); void readHistory(); }, checkInterval);
    const resume = () => { void readLocal(true); void readHistory(); };
    window.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", resume);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(timer);
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", resume);
    };
  });

  return {
    observe,
    main: () => main,
    checkout: (row: WorktreeRow) => shell.viewing(row.path) ? current : local.get(localKey(row)),
    integration: (row: WorktreeRow): WorktreeIntegration | null | undefined => {
      if (!main?.head || !row.head || row.main) return undefined;
      if (main.head === row.head) return { state: "same" };
      return history.get(historyKey(main, row.head));
    },
  };
}
