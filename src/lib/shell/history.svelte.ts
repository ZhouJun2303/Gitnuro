import { onMount, tick } from "svelte";
import { invoke } from "../perf";
import { cancelReads, isReadSuperseded, STATUS_READS } from "../read-scheduler";
import { commits, diffs, sampleImages, sampleNotices, samplePulls, sampleReflog, staged as sampleStaged, unstaged as sampleUnstaged, type FileChange } from "../sample";
import { branchGroup, changedRanges, formatWhen, gravatarUrl, markTokens, numberedDiff, rowAtUnit, sameHistory, splitDiff, windowSlice, type SplitRow } from "../view";
import {
    badge,
    type BlameLine,
    type CommandRecord,
    type CommitDetail,
    type CommitRow,
    type ConflictSides,
    type DiffLine,
    type FileDiff,
    type FilePreview,
    type InProgress,
    type MergeState,
    type RefSnapshot,
    type Settings,
    type StatusFile,
    type StatusSnapshot,
    type Suggestion,
    type UpdateNotice,
  } from "../status";
import type { StoredError } from "./types";
import type { ShellState } from "./state.svelte";
import type { CommitSelectionEvent } from "./commitSelection.svelte";
import { closeBaseline } from "./baseline.svelte";

const ERROR_KEY = "awegit-errors";
const PATCH_CACHE_LIMIT = 100;
/** The first page paints the list; older pages follow without blocking it. */
const HISTORY_FIRST_PAGE = 500;
const HISTORY_FILL_PAGE = 5000;

function cachePatch(shell: ShellState, file: string, diff: FileDiff) {
    if (file in shell.patchCache || Object.keys(shell.patchCache).length < PATCH_CACHE_LIMIT) {
      shell.patchCache = { ...shell.patchCache, [file]: diff };
      return;
    }
    const evicted = Object.keys(shell.patchCache)[0];
    const next: Record<string, FileDiff> = {};
    for (const [key, value] of Object.entries(shell.patchCache)) {
      if (key === evicted) continue;
      next[key] = value;
    }
    next[file] = diff;
    shell.patchCache = next;
    if (evicted && shell.patchHeights[evicted] !== undefined) {
      const heights = { ...shell.patchHeights };
      delete heights[evicted];
      shell.patchHeights = heights;
    }
  }

export function readErrorLog(): StoredError[] {
    if (typeof localStorage === "undefined") return [];
    try {
      const parsed = JSON.parse(localStorage.getItem(ERROR_KEY) ?? "[]") as unknown;
      if (!Array.isArray(parsed)) return [];
      return parsed.flatMap((item) => {
        if (!item || typeof item !== "object") return [];
        const row = item as Partial<StoredError>;
        if (typeof row.at !== "number" || typeof row.text !== "string" || typeof row.id !== "number") return [];
        return [{ id: row.id, at: row.at, title: typeof row.title === "string" ? row.title : "", text: row.text, command: typeof row.command === "string" ? row.command : "" }];
      }).slice(0, 200);
    } catch {
      return [];
    }
  }

export function writeErrorLog(items: StoredError[]) {
    if (typeof localStorage === "undefined") return;
    // A full quota must not surface as an unhandled rejection or break the banner
    // that just recorded the error. Keep fewer entries until one write fits.
    for (const limit of [200, 50, 10, 1]) {
      try {
        localStorage.setItem(ERROR_KEY, JSON.stringify(items.slice(0, limit)));
        return;
      } catch {
        /* try a smaller history */
      }
    }
  }

/** A configured upstream survives on a local branch after the remote branch is pruned. */
function upstreamExists(shell: ShellState, upstream: string) {
    return (shell.refs?.branches ?? []).some((branch) => branch.name === upstream)
      || (shell.refs?.remotes ?? []).some((remote) => remote.branches.some((branch) => `${remote.name}/${branch}` === upstream));
  }

export function currentFilterRefs(shell: ShellState) {
    const current = shell.refs?.branches.find((branch) => branch.current);
    if (!current) return [];
    const names = [current.name];
    if (current.upstream && !names.includes(current.upstream) && upstreamExists(shell, current.upstream)) names.push(current.upstream);
    return names;
  }

function defaultBranchHistory(shell: ShellState) {
    return !shell.allBranches && !shell.graphSolo && !shell.graphBranches?.length;
}

export async function loadCommits(shell: ShellState, path: string | undefined, operation?: string, offset = 0, limit = shell.logLimit, background = false, deferRemoteState = false) {
    const order = shell.settings.commitSort === "topo" ? "topo" : "date";
    const query = shell.sideView === "search" ? shell.commitSearch.trim() : "";
    const extra = background ? { __prefetch: true } : {};
    if (shell.worktreeHistory) {
      const head = shell.worktreeHistoryRow?.head;
      if (!head) return [];
      const revs = [head];
      if (shell.worktreeHistory.base) revs.push("^" + shell.worktreeHistory.base);
      return invoke<CommitRow[]>("commit_log", { path, limit, offset, order, revs, ...extra }, undefined, operation);
    }
    if (query && path) {
      return invoke<CommitRow[]>("search_log", {
        path,
        field: shell.commitSearchField,
        scope: shell.commitSearchScope,
        query,
        limit, offset,
        order,
        ...extra,
      }, undefined, operation);
    }
    if (shell.historyFilter) return invoke<CommitRow[]>("file_history", { path, file: shell.historyFilter, limit, offset, ...extra }, undefined, operation);
    if (defaultBranchHistory(shell)) return invoke<CommitRow[]>("commit_log", { path, limit, offset, order, defaultBranch: true, deferRemoteState, ...extra }, undefined, operation);
    const revs = shell.allBranches ? [] : shell.exactRefs();
    if (revs.length > 0) {
      try {
        return await invoke<CommitRow[]>("commit_log", { path, limit, offset, order, revs, ...extra }, undefined, operation);
      } catch (error) {
        if (readCancelled(error) || shell.graphBranches?.length) throw error;
        return invoke<CommitRow[]>("commit_log", { path, limit, offset, all: false, order, ...extra }, undefined, operation);
      }
    }
    return invoke<CommitRow[]>("commit_log", { path, limit, offset, all: true, order, deferRemoteState, ...extra }, undefined, operation);
  }

const moreReads = new WeakSet<ShellState>();
export async function loadMoreHistory(shell: ShellState) {
    if (shell.mode !== "live" || moreReads.has(shell) || historyFills.get(shell)?.active) return;
    moreReads.add(shell);
    const path = shell.repoPath(), openGen = shell.openGen, contextGen = shell.contextGen, statusGen = shell.statusGen;
    const filter = shell.historyFilter, reflog = shell.reflogOn, order = shell.settings.commitSort;
    const search = [shell.sideView, shell.commitSearch, shell.commitSearchField, shell.commitSearchScope, shell.allBranches, ...shell.exactRefs()];
    const current = () => shell.viewing(path) && shell.openGen === openGen && shell.contextGen === contextGen && shell.statusGen === statusGen && shell.historyFilter === filter && shell.reflogOn === reflog && shell.settings.commitSort === order && shell.same(search, [shell.sideView, shell.commitSearch, shell.commitSearchField, shell.commitSearchScope, shell.allBranches, ...shell.exactRefs()]);
    try {
      if (reflog) {
        const rows = await invoke<typeof shell.reflogRows>("reflog", { path, offset: shell.reflogRows.length, limit: 200 });
        if (current()) shell.reflogRows = [...shell.reflogRows, ...rows];
      } else {
        const rows = await loadCommits(shell, path, undefined, shell.commitsLive.length, 200);
        if (!current()) return;
        const existing = new Set(shell.commitsLive.map((row) => row.id));
        shell.commitsLive = [...shell.commitsLive, ...rows.filter((row) => !existing.has(row.id))];
        shell.logLimit = Math.min(100_000, Math.max(shell.logLimit, shell.commitsLive.length));
        shell.historyFillPending = shell.commitsLive.length < shell.logLimit;
        if (shell.historyFillPending) queueHistoryFill(shell);
      }
    } catch (error) { if (current()) shell.actionError = shell.message(error); }
    finally { moreReads.delete(shell); }
}

const historyFills = new WeakMap<ShellState, { token: number; active: boolean }>();

function historyVisible(shell: ShellState) {
    return shell.section === "history" || shell.standalone === "history";
}

/** Inputs that must stay put while older pages stream in. */
function historyInputs(shell: ShellState) {
    return [shell.repoPath(), shell.sideView, shell.commitSearch, shell.commitSearchField, shell.commitSearchScope,
      shell.historyFilter, shell.allBranches, shell.graphBranches, shell.graphSolo, shell.worktreeHistory?.path, shell.worktreeHistory?.base];
}

