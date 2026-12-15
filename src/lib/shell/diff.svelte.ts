import { invoke } from "../perf";
import { cancelReads, isReadSuperseded } from "../read-scheduler";
import { commits, diffs, sampleImages, sampleNotices, samplePulls, sampleReflog, staged as sampleStaged, unstaged as sampleUnstaged, type FileChange } from "../sample";
import type { Token } from "../highlight";
import { comparePixels, PixelDiffLimitError } from "../pixel-diff";
import { branchGroup, changedRanges, formatWhen, gravatarUrl, markTokens, numberedDiff, splitDiff, windowSlice, type SplitRow } from "../view";
import { isExcelPreviewPath } from "../excel";
import {
    badge,
    type BlameLine,
    type CommandRecord,
    type CommitDetail,
    type CommitRow,
    type ConflictSides,
    type ConflictView,
    type DiffLine,
    type FileDiff,
    type FilePreview,
    type InProgress,
    type RefSnapshot,
    type Settings,
    type StatusFile,
    type StatusSnapshot,
    type Suggestion,
    type UpdateNotice,
  } from "../status";
import type { Mode, Side, Row, Dialog, MergePiece, RepoFacts, MenuItem, ConfirmAsk, TreeEntry, RepoEntry, CommandEntry, RepoJob, PrefTab, LaunchItem, Place, SearchKey } from "./types";
import type { ShellState } from "./state.svelte";

export function sampleRow(shell: ShellState, file: FileChange): Row {
    return {
      path: file.path,
      letter: file.kind,
      tone: file.kind === "A" ? "added" : file.kind === "D" || file.kind === "C" ? "deleted" : "modified",
    };
  }

export function setConflictsOnly(shell: ShellState, on: boolean) {
    shell.conflictsOnly = on;
    if (!on) return;
    const visible = [...shell.shownUnstaged, ...shell.shownStaged];
    if (shell.selectedPath && visible.some((file) => file.path === shell.selectedPath)) return;
    const next = shell.shownUnstaged[0] ?? shell.shownStaged[0];
    if (!next) return;
    shell.selectFile(next.path, shell.shownUnstaged[0] ? "unstaged" : "staged");
  }

export function discardableEntries(shell: ShellState, indexes: number[]) {
    if (shell.selectedSide !== "unstaged") return [];
    return indexes
      .map((index) => ({ line: shell.diffLines[index], index }))
      .filter((entry): entry is { line: DiffLine; index: number } => !!entry.line && entry.line.workAt != null && (entry.line.kind === "add" || entry.line.kind === "delete"));
  }

function wideCode(code: number) {
  return (code >= 0x1100 && code <= 0x115f)
    || (code >= 0x2e80 && code <= 0xa4cf)
    || (code >= 0xac00 && code <= 0xd7a3)
    || (code >= 0xf900 && code <= 0xfaff)
    || (code >= 0xfe30 && code <= 0xfe4f)
    || (code >= 0xff00 && code <= 0xff60)
    || (code >= 0xffe0 && code <= 0xffe6);
}

export function textColumns(shell: ShellState, text: string) {
    let wide = false;
    for (let index = 0; index < text.length; index++) {
      const code = text.charCodeAt(index);
      if (code === 9 || code >= 0x1100) {
        wide = true;
        break;
      }
    }
    if (!wide) return text.length;
    let column = 0;
    for (let index = 0; index < text.length;) {
      const code = text.codePointAt(index) ?? 0;
      if (code === 9 && !shell.settings.showWhitespace) column = (Math.floor(column / 8) + 1) * 8;
      else column += wideCode(code) ? 2 : 1;
      index += code > 0xffff ? 2 : 1;
    }
    return column;
  }

export function sampleSplitOf(shell: ShellState, lines: string[]) {
    return splitDiff(
      lines.map((text) => ({
        kind: text.startsWith("@@") ? "hunk" as const : text.startsWith("+") && !text.startsWith("+++") ? "add" as const : text.startsWith("-") && !text.startsWith("---") ? "delete" as const : "context" as const,
        text,
      })),
    );
  }

export function pickSplitSide(shell: ShellState, event: MouseEvent) {
    const side = (event.target as HTMLElement).closest("[data-side]")?.getAttribute("data-side");
    if (side === "left" || side === "right") shell.splitPick = side;
  }

export function splitColumnsOf(shell: ShellState, rows: SplitRow[]) {
    const cached = splitColumnsCache.get(rows);
    const whitespace = shell.settings.showWhitespace;
    const marks = shell.settings.showDiffMarks;
    if (cached?.whitespace === whitespace && cached.marks === marks) return cached.value;
    let left = 0;
    let right = 0;
    for (const row of rows) {
      left = Math.max(left, textColumns(shell, row.left));
      right = Math.max(right, textColumns(shell, row.right));
    }
    const mark = marks ? 1 : 0;
    const value = { left: left + mark, right: right + mark };
    splitColumnsCache.set(rows, { whitespace, marks, value });
    return value;
  }

const splitColumnsCache = new WeakMap<object, {
  whitespace: boolean;
  marks: boolean;
  value: { left: number; right: number };
}>();

export function cachedSplit(shell: ShellState, file: string, lines: DiffLine[]) {
    const context = shell.baseline
      ? `${shell.baseline.id}:${shell.baselineHistory ? (shell.baselineEntry ? (shell.baselineEntry.kind === "commit" ? `commit:${shell.baselineEntry.id}` : "worktree") : "cumulative") : "files"}`
      : (shell.selectedCommit ?? "");
    const key = `${context}:${file}`;
    const whitespace = shell.settings.showWhitespace;
    const marks = shell.settings.showDiffMarks;
    const hit = shell.patchSplits.get(key);
    if (hit?.lines === lines && hit.whitespace === whitespace && hit.marks === marks) return hit;
    if (shell.patchSplits.size > 40) shell.patchSplits.clear();
    const rows = hit?.lines === lines ? hit.rows : splitDiff(lines);
    const value = { lines, rows, columns: splitColumnsOf(shell, rows), whitespace, marks };
    shell.patchSplits.set(key, value);
    return value;
  }

export function splitScroller(shell: ShellState, node: HTMLElement, columns?: { left: number; right: number }) {
    const sides = ["left", "right"] as const;
    const bar = (side: string) => node.querySelector<HTMLElement>(`.split-bar[data-bar="${side}"]`);
    let wide = columns;
    const apply = () => {
      for (const side of sides) {
        const track = bar(side);
        if (!track?.firstElementChild) continue;
        const chars = wide?.[side] ?? 0;
        (track.firstElementChild as HTMLElement).style.width = chars > 0 ? `calc(${chars}ch + 16px)` : "";
        node.style.setProperty(`--sx-${side}`, `${track.scrollLeft}px`);
      }
    };
    // Both columns scroll together so lines stay aligned; the follower clamps
    // at its own width and its echoed scroll event must not scroll the leader back.
    let echo: { side: string; value: number } | null = null;
    const onScroll = (event: Event) => {
      const target = event.target as HTMLElement;
      const side = target.dataset?.bar;
      if (!side) return;
      node.style.setProperty(`--sx-${side}`, `${target.scrollLeft}px`);
      if (echo) {
        if (echo.side === side && Math.abs(echo.value - target.scrollLeft) <= 1) {
          echo = null;
          return;
        }
        echo = null;
      }
      const otherSide = side === "left" ? "right" : "left";
      const other = bar(otherSide);
      if (!other || Math.abs(other.scrollLeft - target.scrollLeft) < 1) return;
      other.scrollLeft = target.scrollLeft;
      const at = other.scrollLeft;
      node.style.setProperty(`--sx-${otherSide}`, `${at}px`);
      echo = { side: otherSide, value: at };
    };
    const onWheel = (event: WheelEvent) => {
      const delta = event.shiftKey && !event.deltaX ? event.deltaY : event.deltaX;
      if (!delta || Math.abs(delta) < Math.abs(event.shiftKey ? 0 : event.deltaY)) return;
      const hit = (event.target as HTMLElement).closest<HTMLElement>("[data-side], [data-bar]");
      const side = hit?.dataset.side ?? hit?.dataset.bar ?? shell.splitPick;
      const track = bar(side);
      if (!track) return;
      event.preventDefault();
      track.scrollLeft += delta;
    };
    node.addEventListener("scroll", onScroll, true);
    node.addEventListener("wheel", onWheel, { passive: false });
    apply();
    return {
      update(next?: { left: number; right: number }) {
        wide = next;
        apply();
      },
      destroy() {
        node.removeEventListener("scroll", onScroll, true);
        node.removeEventListener("wheel", onWheel);
      },
    };
  }

export function mergeToolLabel(shell: ShellState, file = shell.selectedPath ?? "") {
    const tool = shell.resolvedTool("merge", file);
    if (tool) return shell.toolLabel(tool);
    const named = shell.settings.mergeToolName.trim();
    if (named) return named;
    const command = shell.settings.mergeTool.trim();
    if (!command) return "";
    const program = command.split(/\s+/)[0] ?? "";
    const base = program.split(/[\\/]/).pop() ?? program;
    return base.replace(/\.exe$/i, "");
}

