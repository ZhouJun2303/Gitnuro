import { invoke } from "../perf";
import type { CommitDetail, CommitRow, FileDiff, StatusFile } from "../status";
import type { PatchSides } from "./types";
import type { ShellState } from "./state.svelte";

export type BaselineState = {
  id: string;
  shortId: string;
  summary: string;
  author: string;
  at: number;
};

export type BaselineHistory = { file: string; commits: CommitRow[] };

export type BaselineEntry = { kind: "commit"; id: string; shortId: string; summary: string } | { kind: "worktree" };

export type BaselineCommit = { id: string; summary?: string; author?: string; at?: number; email?: string };

/** File filters for the cumulative diff, remembered per repository. */
export type BaselineFilter = { hideFakeignore: boolean; extensions: string[] };

const FILTER_KEY = "awegit.baseline.filters";

export function readBaselineFilter(path: string): BaselineFilter {
  try {
    const stored = JSON.parse(localStorage.getItem(FILTER_KEY) ?? "{}") as Record<string, Partial<BaselineFilter>>;
    const found = stored[path];
    return {
      hideFakeignore: found?.hideFakeignore === true,
      extensions: Array.isArray(found?.extensions) ? found.extensions.filter((item): item is string => typeof item === "string") : [],
    };
  } catch {
    return { hideFakeignore: false, extensions: [] };
  }
}

export function saveBaselineFilter(path: string, filter: BaselineFilter) {
  try {
    const stored = JSON.parse(localStorage.getItem(FILTER_KEY) ?? "{}") as Record<string, BaselineFilter>;
    stored[path] = filter;
    localStorage.setItem(FILTER_KEY, JSON.stringify(stored));
  } catch {
    /* storage is optional outside the desktop shell */
  }
}

const REFRESH_DELAY_MS = 300;

function sameFile(left: StatusFile, right: StatusFile) {
  return left.path === right.path && left.kind === right.kind && left.previousPath === right.previousPath && left.submoduleDirty === right.submoduleDirty;
}

function sameFiles(left: readonly StatusFile[], right: readonly StatusFile[]) {
  if (left === right) return true;
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    if (!sameFile(left[index]!, right[index]!)) return false;
  }
  return true;
}

function sameCommits(left: readonly CommitRow[], right: readonly CommitRow[]) {
  if (left === right) return true;
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    if (left[index]!.id !== right[index]!.id || left[index]!.summary !== right[index]!.summary) return false;
  }
  return true;
}

function sameDiff(left: FileDiff | null, right: FileDiff | null) {
  if (left === right) return true;
  if (!left || !right) return false;
  if (left.path !== right.path || left.binary !== right.binary || left.truncated !== right.truncated
    || left.loadable !== right.loadable || left.oldBytes !== right.oldBytes || left.newBytes !== right.newBytes
    || left.lines.length !== right.lines.length) return false;
  for (let index = 0; index < left.lines.length; index += 1) {
    if (left.lines[index]!.kind !== right.lines[index]!.kind || left.lines[index]!.text !== right.lines[index]!.text) return false;
  }
  return true;
}

function applyDiff(shell: ShellState, file: string, diff: FileDiff) {
  const unchanged = shell.historyFile === file && sameDiff(shell.historyDiff, diff);
  shell.historyFile = file;
  if (unchanged) return;
  shell.patchCache = { [file]: diff };
  shell.historyDiff = diff;
  shell.patchVersion += 1;
  if (shell.patchHeights[file] !== undefined) {
    const heights = { ...shell.patchHeights };
    delete heights[file];
    shell.patchHeights = heights;
  }
}

function context(shell: ShellState) {
  return shell.settings.showEntireFile ? 100000 : (shell.settings.diffContext ?? 3);
}

export function closeBaseline(shell: ShellState) {
  if (shell.baselineTimer !== null) {
    clearTimeout(shell.baselineTimer);
    shell.baselineTimer = null;
  }
  if (!shell.baseline && !shell.baselineHistory && !shell.baselineEntry) return;
  shell.baselineToken += 1;
  shell.baseline = null;
  shell.baselineHistory = null;
  shell.baselineEntry = null;
  shell.patchSidesCache.clear();
}