function historyScope(shell: ShellState) {
    return [...historyInputs(shell), shell.worktreeHistoryRow?.head, ...(shell.allBranches || defaultBranchHistory(shell) ? [] : shell.exactRefs())];
}

/**
 * Older pages load only after the first page has painted. Background priority
 * keeps a long history from holding the slot a diff read needs.
 */
export function queueHistoryFill(shell: ShellState) {
    if (!shell.historyFillPending || shell.mode !== "live" || shell.busy || shell.reflogOn || !historyVisible(shell)) return;
    const path = shell.repoPath();
    if (!path || shell.commitsLive.length === 0 || shell.commitsLive.length >= shell.logLimit) {
      shell.historyFillPending = false;
      return;
    }
    const previous = historyFills.get(shell);
    if (previous?.active) return;
    const state = { token: (previous?.token ?? 0) + 1, active: true };
    historyFills.set(shell, state);
    const openGen = shell.openGen, contextGen = shell.contextGen, statusGen = shell.statusGen;
    const scope = historyScope(shell);
    const current = () => historyFills.get(shell)?.token === state.token
      && historyVisible(shell) && shell.viewing(path)
      && shell.openGen === openGen && shell.contextGen === contextGen && shell.statusGen === statusGen
      && shell.same(scope, historyScope(shell));
    let failed = false;
    void (async () => {
      try {
        while (current() && shell.commitsLive.length < shell.logLimit) {
          const offset = shell.commitsLive.length;
          const want = Math.min(HISTORY_FILL_PAGE, shell.logLimit - offset);
          const rows = await loadCommits(shell, path, undefined, offset, want, true);
          if (!current()) return;
          const known = new Set(shell.commitsLive.map((row) => row.id));
          const fresh = rows.filter((row) => !known.has(row.id));
          if (fresh.length === 0) {
            shell.historyFillPending = false;
            return;
          }
          shell.commitsLive = [...shell.commitsLive, ...fresh];
          if (rows.length < want) {
            shell.historyFillPending = false;
            return;
          }
        }
        if (current()) shell.historyFillPending = false;
      } catch (error) {
        failed = true;
        if (current() && !isReadSuperseded(error)) shell.actionError = shell.message(error);
      } finally {
        state.active = false;
        // A refresh can replace the context while a page is in flight.
        if (!failed && historyFills.get(shell)?.token === state.token && shell.historyFillPending) queueHistoryFill(shell);
      }
    })();
}

type ContextParts = { history: boolean; flow: boolean; deferHistory?: boolean };
const contextReads = new WeakMap<ShellState, { key: string; promise: Promise<void> }>();

function readCancelled(error: unknown) {
    if (isReadSuperseded(error)) return true;
    const text = error instanceof Error ? error.message : String(error);
    return /awegit:cancelled:/i.test(text);
}

export function loadContext(shell: ShellState, operation?: string, parts: ContextParts = { history: true, flow: true }, options: { cancel?: boolean } = {}): Promise<void> {
    // Publishing the status and refs changes the resolved branch scope during an open.
    const key = JSON.stringify([shell.openGen, historyInputs(shell), shell.settings.commitSort, shell.logLimit, parts, operation]);
    const current = contextReads.get(shell);
    if (current?.key === key) return current.promise;
    const path = shell.repoPath();
    // A filter click in another window must not cancel the reads that window is refreshing.
    if (path && options.cancel !== false) cancelReads(path, [...STATUS_READS, "repository_refs", "in_progress", "merge_state"]);
    const promise = readContext(shell, operation, parts).catch((error) => {
      // Changing the branch filter intentionally cancels the previous read.
      // Callers often fire-and-forget this refresh, so an expected cancellation
      // must not surface as an unhandled page error.
      if (readCancelled(error)) return;
      throw error;
    }).finally(() => {
      if (contextReads.get(shell)?.promise === promise) contextReads.delete(shell);
    });
    contextReads.set(shell, { key, promise });
    return promise;
}

async function readContext(shell: ShellState, operation?: string, parts: ContextParts = { history: true, flow: true }) {
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const gen = ++shell.contextGen;
    const current = () => gen === shell.contextGen && openGen === shell.openGen && shell.viewing(path);
    const firstPage = Math.min(shell.logLimit, Math.max(HISTORY_FIRST_PAGE, shell.commitsLive.length));
    // An empty list is still loading. A later status snapshot must not turn that into "no commits".
    const trackLoading = parts.history && shell.commitsLive.length === 0;
    if (trackLoading) shell.historyLoading = true;
    const hasSearch = shell.sideView === "search" && !!shell.commitSearch.trim();
    const simpleScope = !shell.worktreeHistory && !shell.historyFilter && !hasSearch && (shell.allBranches || defaultBranchHistory(shell));
    const deferRemoteState = trackLoading && firstPage <= HISTORY_FIRST_PAGE && simpleScope;
    const markHistory = async () => {
      if (!path || !simpleScope || !current()) return;
      const ids = shell.commitsLive.filter((row) => row.remoteMarksPending).map((row) => row.id);
      if (!ids.length) return;
      const marks = await invoke<{ unpushed: string[]; remoteOnly: string[] }>("commit_remote_marks", {
        path, ids, defaultBranch: defaultBranchHistory(shell), __prefetch: true,
      }, undefined, operation).catch(() => null);
      if (!marks || !current()) return;
      const requested = new Set(ids);
      const unpushed = new Set(marks.unpushed), remoteOnly = new Set(marks.remoteOnly);
      shell.commitsLive = shell.commitsLive.map((row) => row.remoteMarksPending && requested.has(row.id)
        ? { ...row, unpushed: unpushed.has(row.id), remoteOnly: remoteOnly.has(row.id), remoteMarksPending: undefined }
        : row);
    };
    const publishHistory = async () => {
      let rows = await loadCommits(shell, path, operation, 0, firstPage, false, deferRemoteState);
      if (!current()) return;
      if (deferRemoteState) rows = rows.map((row) => ({ ...row, remoteMarksPending: true }));
      if (!sameHistory(shell.commitsLive, rows)) shell.commitsLive = rows;
      shell.historyFillPending = rows.length >= firstPage && firstPage < shell.logLimit;
      if (trackLoading) shell.historyLoading = false;
      await markHistory();
      if (!current()) return;
      if (shell.historyFillPending) queueHistoryFill(shell);
    };
    // Only explicitly selected branches and worktrees need the sidebar's full inventory.
    const earlyHistory = parts.history && !shell.worktreeHistory && (shell.allBranches || defaultBranchHistory(shell) || shell.historyFilter || hasSearch)
      ? Promise.allSettled([publishHistory()]) : null;
    const progress = parts.flow ? Promise.allSettled([(async () => {
      const state = await invoke<InProgress | null>("in_progress", { path }, undefined, operation);
      if (!current()) return;
      const merge = state === "merge"
        ? await invoke<MergeState | null>("merge_state", { path }, undefined, operation).catch(() => null)
        : null;
      if (!current()) return;
      shell.progress = state;
      if (!sameMergeState(shell.mergeState, merge)) shell.mergeState = merge;
      if (merge) fillMergeProgress(shell, merge);
      else clearMergeProgress(shell);
    })()]) : null;
    try {
    const nextRefs = await invoke<RefSnapshot>("repository_refs", { path }, undefined, operation);
    if (!current()) return;
    const { revision, ...visibleRefs } = nextRefs;
    const refsChanged = !shell.same(shell.refs, visibleRefs);
    if (!parts.history && !parts.deferHistory) {
      if (refsChanged) {
        if (defaultBranchHistory(shell) && !shell.worktreeHistory && !shell.historyFilter && !hasSearch) {
          const previousTips = shell.refs?.currentHistoryTips;
          const nextTips = nextRefs.currentHistoryTips;
          if (!previousTips || !nextTips || !shell.same(previousTips, nextTips)) parts = { ...parts, history: true };
        } else {
          const loaded = new Set(shell.commitsLive.map((row) => row.id));
          const previousTips = shell.refs?.labels ?? {};
          if (Object.keys(nextRefs.labels ?? {}).some((id) => !loaded.has(id) && !Object.hasOwn(previousTips, id))) parts = { ...parts, history: true };
        }
      }
      const detached = (refs: RefSnapshot | null) => (refs?.worktrees ?? []).filter((row) => row.detached).map((row) => row.head);
      const scoped = shell.worktreeHistory;
      const nextHead = nextRefs.worktrees.find((row) => shell.jobKey(row.path) === shell.jobKey(scoped?.path))?.head;
      if ((shell.allBranches && !shell.same(detached(shell.refs), detached(nextRefs))) ||
        (scoped && (nextHead !== shell.worktreeHistoryRow?.head || (!!scoped.base && !shell.same(shell.refs?.labels, nextRefs.labels))))) {
        parts = { ...parts, history: true };
      }
    }
    if (refsChanged) shell.refs = visibleRefs;
    if (!parts.history && refsChanged && nextRefs.labels) {
      const labels = nextRefs.labels;
      const localNames = new Set(nextRefs.branches.map((branch) => branch.name));
      const remoteNames = new Set(nextRefs.remotes.flatMap((remote) => remote.branches.map((branch) => `${remote.name}/${branch}`)));
      const byId = new Map(shell.commitsLive.map((row) => [row.id, row]));
      const ancestors = async (names: Set<string>) => {
        const found = new Set<string>();
        const queue = Object.entries(labels).filter(([, labels]) => labels.some((label) => names.has(label))).map(([id]) => id);
        for (let index = 0; index < queue.length; index++) {
          const id = queue[index]; if (found.has(id)) continue;
          found.add(id); queue.push(...(byId.get(id)?.parents ?? []));
          if (index % 1000 === 999) await new Promise<void>((resolve) => setTimeout(resolve, 0));
          if (gen !== shell.contextGen || openGen !== shell.openGen) return found;
        }
        return found;
      };
      const [local, remote] = await Promise.all([ancestors(localNames), ancestors(remoteNames)]);
      if (gen !== shell.contextGen || openGen !== shell.openGen || !shell.viewing(path)) return;
      const rows: CommitRow[] = [];
      for (let index = 0; index < shell.commitsLive.length; index++) {
        const row = shell.commitsLive[index], refs = labels[row.id] ?? [];
        const unpushed = remote.has(row.id) ? false : local.has(row.id) ? true : row.unpushed;
        const remoteOnly = local.has(row.id) ? false : remote.has(row.id) ? true : row.remoteOnly;
        rows.push(shell.same(row.refs, refs) && row.unpushed === unpushed && row.remoteOnly === remoteOnly ? row : { ...row, refs, unpushed, remoteOnly });
        if (index % 1000 === 999) await new Promise<void>((resolve) => setTimeout(resolve, 0));
      }
      if (gen !== shell.contextGen || openGen !== shell.openGen || !shell.viewing(path)) return;
      if (rows.some((row, index) => row !== shell.commitsLive[index])) shell.commitsLive = rows;
    }
    if (shell.graphBranches?.length) {
      const available = new Set([
        ...nextRefs.branches.map((branch) => branch.name),
        ...nextRefs.remotes.flatMap((remote) => remote.branches.map((branch) => `${remote.name}/${branch}`)),
        ...nextRefs.tags.map((tag) => tag.name),
        ...nextRefs.tags.map((tag) => `refs/tags/${tag.name}`),
      ]);
      const remaining = shell.graphBranches.filter((name) => available.has(name));
      if (remaining.length !== shell.graphBranches.length) {
        shell.graphBranches = remaining;
        if (!remaining.length) shell.allBranches = true;
      }
    }
    shell.signOff = nextRefs.signOffSet ? !!nextRefs.signOff : shell.settings.signOff;
    const results = await Promise.all([
      earlyHistory ?? Promise.allSettled([parts.history ? publishHistory() : markHistory()]),
      progress ?? [],
    ]);
    if (!current()) return;
    for (const [result] of results) {
      if (result?.status === "rejected") throw result.reason;
    }
    shell.contextRevision = revision ?? 0;
    } finally {
      if (trackLoading && shell.contextGen === gen) shell.historyLoading = false;
    }
  }