export function mergeToolMissing(shell: ShellState, file = shell.selectedPath ?? "") {
    const tool = shell.resolvedTool("merge", file);
    if (tool) return !tool.path.trim();
    return !shell.settings.mergeToolPath.trim();
}

export function describeToolError(shell: ShellState, kind: "merge" | "diff", error: unknown, file = shell.selectedPath ?? "") {
    const tool = shell.resolvedTool(kind, file);
    const name = (tool ? shell.toolLabel(tool) : kind === "merge" ? shell.settings.mergeToolName : shell.settings.diffToolName).trim();
    const path = (tool?.path ?? (kind === "merge" ? shell.settings.mergeToolPath : shell.settings.diffToolPath)).trim();
    return [shell.tr("chrome.toolFailed", { name: name || shell.tr("chrome.toolUnnamed") }), shell.tr("chrome.toolPathLine", { path: path || shell.tr("chrome.toolPathEmpty") }), "", shell.message(error)].join("\n");
}

export async function launchExternal(shell: ShellState, kind: "merge" | "diff", file: string, template?: string) {
    if (!file || shell.writeBlocked) return;
    try {
      await invoke("launch_tool", { path: shell.repoPath(), kind, file, tool: template ?? shell.toolTemplate(kind, file) });
    } catch (error) {
      shell.actionError = describeToolError(shell, kind, error, file);
    }
}

export async function openConflictTool(shell: ShellState) {
    const file = shell.selectedPath;
    if (!file || !mergeToolLabel(shell, file) || shell.writeBlocked) return;
    await launchExternal(shell, "merge", file);
}

export async function applyConflictChoice(shell: ShellState, ours: boolean, theirs: boolean) {
    const file = shell.selectedPath;
    const view = shell.activeConflict;
    if (!file || !view) return;
    if (shell.mode === "live" && shell.writeBlocked) return;
    if (ours && theirs) {
      await shell.openTextMerge(file);
      return;
    }
    if (!ours && !theirs || shell.mode !== "live") return;
    await shell.mutate({ action: "resolve", file, side: ours ? "ours" : "theirs", text: "" });
  }

type DiffFlight = { key: string; promise: Promise<void> };

/** One in-flight read per shell. Joining the same key must not bump diffToken. */
const diffFlights = new WeakMap<ShellState, DiffFlight>();

export async function loadDiff(shell: ShellState, loadLarge = false, watchRevision?: number) {
    // A standalone merge window owns the conflict reads for its workbench.
    // Letting a status refresh start a normal diff here cancels conflict_view
    // or conflict_sides through the shared read scheduler and leaves the
    // merge panel with its headers but no pieces to render.
    if (shell.standalone === "merge") return;
    if (shell.mode !== "live" || !shell.selectedPath || shell.section !== "changes") {
      shell.diff = null;
      shell.diffError = null;
      shell.conflictView = null;
      shell.conflictPreview = null;
      return;
    }
    const file = shell.selectedPath;
    if (shell.pendingStage?.(file) !== undefined) {
      shell.diffToken += 1;
      shell.diff = null;
      shell.diffError = null;
      shell.conflictView = null;
      shell.conflictPreview = null;
      shell.preview = null;
      shell.imageOld = null;
      shell.imageNew = null;
      return;
    }
    const stagedSide = shell.selectedSide === "staged";
    const path = shell.repoPath();
    const loadKey = `${path}\0${stagedSide ? "staged" : "unstaged"}\0${file}`;
    const load = loadLarge || shell.largeLoaded.has(loadKey);
    const unified = shell.settings.showEntireFile ? 100000 : (shell.settings.diffContext ?? 3);
    const showPreview = shell.settings.showConflictPreview === true;
    const flightKey = `${loadKey}\0${load ? "large" : "text"}\0${unified}\0${shell.settings.ignoreSpace ? "ignore-space" : "keep-space"}\0${shell.statusGen}\0${showPreview ? "preview" : "cards"}\0${watchRevision ?? ""}`;
    const existing = diffFlights.get(shell);
    if (existing?.key === flightKey) {
      await existing.promise;
      return;
    }
    const token = ++shell.diffToken;
    if (loadLarge) shell.largeLoaded.add(loadKey);
    const rows = stagedSide ? shell.snapshot?.staged : shell.snapshot?.unstaged;
    const conflicted = rows?.some((item) => item.path === file && item.kind === "conflict") ?? false;
    const flight: DiffFlight = { key: flightKey, promise: Promise.resolve() };
    // A new file event must bypass requests started before that event.
    const freshness = watchRevision === undefined ? {} : { __watchRevision: watchRevision };
    let retryAfterCancellation = false;
    const promise = shell.withWork(shell.tr("chrome.readingFile"), async () => {
    try {
      if (conflicted) {
        const view = await invoke<ConflictView>("conflict_view", { path, file, ...freshness });
        const preview = showPreview
          ? await invoke<ConflictSides>("conflict_sides", { path, file, ...freshness }).catch(() => null)
          : null;
        if (token === shell.diffToken && shell.viewing(path) && shell.selectedPath === file) {
          shell.conflictView = view;
          shell.conflictPreview = preview;
          shell.diff = null;
          shell.diffError = null;
          shell.preview = null;
          shell.imageNew = null;
          shell.imageOld = null;
        }
        return;
      }
      shell.conflictView = null;
      shell.conflictPreview = null;
      const value = await invoke<FileDiff>("file_diff", {
        path,
        file,
        staged: stagedSide,
        unified,
        ignoreSpace: shell.settings.ignoreSpace,
        load,
        ...freshness,
      });
      if (token === shell.diffToken && shell.viewing(path)) {
        if (!shell.same(shell.diff, value)) shell.diff = value;
        shell.diffError = null;
        if (value.binary) {
          if (isExcelPreviewPath(file)) {
            // The spreadsheet view reads both revisions itself; skip the image probe.
            shell.preview = null;
            shell.imageNew = null;
            shell.imageOld = null;
          } else {
            // Match the exact sides used by file_diff: HEAD → index, or index → work tree.
            const read = (bytes: number | null | undefined, old: boolean) => {
              if (bytes == null || bytes > 8_000_000) return Promise.resolve(null);
              return (old && stagedSide
                ? invoke<FilePreview | null>("revision_preview", { path, rev: "HEAD", file, ...freshness })
                : invoke<FilePreview | null>("file_preview", { path, file, staged: old || stagedSide, ...freshness }))
                .catch(() => null);
            };
            const [older, preview] = await Promise.all([read(value.oldBytes, true), read(value.newBytes, false)]);
            if (token !== shell.diffToken || !shell.viewing(path) || shell.selectedPath !== file) return;
            shell.preview = preview;
            shell.imageNew = preview?.mime.startsWith("image/") ? preview.dataUrl : null;
            shell.imageOld = older?.mime.startsWith("image/") ? older.dataUrl : null;
          }
        } else {
          shell.preview = null;
          shell.imageNew = null;
          shell.imageOld = null;
        }
      }
    } catch (error) {
      if (isReadSuperseded(error)) {
        retryAfterCancellation = token === shell.diffToken
          && shell.viewing(path)
          && shell.selectedPath === file
          && shell.section === "changes";
        return;
      }
      if (token === shell.diffToken && shell.viewing(path)) {
        shell.diff = null;
        shell.conflictView = null;
        shell.conflictPreview = null;
        shell.diffError = shell.message(error);
      }
    }
    }).finally(() => {
      if (diffFlights.get(shell) !== flight) return;
      diffFlights.delete(shell);
      if (retryAfterCancellation) {
        queueMicrotask(() => {
          if (token !== shell.diffToken || !shell.viewing(path) || shell.selectedPath !== file || shell.section !== "changes") return;
          void shell.loadDiff(loadLarge, watchRevision);
        });
      }
    });
    flight.promise = promise;
    diffFlights.set(shell, flight);
    await promise;
  }

export function tabText(shell: ShellState, path: string) {
    const named = shell.settings.tabLabels.find((item) => item.startsWith(`${path}\t`));
    return named ? named.slice(path.length + 1) : shell.folderName(path);
  }

/** Tab label; appends the parent folder when another open tab has the same name. */
export function tabDisplay(shell: ShellState, path: string) {
    const name = tabText(shell, path);
    const key = name.trim().toLowerCase();
    const shared = key !== "" && shell.repos.some((peer) => normalPath(shell, peer) !== normalPath(shell, path) && tabText(shell, peer).trim().toLowerCase() === key);
    if (!shared) return name;
    const parent = shell.folderName(shell.parentDir(path));
    return parent ? `${name} (${parent})` : name;
  }

export function tabColor(shell: ShellState, path: string) {
    const named = shell.settings.tabColors.find((item) => item.startsWith(`${path}\t`));
    return named ? named.slice(path.length + 1) : "";
  }

export function pairSetting(shell: ShellState, list: string[], path: string, value: string) {
    return [...list.filter((item) => !item.startsWith(`${path}\t`)), ...(value.trim() ? [`${path}\t${value.trim()}`] : [])];
  }

export function setLayout(shell: ShellState, next: "list" | "tree" | "combined") {
    shell.settings = { ...shell.settings, fileLayout: next, treeFiles: next === "tree" };
    void shell.savePrefs(false);
  }