export function exitBaseline(shell: ShellState) {
  if (shell.standalone === "baseline" && shell.inApp()) {
    void shell.closeStandaloneWindow();
    return;
  }
  const id = shell.baseline?.id;
  closeBaseline(shell);
  if (id) void shell.selectCommit(id);
}

export async function openBaseline(shell: ShellState, commit: BaselineCommit) {
  if (shell.mode !== "live") return;
  const path = shell.repoPath();
  if (!path) return;
  const openGen = shell.openGen;
  const ok = await invoke<boolean>("commit_on_branch", { path, id: commit.id }).catch(() => false);
  if (openGen !== shell.openGen || !shell.viewing(path)) return;
  if (!ok) {
    shell.actionError = shell.tr("chrome.baselineOffBranch");
    return;
  }
  shell.baselineFilter = readBaselineFilter(path);
  // A standalone window receives only the commit id, so read the rest itself.
  const detail = commit.summary === undefined
    ? await invoke<CommitDetail>("commit_detail", { path, id: commit.id }).catch(() => null)
    : null;
  if (openGen !== shell.openGen || !shell.viewing(path)) return;
  closeBaseline(shell);
  shell.patchCache = {};
  shell.comparePair = null;
  shell.resetCommitView();
  shell.baseline = {
    id: commit.id,
    shortId: commit.id.slice(0, 7),
    summary: commit.summary ?? detail?.summary ?? "",
    author: commit.author ?? detail?.author ?? "",
    at: commit.at ?? detail?.authorAt ?? 0,
  };
  shell.selectedCommit = commit.id;
  const rowAt = shell.historyItems.findIndex((row) => row.id === commit.id);
  if (rowAt >= 0) shell.selectedIndex = rowAt;
  const row = shell.commitsLive.find((item) => item.id === commit.id);
  shell.commitDetail = detail ?? {
    id: commit.id,
    summary: commit.summary ?? row?.summary ?? "",
    body: "",
    author: commit.author ?? row?.author ?? "",
    authorEmail: commit.email ?? row?.email ?? "",
    authorAt: commit.at ?? row?.at ?? 0,
    committer: commit.author ?? row?.author ?? "",
    committerEmail: commit.email ?? row?.email ?? "",
    committerAt: commit.at ?? row?.at ?? 0,
    parents: row?.parents ?? [],
  };
  shell.blameLines = null;
  shell.section = "history";
  const token = ++shell.baselineToken;
  const gen = shell.patchGen;
  const current = () => token === shell.baselineToken && gen === shell.patchGen && openGen === shell.openGen && shell.viewing(path);
  let first: string | null = null;
  await shell.withWork(shell.tr("chrome.readingCommit"), async () => {
    try {
      const files = await invoke<StatusFile[]>("baseline_files", { path, base: commit.id, fakeIgnore: shell.baselineFilter.hideFakeignore });
      if (!current()) return;
      shell.commitFiles = files;
      shell.historyFile = files[0]?.path ?? null;
      first = shell.historyFile;
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  });
  if (first && current()) await loadBaselineFile(shell, first);
}

export async function loadBaselineFile(shell: ShellState, file: string, select = true, force = false) {
  const baseline = shell.baseline;
  if (!baseline || !file) return;
  const path = shell.repoPath();
  if (!path) return;
  if (select) {
    shell.historyFile = file;
    shell.commitCollapsed = shell.expandParents(file, shell.commitCollapsed);
  }
  const details = !!shell.baselineHistory;
  const cached = shell.patchCache[file];
  if (cached && !details && !force && select) {
    shell.historyDiff = cached;
    return;
  }
  const token = shell.baselineToken;
  const gen = shell.patchGen;
  const openGen = shell.openGen;
  const history = shell.baselineHistory;
  const entry = shell.baselineEntry;
  const current = () => token === shell.baselineToken && gen === shell.patchGen && openGen === shell.openGen
    && shell.viewing(path) && shell.baseline === baseline
    && shell.baselineHistory === history && shell.baselineEntry === entry;
  await shell.withWork(shell.tr("chrome.readingFile"), async () => {
    try {
      const diff = await invoke<FileDiff>("baseline_file", { path, base: baseline.id, file, unified: context(shell), ignoreSpace: shell.settings.ignoreSpace });
      if (!current()) return;
      applyDiff(shell, file, diff);
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  });
}

export async function openBaselineFileHistory(shell: ShellState, file: string) {
  const baseline = shell.baseline;
  if (!baseline || !file) return;
  const path = shell.repoPath();
  if (!path) return;
  const token = shell.baselineToken;
  const openGen = shell.openGen;
  const request = ++shell.baselineHistoryToken;
  const current = () => token === shell.baselineToken && openGen === shell.openGen && request === shell.baselineHistoryToken
    && shell.viewing(path) && shell.baseline === baseline;
  try {
    const commits = await invoke<CommitRow[]>("baseline_file_history", { path, base: baseline.id, file });
    if (!current()) return;
    shell.baselineHistory = { file, commits };
    shell.baselineEntry = null;
    shell.historyFile = file;
    shell.commitCollapsed = shell.expandParents(file, shell.commitCollapsed);
    await loadBaselineFile(shell, file, false, true);
  } catch (error) {
    if (current()) shell.actionError = shell.message(error);
  }
}

export function closeBaselineFileHistory(shell: ShellState) {
  const file = shell.historyFile;
  shell.baselineHistoryToken += 1;
  shell.baselineHistory = null;
  shell.baselineEntry = null;
  if (file) void loadBaselineFile(shell, file, false, true);
}

/** Reload the baseline diff after a shared diff option changes. */
export function reloadBaselineDiff(shell: ShellState) {
  const file = shell.historyFile;
  if (!shell.baseline || !file) return;
  shell.patchGen += 1;
  shell.patchCache = {};
  shell.patchVersion += 1;
  shell.patchHeights = {};
  shell.historyDiff = null;
  void loadBaselineFile(shell, file, false, true);
}

export async function selectBaselineEntry(shell: ShellState, entry: BaselineEntry | null) {
  const baseline = shell.baseline;
  const history = shell.baselineHistory;
  const file = shell.historyFile;
  if (!baseline || !history || !file) return;
  const path = shell.repoPath();
  if (!path) return;
  shell.baselineEntry = entry;
  const token = shell.baselineToken;
  const gen = shell.patchGen;
  const openGen = shell.openGen;
  const current = () => token === shell.baselineToken && gen === shell.patchGen && openGen === shell.openGen
    && shell.viewing(path) && shell.baseline === baseline && shell.baselineHistory === history && shell.baselineEntry === entry;
  await shell.withWork(shell.tr("chrome.readingFile"), async () => {
    try {
      const diff = entry?.kind === "commit"
        ? await invoke<FileDiff>("show_commit_file", { path, id: entry.id, file, unified: context(shell), ignoreSpace: shell.settings.ignoreSpace })
        : await invoke<FileDiff>("baseline_file", {
            path,
            base: entry ? "HEAD" : baseline.id,
            file,
            unified: context(shell),
            ignoreSpace: shell.settings.ignoreSpace,
          });
      if (!current()) return;
      applyDiff(shell, file, diff);
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  });
}

export function patchSides(shell: ShellState, file: string): PatchSides | null {
  const baseline = shell.baseline;
  if (!baseline) return null;
  const change = shell.commitFiles.find((item) => item.path === file);
  const oldFile = change?.previousPath || file;
  if (!shell.baselineHistory || !shell.baselineEntry) {
    return { before: { kind: "rev", rev: baseline.id, file: oldFile }, after: { kind: "worktree", file } };
  }
  if (shell.baselineEntry.kind === "worktree") {
    return { before: { kind: "rev", rev: "HEAD", file }, after: { kind: "worktree", file } };
  }
  const entry = shell.baselineEntry;
  return {
    before: { kind: "rev", rev: `${entry.id}^`, file },
    after: { kind: "rev", rev: entry.id, file },
  };
}

export function baselineLocalChange(shell: ShellState, file: string) {
  const snapshot = shell.snapshot;
  return !!snapshot && (snapshot.staged.some((item) => item.path === file) || snapshot.unstaged.some((item) => item.path === file));
}

export function scheduleBaselineRefresh(shell: ShellState) {
  if (!shell.baseline) return;
  if (shell.baselineTimer !== null) clearTimeout(shell.baselineTimer);
  const openGen = shell.openGen;
  const path = shell.repoPath();
  shell.baselineTimer = setTimeout(() => {
    shell.baselineTimer = null;
    if (openGen !== shell.openGen || !shell.viewing(path)) return;
    void refreshBaseline(shell).catch((error) => {
      if (shell.viewing(path)) shell.actionError = shell.message(error);
    });
  }, REFRESH_DELAY_MS);
}

export async function refreshBaseline(shell: ShellState) {
  const baseline = shell.baseline;
  if (!baseline) return;
  const path = shell.repoPath();
  if (!path) return;
  const token = shell.baselineToken;
  const openGen = shell.openGen;
  const current = () => token === shell.baselineToken && openGen === shell.openGen && shell.viewing(path) && shell.baseline === baseline;
  // A staged write cancels in-flight reads. A cancelled or failed check is not
  // proof the baseline left the branch, so keep the view and let the next refresh retry.
  let ok: boolean;
  try {
    ok = await invoke<boolean>("commit_on_branch", { path, id: baseline.id });
  } catch {
    return;
  }
  if (!current()) return;
  if (!ok) {
    closeBaseline(shell);
    shell.actionError = shell.tr("chrome.baselineOffBranch");
    return;
  }
  let files: StatusFile[];
  try {
    files = await invoke<StatusFile[]>("baseline_files", { path, base: baseline.id, fakeIgnore: shell.baselineFilter.hideFakeignore });
  } catch (error) {
    if (current()) shell.actionError = shell.message(error);
    return;
  }
  if (!current()) return;

  let history = shell.baselineHistory;
  if (history && !files.some((file) => file.path === history!.file)) {
    history = null;
    shell.baselineHistoryToken += 1;
    shell.baselineHistory = null;
    shell.baselineEntry = null;
  }
  if (history) {
    try {
      const commits = await invoke<CommitRow[]>("baseline_file_history", { path, base: baseline.id, file: history.file });
      if (!current()) return;
      if (!sameCommits(history.commits, commits)) {
        history = { file: history.file, commits };
        shell.baselineHistory = history;
      }
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  }
  let entry = shell.baselineEntry;
  if (history) {
    if (entry?.kind === "commit") {
      const id = entry.id;
      if (!history.commits.some((commit) => commit.id === id)) entry = null;
    }
    if (entry?.kind === "worktree" && !baselineLocalChange(shell, history.file)) entry = null;
  } else {
    entry = null;
  }
  if (entry !== shell.baselineEntry) shell.baselineEntry = entry;

  const previousFile = shell.historyFile;
  const file = history?.file
    ?? (previousFile && files.some((item) => item.path === previousFile) ? previousFile : files[0]?.path ?? null);
  if (!sameFiles(shell.commitFiles, files)) shell.commitFiles = files;
  if (!file) {
    shell.historyFile = null;
    shell.historyDiff = null;
    shell.patchCache = {};
    return;
  }
  if (shell.historyFile !== file) shell.historyFile = file;

  let diff: FileDiff | null = null;
  try {
    if (history) {
      diff = entry?.kind === "commit"
        ? await invoke<FileDiff>("show_commit_file", { path, id: entry.id, file, unified: context(shell), ignoreSpace: shell.settings.ignoreSpace })
        : await invoke<FileDiff>("baseline_file", { path, base: entry ? "HEAD" : baseline.id, file, unified: context(shell), ignoreSpace: shell.settings.ignoreSpace });
    } else {
      diff = await invoke<FileDiff>("baseline_file", { path, base: baseline.id, file, unified: context(shell), ignoreSpace: shell.settings.ignoreSpace });
    }
  } catch (error) {
    if (current()) shell.actionError = shell.message(error);
    return;
  }
  if (!current() || !diff) return;
  if (shell.historyFile !== file) return;
  if (history && (shell.baselineHistory !== history || shell.baselineEntry !== entry)) return;
  if (!history && shell.baselineHistory) return;
  applyDiff(shell, file, diff);
}