function sameMergeState(left: MergeState | null, right: MergeState | null) {
    if (left === right) return true;
    if (!left || !right) return false;
    if (left.source !== right.source || left.into !== right.into || left.files.length !== right.files.length) return false;
    return left.files.every((file, index) => {
      const other = right.files[index];
      return file.status === other?.status && file.path === other?.path && file.previousPath === other?.previousPath;
    });
  }

/** Fill the composer for a paused merge without replacing a draft the user wrote. */
function fillMergeProgress(shell: ShellState, state: MergeState) {
    const summary = shell.tr("dialog.mergeTitleLine", { source: state.source, into: state.into });
    if (!shell.summary.trim() || shell.summary === shell.mergeProgressAutoSummary) shell.summary = summary;
    shell.mergeProgressAutoSummary = summary;
  }

function clearMergeProgress(shell: ShellState) {
    if (shell.mergeProgressAutoSummary && shell.summary === shell.mergeProgressAutoSummary) shell.summary = "";
    shell.mergeProgressAutoSummary = "";
  }


export async function previewCherry(shell: ShellState, rev: string, record: boolean, summary = "") {
    const path = shell.repoPath(), openGen = shell.openGen;
    const target = summary ? `${rev.slice(0, 7)} "${summary}"` : rev.slice(0, 7);
    const note = record ? ` ${shell.tr("dialog.cherryPickRecordNote")}` : "";
    const intro = `${shell.tr("dialog.cherryPickBody")}${note}`;
    const title = shell.tr(record ? "menu.cherryPickRecord" : "menu.cherryPick");
    shell.ask(title, intro, () => void shell.mutate({ action: "cherryPick", rev, record }), [], { subject: target, detail: shell.tr("chrome.reading") });
    const owner = shell.confirmAsk;
    const text = await invoke<string>("cherry_preview", { path, rev }).catch(() => "");
    if (owner && shell.confirmAsk === owner && openGen === shell.openGen && shell.viewing(path)) {
      shell.confirmAsk = { ...owner, detail: text.trim().replace(/^[0-9a-f]{40,64}\s*/i, "").trim() };
    }
  }

export function showSideRefs(shell: ShellState) {
    const restore = shell.sideView === "search" && shell.commitSearch.trim() !== "";
    shell.sideView = "refs";
    shell.commitSearchOpen = false;
    shell.commitSearchGen += 1;
    window.clearTimeout(shell.commitSearchTimer);
    const path = shell.repoPath();
    if (path) cancelReads(path);
    void tick().then(() => shell.sideFilter?.focus());
    if (restore && shell.mode === "live") void shell.loadContext();
  }

export function showSideSearch(shell: ShellState) {
    shell.sideView = "search";
    shell.section = "history";
    shell.commitSearchOpen = false;
    void tick().then(() => shell.commitSearchEl?.focus());
    if (shell.commitSearch.trim() && shell.mode === "live") queueCommitSearch(shell);
  }

export function queueCommitSearch(shell: ShellState) {
    window.clearTimeout(shell.commitSearchTimer);
    const gen = ++shell.commitSearchGen;
    const path = shell.repoPath();
    if (path) cancelReads(path);
    shell.commitSearchTimer = window.setTimeout(() => {
      if (gen !== shell.commitSearchGen || shell.sideView !== "search" || shell.mode !== "live") return;
      void refreshSearchedCommits(shell, gen);
    }, 200);
  }

export function pickCommitSearch(shell: ShellState, field: "message" | "author" | "path" | "diff") {
    shell.commitSearchField = field;
    shell.commitSearchOpen = false;
    queueCommitSearch(shell);
    void tick().then(() => shell.commitSearchEl?.focus());
  }

export function pickCommitScope(shell: ShellState, scope: "repository" | "branch") {
    shell.commitSearchScope = scope;
    shell.commitSearchOpen = false;
    queueCommitSearch(shell);
    void tick().then(() => shell.commitSearchEl?.focus());
  }

async function refreshSearchedCommits(shell: ShellState, gen: number) {
    const path = shell.repoPath();
    const firstPage = Math.min(shell.logLimit, HISTORY_FIRST_PAGE);
    try {
      const rows = await loadCommits(shell, path, undefined, 0, firstPage);
      if (gen !== shell.commitSearchGen) return;
      if (!sameHistory(shell.commitsLive, rows)) shell.commitsLive = rows;
      shell.historyFillPending = rows.length >= firstPage && firstPage < shell.logLimit;
      if (shell.historyFillPending) queueHistoryFill(shell);
    } catch (error) {
      if (gen !== shell.commitSearchGen) return;
      shell.actionError = shell.message(error);
    }
  }