export async function toggleFakeIgnore(shell: ShellState) {
    shell.settings = { ...shell.settings, fakeIgnore: shell.settings.fakeIgnore === false };
    await shell.savePrefs(false);
    if (shell.mode !== "live") return;
    try {
      shell.applySnapshot(await invoke<StatusSnapshot>("workspace_status", { path: shell.repoPath() }));
      await shell.loadDiff();
    } catch (error) {
      shell.actionError = shell.message(error);
    }
  }

export function openFileView(shell: ShellState, event: MouseEvent) {
    event.stopPropagation();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    shell.submenu = null;
    shell.menu = { x: rect.left, y: rect.bottom + 4, items: shell.fileViewMenu() };
  }

export function moveHunk(shell: ShellState, delta: number) {
    const nodes: number[] = [];
    shell.diffLines.forEach((line, index) => {
      if (line.kind === "hunk") nodes.push(index);
    });
    if (nodes.length === 0) return;
    shell.hunkAt = (shell.hunkAt + delta + nodes.length) % nodes.length;
    const index = nodes[shell.hunkAt] ?? 0;
    shell.diffAnchor = index;
    shell.diffSelected = [index];
    if (shell.settings.diffStyle === "split") {
      shell.diffEl?.querySelector(`[data-line="${index}"]`)?.scrollIntoView({ block: "center" });
      return;
    }
    const top = Math.max(0, index * shell.diffRowHeight - 36);
    shell.diffTop = top;
    if (shell.diffEl) shell.diffEl.scrollTop = top;
  }

export function copyPatch(shell: ShellState, indexes?: number[], source = shell.diff?.lines ?? []) {
    const lines = source;
    const chosen = new Set(indexes && indexes.length > 0 ? indexes : lines.map((_, index) => index));
    if (indexes && indexes.length > 0) {
      for (const index of indexes) {
        for (let cursor = index; cursor >= 0; cursor -= 1) {
          const kind = lines[cursor]?.kind;
          if (kind === "hunk") {
            chosen.add(cursor);
            break;
          }
          if (kind === "meta") break;
        }
      }
    }
    const text = [...chosen]
      .sort((left, right) => left - right)
      .map((index) => lines[index]?.text ?? "")
      .filter((line) => line.length > 0)
      .join("\n");
    if (text) shell.copyText(text);
  }

type ChangeHunk = { file: string; first: number; last: number; start: number; end: number };

function changeHunkAt(shell: ShellState, index: number, source = shell.diffLines, target = shell.selectedPath): ChangeHunk | null {
    const lines = source;
    const file = target;
    if (!file || index < 0 || index >= lines.length) return null;
    let start = -1;
    for (let cursor = index; cursor >= 0; cursor -= 1) {
      const kind = lines[cursor]?.kind;
      if (kind === "hunk") {
        start = cursor;
        break;
      }
      if (kind === "meta") break;
    }
    if (start < 0) return null;
    const match = (lines[start]?.text ?? "").match(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/);
    if (!match) return null;
    const oldStart = Number(match[1]);
    const oldCount = match[2] == null ? 1 : Number(match[2]);
    const newStart = Number(match[3]);
    const newCount = match[4] == null ? 1 : Number(match[4]);
    const first = newCount > 0 ? newStart : oldStart;
    const last = first + Math.max(newCount > 0 ? newCount : oldCount, 1) - 1;
    let end = lines.length;
    for (let cursor = start + 1; cursor < lines.length; cursor += 1) {
      if (lines[cursor]?.kind === "hunk" || lines[cursor]?.kind === "meta") {
        end = cursor;
        break;
      }
    }
    return { file, first, last, start, end };
  }

function changeLocation(hunk: ChangeHunk) {
    return `${hunk.file}:${hunk.first === hunk.last ? String(hunk.first) : `${hunk.first}-${hunk.last}`}`;
  }

/** File and line range of the hunk around `index`, for an AI prompt. */
export function changeInfoText(shell: ShellState, index: number, source = shell.diffLines, target = shell.selectedPath) {
    const hunk = changeHunkAt(shell, index, source, target);
    return hunk ? changeLocation(hunk) : "";
  }

/** Location plus the hunk content around `index`, for an AI prompt. */
export function changeDetailsText(shell: ShellState, index: number, source = shell.diffLines, target = shell.selectedPath) {
    const hunk = changeHunkAt(shell, index, source, target);
    if (!hunk) return "";
    const body = source.slice(hunk.start, hunk.end).map((line) => line.text).join("\n");
    return body ? `${changeLocation(hunk)}\n${body}` : "";
  }

export function groupLabel(shell: ShellState, folder: string) {
    const named = shell.settings.groupNames.find((item) => item.startsWith(`${folder}\t`));
    return named ? named.slice(folder.length + 1) : shell.folderName(folder);
  }

export function fitImage(shell: ShellState, event: Event) {
    const image = event.currentTarget as HTMLImageElement;
    const side = Math.max(image.naturalWidth, image.naturalHeight);
    const scale = side > 0 && side < 128 ? Math.floor(128 / side) : 1;
    image.style.width = scale > 1 ? `${image.naturalWidth * scale}px` : "";
    image.style.imageRendering = scale > 1 ? "pixelated" : "";
  }

const pixelJobs = new WeakMap<ShellState, AbortController>();

export function clearPixel(shell: ShellState) {
    pixelJobs.get(shell)?.abort();
    pixelJobs.delete(shell);
    if (shell.pixelUrl.startsWith("blob:")) URL.revokeObjectURL(shell.pixelUrl);
    shell.pixelUrl = "";
    shell.pixelStatus = "idle";
}

export async function paintPixel(shell: ShellState, left: string, right: string) {
    clearPixel(shell);
    const controller = new AbortController();
    pixelJobs.set(shell, controller);
    const path = shell.repoPath();
    const openGen = shell.openGen;
    const file = shell.selectedPath;
    const side = shell.selectedSide;
    const commit = shell.selectedCommit;
    const historyFile = shell.historyFile;
    const section = shell.section;
    const old = shell.imageOld;
    const next = shell.imageNew;
    const current = () => pixelJobs.get(shell) === controller && openGen === shell.openGen && shell.repoPath() === path
      && shell.selectedPath === file && shell.selectedSide === side && shell.selectedCommit === commit && shell.historyFile === historyFile
      && shell.section === section && shell.imageOld === old && shell.imageNew === next && shell.imageMode === "pixel";
    shell.pixelStatus = "working";
    try {
      const blob = await comparePixels(left, right, controller.signal);
      if (!current()) return;
      shell.pixelUrl = URL.createObjectURL(blob);
      shell.pixelStatus = "idle";
    } catch (error) {
      if (current()) shell.pixelStatus = error instanceof PixelDiffLimitError ? "too-large" : "error";
    } finally {
      if (pixelJobs.get(shell) === controller) pixelJobs.delete(shell);
    }
}

export function selectChangeFile(shell: ShellState, path: string) {
    if (!path) return;
    shell.historyFile = path;
    shell.commitCollapsed = shell.expandParents(path, shell.commitCollapsed);
    shell.revealSelectedRow();
    if (shell.mode === "live") void shell.pickCommitFile(path);
  }

export function selectTreeFile(shell: ShellState, path: string) {
    if (!path) return;
    shell.historyFile = path;
    shell.treeCollapsed = shell.expandParents(path, shell.treeCollapsed);
    shell.blobTop = 0;
    shell.preview = null;
    shell.treeBinary = false;
    if (shell.mode === "live") void shell.openTreeFile(path);
    shell.revealSelectedRow();
  }

type BlameRead = { path: string | undefined; file: string; version: string; count: number; current: () => boolean; pending: Set<number>; loaded: Set<number> };
const blameReads = new WeakMap<ShellState, BlameRead>();

export async function loadBlameRange(shell: ShellState) {
    const read = blameReads.get(shell);
    if (!read?.current() || !shell.blameLines?.length) return;
    const start = Math.floor(Math.max(0, shell.blameTop / shell.diffRowHeight) / 200) * 200;
    if (read.pending.has(start) || read.loaded.has(start)) return;
    const end = Math.min(start + 200, read.count);
    if (end <= start) return;
    read.pending.add(start);
    try {
      const rows = await invoke<BlameLine[]>("blame_file", { path: read.path, file: read.file, start: start + 1, end, version: read.version });
      if (!read.current() || !shell.blameLines) return;
      const next = [...shell.blameLines];
      for (const row of rows) if (!row.truncated && row.line > 0 && row.line <= next.length) next[row.line - 1] = row;
      shell.blameLines = next; read.loaded.add(start);
    } catch (error) { if (read.current()) shell.actionError = shell.message(error); }
    finally { read.pending.delete(start); }
  }

export async function showBlame(shell: ShellState, file: string) {
    const path = shell.repoPath();
    if (path) cancelReads(path);
    const openGen = shell.openGen;
    const gen = ++shell.blameGen;
    const selection = shell.selectedPath;
    const side = shell.selectedSide;
    const section = shell.section;
    const patchGen = shell.patchGen;
    const commit = shell.selectedCommit;
    const historyFile = shell.historyFile;
    const current = () => gen === shell.blameGen && openGen === shell.openGen && shell.repoPath() === path
      && shell.selectedPath === selection && shell.selectedSide === side && shell.section === section
      && shell.patchGen === patchGen && shell.selectedCommit === commit && shell.historyFile === historyFile && shell.blameLines !== null;
    shell.blameLines = [];
    shell.blameTop = 0;
    await shell.withWork(shell.tr("chrome.readingFile"), async () => {
      try {
        const source = await invoke<{ text: string; version: string; truncated: boolean }>("blame_source", { path, file });
        if (!current() || shell.blameLines === null) return;
        const text = source.text.split(/\r?\n/); if (text.at(-1) === "") text.pop();
        const rows: BlameLine[] = [];
        for (let index = 0; index < Math.min(text.length, 50_000); index++) {
          rows.push({ id: "", shortId: "", summary: "", author: "", line: index + 1, text: text[index], truncated: false });
          if (index % 1000 === 999) { await new Promise<void>((resolve) => requestAnimationFrame(() => resolve())); if (!current()) return; }
        }
        if (source.truncated || text.length > 50_000) rows.push({ id: "", shortId: "", summary: "", author: "", line: 0, text: "…", truncated: true });
        shell.blameLines = rows;
        const visible = () => current() && shell.blameLines !== null;
        blameReads.set(shell, { path, file, version: source.version, count: Math.min(text.length, 50_000), current: visible, pending: new Set(), loaded: new Set() });
        void loadBlameRange(shell);
      } catch (error) {
        if (current()) shell.actionError = shell.message(error);
      }
    });
  }

export function flatEntries(shell: ShellState, files: Row[]) {
    const cached = flatEntryCache.get(files);
    if (cached) return cached;
    const entries = [...files]
      .sort((a, b) => a.path.localeCompare(b.path))
      .map((file) => ({ key: `file:${file.path}`, kind: "file" as const, path: file.path, file, depth: 0 }));
    flatEntryCache.set(files, entries);
    return entries;
  }

const flatEntryCache = new WeakMap<object, TreeEntry[]>();

export function asTree(shell: ShellState, files: Row[], collapsed = shell.collapsedDirs) {
    type Node = { name: string; path: string; kind: "dir" | "file"; file?: Row; children: Node[] };
    const root: Node = { name: "", path: "", kind: "dir", children: [] };
    // A map per directory keeps sibling lookup O(1); scanning `children` for every
    // path segment turned a flat 50k-file list into minutes of work.
    const lookup = new Map<Node, Map<string, Node>>();
    const childrenOf = (node: Node) => {
      let map = lookup.get(node);
      if (!map) {
        map = new Map();
        lookup.set(node, map);
      }
      return map;
    };
    for (const file of files) {
      const parts = file.path.split(/[/\\]/);
      let node = root;
      let acc = "";
      parts.forEach((part, index) => {
        acc = acc ? `${acc}/${part}` : part;
        const last = index === parts.length - 1;
        const siblings = childrenOf(node);
        let child = siblings.get(part);
        if (!child) {
          child = { name: part, path: acc, kind: last ? "file" : "dir", file: last ? file : undefined, children: [] };
          siblings.set(part, child);
          node.children.push(child);
        } else if (last) {
          child.kind = "file";
          child.file = file;
        }
        node = child;
      });
    }
    const sortNodes = (nodes: Node[]) => {
      nodes.sort((a, b) => (a.kind === b.kind ? a.name.localeCompare(b.name) : a.kind === "dir" ? -1 : 1));
      for (const node of nodes) sortNodes(node.children);
    };
    sortNodes(root.children);
    const hidden = new Set(collapsed);
    const flat: TreeEntry[] = [];
    const walk = (nodes: Node[], depth: number) => {
      for (const node of nodes) {
        flat.push({ key: `${node.kind}:${node.path}`, kind: node.kind, path: node.path, file: node.file, depth });
        if (node.kind === "dir" && !hidden.has(node.path)) walk(node.children, depth + 1);
      }
    };
    walk(root.children, 0);
    return flat;
  }

export function toggleDir(shell: ShellState, path: string) {
    shell.collapsedDirs = shell.collapsedDirs.includes(path) ? shell.collapsedDirs.filter((item) => item !== path) : [...shell.collapsedDirs, path];
  }

export type FolderFold = "open-all" | "close-all" | "open-first" | "close-first";

/** Directory paths (joined with `/`, same keying as `asTree`) within a depth range. */
function dirsBetween(files: Row[], minDepth: number, maxDepth: number) {
    const dirs = new Set<string>();
    for (const file of files) {
      const parts = file.path.split(/[/\\]/);
      let acc = "";
      for (let index = 0; index < parts.length - 1; index += 1) {
        acc = acc ? `${acc}/${parts[index]}` : parts[index];
        if (index >= minDepth && index <= maxDepth) dirs.add(acc);
      }
    }
    return dirs;
  }

/**
 * Fold every folder in both panes at once. `collapsedDirs` is shared by the
 * unstaged and staged trees, so one action keeps the two panes in step.
 */
export function setFolderFold(shell: ShellState, mode: FolderFold) {
    const files = [...shell.shownUnstaged, ...shell.shownStaged];
    if (mode === "open-all") shell.collapsedDirs = [];
    else if (mode === "close-all") shell.collapsedDirs = [...dirsBetween(files, 0, Number.MAX_SAFE_INTEGER)];
    else if (mode === "open-first") shell.collapsedDirs = [...dirsBetween(files, 1, Number.MAX_SAFE_INTEGER)];
    else shell.collapsedDirs = [...dirsBetween(files, 0, 0)];
  }

export function toggleCommitDir(shell: ShellState, path: string) {
    shell.commitCollapsed = shell.commitCollapsed.includes(path) ? shell.commitCollapsed.filter((item) => item !== path) : [...shell.commitCollapsed, path];
  }

let highlighter = $state.raw<typeof import("../highlight")>();
let highlightRequested = false;

export function paint(shell: ShellState, text: string, path: string): Token[] {
    const syntax = !shell.settings.disableSyntaxHighlight && !shell.heavyWrap;
    if (syntax && text && !highlightRequested) {
      highlightRequested = true;
      void import("../highlight").then((value) => { highlighter = value; }).catch(() => {});
    }
    const tokens = (syntax && highlighter?.highlight(text, path)) || [{ text, cls: "" }];
    if (!shell.settings.showWhitespace) return tokens;
    return tokens.map((token) => ({ ...token, text: token.text.replace(/ /g, "·").replace(/\t/g, "→") }));
  }

export function sampleBlob(shell: ShellState, path: string) {
    const lines = diffs[path];
    if (!lines) return "";
    return lines
      .filter((line) => !line.startsWith("@@") && !line.startsWith("-"))
      .map((line) => (line.startsWith("+") || line.startsWith(" ") ? line.slice(1) : line))
      .join("\n");
  }