export async function searchContent(shell: ShellState, kind: string, needle: string) {
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const query = shell.commitQuery;
    const gen = ++shell.contentSearchGen;
    const current = () => gen === shell.contentSearchGen && openGen === shell.openGen
      && shell.repoPath() === path && shell.commitQuery === query;
    if (path) cancelReads(path);
    try {
      const hits = await invoke<{ id: string; shortId: string; summary: string }[]>("search_commits", { path, kind, needle });
      if (current()) shell.contentHits = hits;
    } catch (error) {
      if (!current()) return;
      shell.actionError = shell.message(error);
      shell.contentHits = [];
    }
  }

/** `On <branch>: …` and `WIP on <branch>: …` split into a branch plate and a stash plate. */
export function stashParts(summary: string, refs: string[] = []): { branch: string; message: string } | null {
  const match = /^(?:WIP )?on ([^:]+): (.*)$/i.exec(summary.trim());
  if (match) return { branch: match[1].trim(), message: match[2] };
  if (refs.some((label) => label === "stash" || label.startsWith("stash"))) return { branch: "", message: summary };
  return null;
}

let refKindCache: { refs: RefSnapshot | null; branches: Set<string>; tags: Set<string> } = {
  refs: null,
  branches: new Set(),
  tags: new Set(),
};

export function refKind(shell: ShellState, label: string) {
    if (label === "stash" || label.startsWith("stash")) return "stash";
    if (refKindCache.refs !== shell.refs) {
      refKindCache = {
        refs: shell.refs,
        branches: new Set((shell.refs?.branches ?? []).map((branch) => branch.name)),
        tags: new Set((shell.refs?.tags ?? []).map((tag) => tag.name)),
      };
    }
    if (refKindCache.branches.has(label)) return "local";
    if (refKindCache.tags.has(label)) return "tag";
    if (label.includes("/")) return "remote";
    if (/^v?\d/.test(label)) return "tag";
    return "local";
  }

export type RefLabels = { branch: string[]; plain: string[]; branchSet: ReadonlySet<string> };

const refLabelsCache = new WeakMap<object, { refs: RefSnapshot | null; value: RefLabels }>();

export function refLabels(shell: ShellState, labels: string[]): RefLabels {
    const cached = refLabelsCache.get(labels);
    if (cached?.refs === shell.refs) return cached.value;
    const seen = new Set<string>();
    const branch: string[] = [];
    const plain: string[] = [];
    for (const label of labels) {
      if (seen.has(label)) continue;
      seen.add(label);
      const kind = shell.refKind(label);
      if (kind === "local" || kind === "remote") branch.push(label);
      else plain.push(label);
    }
    const value = { branch, plain, branchSet: new Set(branch) };
    refLabelsCache.set(labels, { refs: shell.refs, value });
    return value;
  }

export function branchRefLabels(shell: ShellState, labels: string[]) {
    return refLabels(shell, labels).branch;
  }

export function plainRefLabels(shell: ShellState, labels: string[]) {
    return refLabels(shell, labels).plain;
  }

/** Revisions the history should walk while “checked branches only” is on. */
export function exactRefs(shell: ShellState): string[] {
    if (shell.graphBranches?.length) {
      const names = new Set(shell.graphBranches);
      const locals = new Set<string>();
      const remotes = new Set<string>();
      for (const branch of shell.refs?.branches ?? []) locals.add(branch.name);
      for (const remote of shell.refs?.remotes ?? []) {
        for (const branch of remote.branches) remotes.add(`${remote.name}/${branch}`);
      }
      for (const branch of shell.refs?.branches ?? []) {
        const upstream = branch.upstream;
        if (names.has(branch.name) && upstream && (locals.has(upstream) || remotes.has(upstream)) && !shell.refHidden(upstream)) names.add(upstream);
      }
      return [...names].map((name) => locals.has(name) ? `refs/heads/${name}` : remotes.has(name) ? `refs/remotes/${name}` : name);
    }
    const visible = (name: string, forced: boolean) => forced || !shell.refHidden(name);
    if (shell.graphSolo) {
      const names = [shell.graphSolo];
      const local = shell.refs?.branches.find((branch) => branch.name === shell.graphSolo);
      if (local?.upstream && !names.includes(local.upstream) && upstreamExists(shell, local.upstream)) names.push(local.upstream);
      return names.filter((name, index) => visible(name, index === 0));
    }
    return shell.currentFilterRefs().filter((name, index) => visible(name, index === 0)).map((name, index) =>
      index === 0 || shell.refs?.branches.some((branch) => branch.name === name) ? "refs/heads/" + name : "refs/remotes/" + name);
  }

export function soloBranch(shell: ShellState, name: string) {
    shell.worktreeHistory = null;
    const selected = shell.allBranches ? [] : shell.graphBranches?.length ? shell.graphBranches : shell.graphSolo ? [shell.graphSolo] : [];
    shell.graphBranches = selected.includes(name) ? selected.filter((item) => item !== name) : [...selected, name];
    shell.graphSolo = null;
    shell.allBranches = shell.graphBranches.length === 0;
    if (shell.mode === "live") void shell.loadContext();
  }

export function toggleHistoryScope(shell: ShellState) {
    shell.worktreeHistory = null;
    shell.allBranches = !shell.allBranches;
    if (shell.allBranches) {
      shell.graphSolo = null;
      shell.graphBranches = [];
    }
    if (shell.mode === "live") void shell.loadContext();
  }

export function clearHistoryFilter(shell: ShellState) {
    shell.worktreeHistory = null;
    shell.allBranches = true;
    shell.graphSolo = null;
    shell.graphBranches = [];
    shell.historyFilter = "";
    shell.shareHistoryScope();
    if (shell.mode === "live") void shell.loadContext(undefined, { history: true, flow: true }, { cancel: shell.standalone !== "commits" });
  }

export function isCommitUnpushed(shell: ShellState, commit: { unpushed?: boolean; refs?: string[]; badges?: string[]; id?: string }) {
    if (commit.unpushed === true) return true;
    if (commit.refs?.includes("stash") || commit.badges?.includes("stash") || commit.id?.startsWith("stash@")) return true;
    return false;
  }