export function fileKind(shell: ShellState, path: string) {
    const base = path.split(/[/\\]/).pop() ?? "";
    const dot = base.lastIndexOf(".");
    const ext = dot >= 0 ? base.slice(dot + 1).toLowerCase() : "";
    if (["png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "avif"].includes(ext)) return "image";
    if (ext === "json") return "json";
    if (["xml", "html", "htm", "svg", "xaml", "plist", "prefab", "csproj", "uxml"].includes(ext)) return "markup";
    if (["md", "txt", "rst", "adoc"].includes(ext)) return "text";
    if (["cs", "kt", "kts", "java", "ts", "tsx", "js", "jsx", "mjs", "cjs", "rs", "py", "go", "c", "cc", "cpp", "h", "hpp", "svelte", "vue", "css", "scss", "less", "php", "rb", "swift", "lua", "dart", "scala", "sh", "ps1", "sql"].includes(ext)) return "code";
    return "file";
  }

export function expandParents(shell: ShellState, path: string, collapsed: string[]) {
    const parts = path.split(/[/\\]/);
    const open = new Set<string>();
    let acc = "";
    for (let index = 0; index < parts.length - 1; index += 1) {
      acc = acc ? `${acc}/${parts[index]}` : (parts[index] ?? "");
      open.add(acc);
    }
    return collapsed.filter((item) => !open.has(item));
  }

export function collapseTreeExcept(shell: ShellState, paths: string[], focus: string | null) {
    const dirs = new Set<string>();
    for (const path of paths) {
      const parts = path.split(/[/\\]/);
      let acc = "";
      for (let index = 0; index < parts.length - 1; index += 1) {
        acc = acc ? `${acc}/${parts[index]}` : (parts[index] ?? "");
        dirs.add(acc);
      }
    }
    const open = new Set(focus ? dirs : []);
    if (focus) {
      open.clear();
      const parts = focus.split(/[/\\]/);
      let acc = "";
      for (let index = 0; index < parts.length - 1; index += 1) {
        acc = acc ? `${acc}/${parts[index]}` : (parts[index] ?? "");
        open.add(acc);
      }
    }
    return [...dirs].filter((dir) => !open.has(dir));
  }

export function markedLine(shell: ShellState, text: string, other: string, path: string) {
    const tokens = shell.paint(text, path);
    const plain = tokens.map((token) => ({ ...token, hot: false }));
    if (!other || other === text) return plain;
    const width = tokens.reduce((sum, token) => sum + token.text.length, 0);
    if (width !== text.length) return plain;
    return markTokens(tokens, changedRanges(other, text));
  }

export function patchOf(shell: ShellState, file: string) {
    shell.patchVersion;
    return shell.patchCache[file] ?? (shell.historyDiff?.path === file ? shell.historyDiff : null);
  }

const rowPaths = new WeakMap<readonly Row[], Set<string>>();

export function pickedIn(shell: ShellState, rows: Row[]) {
    if (shell.picked.length === 0) return [];
    let names = rowPaths.get(rows);
    if (!names) {
      names = new Set(rows.map((file) => file.path));
      rowPaths.set(rows, names);
    }
    return shell.picked.filter((path) => names.has(path));
  }

/** Batch completion must not scan the entire batch once per selected file. */
export function unpickFiles(shell: ShellState, files: readonly string[]) {
    const removed = new Set(files);
    shell.picked = shell.picked.filter((path) => !removed.has(path));
  }

export async function discardPicked(shell: ShellState, files = [...shell.picked]) {
    const names = [...new Set(files.filter((path) => path.length > 0))];
    if (names.length === 0 || shell.writeBlocked) return;
    await shell.mutate({ action: "discardUnstaged", files: names });
    if (!shell.actionError) unpickFiles(shell, names);
  }

export async function unstagePicked(shell: ShellState, files = [...shell.picked]) {
    if (files.length === 0 || shell.stageDisabled) return;
    const pending = shell.mutate({ action: "stagePaths", files, unstage: true });
    unpickFiles(shell, files);
    await pending;
  }

export async function stagePicked(shell: ShellState, files = [...shell.picked]) {
    if (files.length === 0 || shell.stageDisabled) return;
    const pending = shell.mutate({ action: "stagePaths", files, unstage: false });
    unpickFiles(shell, files);
    await pending;
  }

/** Conflict files among the picked rows; other picked files are left alone. */
export function pickedConflicts(shell: ShellState, files = [...shell.picked]) {
    const names = new Set(files);
    return shell.unstaged.filter((file) => file.letter === "C" && names.has(file.path)).map((file) => file.path);
  }

/** Keep `ours` or `theirs` for every picked conflict in one write. */
export async function resolvePicked(shell: ShellState, side: "ours" | "theirs", files = [...shell.picked]) {
    const names = [...new Set(files.filter((path) => path.length > 0))];
    if (names.length === 0 || shell.mode !== "live") return;
    await shell.mutate({ action: "resolvePaths", files: names, side });
    if (!shell.actionError) unpickFiles(shell, names);
  }

export function stageChosen(shell: ShellState, side: Side, files: string[]) {
    if (files.length > 1) {
      if (side === "staged") void shell.unstagePicked(files);
      else void shell.stagePicked(files);
      return;
    }
    const file = files[0];
    if (file) shell.runChange(side === "staged" ? "unstage_path" : "stage_path", { file });
  }

function rowOnSide(shell: ShellState, path: string, side: Side) {
    const rows = side === "staged" ? shell.staged : shell.unstaged;
    return rows.find((item) => item.path === path);
  }

function readingOnly(shell: ShellState) {
    return shell.onlyDiffReads();
  }

const flipping = new Set<string>();

/** Open or unclosed conflict markers. A cleaned file is safe to stage. */
function conflictMarkers(working: string) {
    let open = false;
    for (const line of working.split("\n")) {
      if (line.startsWith("<<<<<<<")) {
        open = true;
        continue;
      }
      if (open && line.startsWith(">>>>>>>")) return true;
    }
    return open;
  }

async function conflictCanStage(shell: ShellState, repo: string, path: string) {
    try {
      const view = await invoke<ConflictView>("conflict_view", { path: repo, file: path });
      if (shell.repoPath() !== repo) return false;
      if (view.binary) {
        shell.actionError = shell.tr("chrome.stageConflictBinary");
        return false;
      }
      const sides = await invoke<ConflictSides>("conflict_sides", { path: repo, file: path });
      if (shell.repoPath() !== repo || shell.dialog) return false;
      if (conflictMarkers(sides.working)) {
        shell.actionError = null;
        await shell.openTextMerge(path);
        shell.mergeLeft = view.theirs.label || shell.mergeLeft;
        shell.mergeRight = view.ours.label || shell.mergeRight;
        return false;
      }
      return true;
    } catch (error) {
      if (shell.repoPath() !== repo) return false;
      const text = shell.message(error);
      // Status can still say "conflict" after the index was already resolved.
      if (text.includes("is not unmerged")) return true;
      shell.actionError = text;
      return false;
    }
  }

/** Double-click moves one file to the other side. Conflicts are not staged blindly. */
export async function flipStage(shell: ShellState, path: string, side: Side) {
    if (shell.mode !== "live" || shell.stageDisabled || !path || shell.dialog || shell.menu || shell.launchOpen) return;
    const repo = shell.repoPath();
    const file = rowOnSide(shell, path, side);
    if (!repo || !file) return;
    const openGen = shell.openGen;
    const picked = shell.picked;
    const index = side === "unstaged" && shell.selectedSide === side && shell.selectedPath === path
      ? shell.shownUnstaged.findIndex((item) => item.path === path) : -1;
    const key = `${shell.jobKey(repo)}\0${side}\0${path}`;
    const checking = file.letter === "C";
    if (checking && flipping.has(key)) return;
    if (checking) flipping.add(key);
    try {
      if (file.letter === "C") {
        const ready = await conflictCanStage(shell, repo, path);
        if (!ready || shell.repoPath() !== repo || shell.dialog || shell.menu || shell.launchOpen) return;
        if (!rowOnSide(shell, path, side)) return;
      }
      const reading = readingOnly(shell);
      const result = await shell.runChange(side === "staged" ? "unstage_path" : "stage_path", { file: path }, reading);
      // Clicking a pending row also counts as choosing a preview, even on the same path.
      if (index < 0 || !result || shell.openGen !== openGen || shell.repoPath() !== repo || shell.selectedPath !== path || shell.picked !== picked) return;
      const remaining = shell.shownUnstaged.filter((item) => item.path !== path);
      const next = remaining[index] ?? remaining[index - 1];
      if (next) shell.selectFile(next.path, "unstaged");
    } finally {
      if (checking) flipping.delete(key);
    }
  }

export async function deletePicked(shell: ShellState, files = [...shell.picked]) {
    const names = [...new Set(files.filter((path) => path.length > 0))];
    if (names.length === 0) return;
    if (names.length === 1) await shell.mutate({ action: "delete", file: names[0] });
    else await shell.mutate({ action: "deletePaths", files: names });
    unpickFiles(shell, names);
  }

export function confirmPicked(shell: ShellState, files: string[], title: string, run: (files: string[]) => Promise<void>) {
    if (files.length === 0 || shell.mode !== "live") return;
    shell.ask(title, "", (selectedFiles = files) => void run(selectedFiles), files, { danger: true, selectedFiles: files });
  }

function pathSelection(files: string[], candidates: string[] = files) {
    const names = [...new Set(files.filter((path) => path.length > 0))];
    const listed = [...new Set([...candidates, ...names].filter((path) => path.length > 0))];
    return { names, listed };
  }

export function discardChosen(shell: ShellState, files: string[], focusConfirm = false, candidates = files, side: Side = "unstaged") {
    const { names, listed } = pathSelection(files, candidates);
    if (names.length === 0 || shell.mode !== "live") return;
    const allowed = new Set(listed);
    const includesSubmodule = shell.refs?.submodules.some((row) => allowed.has(row.path));
    const renames = new Map<string, string>();
    if (side === "staged") {
      for (const row of shell.stagedFiles) {
        if (row.kind === "renamed" && row.previousPath && allowed.has(row.path)) renames.set(row.path, row.previousPath);
      }
    }
    const path = shell.repoPath(), openGen = shell.openGen;
    const body = side === "staged" ? "dialog.discardStagedBody" : includesSubmodule ? "dialog.discardSubmoduleBody" : "dialog.discardFilesBody";
    shell.ask(shell.tr("chrome.discardSelected"), shell.tr(body), (selectedFiles = names) => {
      if (shell.openGen !== openGen || !shell.viewing(path)) return;
      const chosen = [...new Set(selectedFiles.filter((file) => allowed.has(file)))];
      if (chosen.length === 0) return;
      const request = side === "unstaged"
        ? { action: "discardUnstaged", files: chosen }
        : { action: "discardStaged", files: chosen.flatMap((file) => {
            const previous = renames.get(file);
            return previous ? [previous, file] : [file];
          }) };
      const discard = shell.bindMutation(request);
      void discard().then((outcome) => {
        if (outcome === "completed" && openGen === shell.openGen && shell.viewing(path)) unpickFiles(shell, chosen);
      });
    }, listed, { danger: true, focusConfirm, selectedFiles: names });
  }

export function deleteChosen(shell: ShellState, files: string[], candidates = files) {
    const { names, listed } = pathSelection(files, candidates);
    if (names.length === 0 || shell.mode !== "live") return;
    if (names.length === 1) {
      const remove = shell.bindMutation({ action: "delete", file: names[0] });
      shell.ask(shell.tr("menu.deleteFile"), shell.tr("dialog.deleteBody"), () => void remove(), [], { subject: names[0], danger: true });
      return;
    }
    shell.ask(shell.tr("chrome.deleteSelected"), "", (selectedFiles = names) => {
      const allowed = new Set(listed);
      const chosen = [...new Set(selectedFiles.filter((file) => allowed.has(file)))];
      if (chosen.length === 0) return;
      const remove = shell.bindMutation(chosen.length === 1 ? { action: "delete", file: chosen[0] } : { action: "deletePaths", files: chosen });
      void remove();
    }, listed, { danger: true, selectedFiles: names });
  }

export function openStash(shell: ShellState, files: string[], candidates = files) {
    const requested = [...new Set(files.filter((path) => path.length > 0))];
    let available = candidates;
    if (available.length === 0) {
      if (requested.length > 0) available = requested;
      else available = [...shell.unstaged, ...shell.staged].map((file) => file.path);
    }
    const initial = requested.length > 0 ? requested : available;
    const { names, listed } = pathSelection(initial, available);
    shell.draft = "";
    if (names.length === 0) {
      shell.stashFiles = [];
      shell.stashSelectedFiles = [];
      shell.dialog = "stash";
      return;
    }
    const selected = new Set(names);
    const untracked = (file: Row) => (file.letter === "A" || file.letter === "?") && selected.has(file.path);
    const selectedUntracked = shell.unstaged.some(untracked) || shell.staged.some(untracked);
    shell.includeUntracked = shell.settings.stashIncludeUntracked || selectedUntracked;
    shell.stashFiles = listed;
    shell.stashSelectedFiles = names;
    shell.dialog = "stash";
  }

export function ignoreTargets(shell: ShellState, path: string, side: Side) {
    const rows = side === "staged" ? shell.shownStaged : shell.shownUnstaged;
    const selected = shell.pickedIn(rows);
    if (selected.length > 1 && selected.includes(path)) return selected;
    return [path];
  }

export async function addIgnore(shell: ShellState, paths: string[], fake: boolean, directory: boolean) {
    const files = [...new Set(paths.filter((path) => path.length > 0))];
    if (files.length === 0 || shell.mode !== "live" || shell.writeBlocked) return;
    const path = shell.repoPath(), openGen = shell.openGen;
    const append = shell.bindMutation({ action: "appendIgnore", files, fake, directory });
    if (fake && shell.settings.fakeIgnore === false) {
      shell.settings = { ...shell.settings, fakeIgnore: true };
      void shell.savePrefs(false);
    }
    await append();
    if (shell.viewing(path) && shell.openGen === openGen) unpickFiles(shell, files);
  }

export function filesInDir(shell: ShellState, dir: string, side: Side) {
    const source = side === "staged" ? shell.shownStaged : shell.shownUnstaged;
    return source
      .filter((file) => file.path === dir || file.path.startsWith(`${dir}/`) || file.path.startsWith(`${dir}\\`))
      .map((file) => file.path);
  }

export async function stageFolder(shell: ShellState, dir: string, unstage: boolean) {
    if (shell.mode !== "live" || shell.stageDisabled) return;
    const files = shell.filesInDir(dir, unstage ? "staged" : "unstaged");
    if (files.length === 0) return;
    const pending = shell.runChange(unstage ? "unstage_path" : "stage_path", {
      file: dir, files, filtered: shell.fileQuery.trim().length > 0 || shell.conflictsOnly,
    }, readingOnly(shell));
    unpickFiles(shell, files);
    await pending;
  }

export function copyText(shell: ShellState, text: string) {
    const fallback = () => {
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.opacity = "0";
      area.style.left = "0";
      area.style.top = "0";
      document.body.appendChild(area);
      area.focus({ preventScroll: true });
      area.select();
      document.execCommand("copy");
      area.remove();
    };
    const clipboard = navigator.clipboard;
    if (!clipboard?.writeText) {
      fallback();
      return;
    }
    return clipboard.writeText(text).catch(() => {
      fallback();
    });
  }

export function clearTextSelection(shell: ShellState) {
    const had = Boolean(shell.heldText || shell.textWhere || shell.textFile);
    shell.heldText = null;
    shell.textWhere = null;
    shell.textFile = null;
    if (!had) return;
    document.querySelectorAll<HTMLElement>(".select-all").forEach((node) => {
      node.classList.remove("select-all");
      node.removeAttribute("data-select-side");
    });
    window.getSelection()?.removeAllRanges();
  }

export function rememberPointer(shell: ShellState, event: MouseEvent) {
    if (event.button !== 0) return;
    shell.clearTextSelection();
    const node = event.target instanceof Element ? event.target : null;
    if (!node || node.closest("input, textarea, select, [contenteditable='true'], .palette, .dialog, .menu")) return;
    const blob = node.closest<HTMLElement>(".blob-body");
    if (blob) {
      shell.keyTarget = "blob";
      shell.selectRoot = blob;
      return;
    }
    const card = node.closest<HTMLElement>(".fork-card");
    if (card) {
      shell.keyTarget = "detail";
      shell.selectRoot = card;
      return;
    }
    const diffBody = node.closest<HTMLElement>(".diff-body");
    if (diffBody || node.closest("section.diff, .detail-pane")) {
      shell.keyTarget = "diff";
      shell.selectRoot = diffBody;
      return;
    }
    if (node.closest(".staged-pane")) {
      shell.keyTarget = "staged";
      shell.selectRoot = null;
      return;
    }
    if (node.closest(".unstaged-pane")) {
      shell.keyTarget = shell.fileLayout === "combined" ? "combined" : "unstaged";
      shell.selectRoot = null;
      return;
    }
    if (node.closest(".commit-row")) {
      shell.keyTarget = "commits";
      shell.selectRoot = null;
    }
  }

export function diffSide(shell: ShellState, root: HTMLElement) {
    if (!root.classList.contains("split")) return "all";
    if (root.classList.contains("pick-right")) return "right";
    if (root.classList.contains("pick-left")) return "left";
    return shell.splitPick;
  }

export function blockText(shell: ShellState, root: HTMLElement, side: "left" | "right" | "all") {
    if ((side === "left" || side === "right") && root === shell.diffEl && shell.splitRows.length > 0) {
      const mark = side === "left" ? "delete" : "add";
      return shell.splitRows
        .map((row) => {
          const kind = side === "left" ? row.leftKind : row.rightKind;
          const text = side === "left" ? row.left : row.right;
          return (shell.settings.showDiffMarks && kind === mark ? (side === "left" ? "-" : "+") : "") + text;
        })
        .join("\n");
    }
    if (side === "left" || side === "right") {
      return [...root.querySelectorAll<HTMLElement>(`.split-code[data-side="${side}"] .split-text`)]
        .map((node) => node.textContent ?? "")
        .join("\n");
    }
    if (root.classList.contains("blob-body")) return shell.blobLines.join("\n");
    if (root.classList.contains("fork-card")) {
      const subject = root.querySelector(".detail-message")?.textContent?.trim() ?? "";
      const body = root.querySelector(".detail-body-text")?.textContent ?? "";
      return [subject, body].filter((part) => part.length > 0).join("\n\n");
    }
    if (root.querySelector("button.virtual-row") && shell.blameLines) return shell.blameLines.map((line) => line.text).join("\n");
    if (shell.section === "changes" && root.closest("section.diff")) {
      return shell.mode === "live" ? (shell.diff?.lines ?? []).map((line) => line.text).join("\n") : shell.selectedDiff.join("\n");
    }
    if (root.tagName === "PRE") return root.textContent ?? "";
    const lines = [...root.querySelectorAll<HTMLElement>(":scope > span")];
    if (lines.length > 0) return lines.map((node) => node.textContent ?? "").join("\n");
    return root.innerText || "";
  }

export function activeTextRoot(shell: ShellState) {
    if (shell.selectRoot?.isConnected) return shell.selectRoot;
    if (shell.keyTarget === "blob") return document.querySelector<HTMLElement>(".blob-body");
    if (shell.keyTarget === "detail") return document.querySelector<HTMLElement>(".fork-card");
    if (shell.keyTarget === "diff") return document.querySelector<HTMLElement>(shell.section === "changes" ? "section.diff .diff-body" : ".detail-pane .diff-body, .detail .diff-body");
    return null;
  }

export function fileTargetRows(shell: ShellState) {
    let target = shell.keyTarget;
    if (target !== "staged" && target !== "unstaged" && target !== "combined") target = shell.selectedSide === "staged" && shell.shownStaged.length > 0 ? "staged" : "unstaged";
    if (target === "staged" && shell.shownStaged.length === 0 && shell.shownUnstaged.length > 0) target = shell.fileLayout === "combined" ? "combined" : "unstaged";
    if (target === "unstaged" && shell.shownUnstaged.length === 0 && shell.shownStaged.length > 0) target = "staged";
    const rows = target === "staged" ? shell.shownStaged : target === "combined" ? [...shell.shownStaged, ...shell.shownUnstaged] : shell.shownUnstaged;
    return { target, rows };
  }

export function selectAllFiles(shell: ShellState) {
    shell.clearTextSelection();
    const { target, rows } = shell.fileTargetRows();
    if (rows.length === 0) return;
    shell.keyTarget = target;
    shell.picked = [...new Set(rows.map((file) => file.path))];
    const side: Side = target === "staged" ? "staged" : "unstaged";
    const keep = rows.some((file) => file.path === shell.selectedPath && (target === "combined" || shell.selectedSide === side));
    if (target === "staged" || target === "unstaged") shell.selectedSide = side;
    if (!keep) {
      const first = rows[0];
      if (!first) return;
      shell.selectedPath = first.path;
      if (target === "staged") shell.selectedSide = "staged";
      else if (target === "unstaged") shell.selectedSide = "unstaged";
      else shell.selectedSide = shell.shownStaged.some((file) => file.path === first.path) ? "staged" : "unstaged";
      shell.blameLines = null;
      if (shell.mode === "live") void shell.loadDiff();
    }
  }

export function collapseFileSelection(shell: ShellState, rows: Row[]) {
    const keep = rows.find((file) => file.path === shell.selectedPath) ?? rows[0];
    if (!keep) {
      shell.picked = [];
      return;
    }
    shell.picked = [keep.path];
    if (shell.selectedPath === keep.path) return;
    shell.selectedPath = keep.path;
    if (shell.keyTarget === "staged") shell.selectedSide = "staged";
    else if (shell.keyTarget === "unstaged") shell.selectedSide = "unstaged";
    shell.blameLines = null;
    if (shell.mode === "live") void shell.loadDiff();
  }

export function toggleAllDiffLines(shell: ShellState) {
    if (shell.blameLines || shell.section !== "changes" || shell.diffLines.length === 0) return false;
    const selected = new Set(shell.diffSelected);
    const complete = selected.size === shell.diffLines.length && shell.diffLines.every((_, index) => selected.has(index));
    shell.clearTextSelection();
    if (complete) {
      shell.diffSelected = [];
      return true;
    }
    shell.diffAnchor = 0;
    shell.diffSelected = shell.diffLines.map((_, index) => index);
    return true;
  }

export function selectAllHere(shell: ShellState) {
    const textZone = shell.keyTarget === "diff" || shell.keyTarget === "blob" || shell.keyTarget === "detail";
    if (textZone && shell.keyTarget === "diff" && shell.toggleAllDiffLines()) {
      if (shell.diffSelected.length > 0) {
        const root = shell.activeTextRoot();
        if (root) {
          const side = shell.diffSide(root);
          const text = shell.blockText(root, side).replace(/\n$/, "");
          if (text.length > 0) {
            shell.heldText = text;
            shell.textSide = side;
          }
        }
      }
      return;
    }
    if (textZone && (shell.heldText || shell.textWhere || shell.textFile)) {
      shell.clearTextSelection();
      return;
    }
    const root = shell.activeTextRoot();
    if (root && textZone) {
      const side = shell.diffSide(root);
      const text = shell.blockText(root, side).replace(/\n$/, "");
      if (text.length > 0) {
        shell.heldText = text;
        shell.textSide = side;
        shell.textFile = null;
        shell.textWhere = null;
        if (shell.keyTarget === "blob") shell.textWhere = "blob";
        else if (shell.keyTarget === "detail") shell.textWhere = "detail";
        else if (shell.section === "changes" && root.closest("section.diff")) shell.textWhere = "changes";
        else shell.textFile = root.dataset.file || root.closest<HTMLElement>("[data-file]")?.dataset.file || null;
        if (!shell.textWhere && !shell.textFile) {
          root.classList.add("select-all");
          root.dataset.selectSide = side;
        }
        return;
      }
    }
    if (shell.section !== "changes") return;
    const { rows } = shell.fileTargetRows();
    const picked = new Set(shell.picked);
    if (rows.length > 1 && rows.every((file) => picked.has(file.path))) {
      shell.collapseFileSelection(rows);
      return;
    }
    shell.selectAllFiles();
  }

export function pathsForCopy(shell: ShellState) {
    if (shell.section !== "changes") return "";
    const rows = shell.keyTarget === "staged" ? shell.shownStaged : shell.keyTarget === "combined" ? [...shell.shownStaged, ...shell.shownUnstaged] : shell.keyTarget === "unstaged" ? shell.shownUnstaged : [];
    const chosen = shell.pickedIn(rows);
    return chosen.length > 1 ? chosen.join("\n") : "";
  }

export function fullPath(shell: ShellState, file: string) {
    const root = shell.snapshot?.path ?? "";
    const sep = root.includes("\\") ? "\\" : "/";
    const relative = sep === "\\" ? file.replaceAll("/", "\\") : file.replaceAll("\\", "/");
    return root ? `${root.replace(/[\\/]+$/, "")}${sep}${relative}` : relative;
  }

export function selectFile(shell: ShellState, path: string, side: Side, event?: MouseEvent) {
    // The second click of a double-click must not restart the same preview.
    if (event && event.detail > 1 && !event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey
      && shell.selectedPath === path && shell.selectedSide === side) return;
    const samePreview = shell.selectedPath === path && shell.selectedSide === side
      && shell.diff?.path === path && shell.diff.staged === (side === "staged");
    shell.blameGen += 1;
    shell.clearTextSelection();
    shell.conflictView = null;
    if (path !== shell.mergeFile) shell.textMerge = false;
    shell.selectedPath = path;
    shell.selectedSide = side;
    shell.blameLines = null;
    shell.diffAnchor = 0;
    shell.diffSelected = [];
    shell.diffTop = 0;
    if (shell.diffEl) shell.diffEl.scrollTop = 0;
    if (event?.shiftKey || event?.ctrlKey || event?.metaKey) {
      shell.picked = shell.picked.includes(path) ? shell.picked.filter((item) => item !== path) : [...shell.picked, path];
    } else {
      shell.picked = [path];
      const rows = side === "staged" ? shell.shownStaged : shell.shownUnstaged;
      const at = rows.findIndex((row) => row.path === path);
      if (at >= 0) shell.selectedIndex = at;
    }
    if (shell.mode === "live" && !samePreview) void shell.loadDiff();
  }

/** A folder click picks every file under it, so discard and stage act on the whole folder. */
export function selectFolder(shell: ShellState, dir: string, side: Side, event?: MouseEvent) {
    const files = shell.filesInDir(dir, side);
    if (files.length === 0) return;
    shell.blameGen += 1;
    shell.clearTextSelection();
    shell.conflictView = null;
    if (files.includes(shell.mergeFile ?? "")) shell.textMerge = false;
    if (event?.shiftKey || event?.ctrlKey || event?.metaKey) {
      const picked = new Set(shell.picked);
      if (files.every((path) => picked.has(path))) unpickFiles(shell, files);
      else shell.picked = [...new Set([...shell.picked, ...files])];
    } else {
      shell.picked = files;
    }
    const first = files[0];
    if (!first) return;
    shell.selectedPath = first;
    shell.selectedSide = side;
    shell.blameLines = null;
    shell.diffAnchor = 0;
    shell.diffSelected = [];
    shell.diffTop = 0;
    if (shell.diffEl) shell.diffEl.scrollTop = 0;
    const rows = side === "staged" ? shell.shownStaged : shell.shownUnstaged;
    const at = rows.findIndex((row) => row.path === first);
    if (at >= 0) shell.selectedIndex = at;
    if (shell.mode === "live") void shell.loadDiff();
  }

const liveRows = new WeakMap<StatusFile, Row>();

export function toRow(shell: ShellState, file: StatusFile) {
    const cached = liveRows.get(file);
    if (cached) return cached;
    const mark = badge(file.kind);
    const row = { path: file.path, letter: mark.letter, tone: mark.tone };
    liveRows.set(file, row);
    return row;
  }

export function fileName(shell: ShellState, path: string) {
    const slash = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
    return slash >= 0 ? path.slice(slash + 1) : path;
  }

export function parentDir(shell: ShellState, path: string) {
    const slash = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
    return slash >= 0 ? path.slice(0, slash) : "";
  }

export function folderName(shell: ShellState, path: string) {
    const trimmed = path.replace(/[\\/]+$/, "");
    const slash = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
    return slash >= 0 ? trimmed.slice(slash + 1) : trimmed;
  }

export function normalPath(shell: ShellState, path: string) {
    return path.replace(/[\\/]+$/, "").replaceAll("\\", "/").toLowerCase();
  }

export function lineText(shell: ShellState, line: DiffLine) {
    return line.text.startsWith("+") || line.text.startsWith("-") || line.text.startsWith(" ")
      ? line.text.slice(1)
      : line.text;
  }

export function splitLineAt(shell: ShellState, row: SplitRow, side: "left" | "right") {
    if (row.lineIndex != null) return row.lineIndex;
    if (side === "left") return row.leftIndex ?? row.rightIndex ?? null;
    return row.rightIndex ?? row.leftIndex ?? null;
  }

export function selectDiffRange(shell: ShellState, from: number, to: number) {
    const start = Math.min(from, to);
    const end = Math.max(from, to);
    const next: number[] = [];
    for (let index = start; index <= end; index += 1) next.push(index);
    shell.diffSelected = next;
  }

export function toggleDiffLine(shell: ShellState, index: number) {
    shell.diffAnchor = index;
    shell.diffSelected = shell.diffSelected.includes(index) ? shell.diffSelected.filter((item) => item !== index) : [...shell.diffSelected, index].sort((left, right) => left - right);
  }

export function clickDiffLine(shell: ShellState, index: number, event: MouseEvent) {
    if (shell.baseline) return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest(".gutter, .split-no")) return;
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed && selection.anchorNode && target?.contains(selection.anchorNode)) return;
    if (event.shiftKey) shell.selectDiffRange(shell.diffAnchor, index);
    else if (event.ctrlKey || event.metaKey) shell.toggleDiffLine(index);
    else {
      shell.diffAnchor = index;
      shell.diffSelected = [index];
    }
  }

export function dragDiffLine(shell: ShellState, index: number, event: MouseEvent) {
    if (shell.baseline || event.button !== 0) return;
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) {
      shell.toggleDiffLine(index);
      return;
    }
    const anchor = event.shiftKey ? shell.diffAnchor : index;
    if (!event.shiftKey) shell.diffAnchor = index;
    shell.selectDiffRange(anchor, index);
    let frame = 0;
    let pendingX = event.clientX;
    let pendingY = event.clientY;
    let lastLine = index;
    const apply = () => {
      const body = shell.diffEl;
      if (!body) return;
      const rect = body.getBoundingClientRect();
      if (pendingY < rect.top + 28) body.scrollTop -= shell.diffRowHeight;
      else if (pendingY > rect.bottom - 28) body.scrollTop += shell.diffRowHeight;
      const hit = document.elementsFromPoint(pendingX, pendingY).find(
        (node): node is HTMLElement =>
          node instanceof HTMLElement && body.contains(node) && Number.isInteger(Number(node.dataset.line)),
      );
      const next = Number(hit?.dataset.line);
      if (Number.isInteger(next) && next !== lastLine) {
        lastLine = next;
        shell.selectDiffRange(anchor, next);
      }
    };
    const move = (ev: MouseEvent) => {
      pendingX = ev.clientX;
      pendingY = ev.clientY;
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        apply();
      });
    };
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      if (frame) {
        cancelAnimationFrame(frame);
        frame = 0;
        apply();
      }
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  }