export async function showReflog(shell: ShellState) {
    const gen = ++shell.reflogGen;
    shell.reflogOn = !shell.reflogOn;
    shell.treeOn = false;
    if (!shell.reflogOn || shell.mode !== "live") return;
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const current = () => gen === shell.reflogGen && shell.reflogOn && openGen === shell.openGen && shell.viewing(path);
    try {
      const rows = await invoke<typeof shell.reflogRows>("reflog", { path, limit: 200 });
      if (current()) shell.reflogRows = rows;
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  }

export async function openTreeFile(shell: ShellState, file: string) {
    if (!shell.selectedCommit) return;
    const path = shell.repoPath();
    const rev = shell.selectedCommit;
    const gen = shell.patchGen;
    const openGen = shell.openGen;
    shell.historyFile = file;
    shell.blobTop = 0;
    const current = () => shell.historyFile === file && shell.selectedCommit === rev && shell.patchGen === gen && shell.openGen === openGen && shell.viewing(path);
    try {
      const view = await invoke<{ binary: boolean; text: string; preview: FilePreview | null; truncated?: boolean }>("blob_view", { path, rev, file });
      if (!current()) return;
      shell.treeBinary = view.binary && !view.preview && !view.text;
      shell.treeTruncated = view.truncated === true;
      if (view.preview) {
        shell.imageOld = null;
        shell.imageNew = view.preview.dataUrl;
        shell.preview = view.preview;
        shell.treeText = "";
      } else {
        shell.treeText = view.text;
        shell.preview = null;
      }
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  }

export async function compareDrops(shell: ShellState) {
    if (shell.drops.length !== 2) return;
    closeBaseline(shell);
    const [from, to] = shell.drops;
    const path = shell.repoPath();
    const openGen = shell.openGen;
    shell.comparePair = [from, to];
    shell.resetCommitView();
    const gen = shell.patchGen;
    const current = () => gen === shell.patchGen && openGen === shell.openGen && shell.viewing(path);
    await shell.withWork(shell.tr("chrome.readingCommit"), async () => {
      try {
        const files = await invoke<StatusFile[]>("compare_files", { path, from, to });
        if (!current()) return;
        shell.commitFiles = files;
        shell.selectedCommit = to;
        shell.historyFile = files[0]?.path ?? null;
        if (shell.historyFile) await shell.pickCommitFile(shell.historyFile);
      } catch (error) {
        if (current()) shell.actionError = shell.message(error);
      }
    });
  }

export async function selectCommit(shell: ShellState, id: string, event?: CommitSelectionEvent) {
    closeBaseline(shell);
    const next = shell.commitSelection.select(id, shell.selectedCommit, shell.historyItems, event);
    if (event?.shiftKey) shell.drops = [...(shell.commitSelection.ids ?? [])];
    if (!next) {
      shell.selectedCommit = null;
      shell.comparePair = null;
      shell.commitDetail = null;
      shell.commitFiles = [];
      shell.blameLines = null;
      shell.resetCommitView();
      return;
    }
    if ((event?.ctrlKey || event?.metaKey) && next === shell.selectedCommit) return;
    id = next;
    shell.comparePair = null;
    shell.selectedCommit = id;
    const rowAt = shell.historyItems.findIndex((row) => row.id === id);
    if (rowAt >= 0) shell.selectedIndex = rowAt;
    shell.blameLines = null;
    shell.resetCommitView();
    shell.emitCommitFocus(id);
    // The list-only window keeps the other window's detail in step and loads none of its own.
    if (shell.standalone === "commits") return;
    const gen = shell.patchGen;
    const row = shell.commitsLive.find((commit) => commit.id === id);
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const current = () => gen === shell.patchGen && shell.selectedCommit === id && openGen === shell.openGen && shell.viewing(path);
    await shell.withWork(shell.tr("chrome.readingCommit"), async () => {
    shell.commitDetail = {
      id,
      body: "",
      summary: row?.summary ?? "",
      author: row?.author ?? "",
      authorEmail: row?.email ?? "",
      authorAt: row?.at ?? 0,
      committer: row?.author ?? "",
      committerEmail: row?.email ?? "",
      committerAt: row?.at ?? 0,
      parents: row?.parents ?? [],
    };
    try {
      const detailTask = invoke<CommitDetail>("commit_detail", { path, id })
        .then((detail) => {
          if (!current()) return;
          shell.commitDetail = detail;
        })
        .catch((error) => {
          if (current()) shell.actionError = shell.message(error);
        });
      const files = await invoke<StatusFile[]>("commit_files", { path, id });
      if (!current()) {
        await detailTask;
        return;
      }
      shell.commitFiles = files;
      const file = files[0]?.path ?? null;
      shell.historyFile = file;
      const diff = file
        ? await invoke<FileDiff>("show_commit_file", {
            path,
            id,
            file,
            unified: shell.settings.showEntireFile ? 100000 : (shell.settings.diffContext ?? 3),
            ignoreSpace: shell.settings.ignoreSpace,
          })
        : null;
      if (!current() || shell.historyFile !== file) {
        await detailTask;
        return;
      }
      shell.historyDiff = diff;
      if (file && diff) {
        shell.patchCache = { [file]: diff };
        shell.patchVersion += 1;
        shell.patchHeights = {};
        shell.openPatches = [];
      }
      await detailTask;
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
    });
    // Keep the tab the user last chose: load its data for the new commit.
    if (current() && (shell.historyTab === "changes" || shell.historyTab === "tree")) await openHistoryTab(shell, shell.historyTab);
  }

export async function pickCommitFile(shell: ShellState, file: string, select = true) {
    const gen = shell.patchGen;
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const id = shell.selectedCommit;
    const pair = shell.comparePair;
    const current = () => gen === shell.patchGen && openGen === shell.openGen && shell.viewing(path);
    if (select) shell.historyFile = file;
    const cached = shell.patchCache[file];
    if (cached) {
      if (select) shell.historyDiff = cached;
      return;
    }
    if (select) shell.historyDiff = null;
    if (!pair && !id) return;
    await shell.withWork(shell.tr("chrome.readingFile"), async () => {
      try {
        const diff = pair
          ? await invoke<FileDiff>("compare_file", {
              path,
              from: pair[0],
              to: pair[1],
              file,
              unified: shell.settings.showEntireFile ? 100000 : (shell.settings.diffContext ?? 3),
              ignoreSpace: shell.settings.ignoreSpace,
            })
          : await invoke<FileDiff>("show_commit_file", {
              path,
              id: id ?? "",
              file,
              unified: shell.settings.showEntireFile ? 100000 : (shell.settings.diffContext ?? 3),
              ignoreSpace: shell.settings.ignoreSpace,
            });
        if (!current()) return;
        cachePatch(shell, file, diff);
        shell.patchVersion += 1;
        if (shell.historyFile === file) shell.historyDiff = diff;
        // Every loaded patch must replace its measured placeholder, including background reads.
        if (shell.patchHeights[file] !== undefined) {
          const heights = { ...shell.patchHeights };
          delete heights[file];
          shell.patchHeights = heights;
        }
      } catch (error) {
        if (current() && (shell.historyFile === file || shell.openPatchSet.has(file))) shell.actionError = shell.message(error);
      }
    });
  }

export async function ensurePatch(shell: ShellState, file: string) {
    if (shell.mode !== "live" || shell.patchCache[file] || (!shell.selectedCommit && !shell.comparePair)) return;
    await pickCommitFile(shell, file, false);
  }

/** Reload commit and file-history patches after a shared diff option changes. */
export function reloadHistoryPatches(shell: ShellState) {
    if (shell.mode !== "live" || (!shell.selectedCommit && !shell.comparePair)) return;
    if (!shell.historyDiff && Object.keys(shell.patchCache).length === 0) return;
    const selected = shell.historyFile;
    const open = [...shell.openPatches];
    shell.patchGen += 1;
    shell.patchCache = {};
    shell.patchVersion += 1;
    shell.patchHeights = {};
    shell.clearPatchQueue();
    shell.historyDiff = null;
    if (selected) void pickCommitFile(shell, selected, true);
    for (const file of open) {
      if (file !== selected) shell.requestPatch(file);
    }
  }

export function togglePatch(shell: ShellState, path: string) {
    if (shell.openPatchSet.has(path)) {
      shell.openPatches = shell.openPatches.filter((item) => item !== path);
      return;
    }
    shell.openPatches = [...shell.openPatches, path];
    shell.historyFile = path;
    shell.requestPatch(path);
  }

export async function toggleAllPatches(shell: ShellState) {
    const paths = shell.commitShown.map((file) => file.path);
    if (paths.length > 0 && paths.every((path) => shell.openPatchSet.has(path))) {
      shell.openPatches = [];
      return;
    }
    // Opening every file only mounts the visible patches; each body loads as it scrolls in.
    shell.openPatches = paths;
    const first = shell.historyFile ?? paths[0];
    if (first) shell.requestPatch(first);
  }

export async function showFileHistory(shell: ShellState, file: string) {
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const gen = ++shell.contextGen;
    shell.historyFilter = file;
    shell.section = "history";
    const current = () => gen === shell.contextGen && openGen === shell.openGen && shell.historyFilter === file && shell.viewing(path);
    try {
      const rows = await invoke<CommitRow[]>("file_history", { path, file, limit: 200 });
      if (!current()) return;
      shell.commitsLive = rows;
      shell.historyTop = 0;
      const first = rows[0];
      if (first) {
        await shell.selectCommit(first.id);
        if (current() && shell.selectedCommit === first.id) await shell.pickCommitFile(file);
      } else {
        shell.selectedCommit = null;
        shell.historyDiff = null;
      }
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  }

export function formatCommitDate(shell: ShellState, at: number, fallback = "") {
    if (!at) return fallback;
    if (shell.settings.dateRelative && fallback) return fallback;
    let base = shell.settings.dateFormat.trim() || (shell.activeLocale === "zh" ? "yyyy年MM月dd日 HH:mm" : "dd MMM yyyy HH:mm");
    if (!/[Hh]{2}[:.]?mm/.test(base)) base += shell.settings.date24h ? " HH:mm" : " hh:mm A";
    const pattern = shell.settings.date24h ? base : base.replace(/HH:mm/g, "hh:mm A");
    return formatWhen(at, pattern, shell.settings.date24h) || fallback;
  }

export function forkWhen(shell: ShellState, at: number) {
    return formatCommitDate(shell, at);
  }

export function forkWhenFull(shell: ShellState, at: number) {
    const clock = shell.forkWhen(at);
    if (!clock) return "";
    const date = new Date(at * 1000);
    const seconds = String(date.getSeconds()).padStart(2, "0");
    const offset = -date.getTimezoneOffset();
    const sign = offset >= 0 ? "+" : "-";
    const abs = Math.abs(offset);
    const hours = String(Math.floor(abs / 60)).padStart(2, "0");
    const minutes = String(abs % 60).padStart(2, "0");
    return `${clock}:${seconds} ${sign}${hours}:${minutes}`;
  }

export function commitSubject(shell: ShellState) {
    return shell.commitDetail?.summary || (shell.mode === "live" ? shell.selectedCommitRow?.summary : shell.sampleRows.find((row) => row.id === shell.selectedCommit)?.summary) || "";
  }

export function commitAuthorName(shell: ShellState) {
    return shell.commitDetail?.author || (shell.mode === "live" ? shell.selectedCommitRow?.author : shell.sampleRows.find((row) => row.id === shell.selectedCommit)?.author) || "";
  }

export function commitWhenShort(shell: ShellState) {
    if (shell.commitDetail?.authorAt) return shell.forkWhen(shell.commitDetail.authorAt);
    if (shell.mode === "live") {
      const row = shell.selectedCommitRow;
      return row?.at ? shell.forkWhen(row.at) : (row?.when ?? "");
    }
    return shell.sampleRows.find((row) => row.id === shell.selectedCommit)?.when ?? "";
  }

export function commitRefs(shell: ShellState) {
    if (shell.mode === "live") return shell.selectedCommitRow?.refs ?? [];
    return shell.sampleRows.find((row) => row.id === shell.selectedCommit)?.badges ?? [];
  }

/** Source and target branch names for a merge commit, when its message names them. */
export function mergeRoute(shell: ShellState) {
    const detail = shell.commitDetail;
    if (!detail || detail.parents.length < 2) return null;
    const summary = detail.summary.trim();
    let match = /^Merge (?:remote-tracking )?branch '([^']+)'(?:\s+of\s+\S+)?(?:\s+into\s+(.+))?$/i.exec(summary);
    if (!match) match = /^Merge pull request #\d+ from (.+?)(?:\s+into\s+(.+))?$/i.exec(summary);
    if (!match) match = /^(?:合并|压缩合并)\s+(.+?)\s+到\s+(.+)$/.exec(summary);
    if (!match) match = /^Merge\s+(.+?)\s+into\s+(.+)$/i.exec(summary);
    if (!match) return null;
    const source = (match[1] ?? "").trim();
    if (!source) return null;
    const into = (match[2] ?? "").trim() || shell.commitRefs()[0] || "";
    return { source, into };
  }

export function differentCommitter(shell: ShellState, detail: CommitDetail | null) {
    if (!detail?.committer && !detail?.committerEmail) return false;
    return detail.author.trim().toLowerCase() !== detail.committer.trim().toLowerCase() || detail.authorEmail.trim().toLowerCase() !== detail.committerEmail.trim().toLowerCase();
  }

export function resetCommitView(shell: ShellState) {
    shell.patchGen += 1;
    shell.patchCache = {};
    shell.patchVersion += 1;
    shell.patchHeights = {};
    shell.openPatches = [];
    shell.clearPatchQueue();
    shell.treePaths = [];
    shell.treeText = "";
    shell.treeCollapsed = [];
    shell.treePrepared = null;
    shell.treeBinary = false;
    shell.treeTruncated = false;
    shell.preview = null;
    shell.blobTop = 0;
    shell.commitCollapsed = [];
    shell.historyFile = null;
    shell.historyDiff = null;
  }

const avatarColors = {
  apple: ["#5b8def", "#e07a3d", "#3aa76d", "#c45b8a", "#7a6ad8", "#c9a227", "#d16464"],
  light: ["#e5dcf0", "#f1dfce", "#d4e9de", "#efd9df", "#d8e1ee", "#efe4c5", "#d4e6e8"],
  dark: ["#554665", "#604735", "#36564d", "#644451", "#404f69", "#575035", "#35535b"],
};

export function avatarColor(shell: ShellState, name: string) {
    const colors = avatarColors[shell.appliedTheme];
    let hash = 0;
    for (const ch of name) hash = (hash + ch.charCodeAt(0)) % colors.length;
    return colors[hash] ?? colors[0];
  }

export function issueHref(shell: ShellState, token: string) {
    if (token.startsWith("http")) return token;
    if (!token.startsWith("#")) return "";
    const remote = shell.refs?.remotes.find((item) => item.url)?.url ?? "";
    const number = token.slice(1);
    const github = remote.match(/github\.com[:/]([^/\s]+\/[^/\s.]+)/i);
    if (github) return `https://github.com/${github[1].replace(/\.git$/, "")}/issues/${number}`;
    const gitlab = remote.match(/gitlab[^/:]*[:/]([^/\s]+\/[^/\s.]+)/i);
    if (gitlab) return `https://gitlab.com/${gitlab[1].replace(/\.git$/, "")}/-/issues/${number}`;
    return "";
  }

export function linkParts(shell: ShellState, text: string) {
    if (!shell.settings.highlightIssues) return [{ text, href: "" }];
    const parts: { text: string; href: string }[] = [];
    const pattern = /https?:\/\/[^\s]+|#\d+/g;
    let cursor = 0;
    for (const match of text.matchAll(pattern)) {
      const index = match.index ?? 0;
      if (index > cursor) parts.push({ text: text.slice(cursor, index), href: "" });
      const token = match[0];
      parts.push({ text: token, href: shell.issueHref(token) });
      cursor = index + token.length;
    }
    if (cursor < text.length) parts.push({ text: text.slice(cursor), href: "" });
    return parts.length > 0 ? parts : [{ text, href: "" }];
  }

export async function openHistoryTab(shell: ShellState, tab: "commit" | "changes" | "tree") {
    if (shell.baseline) closeBaseline(shell);
    shell.historyTab = tab;
    shell.saveLayoutState({ historyTab: tab });
    if (!shell.selectedCommit) return;
    if (tab === "changes" && shell.historyFile) shell.commitCollapsed = shell.expandParents(shell.historyFile, shell.commitCollapsed);
    if (tab === "changes") {
      shell.revealSelectedRow();
      return;
    }
    if (tab !== "tree") return;
    if (shell.mode === "live" && shell.treePaths.length === 0) {
      const rev = shell.selectedCommit;
      const path = shell.repoPath();
      const gen = shell.patchGen;
      const openGen = shell.openGen;
      const current = () => shell.selectedCommit === rev && shell.patchGen === gen && shell.openGen === openGen && shell.viewing(path);
      try {
        const paths = await invoke<string[]>("commit_tree", { path, rev });
        if (!current()) return;
        shell.treePaths = paths;
      } catch (error) {
        if (current()) shell.actionError = shell.message(error);
        return;
      }
    }
    const paths = shell.mode === "live" ? shell.treePaths : shell.sampleTree;
    const file = shell.selectedTreeFile;
    if (shell.treePrepared !== shell.selectedCommit) {
      shell.treeCollapsed = shell.collapseTreeExcept(paths, file);
      shell.treePrepared = shell.selectedCommit;
    } else if (file) {
      shell.treeCollapsed = shell.expandParents(file, shell.treeCollapsed);
    }
    if (shell.mode === "live" && shell.historyTab === "tree" && file && !shell.treeText && !shell.preview) void shell.openTreeFile(file);
    shell.revealSelectedRow();
  }

export function selectSample(shell: ShellState, id: string, event?: CommitSelectionEvent) {
    closeBaseline(shell);
    const next = shell.commitSelection.select(id, shell.selectedCommit, shell.sampleShown, event);
    if (!next) {
      shell.selectedCommit = null;
      shell.selectedPath = null;
      shell.commitDetail = null;
      shell.commitFiles = [];
      shell.resetCommitView();
      return;
    }
    id = next;
    const commit = shell.sampleRows.find((row) => row.id === id);
    shell.selectedCommit = id;
    shell.selectedPath = id;
    shell.resetCommitView();
    shell.historyFile = commit?.files[0]?.path ?? null;
    shell.commitFiles = (commit?.files ?? []).map((file) => ({ path: file.path, kind: file.kind === "A" ? "added" : file.kind === "D" ? "deleted" : "modified", previousPath: null }));
    const at = Math.floor(Date.now() / 1000) - 7200;
    shell.commitDetail = {
      id,
      summary: commit?.summary ?? "",
      body: "",
      author: commit?.author ?? "",
      authorEmail: "jun@example.com",
      authorAt: at,
      committer: commit?.author ?? "",
      committerEmail: "jun@example.com",
      committerAt: at,
      parents: commit?.parents ?? [],
    };
    shell.openPatches = [];
    if (shell.selectedCommit === id && (shell.historyTab === "changes" || shell.historyTab === "tree")) void openHistoryTab(shell, shell.historyTab);
  }

export function whenLabel(shell: ShellState, commit: CommitRow) {
    return formatCommitDate(shell, commit.at, commit.when);
  }

const historyScrollToken = new WeakMap<ShellState, number>();

export function scrollToCommit(shell: ShellState, id: string, index = -1) {
    if (shell.mode === "sample") {
      const node = shell.historyEl?.querySelector<HTMLElement>(`[data-commit-id="${CSS.escape(id)}"]`);
      node?.scrollIntoView({ block: "nearest" });
      return;
    }
    if (index < 0) index = shell.historyItems.findIndex((commit) => commit.id === id);
    if (index < 0) return;
    const row = shell.rowCommit || 28;
    const node = shell.historyEl;
    const view = node?.clientHeight || shell.historyHeight || 0;
    const target = index * row;
    const top = Math.max(0, target - Math.max(0, (view - row) / 2));
    const current = node?.scrollTop ?? shell.historyTop;
    const padding = row;
    if (view > 0 && target >= current + padding && target + row <= current + view - padding) {
      if (Math.abs(shell.historyTop - current) > 1) shell.historyTop = current;
      return;
    }
    shell.historyTop = top;
    if (!node) return;
    const token = (historyScrollToken.get(shell) ?? 0) + 1;
    historyScrollToken.set(shell, token);
    let tries = 0;
    const apply = () => {
      if (historyScrollToken.get(shell) !== token || shell.historyEl !== node) return;
      tries += 1;
      const height = node.clientHeight || view;
      const nextTop = Math.max(0, target - Math.max(0, (height - row) / 2));
      const max = Math.max(0, node.scrollHeight - node.clientHeight);
      const next = Math.min(nextTop, max);
      if (Math.abs(node.scrollTop - next) > 1) node.scrollTop = next;
      if (shell.historyTop !== nextTop) shell.historyTop = nextTop;
      const short = node.scrollHeight + 1 < (index + 1) * row;
      if (tries < 4 && (short || (index > 0 && next + 1 < nextTop))) requestAnimationFrame(apply);
    };
    apply();
  }

function matchRows(shell: ShellState) {
    return shell.mode === "sample" ? shell.sampleShown : shell.historyItems;
  }

function focusFirstCommitMatch(shell: ShellState) {
    const index = shell.commitMatchIndexes[0] ?? -1;
    if (index < 0) return;
    const id = matchRows(shell)[index]?.id ?? "";
    if (id) scrollToCommit(shell, id, shell.mode === "sample" ? -1 : index);
}

/** History rows carry the subject, so ask Git for body matches and merge their ids into the find index. */
function queueCommitMessageSearch(shell: ShellState, query: string) {
    window.clearTimeout(shell.commitQuerySearchTimer);
    const gen = ++shell.commitQuerySearchGen;
    shell.commitQueryMessageHits = [];
    if (shell.mode !== "live" || query.length < 3) return;
    const path = shell.repoPath();
    if (!path || query.startsWith("-") || /[\n\r\0]/.test(query)) return;
    const openGen = shell.openGen;
    shell.commitQuerySearchTimer = window.setTimeout(() => {
      if (gen !== shell.commitQuerySearchGen || openGen !== shell.openGen || shell.commitQuery.trim() !== query || shell.mode !== "live") return;
      void searchCommitMessage(shell, path, query, gen, openGen);
    }, 180);
}

async function searchCommitMessage(shell: ShellState, path: string, query: string, gen: number, openGen: number) {
    const current = () => gen === shell.commitQuerySearchGen
      && openGen === shell.openGen
      && shell.commitQuery.trim() === query
      && shell.mode === "live"
      && shell.repoPath() === path;
    try {
      const rows = await invoke<CommitRow[]>("search_log", {
        path,
        field: "message",
        scope: "repository",
        query,
        limit: Math.min(100_000, Math.max(500, shell.commitsLive.length)),
        offset: 0,
        order: shell.settings.commitSort === "topo" ? "topo" : "date",
      });
      if (!current()) return;
      shell.commitQueryMessageHits = rows.map((row) => row.id);
      focusFirstCommitMatch(shell);
    } catch {
      if (current()) shell.commitQueryMessageHits = [];
    }
}

export function followCommitQuery(shell: ShellState) {
    shell.commitMatchCursor = 0;
    const query = shell.commitQuery.trim();
    queueCommitMessageSearch(shell, query);
    if (!query || /^[sg]:/i.test(query)) return;
    focusFirstCommitMatch(shell);
  }

export function stepCommitMatch(shell: ShellState, delta: number) {
    const hits = shell.commitMatchIndexes;
    const total = hits.length;
    if (total === 0) return;
    const cursor = shell.commitMatchCursor;
    const from = cursor < 0 || cursor >= total ? 0 : cursor;
    const next = (from + delta + total) % total;
    shell.commitMatchCursor = next;
    const index = hits[next] ?? -1;
    const id = matchRows(shell)[index]?.id ?? "";
    if (!id) return;
    scrollToCommit(shell, id, shell.mode === "sample" ? -1 : index);
    if (shell.mode === "sample") shell.selectSample(id);
    else shell.selectCommitSoon(id);
  }

function expandToCommit(shell: ShellState, id: string) {
    let path = shell.hiddenMergePath(id);
    if (!path) return;
    const { all, toggled } = shell.mergeCollapse;
    const next = new Set(toggled);
    while (path) {
      if (all) next.add(path.merge);
      else next.delete(path.merge);
      path = path.outer;
    }
    shell.mergeCollapse = { all, toggled: next };
  }

function nextFrame() {
    return new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
  }

async function presentCommit(shell: ShellState, id: string, current: () => boolean) {
    if (!current()) return;
    expandToCommit(shell, id);
    await tick();
    if (!current()) return;
    scrollToCommit(shell, id);
    await nextFrame();
    if (!current()) return;
    scrollToCommit(shell, id);
    if (!current()) return;
    shell.selectCommitSoon(id);
  }

const REVEAL_LIMIT = 20_000;

async function loadCommitPage(shell: ShellState, path: string, id: string, current: () => boolean) {
    const order = shell.settings.commitSort === "topo" ? "topo" : "date";
    let limit = Math.max(shell.logLimit, shell.commitsLive.length, 500);
    if (shell.commitsLive.length >= limit) limit = Math.min(REVEAL_LIMIT, Math.max(limit * 4, limit + 1));
    while (current() && limit <= REVEAL_LIMIT) {
      const defaultBranch = defaultBranchHistory(shell);
      const revs = shell.allBranches || defaultBranch ? [] : shell.exactRefs();
      const rows = await invoke<CommitRow[]>("commit_log", {
        path,
        limit,
        order,
        all: shell.allBranches || revs.length === 0,
        revs,
        defaultBranch,
      });
      if (!current()) return null;
      const hit = rows.find((commit) => commit.id === id || commit.id.startsWith(id));
      if (hit) return { id: hit.id, rows, widened: false };
      if (rows.length < limit) break;
      const next = Math.min(REVEAL_LIMIT, limit * 4);
      if (next === limit) break;
      limit = next;
    }
    if (!current()) return null;
    const located = await invoke<{ id: string; commits: CommitRow[] }>("locate_ref", { path, name: id, order });
    if (!current()) return null;
    const hit = located.commits.find((commit) => commit.id === located.id)
      ?? located.commits.find((commit) => commit.id === id || commit.id.startsWith(id));
    if (!hit) {
      shell.actionError = shell.tr("chrome.commitMissing");
      return null;
    }
    return { id: hit.id, rows: located.commits, widened: !shell.allBranches };
  }

/** Open All commits and scroll that row into view, loading older history only when the row is not loaded yet. */
export async function revealCommit(shell: ShellState, id: string) {
    if (shell.mode !== "live" || !id) return;
    const seq = ++shell.locateSeq;
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const current = () => seq === shell.locateSeq && openGen === shell.openGen && !!path && shell.viewing(path);
    shell.openHistory();
    shell.reflogOn = false;
    shell.treeOn = false;
    const filtered = shell.historyFilter !== "";
    if (filtered) shell.historyFilter = "";
    if (shell.commitQuery.trim()) shell.commitQuery = "";
    shell.contentHits = null;
    shell.actionError = null;
    const known = !filtered ? shell.commitsLive.find((commit) => commit.id === id || (id.length >= 4 && commit.id.startsWith(id))) : undefined;
    if (known) {
      await presentCommit(shell, known.id, current);
      return;
    }
    if (!path) return;
    await shell.withWork(shell.tr("chrome.locating", { name: id.slice(0, 7) }), async () => {
      try {
        const found = await loadCommitPage(shell, path, id, current);
        if (!current() || !found) return;
        shell.contextGen += 1;
        shell.logLimit = Math.min(REVEAL_LIMIT, Math.max(shell.logLimit, found.rows.length));
        if (found.widened) {
          shell.allBranches = true;
          shell.graphSolo = null;
          shell.graphBranches = [];
          shell.rememberHistoryFilter();
        }
        if (!sameHistory(shell.commitsLive, found.rows)) shell.commitsLive = found.rows;
        await presentCommit(shell, found.id, current);
      } catch (error) {
        if (current()) shell.actionError = shell.message(error);
      }
    });
  }

export function openHistory(shell: ShellState) {
    shell.section = "history";
    shell.reflogOn = false;
    shell.treeOn = false;
  }

export async function locateRef(shell: ShellState, name: string) {
    if (/^[0-9a-f]{4,64}$/i.test(name)) {
      await revealCommit(shell, name);
      return;
    }
    if (shell.mode !== "live") return;
    // A double click fires two clicks, then checkout. Only the newest locate keeps going.
    const seq = ++shell.locateSeq;
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const selectionGen = shell.patchGen;
    const current = () => seq === shell.locateSeq && openGen === shell.openGen && shell.viewing(path);
    const waiting = () => current() && selectionGen === shell.patchGen;
    shell.openHistory();
    shell.worktreeHistory = null;
    if (shell.commitQuery.trim()) shell.commitQuery = "";
    if (shell.historyFilter) shell.historyFilter = "";
    shell.actionError = null;
    // A branch or tag resolves to a filtered log page. `locate_ref` would otherwise
    // walk and materialise every commit above it just to scroll to one row.
    const namedRef =
      (shell.refs?.branches.some((branch) => branch.name === name) ?? false) ||
      (shell.refs?.tags.some((tag) => `refs/tags/${tag.name}` === name || tag.name === name) ?? false) ||
      (shell.refs?.remotes.some((remote) => name === remote.name || name.startsWith(`${remote.name}/`)) ?? false);
    if (!shell.allBranches || namedRef) {
      shell.allBranches = false;
      if (shell.graphBranches?.length) {
        if (!shell.graphBranches.includes(name)) shell.graphBranches = [...shell.graphBranches, name];
      } else shell.graphSolo = name;
      await shell.withWork(shell.tr("chrome.locating", { name }), async () => {
        try {
          const revs = shell.exactRefs();
          const tag = name.startsWith("refs/tags/");
          const [rows, tagTip] = await Promise.all([invoke<CommitRow[]>("commit_log", {
            path,
            limit: shell.logLimit,
            order: shell.settings.commitSort === "topo" ? "topo" : "date",
            revs,
          }), tag && revs.length > 1 ? invoke<CommitDetail>("commit_detail", { path, id: `${name}^{commit}` }) : null]);
          if (!waiting()) return;
          if (!sameHistory(shell.commitsLive, rows)) shell.commitsLive = rows;
          await tick();
          if (!waiting()) return;
          const tip = tag ? tagTip?.id ?? rows[0]?.id : (rows.find((commit) => commit.refs.includes(name)) ?? rows[0])?.id;
          if (!tip) return;
          if (tagTip && !rows.some((row) => row.id === tip)) {
            await revealCommit(shell, tip);
            return;
          }
          expandToCommit(shell, tip);
          await shell.selectCommit(tip);
          await tick();
          if (current() && shell.selectedCommit === tip) shell.scrollToCommit(tip);
        } catch (error) {
          if (!waiting()) return;
          shell.actionError = shell.message(error);
        }
      });
      return;
    }
    await shell.withWork(shell.tr("chrome.locating", { name }), async () => {
      try {
        const found = await invoke<{ id: string; commits: CommitRow[] }>("locate_ref", {
          path,
          name,
          order: shell.settings.commitSort === "topo" ? "topo" : "date",
        });
        if (!waiting()) return;
        shell.logLimit = Math.min(20_000, Math.max(shell.logLimit, found.commits.length));
        if (!sameHistory(shell.commitsLive, found.commits)) shell.commitsLive = found.commits;
        await tick();
        if (!waiting()) return;
        expandToCommit(shell, found.id);
        await shell.selectCommit(found.id);
        await tick();
        if (current() && shell.selectedCommit === found.id) shell.scrollToCommit(found.id);
      } catch (error) {
        if (!waiting()) return;
        shell.actionError = shell.message(error);
      }
    });
  }

export async function locateStash(shell: ShellState, stash: { name: string; id?: string }) {
    if (shell.mode !== "live") return;
    shell.openHistory();
    const id = stash.id || stash.name;
    await shell.withWork(shell.tr("chrome.locating", { name: stash.name }), async () => {
      expandToCommit(shell, id);
      await tick();
      await shell.selectCommit(id);
      await tick();
      shell.scrollToCommit(id);
    });
  }

export function revealHead(shell: ShellState) {
    shell.section = "history";
    const name = shell.snapshot?.branch;
    const index = shell.shownCommits.findIndex((commit) => (name ? commit.refs.includes(name) : commit.refs.length > 0));
    const top = Math.max(0, index) * shell.rowCommit;
    shell.historyTop = top;
    shell.historyEl?.scrollTo({ top });
  }

export function dropCommits(shell: ShellState) {
    const chosen = shell.shownCommits.filter((commit) => shell.drops.includes(commit.id));
    if (chosen.length === 0) return;
    const oldest = chosen[chosen.length - 1];
    const parent = oldest.parents[0];
    if (!parent) {
      shell.actionError = "The root commit cannot be dropped.";
      return;
    }
    shell.drops = [];
    void shell.mutate({ action: "rebaseInteractive", onto: parent, drop: chosen.map((commit) => commit.id), autostash: true });
  }

export function toggleDrop(shell: ShellState, id: string) {
    shell.drops = shell.drops.includes(id) ? shell.drops.filter((item) => item !== id) : [...shell.drops, id];
  }

function patchScroller(node: HTMLElement) {
  const detail = node.closest(".detail-scroll");
  if (detail instanceof HTMLElement) return detail;
  let parent = node.parentElement;
  while (parent) {
    const style = getComputedStyle(parent);
    const scrollable = style.overflowY === "auto" || style.overflowY === "scroll";
    if (scrollable && parent.scrollHeight > parent.clientHeight + 1) return parent;
    parent = parent.parentElement;
  }
  return node;
}

/** Keep only the rows of an open commit patch that sit in the detail viewport. */
export function trackPatch(shell: ShellState, node: HTMLElement, spec: { file: string; count: number; rowHeight: number; prefix?: Uint32Array | null }) {
  let current = spec;
  let scroller: HTMLElement | null = null;
  let frame = 0;
  const measure = () => {
    const nextScroller = patchScroller(node);
    if (scroller !== nextScroller) {
      scroller?.removeEventListener("scroll", schedule);
      scroller = nextScroller;
      scroller.addEventListener("scroll", schedule, { passive: true });
    }
    const rowHeight = current.rowHeight || 18;
    const count = current.count;
    const prefix = current.prefix;
    // A node that scrolls itself starts its content at 0; only a nested node has an offset inside the scroller.
    const top = scroller === node ? 0 : node.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
    const viewTop = scroller.scrollTop;
    const viewBottom = viewTop + (scroller.clientHeight || 600);
    let start: number;
    let end: number;
    if (prefix && prefix.length === count + 1) {
      const unitTop = Math.floor((viewTop - top) / rowHeight);
      const unitBottom = Math.ceil((viewBottom - top) / rowHeight);
      start = Math.max(0, rowAtUnit(prefix, Math.max(0, unitTop)) - 30);
      end = Math.min(count, rowAtUnit(prefix, Math.max(0, unitBottom)) + 31);
    } else {
      start = Math.max(0, Math.floor((viewTop - top) / rowHeight) - 30);
      end = Math.min(count, Math.ceil((viewBottom - top) / rowHeight) + 30);
    }
    if (end < 0) end = 0;
    if (start > count) start = count;
    if (end < start) end = start;
    const prev = shell.patchView[current.file];
    if (prev && prev.start === start && prev.end === end) return;
    shell.patchView = { ...shell.patchView, [current.file]: { start, end } };
  };
  const schedule = () => {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      measure();
    });
  };
  measure();
  const resize = new ResizeObserver(schedule);
  resize.observe(node);
  const host = node.closest(".detail-scroll") ?? node.parentElement;
  if (host instanceof HTMLElement && host !== node) resize.observe(host);
  return {
    update(next: { file: string; count: number; rowHeight: number; prefix?: Uint32Array | null }) {
      current = next;
      measure();
    },
    destroy() {
      if (frame) cancelAnimationFrame(frame);
      scroller?.removeEventListener("scroll", schedule);
      resize.disconnect();
      if (!(current.file in shell.patchView)) return;
      const next = { ...shell.patchView };
      delete next[current.file];
      shell.patchView = next;
    },
  };
}