export function chosenDiffLines(shell: ShellState, clicked: number) {
    const source = shell.diffSelected.includes(clicked) ? shell.diffSelected : [clicked];
    let indexes = source.filter((index) => index >= 0 && index < shell.diffLines.length);
    if (indexes.length === 0 && clicked >= 0 && clicked < shell.diffLines.length) indexes = [clicked];
    indexes = [...indexes].sort((left, right) => left - right);
    const same = indexes.length === shell.diffSelected.length && indexes.every((index, at) => shell.diffSelected[at] === index);
    if (!same) {
      shell.diffAnchor = clicked;
      shell.diffSelected = indexes;
    }
    return indexes;
  }

const hunkIndexCache = new WeakMap<DiffLine[], { changes: Int32Array; headers: Map<number, number> }>();

function changedHunkIndex(lines: DiffLine[]) {
    const cached = hunkIndexCache.get(lines);
    if (cached) return cached;
    const changes = new Int32Array(lines.length).fill(-1);
    const headers = new Map<number, number>();
    let header = -1;
    let hunk = -1;
    let inChange = false;
    for (let cursor = 0; cursor < lines.length; cursor += 1) {
      const kind = lines[cursor]?.kind;
      if (kind === "hunk") header = cursor;
      const changed = kind === "add" || kind === "delete";
      if (changed && !inChange) {
        hunk += 1;
        inChange = true;
        if (header >= 0) {
          // A Git header points to the first stageable block in its context.
          headers.set(header, hunk);
          header = -1;
        }
      } else if (!changed && !(kind === "meta" && lines[cursor]?.text.startsWith("\\ "))) {
        inChange = false;
      }
      if (changed) changes[cursor] = hunk;
    }
    const index = { changes, headers };
    hunkIndexCache.set(lines, index);
    return index;
  }

export function hunkOf(shell: ShellState, index: number) {
    const { changes, headers } = changedHunkIndex(shell.diffLines);
    const hunk = headers.get(index) ?? changes[index] ?? -1;
    return hunk >= 0 ? hunk : null;
  }

/** Inclusive start / exclusive end for each displayed hunk in the current diff. */
export function hunkRanges(shell: ShellState) {
    const ranges: { index: number; start: number; end: number }[] = [];
    const { changes } = changedHunkIndex(shell.diffLines);
    let current: { index: number; start: number; end: number } | null = null;
    for (let cursor = 0; cursor < shell.diffLines.length; cursor += 1) {
      const index = changes[cursor] ?? -1;
      if (index < 0) {
        if (current) {
          ranges.push(current);
          current = null;
        }
        continue;
      }
      if (!current || current.index !== index) {
        if (current) ranges.push(current);
        current = { index, start: cursor, end: cursor + 1 };
      } else {
        current.end = cursor + 1;
      }
    }
    if (current) ranges.push(current);
    return ranges;
  }

export function editorLineNo(shell: ShellState, index: number) {
    const row = shell.shownDiffLines[index];
    const number = Number(row?.newNo || row?.oldNo || 0);
    return number > 0 ? number : 1;
  }

export function removesOnApply(shell: ShellState, line: DiffLine, action: "stageLine" | "discardLine", unstage: boolean) {
    if (action === "discardLine") return line.kind === "add";
    return unstage === (line.kind === "add");
  }

export async function applyLineOps(shell: ShellState, action: "stageLine" | "discardLine", entries: { line: DiffLine; index: number }[], binding = { path: shell.repoPath(), file: shell.selectedPath, unstage: shell.selectedSide === "staged", expected: shell.patchExpectation(), openGen: shell.openGen }) {
    const { file, path, unstage, expected, openGen } = binding;
    if (!file || entries.length === 0 || !shell.backend() || shell.writeBlocked || shell.pathPending(file)) return;
    const ordered = [...entries]
      .filter((entry) => (action === "stageLine" ? entry.line.stageAt : entry.line.workAt) != null)
      .sort((left, right) => {
        // Positions were computed against the current file. Apply from the bottom,
        // and remove a line before inserting another at the same index.
        const leftAt = (action === "stageLine" ? left.line.stageAt : left.line.workAt) ?? 0;
        const rightAt = (action === "stageLine" ? right.line.stageAt : right.line.workAt) ?? 0;
        if (leftAt !== rightAt) return rightAt - leftAt;
        const leftRemove = shell.removesOnApply(left.line, action, unstage);
        const rightRemove = shell.removesOnApply(right.line, action, unstage);
        if (leftRemove !== rightRemove) return leftRemove ? -1 : 1;
        return right.index - left.index;
      });
    if (ordered.length === 0) return;
    if (!path) return;
    const current = () => openGen === shell.openGen && shell.viewing(path);
    shell.actionError = null;
    shell.startWork(shell.tr("chrome.working"), path);
    shell.diffSelected = [];
    try {
      const lines = ordered.flatMap((entry) => {
        const at = action === "stageLine" ? entry.line.stageAt : entry.line.workAt;
        return at == null ? [] : [{ text: shell.lineText(entry.line), addition: entry.line.kind === "add", at }];
      });
      if (lines.length === 0) return;
      const value = await invoke<StatusSnapshot & import("../operation-flow").MutationResult>("mutate", {
        path,
        __expectedDiff: expected,
        request: action === "stageLine"
          ? { action: "stageLines", file, lines, unstage }
          : { action: "discardLines", file, lines },
      });
      if (value.outcome === "failed") throw new Error(value.error || value.log);
      if (current()) {
        shell.applySnapshot(value);
        void shell.loadDiff();
      }
    } catch (error) {
      if (!current()) return;
      shell.actionError = shell.message(error);
      if (action === "stageLine" && shell.settings.ignoreSpace) shell.actionError = `${shell.actionError} ${shell.tr("dialog.spaceHint")}`;
      try {
        const status = await invoke<StatusSnapshot>("workspace_status", { path });
        if (!current()) return;
        shell.applySnapshot(status);
        void shell.loadDiff();
      } catch {
        /* keep the action error */
      }
    } finally {
      shell.stopWork(path);
    }
  }

export async function showLineHistory(shell: ShellState, line: DiffLine | undefined, target = shell.selectedPath) {
    const text = line ? shell.lineText(line).trim() : "";
    if (!target || !text) return;
    const path = shell.repoPath(), file = target, openGen = shell.openGen;
    shell.commandOutput = shell.tr("chrome.reading");
    shell.dialog = "output";
    const result = await invoke<string>("pick_history", { path, file, text }).catch((error) => shell.message(error));
    if (shell.dialog === "output" && shell.openGen === openGen && shell.viewing(path) && (shell.selectedPath === file || shell.historyFile === file)) shell.commandOutput = result;
  }
