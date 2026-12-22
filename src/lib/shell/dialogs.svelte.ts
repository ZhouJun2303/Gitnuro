import { onMount, tick } from "svelte";
import { invoke, traceOperation } from "../perf";
import { beginWorktree, occupiedWorktree, openWorktree } from "./worktrees";
import { isReadSuperseded } from "../read-scheduler";
import { areasFor } from "../operation-policy";
import { mergeResponse } from "../reconcile";
import { broadcastLocale } from "../i18n/sync";
import { broadcastAppearance, confirmAppearance } from "../appearance";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commits, diffs, sampleConflictText, sampleConflictViews, sampleImages, sampleNotices, samplePulls, sampleReflog, staged as sampleStaged, unstaged as sampleUnstaged, type FileChange } from "../sample";
import { clipboardCloneUrl, clipboardRemote, cloneTarget, cloneUrl, remoteFromText, repoNameFromUrl, safeFolderName } from "../clonePath";
import {
    badge,
    type BlameLine,
    type CommandRecord,
    type CommitDetail,
    type CommitRow,
    type CommitTypeRecord,
    type ConflictSides,
    type ConflictView,
    type DiffLine,
    type FileDiff,
    type FilePreview,
    type InProgress,
    type RefSnapshot,
    type Account,
    type Settings,
    type StatusFile,
    type StatusSnapshot,
    type Suggestion,
    type ToolRecord,
    type UpdateNotice,
    recentWorkspaceId,
    workspaceTabWidth,
  } from "../status";
import type { Mode, Side, Row, Dialog, MergePiece, MergePick, RepoFacts, MenuItem, ConfirmAsk, TreeEntry, RepoEntry, CommandEntry, CommandFilter, RepoJob, PrefTab, LaunchItem, Place, SearchKey, StatusNoticeId } from "./types";
import { MergeDocument, mergeConflictMark, type MergeChunkDraft, type MergeDocumentPiece } from "./mergeLayout";
import { alignMergeInput, physicalLines } from "./mergeInput";
import { STATUS_NOTICE_ENTRY } from "./types";
import type { ShellState } from "./state.svelte";
import { alignCommitTemplate, commitTypeName, commitTypesOf, isCommentary, isCommitType, setCommitTypes, splitSubject, validCommitTypeName, withoutRepeatedSubject } from "./commitMessage";

export async function selectPrefTab(shell: ShellState, tab: PrefTab) {
    shell.prefTab = tab;
    if (tab === "integration" && !shell.labPage) void shell.loadExternalTools();
    await tick();
    shell.prefPage?.scrollTo(0, 0);
  }

export async function openLaunch(shell: ShellState) {
    if (shell.dialog || shell.textMerge || shell.confirmAsk || shell.forgeOpen) return;
    shell.dismissMenu(false);
    shell.repoPickerOpen = false;
    shell.commandLogOpen = false;
    shell.launch = "";
    shell.launchIndex = 0;
    shell.launchOpen = true;
    await tick();
    shell.launchEl?.focus();
  }

export function closeLaunch(shell: ShellState) {
    shell.launchOpen = false;
    shell.launch = "";
    shell.launchIndex = 0;
    shell.launchMode = "commands";
  }

export function runLaunch(shell: ShellState, item: LaunchItem) {
    if (!item.stay) shell.closeLaunch();
    item.run();
  }

export function onLaunchKey(shell: ShellState, event: KeyboardEvent) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      event.stopPropagation();
      shell.launchIndex = Math.min(shell.matches.length - 1, shell.launchIndex + 1);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      event.stopPropagation();
      shell.launchIndex = Math.max(0, shell.launchIndex - 1);
    } else if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      const item = shell.matches[shell.launchIndex] ?? shell.matches[0];
      if (item) shell.runLaunch(item);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      shell.closeLaunch();
    } else if (event.key === "Backspace" && shell.launchMode === "files" && shell.launch === "") {
      event.preventDefault();
      event.stopPropagation();
      shell.launchMode = "commands";
      shell.launchIndex = 0;
    }
  }

export function placeCommandLog(shell: ShellState) {
    const rect = shell.commandButton?.getBoundingClientRect();
    const width = Math.min(860, window.innerWidth - 16);
    const y = rect ? rect.bottom + 8 : 76;
    const preferred = rect ? rect.left - 280 : 12;
    shell.commandPos = {
      x: Math.max(8, Math.min(preferred, window.innerWidth - width - 8)),
      y,
      width,
      maxHeight: Math.max(280, Math.min(480, window.innerHeight - y - 12)),
    };
  }

export function openCommandLog(shell: ShellState, prefer?: CommandFilter | StatusNoticeId) {
    shell.pruneErrorLog();
    if (prefer === "notices" || (typeof prefer === "string" && prefer in STATUS_NOTICE_ENTRY)) {
      shell.commandFilter = "notices";
      if (prefer !== "notices") shell.commandPick = STATUS_NOTICE_ENTRY[prefer as StatusNoticeId];
    } else if (prefer === "errors" || prefer === "all" || prefer === "user" || prefer === "background") {
      shell.commandFilter = prefer;
    } else if (shell.unseenErrors > 0) {
      shell.commandFilter = "errors";
    } else if (shell.statusNotices.length > 0) {
      shell.commandFilter = "notices";
      if (shell.floorNotice) shell.commandPick = STATUS_NOTICE_ENTRY[shell.floorNotice.id];
    }
    shell.unseenErrors = 0;
    shell.seedSampleCommands();
    if (!shell.visibleCommands().some((item) => item.id === shell.commandPick)) shell.commandPick = shell.visibleCommands()[0]?.id ?? 0;
    shell.repoPickerOpen = false;
    shell.closeLaunch();
    shell.dismissMenu(false);
    shell.placeCommandLog();
    shell.commandLogOpen = true;
  }

export function showCommandFilter(shell: ShellState, next: CommandFilter) {
    shell.commandFilter = next;
    if (!shell.visibleCommands().some((item) => item.id === shell.commandPick)) shell.commandPick = shell.visibleCommands()[0]?.id ?? 0;
  }

export async function fillFromMessage(shell: ShellState, text: string) {
    const [first, ...rest] = text.replace(/\r\n/g, "\n").split("\n");
    shell.applySubject(first ?? "");
    shell.description = rest.join("\n").replace(/^\n/, "").trim();
  }

export async function fillTemplate(shell: ShellState) {
    const path = shell.repoPath(), gen = shell.openGen;
    const summary = shell.summary, description = shell.description;
    const value = await shell.loadFacts(true);
    if (gen !== shell.openGen || !shell.viewing(path)) return;
    if (!value?.template.trim()) return;
    const aligned = alignCommitTemplate(value.template);
    // `feat:` with an empty subject is the template placeholder. Keep the chosen type.
    if (shell.summary === summary && !summary.trim() && splitSubject(aligned.subject).text.trim()) shell.applySubject(aligned.subject);
    if (shell.description === description && (!description.trim() || isCommentary(description))) shell.description = aligned.description;
  }

export function mergeTextReady(text: string) {
    return !/^(?:<<<<<<<.*|=======|>>>>>>>.*|--- Merge Conflict ---)\s*$/m.test(text);
  }

export function hunkIncludes(pick: MergePick, side: "ours" | "theirs") {
    if (pick === "both") return true;
    if (pick === "none") return false;
    return pick === side;
  }

export function pickFromIncludes(theirs: boolean, ours: boolean): MergePick {
    if (theirs && ours) return "both";
    if (theirs) return "theirs";
    if (ours) return "ours";
    return "none";
  }

export function chosenHunkText(piece: Extract<MergePiece, { kind: "hunk" }>, emptyMark = mergeConflictMark) {
    const left = hunkIncludes(piece.pick, "theirs");
    const right = hunkIncludes(piece.pick, "ours");
    if (!left && !right) return emptyMark;
    const parts: string[] = [];
    if (left && (piece.theirs.length > 0 || piece.theirsLines === 1)) parts.push(piece.theirs);
    if (right && (piece.ours.length > 0 || piece.oursLines === 1)) parts.push(piece.ours);
    return parts.join("\n");
  }

export function splitConflicts(shell: ShellState, working: string) {
    const lines = working.split("\n");
    const pieces: MergePiece[] = [];
    let text: string[] = [];
    let ours: string[] = [];
    let base: string[] = [];
    let theirs: string[] = [];
    let mode: "text" | "ours" | "base" | "theirs" = "text";
    let start = -1;
    let markerSize = 7;
    let conflictNumber = 0;
    const flush = () => {
      if (text.length > 0) pieces.push({ kind: "text", text: text.join("\n") });
      text = [];
    };
    for (const [index, line] of lines.entries()) {
      if (mode === "text") {
        const marker = /^(<{3,})(?:[ \t\r]|$)/.exec(line);
        if (marker) {
          start = index;
          markerSize = marker[1].length;
          mode = "ours";
          ours = [];
          base = [];
          theirs = [];
        } else text.push(line);
        continue;
      }
      if (mode === "ours" && line.startsWith("|".repeat(markerSize) + " ")) {
        mode = "base";
        continue;
      }
      if ((mode === "ours" || mode === "base") && line.trimEnd() === "=".repeat(markerSize)) {
        mode = "theirs";
        continue;
      }
      const end = ">".repeat(markerSize);
      if (mode === "theirs" && (line.startsWith(end + " ") || line.trimEnd() === end)) {
        flush();
        pieces.push({
          kind: "hunk",
          id: `merge-hunk-${conflictNumber++}`,
          base: base.join("\n"),
          ours: ours.join("\n"),
          theirs: theirs.join("\n"),
          baseLines: base.length,
          oursLines: ours.length,
          theirsLines: theirs.length,
          markers: [start, index],
          pick: "none",
        });
        mode = "text";
        continue;
      }
      if (mode === "ours") ours.push(line);
      else if (mode === "base") base.push(line);
      else if (mode === "theirs") theirs.push(line);
    }
    if (mode !== "text") text = text.concat(lines.slice(start));
    flush();
    return pieces;
  }

export function joinedPieces(shell: ShellState, pieces: MergePiece[]) {
    return pieces
      .flatMap((piece) => {
        if (piece.kind === "text") return [piece.text];
        const text = chosenHunkText(piece);
        const blankLine = (hunkIncludes(piece.pick, "ours") && piece.oursLines === 1)
          || (hunkIncludes(piece.pick, "theirs") && piece.theirsLines === 1);
        return piece.pick !== "none" && text === "" && !blankLine ? [] : [text];
      })
      .join("\n");
  }

function piecesFromSides(shell: ShellState, sides: { base?: string; ours: string; theirs: string; working: string }) {
    const pieces = shell.splitConflicts(sides.working);
    if (pieces.some((piece) => piece.kind === "hunk")) return pieces;
    const base = physicalLines(sides.base ?? ""), ours = physicalLines(sides.ours), theirs = physicalLines(sides.theirs);
    return [{ kind: "hunk" as const, id: "merge-hunk-0", base: base.join("\n"), ours: ours.join("\n"), theirs: theirs.join("\n"),
      baseLines: base.length, oursLines: ours.length, theirsLines: theirs.length, pick: "none" as const }];
  }

/** Past this, moving the whole text through the window costs more than a merge view is worth. */
const MERGE_TEXT_LIMIT = 8_000_000;
const MERGE_LINE_LIMIT = 200_000;
/** Above this, opening the merge panel offers a load button instead of building the view. */
const MERGE_AUTO_LIMIT = 200_000;
const MERGE_AUTO_LINES = 8_000;

function textTooBig(text: string) {
    if (text.length > MERGE_TEXT_LIMIT) return true;
    let lines = 1;
    for (let index = 0; index < text.length; index += 1) {
      if (text.charCodeAt(index) === 10 && ++lines > MERGE_LINE_LIMIT) return true;
    }
    return false;
  }

function textNeedsLoad(text: string) {
    if (text.length > MERGE_AUTO_LIMIT) return true;
    let lines = 1;
    for (let index = 0; index < text.length; index += 1) {
      if (text.charCodeAt(index) === 10 && ++lines > MERGE_AUTO_LINES) return true;
    }
    return false;
  }

function sidesTooBig(sides: { base?: string; ours: string; theirs: string; working: string }) {
    return textTooBig(sides.working) || textTooBig(sides.base ?? "") || textTooBig(sides.ours) || textTooBig(sides.theirs);
  }

function sidesNeedLoad(sides: { base?: string; ours: string; theirs: string; working: string }) {
    return textNeedsLoad(sides.working) || textNeedsLoad(sides.base ?? "") || textNeedsLoad(sides.ours) || textNeedsLoad(sides.theirs);
  }

function conflictReadTooLarge(error: unknown) {
    const message = error instanceof Error ? error.message : String(error);
    return /conflict (?:side|working file) exceeds|exceeds \d+ bytes/i.test(message);
  }

type MergeDraft = {
  version?: string;
  result?: string;
  edited: boolean;
  chunks?: MergeChunkDraft[];
  /** Kept for drafts written before line selection. */
  choices?: { id: string; pick: MergePick }[];
  /** Kept for drafts written by older builds. */
  pieces?: MergePiece[];
  signature?: string;
  savedAt: number;
};

function mergeStorage(): Storage | null {
  try {
    return typeof window !== "undefined" ? window.localStorage : null;
  } catch {
    return null;
  }
}

function mergeDraftKey(shell: ShellState, file = shell.mergeFile) {
  const repo = shell.repoPath() || (shell.mode === "sample" ? "sample" : "");
  return `awegit.merge-draft.v1:${repo}\0${file}`;
}

function mergePieceSignature(pieces: MergeDocumentPiece[]) {
  return pieces.map((piece, index) => {
    if (piece.kind === "text") return `t:${index}:${piece.text.length}:${piece.text.slice(0, 12)}:${piece.text.slice(-12)}`;
    if (piece.kind === "context") return `c:${index}:${piece.lines.length}`;
    if (piece.kind === "change") return `a:${index}:${piece.columns.ours.length}:${piece.columns.theirs.length}:${piece.columns.result.length}`;
    return `h:${index}:${piece.id ?? `merge-hunk-${index}`}:${piece.base?.length ?? 0}:${piece.ours.length}:${piece.theirs.length}:${piece.baseLines ?? 0}:${piece.oursLines ?? 0}:${piece.theirsLines ?? 0}`;
  }).join("|");
}

function readMergeDraft(shell: ShellState, sides: ConflictSides, legacy: MergePiece[], pieces: MergeDocumentPiece[]) {
  const storage = mergeStorage();
  if (!storage || !shell.mergeFile) return false;
  try {
    const key = mergeDraftKey(shell);
    const raw = storage.getItem(key);
    if (!raw) return false;
    const draft = JSON.parse(raw) as Partial<MergeDraft>;
    if (draft.edited && typeof draft.result !== "string") return false;
    if (!Array.isArray(draft.chunks) && !Array.isArray(draft.choices) && !Array.isArray(draft.pieces)) return false;
    const currentVersion = sides.version?.trim() ?? "";
    const savedVersion = draft.version?.trim() ?? "";
    if ((currentVersion || savedVersion) && currentVersion !== savedVersion) {
      storage.removeItem(key);
      return false;
    }
    if (draft.signature && draft.signature !== mergePieceSignature(draft.chunks ? pieces : legacy)) {
      storage.removeItem(key);
      return false;
    }
    const savedById = new Map<string, MergePick>();
    draft.choices?.forEach((choice) => {
      if (choice && typeof choice.id === "string" && ["ours", "theirs", "both", "none"].includes(choice.pick)) savedById.set(choice.id, choice.pick);
    });
    draft.pieces?.forEach((piece, index) => {
      if (piece?.kind === "hunk") savedById.set(piece.id ?? `merge-hunk-${index}`, piece.pick);
    });
    const restored = pieces.map((piece, index) => {
      if (piece.kind !== "hunk") return piece;
      const saved = savedById.get(piece.id ?? `merge-hunk-${index}`);
      return saved ? { ...piece, pick: saved } : piece;
    });
    shell.mergeDocument = new MergeDocument(restored, sides.working, draft.chunks);
    shell.mergeResult = draft.result ?? "";
    shell.mergeEdited = draft.edited === true;
    shell.mergeManualReady = shell.mergeEdited && mergeTextReady(shell.mergeResult);
    shell.mergeEditing = false;
    shell.mergeDirty = false;
    shell.mergeDraftSaved = true;
    return true;
  } catch {
    return false;
  }
}

export function saveMergeDraft(shell: ShellState) {
    const document = shell.mergeDocument;
    if (!shell.mergeFile || shell.mergeKind !== "text" || !document) return false;
    const storage = mergeStorage();
    if (!storage) {
      shell.mergeError = shell.tr("dialog.mergeDraftFailed");
      return false;
    }
    const draft: MergeDraft = {
      version: shell.mergeVersion || shell.conflict?.version,
      result: shell.mergeEdited ? shell.mergeResult : undefined,
      edited: shell.mergeEdited,
      chunks: document.drafts(),
      signature: mergePieceSignature(document.pieces),
      savedAt: Date.now(),
    };
    try {
      storage.setItem(mergeDraftKey(shell), JSON.stringify(draft));
      shell.mergeDraftSaved = true;
      shell.mergeDirty = false;
      return true;
    } catch {
      shell.mergeError = shell.tr("dialog.mergeDraftFailed");
      return false;
    }
  }

function clearMergeDraft(shell: ShellState, file = shell.mergeFile) {
  const storage = mergeStorage();
  if (!storage || !file) return;
  try { storage.removeItem(mergeDraftKey(shell, file)); } catch { /* storage can be unavailable in private windows */ }
}

function restoreMergeState(shell: ShellState, sides: ConflictSides) {
    shell.mergeVersion = sides.version ?? "";
    shell.mergeDraftSaved = false;
    const legacy = piecesFromSides(shell, sides);
    const pieces = alignMergeInput(sides, legacy);
    if (shell.mergeEdited || !readMergeDraft(shell, sides, legacy, pieces)) {
      const document = new MergeDocument(pieces, sides.working);
      shell.mergeDocument = document;
      if (shell.mergeEditing && !shell.mergeEdited) shell.mergeResult = document.text();
    }
  }

function showFileMerge(shell: ShellState, file: string) {
    shell.mergeFile = file;
    shell.mergeDocument = null;
    shell.mergeKind = "file";
    shell.mergeLarge = false;
    shell.mergeExcelNeedsConfirm = false;
    shell.mergeExcelLoadApproved = false;
    shell.mergeResult = "";
    shell.conflict = null;
    shell.mergeVersion = "";
    shell.mergeDraftSaved = false;
    shell.mergeManualReady = false;
    shell.textMerge = true;
  }

function showExcelMerge(shell: ShellState, file: string, view?: ConflictView) {
    shell.mergeFile = file;
    shell.mergeDocument = null;
    shell.mergeKind = "excel";
    const needsConfirmation = !!view && excelMergeNeedsConfirmation(view);
    shell.mergeLarge = false;
    shell.mergeExcelNeedsConfirm = needsConfirmation;
    shell.mergeExcelLoadApproved = !needsConfirmation;
    if (view) {
      shell.mergeFileMeta = {
        ...shell.mergeFileMeta,
        [file]: {
          ...shell.mergeFileMeta[file],
          binary: view.binary,
          conflictKind: view.kind,
          oursBytes: view.ours.bytes,
          theirsBytes: view.theirs.bytes,
        },
      };
    }
    shell.mergeResult = "";
    shell.conflict = null;
    shell.mergeVersion = "";
    shell.mergeDraftSaved = false;
    shell.mergeManualReady = false;
    shell.textMerge = true;
}

// Compressed XLSX files can expand dramatically while parsing. Ask before
// loading well below the hard 8 MB per-side limit so generated 100k-row files
// do not monopolize the UI thread without warning.
const EXCEL_MERGE_CONFIRM_BYTES = 3 * 1024 * 1024;
const EXCEL_MERGE_CONFIRM_TOTAL_BYTES = 6 * 1024 * 1024;

function excelMergeNeedsConfirmation(view: ConflictView) {
  return Math.max(view.ours.bytes, view.theirs.bytes) >= EXCEL_MERGE_CONFIRM_BYTES
    || view.ours.bytes + view.theirs.bytes >= EXCEL_MERGE_CONFIRM_TOTAL_BYTES;
}

/** Build the merge view once the user asks for a file too large to draw on open. */
export async function loadTextMerge(shell: ShellState) {
    const file = shell.mergeFile;
    const generation = shell.mergeGeneration;
    if (!file || shell.mergeApplying || shell.mergeLoading) return;
    shell.mergeLoading = true;
    shell.mergeError = "";
    try {
      const sides = shell.mode === "sample" ? sampleConflictText[file] : await invoke<ConflictSides>("conflict_sides", { path: shell.repoPath(), file, layout: "full" });
      if (!shell.textMerge || shell.mergeFile !== file || shell.mergeGeneration !== generation) return;
      if (!sides || sidesTooBig(sides)) {
        showFileMerge(shell, file);
        return;
      }
      shell.conflict = sides;
      restoreMergeState(shell, sides);
      shell.mergeLarge = false;
    } catch (error) {
      if (shell.mergeGeneration === generation) {
        if (conflictReadTooLarge(error)) showFileMerge(shell, file);
        else shell.mergeError = mergeReadFailure(shell, error);
      }
    } finally {
      if (shell.mergeGeneration === generation) shell.mergeLoading = false;
    }
  }

function mergeReadInterrupted(error: unknown) {
  if (isReadSuperseded(error)) return true;
  const raw = (error instanceof Error ? error.message : String(error)).trim();
  return /^awegit:cancelled:/i.test(raw);
}

const MERGE_READ_ATTEMPTS = 8;

/** A refresh or another window can cancel the Git process under this panel. Retry instead of showing an empty diff. */
async function retryInterruptedMerge(shell: ShellState, error: unknown, stillOpen: () => boolean, retry: number, file: string, generation: number) {
  if (!mergeReadInterrupted(error) || !stillOpen() || retry >= MERGE_READ_ATTEMPTS) return false;
  await new Promise<void>((resolve) => setTimeout(resolve, Math.min(40 * (retry + 1), 240)));
  if (!stillOpen()) return true;
  let spins = 0;
  while (shell.refreshing && stillOpen() && spins < 40) {
    await new Promise<void>((resolve) => setTimeout(resolve, 50));
    spins += 1;
  }
  if (!stillOpen()) return true;
  await readTextMerge(shell, file, generation, false, retry + 1);
  return true;
}

function mergeReadFailure(shell: ShellState, error: unknown) {
  return shell.message(error) || shell.tr("error.cancelled");
}

function excelConflictPathsMatch(file: string, view: ConflictView) {
  // Excel merge reads all three stages under one path. Rename conflicts need
  // the regular file-side resolver because their stages use different paths.
  const paths = [view.basePath, view.oursPath, view.theirsPath]
    .filter((path): path is string => !!path)
    .map((path) => path.replaceAll("\\", "/"));
  const current = file.replaceAll("\\", "/");
  return paths.every((path) => path === current);
}

export async function openTextMerge(shell: ShellState, file: string) {
    if (shell.inApp() && shell.standalone !== "merge") {
      try {
        let size: { width?: number; height?: number } = {};
        try { size = JSON.parse(mergeStorage()?.getItem("awegit.mergeWindowSize") ?? "{}"); } catch { /* native defaults */ }
        await invoke("open_window", { view: "merge", repo: shell.repoPath(), file,
          width: Number.isFinite(size?.width) ? size.width : null,
          height: Number.isFinite(size?.height) ? size.height : null });
      } catch (error) { shell.actionError = shell.message(error); }
      return;
    }
    if (shell.textMerge && shell.mergeFile === file) return;
    if (!shell.textMerge) shell.beginMergeSession();
    shell.standalone = "merge";
    const generation = ++shell.mergeGeneration;
    shell.mergeLoading = true;
    try { await readTextMerge(shell, file, generation); }
    finally { if (generation === shell.mergeGeneration) shell.mergeLoading = false; }
  }

async function readTextMerge(shell: ShellState, file: string, generation: number, reset = true, retry = 0) {
    if (reset) {
      shell.mergeFile = file;
      shell.mergeDirty = false;
      shell.mergeEdited = false;
      shell.mergeEditing = false;
      shell.mergeError = "";
      shell.textMerge = true;
      shell.mergeDocument = null;
      shell.mergeResult = "";
      shell.mergeVersion = "";
      shell.mergeDraftSaved = false;
      shell.mergeManualReady = false;
    shell.conflictView = null;
    shell.mergeKind = "text";
    shell.mergeLarge = false;
    } else {
      shell.mergeError = "";
      shell.textMerge = true;
    }
    shell.section = "changes";
    const already = shell.selectedPath === file;
    shell.mergeFile = file;
    shell.selectedPath = file;
    const path = shell.repoPath();
    const stillOpen = () => generation === shell.mergeGeneration && shell.textMerge && shell.mergeFile === file
      && (shell.mode !== "live" || shell.viewing(path));
    let view = shell.mode === "sample" ? sampleConflictViews[file] : already ? shell.activeConflict : null;
    if (shell.mode === "live" && !view) {
      try {
        view = await invoke<ConflictView>("conflict_view", { path, file });
        if (!stillOpen()) return;
        shell.conflictView = view;
      } catch (error) {
        if (await retryInterruptedMerge(shell, error, stillOpen, retry, file, generation)) return;
        if (stillOpen()) shell.mergeError = mergeReadFailure(shell, error);
        return;
      }
    }
    shell.mergeLeft = view?.theirs.label || shell.tr("dialog.useTheirs");
    shell.mergeRight = view?.ours.label || shell.branchLabel || shell.tr("dialog.useOurs");
    if (view) {
      shell.mergeFileMeta = {
        ...shell.mergeFileMeta,
        [file]: { binary: view.binary, conflictKind: view.kind },
      };
    }
    const excelName = file.toLowerCase();
    if (shell.mode === "live" && view?.binary && excelConflictPathsMatch(file, view)
      && (excelName.endsWith(".xlsx") || excelName.endsWith(".xlsm"))) {
      showExcelMerge(shell, file, view);
      return;
    }
    const editable = shell.mode === "sample"
      ? !!sampleConflictText[file] && (view?.kind ?? "content") === "content"
      : !view?.binary && (view?.kind ?? "content") === "content";
    if (!editable) {
      showFileMerge(shell, file);
      return;
    }
    try {
      const sides = shell.mode === "sample" ? sampleConflictText[file] : await invoke<ConflictSides>("conflict_sides", { path, file, layout: "auto" });
      if (!stillOpen()) return;
      if (!sides || sidesTooBig(sides)) {
        showFileMerge(shell, file);
        return;
      }
      shell.conflict = sides;
      shell.mergeFile = file;
      shell.mergeKind = "text";
      shell.mergeLarge = sidesNeedLoad(sides);
      if (shell.mergeLarge) {
        shell.mergeVersion = sides.version ?? "";
        shell.mergeDocument = null;
        shell.mergeDraftSaved = false;
      } else restoreMergeState(shell, sides);
      shell.textMerge = true;
    } catch (error) {
      if (await retryInterruptedMerge(shell, error, stillOpen, retry, file, generation)) return;
      if (stillOpen()) {
        if (conflictReadTooLarge(error)) showFileMerge(shell, file);
        else shell.mergeError = mergeReadFailure(shell, error);
      }
    }
  }

export function closeTextMerge(shell: ShellState) {
    if (shell.mergeApplying) return;
    shell.guardMerge(() => {
      shell.mergeGeneration++;
      shell.textMerge = false;
      shell.mergeLarge = false;
      shell.mergeExcelNeedsConfirm = false;
      shell.mergeExcelLoadApproved = false;
      shell.mergeLoading = false;
      shell.mergeDocument = null;
      if (shell.inApp() && shell.standalone === "merge") void getCurrentWindow().close();
      else shell.standalone = "";
    });
  }

export type RebaseStep = { verb: string; rev: string; summary: string; message: string };

/** Only checked commits are sent to the backend; unchecked rows are excluded. */
export function buildRebaseSteps(steps: RebaseStep[], picked: string[]): RebaseStep[] {
    if (picked.length === 0) return [];
    const included = new Set(picked);
    return steps
      .filter((step) => included.has(step.rev))
      .map((step) => ({ ...step, message: step.verb === "reword" || step.verb === "squash" || step.verb === "exec" ? step.message : "" }));
  }

export async function applyTextMerge(shell: ShellState, text?: string): Promise<boolean> {
    const file = shell.mergeFile;
    const document = shell.mergeDocument;
    if (!file || shell.mergeApplying || shell.mergeLarge || !document) return false;
    if (shell.mergeEdited ? !shell.mergeManualReady : document.resolved !== document.total) return false;
    return applyMerge(shell, { action: "resolve", file, side: "text", text: text ?? (shell.mergeEdited ? shell.mergeResult : document.text()) });
  }

export async function applyFileMerge(shell: ShellState, side: "ours" | "theirs"): Promise<boolean> {
    if (!shell.mergeFile || shell.mergeApplying) return false;
    return applyMerge(shell, { action: "resolve", file: shell.mergeFile, side, text: "" });
  }

async function applyMerge(shell: ShellState, request: Record<string, unknown>): Promise<boolean> {
    const generation = shell.mergeGeneration, path = shell.repoPath();
    const current = () => generation === shell.mergeGeneration && (shell.mode === "sample" || shell.viewing(path));
    const file = shell.mergeFile;
    shell.mergeError = "";
    shell.mergeApplying = true;
    try {
      const outcome = shell.mode === "live" ? await shell.mutate(request) : "completed";
      if (!current()) return false;
      if (outcome !== "completed") {
        shell.mergeError = shell.actionError || shell.tr("dialog.mergeApplyFailed");
        return false;
      }
    } catch (error) {
      if (current()) shell.mergeError = shell.message(error);
      return false;
    } finally {
      if (current()) shell.mergeApplying = false;
    }
    shell.mergeDirty = false;
    clearMergeDraft(shell, file);
    shell.mergeDraftSaved = false;
    shell.mergeEdited = false;
    shell.mergeEditing = false;
    shell.mergeManualReady = false;
    shell.markMergeResolved(file);
    const next = shell.nextMergeFile(file);
    if (next) {
      await shell.openTextMerge(next);
    } else {
      shell.closeTextMerge();
    }
    return true;
  }

export async function openResolve(shell: ShellState, file: string) {
    await openTextMerge(shell, file);
  }

export function bisectMark(shell: ShellState, id: string) {
    const log = shell.facts?.bisectLog ?? "";
    if (!shell.facts?.bisectActive || !id) return "";
    const short = id.slice(0, 9);
    for (const line of log.split("\n")) {
      if (!line.includes(short) && !line.includes(id)) continue;
      if (/\bgood\b/.test(line)) return "good";
      if (/\bbad\b/.test(line)) return "bad";
    }
    return "";
  }

export function pullRequestUrl(shell: ShellState, branch: string) {
    const remote = shell.refs?.remotes.find((item) => item.url)?.url ?? "";
    const github = remote.match(/github\.com[:/]([^/\s]+\/[^/\s.]+)/i);
    if (github) {
      const project = github[1].replace(/\.git$/, "");
      return `https://github.com/${project}/compare/${encodeURIComponent(branch)}?expand=1`;
    }
    const gitlab = remote.match(/([^@/:]+)[:/]([^/\s]+\/[^/\s.]+)/i);
    if (gitlab && gitlab[1].includes("gitlab")) {
      const project = gitlab[2].replace(/\.git$/, "");
      return `https://${gitlab[1]}/${project}/-/merge_requests/new?merge_request[source_branch]=${encodeURIComponent(branch)}`;
    }
    const bitbucket = remote.match(/bitbucket\.org[:/]([^/\s]+\/[^/\s.]+)/i);
    if (bitbucket) return `https://bitbucket.org/${bitbucket[1].replace(/\.git$/, "")}/pull-requests/new?source=${encodeURIComponent(branch)}`;
    const azure = remote.match(/dev\.azure\.com\/([^/\s]+)\/([^/\s]+)\/_git\/([^/\s.]+)/i);
    if (azure) return `https://dev.azure.com/${azure[1]}/${azure[2]}/_git/${azure[3].replace(/\.git$/, "")}/pullrequestcreate?sourceRef=${encodeURIComponent(branch)}`;
    return "";
  }

export function commitWeb(shell: ShellState, id: string) {
    const remote = shell.refs?.remotes.find((item) => item.url)?.url ?? "";
    const github = remote.match(/github\.com[:/]([^/\s]+\/[^/\s.]+)/i);
    if (github) return `https://github.com/${github[1].replace(/\.git$/, "")}/commit/${id}`;
    const gitlab = remote.match(/([^@/:]+)[:/]([^/\s]+\/[^/\s.]+)/i);
    if (gitlab && gitlab[1].includes("gitlab")) return `https://${gitlab[1]}/${gitlab[2].replace(/\.git$/, "")}/-/commit/${id}`;
    const bitbucket = remote.match(/bitbucket\.org[:/]([^/\s]+\/[^/\s.]+)/i);
    if (bitbucket) return `https://bitbucket.org/${bitbucket[1].replace(/\.git$/, "")}/commits/${id}`;
    return "";
  }

export function requestCheckout(shell: ShellState, name: string) {
    void quickCheckout(shell, name);
  }

export async function quickCheckout(shell: ShellState, name: string, remote?: { remote: string; branch: string }) {
    if (shell.mode !== "live" || shell.pendingReference(name) || (remote && shell.pendingReference(remote.branch))) return;
    shell.locateSeq += 1;
    const branch = remote?.branch ?? name;
    const tag = name.startsWith("refs/tags/");
    const occupied = tag ? undefined : occupiedWorktree(shell, branch);
    if (occupied) return openWorktree(shell, occupied);
    if (shell.refs?.worktrees.some((row) => row.bare && shell.viewing(row.path))) {
      if (remote) {
        beginWorktree(shell, { kind: "add", source: `refs/remotes/${remote.remote}/${remote.branch}` });
      } else if (!tag && shell.refs.branches.some((row) => row.name === branch)) {
        beginWorktree(shell, { kind: "add", source: "refs/heads/" + branch, branch });
      } else {
        beginWorktree(shell, { kind: "add", source: name, detached: true });
      }
      return;
    }
    // One backend write owns saving, checkout and restoration by stash commit id.
    // Pending references absorb repeated double-clicks while other writes can queue.
    if (remote) await shell.mutate({ action: "checkoutRemote", remote: remote.remote, branch: remote.branch });
    else await shell.mutate({ action: "checkout", name });
  }

export function reopenClosed(shell: ShellState) {
    const path = shell.closedTabs[0];
    if (!path) return;
    shell.closedTabs = shell.closedTabs.slice(1);
    void shell.openRepo(path);
  }

export async function pastePatch(shell: ShellState) {
    const path = shell.repoPath(), openGen = shell.openGen;
    const text = await navigator.clipboard?.readText().catch(() => "");
    if (!text?.trim() || !shell.viewing(path) || shell.openGen !== openGen) return;
    shell.openPatchImport(text);
  }

export function confirmSync(shell: ShellState, kind: "fetch" | "pull" | "push") {
    if (kind === "pull") shell.cancelAutomaticFetch();
    const current = shell.refs?.branches.find((branch) => branch.current);
    const upstream = current?.upstream ?? "";
    const firstRemote = shell.refs?.remotes[0]?.name ?? "";
    const upstreamRemote = shell.refs?.remotes.find((remote) => upstream.startsWith(`${remote.name}/`))?.name ?? "";
    shell.syncAll = shell.settings.fetchAllRemotes;
    shell.syncTags = kind === "fetch" ? shell.settings.fetchTags : shell.settings.pushAllTags;
    shell.syncRebase = shell.settings.pullRebase;
    shell.syncForce = false;
    shell.pushBranch = current?.name ?? shell.snapshot?.branch ?? "";
    shell.resetPushTarget();
    shell.draft = upstreamRemote || firstRemote;
    shell.draftExtra = kind === "pull" ? (upstreamRemote ? upstream.slice(upstreamRemote.length + 1) : shell.snapshot?.branch ?? "") : "";
    if (kind === "fetch" ? shell.settings.fetchDialogs : kind === "pull" ? shell.settings.pullDialogs : shell.settings.pushDialogs) shell.dialog = kind;
    else submitSync(shell, kind);
  }

/** Run the sync dialog's current choices. Shared by the dialog submit and the direct toolbar path. */
export function submitSync(shell: ShellState, kind: "fetch" | "pull" | "push") {
    if (kind === "fetch") {
      const remote = shell.syncAll ? null : shell.draft || null;
      const prune = shell.settings.fetchPrune;
      const tags = shell.syncTags;
      shell.settings = { ...shell.settings, fetchPrune: prune, fetchAllRemotes: shell.syncAll, fetchTags: tags };
      void shell.savePrefs(false);
      shell.dialog = null;
      void shell.mutate({ action: "fetch", remote, prune, tags });
      return;
    }
    if (kind === "pull") {
      const request = shell.draft && shell.draftExtra
        ? { action: "pullRef", remote: shell.draft, branch: shell.draftExtra, rebase: shell.syncRebase, autostash: true }
        : { action: "pull", rebase: shell.syncRebase, autostash: true };
      shell.settings = { ...shell.settings, pullRebase: shell.syncRebase };
      void shell.savePrefs(false);
      shell.dialog = null;
      void shell.mutate(request);
      return;
    }
    const target = shell.pushTarget(shell.pushBranch, shell.pushTo);
    const custom = shell.pushCustom?.trim();
    if (shell.pushCustom !== null && (!custom || !target || !shell.pushBranch)) return;
    const remoteRef = custom?.startsWith("refs/") ? custom : undefined;
    const request = target && shell.pushBranch
      ? {
        action: "pushRef", remote: target.remote, branch: shell.pushBranch, remoteRef,
        remoteBranch: remoteRef ? "" : custom ?? target.branch, setUpstream: !remoteRef && target.setUpstream,
        tags: shell.syncTags, forceWithLease: shell.syncForce, force: false,
        killerPush: !remoteRef && shell.settings.killerPush, rebase: shell.settings.pullRebase,
      }
      : { action: "push", remote: shell.draft || null, setUpstream: !shell.refs?.branches.some((branch) => branch.current && branch.upstream), tags: shell.syncTags, forceWithLease: shell.syncForce, killerPush: shell.settings.killerPush, rebase: shell.settings.pullRebase };
    shell.settings = { ...shell.settings, pushAllTags: shell.syncTags };
    void shell.savePrefs(false);
    shell.dialog = null;
    void shell.mutate(request);
}

export async function applyExcelMerge(shell: ShellState, sessionId: string, edits: { sheet: string; row: number; col: number; value: string; source?: string; operation?: string }[]): Promise<boolean> {
    if (!shell.mergeFile || shell.mergeApplying || !sessionId) return false;
    return applyMerge(shell, { action: "resolveExcel", file: shell.mergeFile, sessionId, edits });
}

export function ask(
    shell: ShellState,
    title: string,
    body: string,
    run: (selectedFiles?: string[]) => void,
    files: string[] = [],
    extras: Pick<ConfirmAsk, "subject" | "detail" | "danger" | "focusConfirm" | "confirmLabel" | "revert" | "selectedFiles"> = {},
  ) {
    const listed = [...new Set(files.filter((file) => file.length > 0))];
    const requested = extras.selectedFiles && new Set(extras.selectedFiles);
    const selected = requested ? listed.filter((file) => requested.has(file)) : listed;
    shell.confirmAsk = { title, body, files: listed, ...extras, selectedFiles: selected, run };
  }

export function liveOnly(shell: ShellState, run: () => void) {
    return shell.mode === "live" ? run : undefined;
  }

export async function openForge(shell: ShellState, kind: "notes" | "pulls") {
    shell.forgeOpen = shell.forgeOpen === kind ? null : kind;
    const gen = ++shell.forgeGen, openGen = shell.openGen;
    if (!shell.forgeOpen) return;
    if (shell.mode !== "live") {
      shell.notices = sampleNotices;
      shell.pulls = samplePulls;
      return;
    }
    const path = shell.repoPath();
    const current = () => shell.viewing(path) && shell.openGen === openGen && shell.forgeGen === gen && shell.forgeOpen === kind;
    if (kind === "notes") {
      const notices = await invoke<({ id: string; title: string; url: string; unread: boolean }[])>("forge_notifications").catch(() => []);
      if (current()) shell.notices = notices;
    } else {
      const pulls = await invoke<({ title: string; author: string; branch: string; url: string }[])>("forge_pulls", { path }).catch(() => []);
      if (current()) shell.pulls = pulls;
    }
  }

export function setRebaseVerb(shell: ShellState, rev: string, verb: string) {
    shell.rebaseSteps = shell.rebaseSteps.map((step) => (step.rev === rev ? { ...step, verb } : step));
  }

export function quick(shell: ShellState, event: MouseEvent, dialogName: Dialog, run: () => void) {
    if (event.ctrlKey || event.metaKey) void run();
    else {
      shell.draft = "";
      shell.draftExtra = "";
      shell.dialog = dialogName;
    }
  }

function pushNeedsFetch(output: string) {
  const text = output.toLowerCase().replace(/\s+/g, " ");
  return text.includes("fetch first")
    || text.includes("non-fast-forward")
    || text.includes("tip of your current branch is behind")
    || text.includes("remote contains work that you do not have locally")
    || text.includes("stale info")
    || /非快进|远程包含本地没有的提交|当前分支落后于远程/.test(text);
}

export async function submitCommit(shell: ShellState, pushAfter = false) {
    if (shell.progress) {
      // A rebase, merge, cherry-pick, or revert owns the next commit.
      void shell.continueFlow();
      return;
    }
    if (!shell.canCommit) {
      shell.reportComposerBlock(shell.commitBlockReason);
      return;
    }
    const messageText = shell.fullSummary.trim();
    const description = isCommentary(shell.description) ? "" : shell.description;
    const path = shell.repoPath();
    const draft = { summary: shell.summary, description: shell.description, commitType: shell.commitType, amend: shell.amend, skipHooks: shell.skipHooks };
    const openGen = shell.openGen;
    const shouldPush = pushAfter || shell.settings.pushOnCommit;
    const commitId = traceOperation();
    const branch = shell.snapshot?.branch;
    const intent = shell.snapshot?.commitIntent;
    const current = () => shell.viewing(path) && shell.openGen === openGen;
    // The backend can resolve sign-off before the repository refs finish loading.
    const signOff = shell.refs ? shell.signOff : undefined;
    const commit = shell.runChange("commit_changes", { summary: messageText, description, amend: shell.amend, signOff,
      skipHooks: shell.skipHooks, __task: commitId, __branch: branch, __expectedCommit: intent });
    const pushing = shouldPush ? invoke<import("../operation-flow").MutationResult & { pushTarget?: { remote: string; branch: string; remoteBranch: string } }>("mutate", {
      path, request: { action: "push", forceWithLease: shell.settings.forceWithLease, killerPush: shell.settings.killerPush, rebase: shell.settings.pullRebase }, __pushCommit: commitId, __dependsOn: [commitId], __taskLabel: shell.tr("chrome.push"),
    }).then((value) => ({ value, error: "" }), (error) => ({ value: null, error: shell.message(error) })) : null;
    const value = await commit;
    if (value === undefined) return;
    const failed = value ? "" : (shell.actionError ?? "");
    shell.recordCommand("commit", { title: shell.tr("chrome.commandCommit", { name: messageText || "HEAD" }), command: shell.gitLine(["commit", "-m", messageText]) }, (value?.log ?? failed).trim(), !!value, "user");
    if (!value && path && current() && failed.toLowerCase().includes("index.lock")) {
      const lock = await invoke<{ path: string; ageSecs: number } | null>("stale_index_lock", { path, error: failed }).catch(() => null);
      if (lock && current() && shell.actionError === failed) {
        shell.confirmStaleLock(path, lock, () => {
          if (!current()) return;
          if (shell.snapshot?.branch !== branch || shell.snapshot?.commitIntent?.head !== intent?.head
              || shell.snapshot?.commitIntent?.index !== intent?.index || shell.summary !== draft.summary
              || shell.description !== draft.description || shell.commitType !== draft.commitType
              || shell.amend !== draft.amend || shell.skipHooks !== draft.skipHooks
              || (shell.refs ? shell.signOff : undefined) !== signOff) {
            shell.actionError = shell.tr("dialog.commitChangedBeforeRetry");
            return;
          }
          return submitCommit(shell, shouldPush);
        });
      }
    }
    if (value && shell.viewing(path) && shell.openGen === openGen) {
      const ownsDraft = shell.summary === draft.summary && shell.description === draft.description && shell.commitType === draft.commitType;
      if (ownsDraft) {
        shell.summary = "";
        shell.description = "";
        if (shell.amend === draft.amend) shell.amend = false;
        if (shell.skipHooks === draft.skipHooks) shell.skipHooks = false;
        if (path) shell.drafts.delete(path);
        void shell.fillTemplate();
      }
      shell.scheduleAuxiliary(areasFor("commit"));
      // A commit can end a paused merge; the autostash it kept may come back as conflicts.
      const restoreConflict = shell.conflictCount > 0;
      if (restoreConflict) {
        shell.mergeConflictRestore = true;
        shell.commandOutput = (value.log ?? "").trim();
        shell.dialog = "mergeConflict";
        shell.actionError = null;
      }
    }
    if (value && path && (!shell.viewing(path) || shell.openGen !== openGen)) {
      const saved = shell.drafts.get(path);
      if (saved?.summary === draft.summary && saved.description === draft.description && saved.commitType === draft.commitType) shell.drafts.delete(path);
    }
    if (pushing) {
      const result = await pushing;
      const ok = !!result.value && result.value.outcome === "completed" && !result.value.error;
      const output = result.error || result.value?.error || result.value?.log || result.value?.output || "";
      const target = result.value?.pushTarget;
      shell.recordCommand("push", { title: shell.tr("chrome.push"), command: shell.gitLine(target ? ["push", target.remote, target.branch === target.remoteBranch ? target.branch : `${target.branch}:${target.remoteBranch}`] : ["push"]) }, output, ok, "user");
      if (shell.viewing(path) && shell.openGen === openGen) {
        shell.scheduleAuxiliary(areasFor("push"));
        if (!ok && value) shell.actionError = output;
      }
      if (!ok && value && pushNeedsFetch(output) && shell.viewing(path) && shell.openGen === openGen) void shell.doFetch("background");
    }
  }

export function togglePromptStyle(shell: ShellState, event: MouseEvent) {
    event.preventDefault();
    const aiPromptStyle = shell.settings.aiPromptStyle === "long" ? "short" : "long";
    shell.settings = { ...shell.settings, aiPromptStyle };
    void shell.savePrefs(false);
  }

function explainSuggest(shell: ShellState, error: unknown) {
    const text = shell.message(error);
    if (text.startsWith("Stage changes")) return shell.tr("chrome.suggestNeedStaged");
    if (text.startsWith("AI commit messages are turned off")) return shell.tr("chrome.suggestOff");
    if (text.startsWith("Add an API key")) return shell.tr("chrome.suggestNeedKey");
    if (text.startsWith("Set an API base URL")) return shell.tr("chrome.suggestNeedUrl");
    if (text.startsWith("The model returned an empty")) return shell.tr("chrome.suggestEmpty");
    if (text.startsWith("The model did not reply in")) return shell.tr("chrome.suggestLanguage");
    if (text.startsWith("The staged changes changed during generation")) return shell.tr("chrome.suggestStagedChanged");
    if (text.startsWith("The model reply does not match")) {
      const detail = text.slice("The model reply does not match the commit format:".length).trim();
      const reason = shell.tr("chrome.suggestFormat");
      return detail ? `${reason}\n${detail}` : reason;
    }
    return text;
  }

function explainAiEndpoint(shell: ShellState, error: unknown) {
    const text = shell.message(error);
    if (text.startsWith("Set an API base URL")) return shell.tr("chrome.suggestNeedUrl");
    if (text.startsWith("The API base URL")) return shell.tr("dialog.endpointScheme");
    if (text.startsWith("curl is not available")) return shell.tr("dialog.curlMissing");
    return text;
  }

export async function testAiEndpoint(shell: ShellState) {
    if (shell.aiEndpointBusy) return;
    const baseUrl = shell.settings.aiBaseUrl;
    const apiKey = shell.settings.aiApiKey;
    if (!baseUrl.trim()) {
      shell.aiEndpointNote = shell.tr("chrome.suggestNeedUrl");
      return;
    }
    shell.aiEndpointBusy = "test";
    shell.aiEndpointNote = "";
    try {
      const count = await invoke<number>("test_ai_endpoint", { baseUrl, apiKey });
      if (shell.settings.aiBaseUrl !== baseUrl || shell.settings.aiApiKey !== apiKey) return;
      shell.aiEndpointNote = shell.tr("dialog.endpointOk", { count: String(count) });
    } catch (error) {
      if (shell.settings.aiBaseUrl !== baseUrl || shell.settings.aiApiKey !== apiKey) return;
      shell.aiEndpointNote = explainAiEndpoint(shell, error);
    } finally {
      shell.aiEndpointBusy = "";
    }
  }

export async function loadAiModels(shell: ShellState) {
    if (shell.aiEndpointBusy) return;
    const baseUrl = shell.settings.aiBaseUrl;
    const apiKey = shell.settings.aiApiKey;
    if (!baseUrl.trim()) {
      shell.aiEndpointNote = shell.tr("chrome.suggestNeedUrl");
      return;
    }
    shell.aiEndpointBusy = "models";
    shell.aiEndpointNote = "";
    try {
      const models = await invoke<string[]>("list_ai_models", { baseUrl, apiKey });
      if (shell.settings.aiBaseUrl !== baseUrl || shell.settings.aiApiKey !== apiKey) return;
      shell.aiModels = models;
      shell.aiEndpointNote = models.length ? shell.tr("dialog.modelsLoaded", { count: String(models.length) }) : shell.tr("dialog.noModels");
    } catch (error) {
      if (shell.settings.aiBaseUrl !== baseUrl || shell.settings.aiApiKey !== apiKey) return;
      shell.aiEndpointNote = explainAiEndpoint(shell, error);
    } finally {
      shell.aiEndpointBusy = "";
    }
  }

async function openAiSettings(shell: ShellState, field: "enabled" | "baseUrl" | "apiKey") {
    shell.prefTab = "ai";
    shell.dialog = "prefs";
    await tick();
    const target = shell.prefPage?.querySelector<HTMLInputElement>(`[data-ai-field="${field}"]`);
    target?.focus({ preventScroll: true });
    target?.scrollIntoView({ block: "center" });
  }

export async function suggestMessage(shell: ShellState) {
    const path = shell.repoPath();
    if (shell.aiPending || shell.switching) return;
    shell.actionError = null;
    if (shell.mode !== "live" || !path) {
      shell.actionError = shell.tr("chrome.suggestNeedRepo");
      return;
    }
    if (!shell.settings.aiEnabled) {
      await openAiSettings(shell, "enabled");
      return;
    }
    if (!shell.settings.aiBaseUrl.trim()) {
      await openAiSettings(shell, "baseUrl");
      return;
    }
    if (shell.staged.length === 0) {
      shell.actionError = shell.tr("chrome.suggestNeedStaged");
      return;
    }
    const style = shell.settings.aiPromptStyle === "long" ? "long" : "short";
    const reasoningEffort = shell.settings.aiReasoningEffort;
    const input = { summary: shell.summary, description: shell.description, commitType: shell.commitType, openGen: shell.openGen };
    // The backend verifies the staged diff. A refresh alone cannot invalidate the reply.
    const current = () => shell.viewing(path) && shell.openGen === input.openGen
      && shell.summary === input.summary && shell.description === input.description && shell.commitType === input.commitType;
    try {
      const value = await invoke<Suggestion>("suggest_commit_message", { path, style, reasoningEffort });
      if (current()) {
        shell.applySubject(value.summary);
        shell.description = withoutRepeatedSubject(value.description, shell.commitType, shell.summary);
      }
    } catch (error) {
      if (current()) {
        const text = shell.message(error);
        if (text.startsWith("Add an API key")) await openAiSettings(shell, "apiKey");
        else if (text.startsWith("Set an API base URL")) await openAiSettings(shell, "baseUrl");
        else if (text.startsWith("AI commit messages are turned off")) await openAiSettings(shell, "enabled");
        else shell.actionError = explainSuggest(shell, error);
      }
    }
  }

export function composeTool(shell: ShellState, path: string, args: string) {
    const file = path.trim();
    const rest = args.trim();
    if (!file) return rest;
    const quoted = file.includes(" ") ? `"${file}"` : file;
    return rest ? `${quoted} ${rest}` : quoted;
  }

export function applyToolSettings(shell: ShellState) {
    for (const kind of toolKinds) {
      if (kind === "editor") continue;
      const tool = defaultTool(shell, kind);
      const name = tool?.name ?? "";
      const path = tool?.path ?? "";
      const args = tool?.args ?? "";
      const command = composeTool(shell, path, args);
      if (kind === "merge") {
        shell.settings.mergeToolName = name;
        shell.settings.mergeToolPath = path;
        shell.settings.mergeToolArgs = args;
        shell.settings.mergeTool = command;
      } else {
        shell.settings.diffToolName = name;
        shell.settings.diffToolPath = path;
        shell.settings.diffToolArgs = args;
        shell.settings.diffTool = command;
      }
    }
    if (shell.settings.shellKind === "custom" && shell.settings.shellPath.trim()) {
      shell.settings.terminal = shell.composeTool(shell.settings.shellPath, shell.settings.shellArgs);
    }
  }

type PreferenceLane = { latest: Settings; waiters: Array<() => void>; running: boolean; timer?: ReturnType<typeof setTimeout> };
const preferenceLanes = new WeakMap<ShellState, PreferenceLane>();

export function savePrefs(shell: ShellState, close = true, immediate = close): Promise<void> {
    shell.applyToolSettings();
    if (close) shell.dialog = null;
    if (!shell.backend()) return Promise.resolve();
    let lane = preferenceLanes.get(shell);
    if (!lane) { lane = { latest: $state.snapshot(shell.settings) as Settings, waiters: [], running: false }; preferenceLanes.set(shell, lane); }
    lane.latest = $state.snapshot(shell.settings) as Settings;
    const waiting = new Promise<void>((resolve) => lane!.waiters.push(resolve));
    if (lane.timer) clearTimeout(lane.timer);
    const active = lane;
    const flush = async () => {
      active.timer = undefined;
      if (active.running) return;
      active.running = true;
      const values = active.latest;
      const waiters = active.waiters.splice(0);
      try {
        const baseline = shell.prefsBaseline;
        const fields = baseline ? Object.keys(values).filter((key) => !shell.same(values[key as keyof Settings], baseline[key as keyof Settings])) : undefined;
        const saved = await invoke<Settings>("save_settings", { values, fields, before: baseline });
        const savedTheme = !fields || fields.includes("theme");
        if (savedTheme) confirmAppearance(saved.theme);
        shell.prefsBaseline = savedTheme ? saved : { ...saved, theme: shell.prefsBaseline?.theme ?? values.theme };
        shell.settings = mergeResponse(shell.settings, values, {
          ...saved,
          theme: savedTheme ? saved.theme : shell.settings.theme,
          recentWorkspaceLimit: saved.recentWorkspaceLimit ?? values.recentWorkspaceLimit,
          recentRepoPins: saved.recentRepoPins ?? values.recentRepoPins,
        }, (a, b) => shell.same(a, b));
        shell.syncRecentWorkspace();
        broadcastLocale(shell.settings.locale);
        if (savedTheme && baseline?.theme !== saved.theme) broadcastAppearance(saved.theme);
        applyCommitTypes(shell);
      } catch (error) { shell.actionError = shell.message(error); }
      finally {
        active.running = false;
        for (const resolve of waiters) resolve();
        if (active.waiters.length) active.timer = setTimeout(() => void flush(), 0);
        else preferenceLanes.delete(shell);
      }
    };
    if (!lane.running) {
      if (immediate) void flush();
      else lane.timer = setTimeout(() => void flush(), 80);
    }
    return waiting;
  }

/** Point the composer helpers at the saved types and repair a type that was removed. */
export function applyCommitTypes(shell: ShellState) {
    setCommitTypes(shell.settings.commitTypes);
    if (!isCommitType(shell.settings.commitType)) shell.settings = { ...shell.settings, commitType: shell.preferredCommitType() };
    if (!isCommitType(shell.commitType)) shell.commitType = shell.preferredCommitType();
  }

function syncCommitTypes(shell: ShellState, next: CommitTypeRecord[]) {
    const list = commitTypesOf(next);
    shell.settings = { ...shell.settings, commitTypes: next.length ? list : [] };
    setCommitTypes(shell.settings.commitTypes);
    if (!isCommitType(shell.commitType)) shell.commitType = list[0]?.name ?? "";
    if (!isCommitType(shell.settings.commitType)) shell.settings = { ...shell.settings, commitType: list[0]?.name ?? "" };
  }

export function addCommitType(shell: ShellState, value: string, color: string, label = "") {
    const name = commitTypeName(value);
    const list = commitTypesOf(shell.settings.commitTypes);
    if (!validCommitTypeName(name) || list.some((item) => item.name === name)) return false;
    syncCommitTypes(shell, [...list, { name, color, label: label.trim() }]);
    return true;
  }

export function renameCommitType(shell: ShellState, from: string, value: string) {
    const name = commitTypeName(value);
    const list = commitTypesOf(shell.settings.commitTypes);
    const taken = name !== from && list.some((item) => item.name === name);
    if (!validCommitTypeName(name) || taken) return false;
    if (name === from) return true;
    if (shell.commitType === from) shell.commitType = name;
    if (shell.settings.commitType === from) shell.settings = { ...shell.settings, commitType: name };
    syncCommitTypes(shell, list.map((item) => (item.name === from ? { ...item, name } : item)));
    return true;
  }

export function setCommitTypeField(shell: ShellState, name: string, field: "color" | "label", value: string) {
    const list = commitTypesOf(shell.settings.commitTypes);
    syncCommitTypes(shell, list.map((item) => (item.name === name ? { ...item, [field]: value } : item)));
  }

export function removeCommitType(shell: ShellState, name: string) {
    const list = commitTypesOf(shell.settings.commitTypes);
    if (list.length <= 1) return;
    const next = list.filter((item) => item.name !== name);
    if (shell.commitType === name) shell.commitType = next[0].name;
    if (shell.settings.commitType === name) shell.settings = { ...shell.settings, commitType: next[0].name };
    syncCommitTypes(shell, next);
  }

export function resetCommitTypes(shell: ShellState) {
    shell.settings = { ...shell.settings, commitTypes: [] };
    applyCommitTypes(shell);
  }

export async function browseFolder(shell: ShellState, initial = "") {
    if (!shell.inApp()) return null;
    try {
      return await invoke<string | null>("pick_directory", { initial: initial || null });
    } catch (error) {
      shell.actionError = shell.message(error);
      return null;
    }
  }

export function withSourceRoots(shell: ShellState, value: Settings) {
    const folder = value.cloneDirectory.trim();
    if (!folder || value.sourceDirectories.includes(folder)) return value;
    const groupNames = value.groupNames.some((item) => item.startsWith(`${folder}\t`))
      ? value.groupNames
      : [...value.groupNames, `${folder}\t${shell.folderName(folder)}`];
    return { ...value, sourceDirectories: [folder, ...value.sourceDirectories], groupNames };
  }

export function sourceRootList(shell: ShellState) {
    const paths = [...shell.settings.sourceDirectories];
    const extra = shell.settings.cloneDirectory.trim();
    if (extra && !paths.includes(extra)) paths.unshift(extra);
    return paths.map((path) => ({ path, alias: shell.groupLabel(path) }));
  }

export function addSourceRoot(shell: ShellState, path: string) {
    const folder = path.trim();
    if (!folder) return;
    if (shell.settings.sourceDirectories.includes(folder)) {
      if (shell.settings.cloneDirectory !== folder) shell.settings = { ...shell.settings, cloneDirectory: folder };
      return;
    }
    const groupNames = shell.settings.groupNames.some((item) => item.startsWith(`${folder}\t`))
      ? shell.settings.groupNames
      : [...shell.settings.groupNames, `${folder}\t${shell.folderName(folder)}`];
    shell.settings = {
      ...shell.settings,
      sourceDirectories: [...shell.settings.sourceDirectories, folder],
      groupNames,
      cloneDirectory: shell.settings.cloneDirectory.trim() || folder,
    };
  }

export function removeSourceRoot(shell: ShellState, path: string) {
    const sourceDirectories = shell.settings.sourceDirectories.filter((item) => item !== path);
    const groupNames = shell.settings.groupNames.filter((item) => !item.startsWith(`${path}\t`));
    const cloneDirectory = shell.settings.cloneDirectory === path ? (sourceDirectories[0] ?? "") : shell.settings.cloneDirectory;
    shell.settings = { ...shell.settings, sourceDirectories, groupNames, cloneDirectory };
    void shell.savePrefs(false);
  }

export function setSourceAlias(shell: ShellState, path: string, alias: string) {
    const label = alias.trim() || shell.folderName(path);
    const groupNames = [...shell.settings.groupNames.filter((item) => !item.startsWith(`${path}\t`)), `${path}\t${label}`];
    shell.settings = { ...shell.settings, groupNames };
  }

export function beginOpen(shell: ShellState) {
    shell.draft = "";
    shell.dialog = "open";
  }

export async function readClipboardText(shell: ShellState) {
    if (shell.inApp() || shell.labSceneId === "clipboard-clone") {
      try {
        const text = await invoke<string>("clipboard_text");
        if (text.trim()) return text;
      } catch {
        /* the webview clipboard is the fallback */
      }
    }
    try {
      return (await navigator.clipboard?.readText()) ?? "";
    } catch {
      return "";
    }
  }

export async function beginClone(shell: ShellState, intent: "clone" | "init" = "clone", suggestedUrl?: string) {
    const roots = shell.sourceRootList();
    shell.cloneIntent = intent;
    shell.cloneLargeRepo = false;
    shell.cloneRoot = roots.find((root) => root.path === shell.settings.cloneDirectory)?.path ?? roots[0]?.path ?? "";
    shell.cloneNameManual = false;
    shell.cloneFromClipboard = suggestedUrl !== undefined;
    shell.draft = suggestedUrl ?? "";
    shell.cloneFolder = repoNameFromUrl(shell.draft);
    shell.actionError = null;
    shell.dialog = "clone";
    if (intent !== "clone" || suggestedUrl !== undefined) return;

    const generation = shell.dialogLoadGen;
    const text = await shell.readClipboardText();
    if (generation !== shell.dialogLoadGen || shell.draft || shell.cloneNameManual) return;
    const recognized = clipboardCloneUrl(text);
    shell.onCloneUrl(recognized || clipboardRemote(text));
    if (recognized) shell.clipboardCloneUrls.add(recognized);
  }

export function onCloneUrl(shell: ShellState, value: string) {
    const remote = remoteFromText(value);
    shell.draft = remote || value;
    if (!shell.cloneNameManual) shell.cloneFolder = repoNameFromUrl(shell.draft);
  }

export function onCloneFolder(shell: ShellState, value: string) {
    shell.cloneFolder = value;
    shell.cloneNameManual = safeFolderName(value) !== repoNameFromUrl(remoteFromText(shell.draft) || shell.draft);
  }

export function rememberCloneRoot(shell: ShellState) {
    const folder = shell.cloneRoot.trim();
    if (!folder || shell.settings.cloneDirectory === folder) return;
    shell.settings = { ...shell.settings, cloneDirectory: folder };
    void shell.savePrefs(false);
  }

export function pathsMatch(shell: ShellState, left: string, right: string) {
    const norm = (value: string) => value.replace(/[\\/]+$/, "").replaceAll("\\", "/");
    return norm(left).toLowerCase() === norm(right).toLowerCase();
  }

export async function finishCloneOpen(shell: ShellState, destination: string) {
    await shell.openRepo(destination);
    shell.cloneDone = shell.snapshot?.path && shell.pathsMatch(shell.snapshot.path, destination) ? null : destination;
  }

export function cancelClone(shell: ShellState) {
    shell.cloneCancel = true;
    void cancelOperation(shell, shell.cloneJob?.destination ?? "");
  }

export async function browseCloneRoot(shell: ShellState) {
    const folder = await shell.browseFolder(shell.cloneRoot);
    if (!folder) return;
    shell.addSourceRoot(folder);
    shell.cloneRoot = folder;
    void shell.savePrefs(false);
  }

export async function startClone(shell: ShellState) {
    const url = cloneUrl(shell.draft);
    const destination = shell.cloneTargetPath;
    if (!shell.backend()) return;
    if (shell.cloneJob) {
      shell.actionError = shell.tr("dialog.cloneBusy");
      return;
    }
    if (!url || !destination) {
      shell.actionError = shell.tr("dialog.cloneMissing");
      return;
    }
    shell.rememberCloneRoot();
    const name = safeFolderName(shell.cloneFolder.trim() || repoNameFromUrl(url));
    shell.cloneCancel = false;
    shell.dialog = null;
    shell.actionError = null;
    shell.cloneDone = null;
    shell.cloneJob = { name, destination, workspace: shell.settings.currentWorkspace };
    shell.startWork(shell.tr("chrome.clone"), destination);
    try {
      const report = await invoke<import("../operation-flow").MutationResult>("mutate", {
        path: shell.repoPath(), request: { action: "clone", url, destination, largeRepo: shell.cloneLargeRepo },
      });
      if (report.outcome === "failed") throw new Error(report.error || report.log || "clone failed");
      shell.noteActivity(`clone ${name}`);
      shell.cloneJob = null;
      await shell.finishCloneOpen(destination);
    } catch (error) {
      shell.cloneJob = null;
      if (!shell.cloneCancel) shell.actionError = shell.message(error);
      shell.cloneCancel = false;
    } finally {
      shell.stopWork(destination);
    }
  }

export async function startInit(shell: ShellState) {
    const destination = shell.cloneTargetPath;
    if (!shell.backend()) return;
    if (shell.cloneJob) {
      shell.actionError = shell.tr("dialog.cloneBusy");
      return;
    }
    if (!destination) {
      shell.actionError = shell.tr("dialog.cloneMissing");
      return;
    }
    shell.rememberCloneRoot();
    const name = shell.folderName(destination);
    shell.cloneCancel = false;
    shell.dialog = null;
    shell.actionError = null;
    shell.cloneDone = null;
    shell.cloneJob = { name, destination, workspace: shell.settings.currentWorkspace };
    try {
      const report = await invoke<import("../operation-flow").MutationResult>("mutate", { path: shell.repoPath(), request: { action: "init", destination } });
      if (report.outcome === "failed") throw new Error(report.error || report.log || "init failed");
      shell.noteActivity(`init ${name}`);
      shell.cloneJob = null;
      await shell.finishCloneOpen(destination);
    } catch (error) {
      shell.cloneJob = null;
      if (!shell.cloneCancel) shell.actionError = shell.message(error);
      shell.cloneCancel = false;
    }
  }

export async function openSourceRoot(shell: ShellState, path: string) {
    if (shell.settings.cloneDirectory !== path) {
      shell.settings = { ...shell.settings, cloneDirectory: path };
      void shell.savePrefs(false);
    }
    const folder = await shell.browseFolder(path);
    if (folder) void shell.openRepo(folder);
  }

export async function browseSourceRoot(shell: ShellState) {
    const folder = await shell.browseFolder();
    if (!folder) return;
    shell.addSourceRoot(folder);
    void shell.savePrefs(false);
  }

/** Open a work-tree file using the current operating system's file association. */
export async function openFile(shell: ShellState, file: string) {
    if (!shell.backend()) return;
    try {
      await invoke("open_file", { path: shell.fullPath(file) });
    } catch (error) {
      shell.actionError = shell.message(error);
    }
  }

export async function openLocal(shell: ShellState, path: string, openDirectory = false) {
    if (!shell.backend()) return;
    try {
      await invoke("reveal_path", { path, openDirectory });
    } catch (error) {
      shell.actionError = shell.message(error);
    }
  }

/** Open a work-tree file in a configured editor; without a template the backend picks one. */
export async function openInEditor(shell: ShellState, file: string, line = 0, template?: string, separate = false) {
    if (!file) return;
    try {
      await invoke("open_editor", { path: shell.repoPath(), file, line, tool: template ?? null, separate });
    } catch (error) {
      shell.actionError = shell.message(error);
    }
  }

export type ExternalTool = {
    name: string;
    path: string;
    args: string;
    primary: boolean;
  };

export type CommonTool = {
    name: string;
    path: string;
    diffArgs: string;
    mergeArgs: string;
  };

export type EditorTool = {
    name: string;
    path: string;
    args: string;
  };

export type ToolKind = "diff" | "merge" | "editor";

export type ToolSource = "detected" | "common";

const toolKinds: ToolKind[] = ["diff", "merge", "editor"];

function legacyToolName(shell: ShellState, kind: ToolKind) {
    return kind === "merge" ? shell.settings.mergeToolName : shell.settings.diffToolName;
  }

function legacyToolPath(shell: ShellState, kind: ToolKind) {
    return kind === "merge" ? shell.settings.mergeToolPath : shell.settings.diffToolPath;
  }

function legacyToolArgs(shell: ShellState, kind: ToolKind) {
    return kind === "merge" ? shell.settings.mergeToolArgs : shell.settings.diffToolArgs;
  }

export function toolsOf(shell: ShellState, kind: ToolKind): ToolRecord[] {
    if (kind === "editor") return shell.settings.editorTools;
    return kind === "merge" ? shell.settings.mergeTools : shell.settings.diffTools;
  }

function setTools(shell: ShellState, kind: ToolKind, tools: ToolRecord[]) {
    const next = ensureFallback(tools);
    if (kind === "editor") shell.settings = { ...shell.settings, editorTools: next };
    else if (kind === "merge") shell.settings = { ...shell.settings, mergeTools: next };
    else shell.settings = { ...shell.settings, diffTools: next };
  }

/** One tool owns the fallback for files that match no extension rule. */
function ensureFallback(tools: ToolRecord[]) {
    if (tools.length === 0 || tools.some((tool) => tool.fallback)) return tools;
    const empty = tools.findIndex((tool) => tool.extensions.length === 0);
    const at = empty >= 0 ? empty : 0;
    return tools.map((tool, index) => (index === at ? { ...tool, fallback: true } : tool));
  }

export function newToolId() {
    return `tool-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
  }

export function normalizeToolExtension(value: string) {
    const text = value.trim();
    if (text === "*") return "*";
    return text.replace(/^\*\./, "").replace(/^\.+/, "").toLowerCase();
  }

export function toolFileSuffix(file: string) {
    const leaf = file.split(/[/\\]/).pop() ?? file;
    const dot = leaf.lastIndexOf(".");
    return dot > 0 && dot < leaf.length - 1 ? leaf.slice(dot + 1).toLowerCase() : "";
  }

export function toolIsGeneric(tool: ToolRecord) {
    return tool.fallback || tool.extensions.length === 0 || tool.extensions.every((item) => normalizeToolExtension(item) === "*");
  }

function toolMatches(tool: ToolRecord, file: string) {
    const leaf = (file.split(/[/\\]/).pop() ?? file).toLowerCase();
    return tool.extensions.some((item) => {
      const value = normalizeToolExtension(item);
      if (value === "*") return true;
      return value.length > 0 && (leaf === value || leaf.endsWith(`.${value}`));
    });
  }

/** Exact suffix matches first, then all-files tools. List order is the priority. */
export function applicableTools(shell: ShellState, kind: ToolKind, file: string) {
    const tools = toolsOf(shell, kind);
    const exact = tools.filter((tool) => toolMatches(tool, file));
    const generic = tools.filter((tool) => toolIsGeneric(tool) && !exact.includes(tool));
    const ordered = [...exact, ...generic];
    return ordered.length > 0 ? ordered : tools;
  }

export function defaultTool(shell: ShellState, kind: ToolKind) {
    const tools = toolsOf(shell, kind);
    return tools.find((tool) => tool.fallback) ?? tools.find(toolIsGeneric) ?? tools[0] ?? null;
  }

export function resolvedTool(shell: ShellState, kind: ToolKind, file: string) {
    return applicableTools(shell, kind, file)[0] ?? defaultTool(shell, kind);
  }

export function toolLabel(tool: Pick<ToolRecord, "name" | "path"> | ExternalTool) {
    const named = tool.name.trim();
    if (named) return named;
    const leaf = tool.path.split(/[/\\]/).pop() ?? "";
    return leaf.replace(/\.(exe|bat|cmd|com)$/i, "") || leaf;
  }

export function toolExtensionLabel(tool: ToolRecord) {
    const parts = tool.extensions
      .map(normalizeToolExtension)
      .filter((item) => item.length > 0 && item !== "*")
      .map((item) => `.${item}`);
    if (tool.fallback) parts.unshift("*");
    return parts.length > 0 ? parts.join(" ") : "*";
  }

export function toolTemplate(shell: ShellState, kind: ToolKind, file: string) {
    const tool = resolvedTool(shell, kind, file);
    if (tool?.path.trim()) return composeTool(shell, tool.path, tool.args);
    return kind === "merge" ? shell.settings.mergeTool : shell.settings.diffTool;
  }

export function openToolSettings(shell: ShellState, kind: ToolKind, toolId = "") {
    shell.prefTab = "integration";
    shell.toolKind = kind;
    shell.toolPick = toolId;
    shell.dialog = "prefs";
  }

export function selectedTool(shell: ShellState, kind: ToolKind) {
    const tools = toolsOf(shell, kind);
    return tools.find((tool) => tool.id === shell.toolPick) ?? tools[0] ?? null;
  }

export function selectTool(shell: ShellState, toolId: string) {
    shell.toolPick = toolId;
  }

export function addTool(shell: ShellState, kind: ToolKind) {
    const tool: ToolRecord = { id: newToolId(), name: "", path: "", args: "", extensions: [], fallback: false };
    setTools(shell, kind, [...toolsOf(shell, kind), tool]);
    shell.toolPick = tool.id;
    void shell.savePrefs(false);
    return tool;
  }

export function removeTool(shell: ShellState, kind: ToolKind, toolId: string) {
    const tools = toolsOf(shell, kind);
    if (!tools.some((tool) => tool.id === toolId)) return;
    setTools(shell, kind, tools.filter((tool) => tool.id !== toolId));
    if (shell.toolPick === toolId) shell.toolPick = "";
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

export function moveTool(shell: ShellState, kind: ToolKind, toolId: string, delta: number) {
    const tools = [...toolsOf(shell, kind)];
    const at = tools.findIndex((tool) => tool.id === toolId);
    const next = at + delta;
    if (at < 0 || next < 0 || next >= tools.length) return;
    const [tool] = tools.splice(at, 1);
    if (tool) tools.splice(next, 0, tool);
    setTools(shell, kind, tools);
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

export function setToolExtensions(shell: ShellState, kind: ToolKind, toolId: string, text: string) {
    const parts = text
      .split(/[,;\s]+/)
      .map(normalizeToolExtension)
      .filter((item) => item.length > 0 && item !== "*");
    const extensions = [...new Set(parts)];
    const tools = toolsOf(shell, kind).map((tool) => (tool.id === toolId ? { ...tool, extensions } : tool));
    setTools(shell, kind, tools);
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

export function setToolField(shell: ShellState, kind: ToolKind, toolId: string, field: "name" | "path" | "args", value: string) {
    const tools = toolsOf(shell, kind).map((tool) => (tool.id === toolId ? { ...tool, [field]: value } : tool));
    setTools(shell, kind, tools);
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

export function toolTypeRows(shell: ShellState, kind: ToolKind) {
    const tools = toolsOf(shell, kind);
    const suffixes = [...new Set(
      tools.flatMap((tool) => tool.extensions.map(normalizeToolExtension).filter((item) => item.length > 0 && item !== "*")),
    )].sort();
    const rows = suffixes.map((suffix) => ({
      key: suffix,
      label: `.${suffix}`,
      tool: tools.find((tool) => tool.extensions.some((item) => normalizeToolExtension(item) === suffix)) ?? null,
    }));
    rows.push({ key: "*", label: "*", tool: defaultTool(shell, kind) });
    return rows;
  }

export function setFallbackTool(shell: ShellState, kind: ToolKind, toolId: string) {
    if (!toolId) return;
    const tools = toolsOf(shell, kind).map((tool) => ({ ...tool, fallback: tool.id === toolId }));
    setTools(shell, kind, tools);
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

function cleanedExtensions(extensions: string[]) {
    return [...new Set(
      extensions
        .map(normalizeToolExtension)
        .filter((item) => item.length > 0 && item !== "*"),
    )];
  }

/** Move `suffix` to `toolId`; every other tool loses it. */
export function assignToolType(shell: ShellState, kind: ToolKind, suffix: string, toolId: string) {
    const extension = normalizeToolExtension(suffix);
    if (!extension || extension === "*" || !toolId) return;
    const tools = toolsOf(shell, kind).map((tool) => tool.id === toolId
      ? { ...tool, extensions: cleanedExtensions([...tool.extensions, extension]) }
      : { ...tool, extensions: tool.extensions.filter((item) => normalizeToolExtension(item) !== extension) });
    setTools(shell, kind, tools);
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

export function removeToolType(shell: ShellState, kind: ToolKind, suffix: string) {
    const extension = normalizeToolExtension(suffix);
    if (!extension || extension === "*") return;
    const tools = toolsOf(shell, kind).map((tool) => ({
      ...tool,
      extensions: tool.extensions.filter((item) => normalizeToolExtension(item) !== extension),
    }));
    setTools(shell, kind, tools);
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

/** Rename a suffix in place, keeping the tool that owns it. */
export function renameToolType(shell: ShellState, kind: ToolKind, oldSuffix: string, newSuffix: string) {
    const from = normalizeToolExtension(oldSuffix);
    const to = normalizeToolExtension(newSuffix);
    if (!from || from === "*" || from === to) return;
    if (!to || to === "*") {
      removeToolType(shell, kind, from);
      return;
    }
    const owner = toolsOf(shell, kind).find((tool) => tool.extensions.some((item) => normalizeToolExtension(item) === from));
    if (!owner) return;
    const tools = toolsOf(shell, kind).map((tool) => {
      const extensions = tool.extensions.filter((item) => {
        const value = normalizeToolExtension(item);
        return value !== from && value !== to;
      });
      if (tool.id === owner.id) extensions.push(to);
      return { ...tool, extensions: cleanedExtensions(extensions) };
    });
    setTools(shell, kind, tools);
    applyToolSettings(shell);
    void shell.savePrefs(false);
  }

export async function browseToolPath(shell: ShellState, kind: ToolKind, toolId: string) {
    if (!shell.inApp()) return;
    const tool = toolsOf(shell, kind).find((item) => item.id === toolId);
    try {
      const file = await invoke<string | null>("pick_file", { initial: tool?.path.trim() || null, kind: "program" });
      if (!file) return;
      const tools = toolsOf(shell, kind).map((item) => {
        if (item.id !== toolId) return item;
        const name = item.name.trim() || toolLabel({ name: "", path: file });
        return { ...item, name, path: file };
      });
      setTools(shell, kind, tools);
      applyToolSettings(shell);
      void shell.savePrefs(false);
    } catch (error) {
      shell.actionError = shell.message(error);
    }
  }

export async function importTools(shell: ShellState, kind: ToolKind, source: ToolSource) {
    let incoming: { name: string; path: string; args: string }[] = [];
    try {
      if (source === "common") {
        const rows = await invoke<CommonTool[]>("common_tools");
        incoming = rows
          .map((row) => ({ name: row.name, path: row.path, args: kind === "merge" ? row.mergeArgs : row.diffArgs }))
          .filter((row) => row.args.trim().length > 0);
      } else {
        const catalog = kind === "merge" ? shell.mergeTools : shell.diffTools;
        incoming = catalog.map((item) => ({ name: item.name, path: item.path, args: item.args }));
      }
    } catch (error) {
      shell.actionError = shell.message(error);
      return 0;
    }
    const tools = [...toolsOf(shell, kind)];
    let added = 0;
    for (const item of incoming) {
      if (!item.path.trim() || tools.some((tool) => shell.pathsMatch(tool.path, item.path))) continue;
      tools.push({ id: newToolId(), name: item.name, path: item.path, args: item.args, extensions: [], fallback: false });
      added += 1;
    }
    if (added > 0) {
      setTools(shell, kind, tools);
      applyToolSettings(shell);
      void shell.savePrefs(false);
    }
    return added;
  }

/** Scan install paths only when the user opens the picker for this tool kind. */
export function openEditorImport(shell: ShellState, kind: ToolKind = "editor") {
    shell.toolImportKind = kind;
    shell.dialog = "editorImport";
    shell.editorCandidates = [];
    shell.editorPicked = [];
    shell.editorDetecting = false;
    void detectEditors(shell);
  }

export async function detectEditors(shell: ShellState) {
    const kind = shell.toolImportKind;
    const request = ++shell.toolDetectRequest;
    shell.actionError = "";
    shell.editorDetecting = true;
    try {
      const rows = kind === "editor"
        ? await invoke<EditorTool[]>("editor_tools")
        : (await invoke<CommonTool[]>("common_tools"))
          .map((row) => ({ name: row.name, path: row.path, args: kind === "merge" ? row.mergeArgs : row.diffArgs }))
          .filter((row) => row.args.trim().length > 0);
      if (shell.dialog !== "editorImport" || request !== shell.toolDetectRequest) return;
      shell.editorCandidates = rows;
      shell.editorPicked = shell.editorPicked.filter((path) => rows.some((row) => shell.pathsMatch(row.path, path))
        && !toolsOf(shell, kind).some((tool) => shell.pathsMatch(tool.path, path)));
    } catch (error) {
      if (shell.dialog === "editorImport" && request === shell.toolDetectRequest) shell.actionError = shell.message(error);
    } finally {
      if (request === shell.toolDetectRequest) shell.editorDetecting = false;
    }
  }

export function toggleEditorCandidate(shell: ShellState, path: string) {
    const on = shell.editorPicked.some((item) => shell.pathsMatch(item, path));
    shell.editorPicked = on
      ? shell.editorPicked.filter((item) => !shell.pathsMatch(item, path))
      : [...shell.editorPicked, path];
  }

export function importEditorCandidates(shell: ShellState) {
    if (shell.editorDetecting) return;
    const kind = shell.toolImportKind;
    const picked = shell.editorCandidates.filter((row) => shell.editorPicked.some((path) => shell.pathsMatch(path, row.path)));
    const tools = [...toolsOf(shell, kind)];
    const fresh: ToolRecord[] = [];
    for (const row of picked) {
      if (!row.path.trim() || tools.some((tool) => shell.pathsMatch(tool.path, row.path))) continue;
      const tool: ToolRecord = { id: newToolId(), name: row.name, path: row.path, args: row.args, extensions: [], fallback: false };
      tools.push(tool);
      fresh.push(tool);
    }
    if (fresh.length > 0) {
      setTools(shell, kind, tools);
      applyToolSettings(shell);
      shell.toolPick = fresh[0].id;
      void shell.savePrefs(false);
    }
    closeEditorImport(shell);
  }

export function closeEditorImport(shell: ShellState) {
    shell.toolDetectRequest += 1;
    shell.editorCandidates = [];
    shell.editorPicked = [];
    shell.editorDetecting = false;
    shell.dialog = "prefs";
    shell.prefTab = "integration";
    shell.toolKind = shell.toolImportKind;
  }

export async function loadExternalTools(shell: ShellState) {
    if (shell.labPage) return;
    if (!shell.backend()) {
      shell.mergeTools = [];
      shell.diffTools = [];
      return;
    }
    let catalog: { merge: ExternalTool[]; diff: ExternalTool[] };
    try {
      catalog = await invoke("external_tools");
    } catch {
      return;
    }
    shell.mergeTools = catalog.merge ?? [];
    shell.diffTools = catalog.diff ?? [];
    // Editors are detected only from the "Detect" button, never at startup.
    let changed = repairToolList(shell, "editor").changed;
    for (const kind of ["diff", "merge"] as const) {
      changed = ensureToolList(shell, kind, kind === "merge" ? shell.mergeTools : shell.diffTools) || changed;
    }
    if (changed) {
      applyToolSettings(shell);
      await shell.savePrefs(false);
    }
  }

function repairToolList(shell: ShellState, kind: ToolKind) {
    const list = toolsOf(shell, kind);
    let changed = false;
    const repaired = list.map((tool) => {
      if (tool.id && tool.extensions && typeof tool.fallback === "boolean") return tool;
      changed = true;
      return { ...tool, id: tool.id || newToolId(), extensions: tool.extensions ?? [], fallback: tool.fallback ?? false };
    });
    if (changed) setTools(shell, kind, repaired);
    return { list: repaired, changed };
  }

function ensureToolList(shell: ShellState, kind: ToolKind, catalog: { name: string; path: string; args: string; primary?: boolean }[]) {
    const { list: repaired, changed } = repairToolList(shell, kind);
    if (repaired.length > 0) return changed;
    const path = legacyToolPath(shell, kind).trim();
    if (path) {
      const record: ToolRecord = {
        id: newToolId(),
        name: legacyToolName(shell, kind).trim() || toolLabel({ name: "", path }),
        path,
        args: legacyToolArgs(shell, kind),
        extensions: [],
        fallback: true,
      };
      setTools(shell, kind, [record]);
      return true;
    }
    const preset = catalog.find((item) => item.primary) ?? catalog[0];
    if (!preset) return false;
    setTools(shell, kind, [{ id: newToolId(), name: preset.name, path: preset.path, args: preset.args, extensions: [], fallback: true }]);
    return true;
  }

export function fillCommand(shell: ShellState, template: string, answers: Record<string, string>) {
    let text = template;
    const entries = Object.entries(answers);
    entries.forEach(([label, value], index) => {
      text = text.replaceAll(`\${${label}}`, value).replaceAll(`\${${index + 1}}`, value);
      if (index === 0) text = text.replaceAll("${input}", value);
    });
    return text;
  }

export function sendCommand(shell: ShellState, command: string) {
    const text = shell.fillCommand(command, {});
    if (/^https?:\/\//i.test(text.trim())) {
      void openUrl(text.trim());
      shell.dialog = null;
      return;
    }
    void shell.mutate({
      action: "custom",
      command: text,
      repo: shell.snapshot?.path ?? "",
      sha: shell.selectedCommit ?? "",
      branch: shell.snapshot?.branch ?? "",
      file: shell.selectedPath ?? shell.historyFile ?? "",
    });
  }

export function runCommand(shell: ShellState, command: Pick<CommandRecord, "command" | "prompt">) {
    const fields = command.prompt.split("\n").map((item) => item.trim()).filter(Boolean);
    if (fields.length > 0) {
      shell.pendingCommand = { id: "", name: "", target: "", command: command.command, prompt: command.prompt, shared: true, repo: "" };
      shell.draft = "";
      shell.fieldValues = Object.fromEntries(fields.map((label) => [label, ""]));
      shell.dialog = "askInput";
      return;
    }
    shell.sendCommand(command.command);
  }

export function saveCommand(shell: ShellState) {
    const name = shell.draft.trim();
    const command = shell.draftUser.trim();
    if (!name || !command) return;
    const record: CommandRecord = { id: `cmd-${Date.now()}`, name, target: shell.draftExtra || "repository", command, prompt: shell.commandPrompt.trim(), shared: shell.commandShared, repo: shell.snapshot?.path ?? "" };
    shell.settings = { ...shell.settings, commands: [...shell.settings.commands, record] };
    shell.draft = "";
    shell.draftUser = "";
    void shell.savePrefs(false);
  }

export function removeCommand(shell: ShellState, id: string) {
    shell.settings = { ...shell.settings, commands: shell.settings.commands.filter((command) => command.id !== id) };
    void shell.savePrefs(false);
  }

export function saveAccount(shell: ShellState) {
    const previous = shell.settings.accounts.find((item) => item.id === shell.editingAccount);
    const account: Account = {
      id: shell.editingAccount || `acct-${Date.now()}`,
      forge: shell.hostForge,
      label: shell.draft || shell.hostForge,
      token: shell.draftUser,
      host: shell.draftExtra,
      clientId: shell.settings.oauthClientId,
      login: previous?.login ?? "",
      name: previous?.name ?? "",
      email: previous?.email ?? "",
      avatarUrl: previous?.avatarUrl ?? "",
      defaultForHost: previous?.defaultForHost ?? false,
    };
    const accounts = shell.editingAccount ? shell.settings.accounts.map((item) => (item.id === shell.editingAccount ? account : item)) : [...shell.settings.accounts, account];
    shell.settings = { ...shell.settings, accounts };
    shell.editingAccount = account.id;
    void shell.savePrefs(false);
  }

export function openRebase(shell: ShellState) {
    if (!shell.selectedCommit) return;
    const source = shell.mode === "live" ? shell.commitsLive : commits.map((commit) => ({ id: commit.id, summary: commit.summary }));
    const index = source.findIndex((commit) => commit.id === shell.selectedCommit);
    const newer = index > 0 ? source.slice(0, index).slice().reverse() : [];
    if (newer.length === 0) {
      shell.actionError = shell.tr("dialog.rebaseNothing");
      return;
    }
    shell.updateRefs = shell.settings.rebaseUpdateRefs;
    shell.rebaseSteps = newer.map((commit) => ({ verb: "pick", rev: commit.id, summary: commit.summary, message: commit.summary }));
    shell.rebasePicked = newer.map((commit) => commit.id);
    shell.rebaseConflictFiles = [];
    shell.rebaseConflictKnown = false;
    shell.dialog = "rebase";
    if (shell.mode === "live") {
      const path = shell.repoPath();
      const onto = shell.selectedCommit;
      const stillEditing = () => shell.dialog === "rebase" && shell.mode === "live" && shell.selectedCommit === onto && shell.viewing(path);
      void invoke<string[]>("rebase_conflicts", { path, onto })
        .then((files) => { if (stillEditing()) { shell.rebaseConflictFiles = files; shell.rebaseConflictKnown = true; } })
        .catch(() => { if (stillEditing()) shell.rebaseConflictKnown = false; });
    }
  }

export function moveStep(shell: ShellState, index: number, delta: number) {
    const next = index + delta;
    if (next < 0 || next >= shell.rebaseSteps.length) return;
    const copy = [...shell.rebaseSteps];
    const [item] = copy.splice(index, 1);
    copy.splice(next, 0, item);
    shell.rebaseSteps = copy;
  }

/** Backend marker: the branch has commits that exist nowhere else. */
const NOT_MERGED = "branch is not fully merged";

/** Offer the force delete only after Git reported commits that would be lost. */
export async function deleteBranchNow(shell: ShellState, name: string, force = false, path = shell.repoPath()) {
    const openGen = shell.openGen;
    const outcome = await shell.mutate({ action: "deleteBranch", name, force }, "user", false, path);
    if (!shell.viewing(path) || shell.openGen !== openGen) return;
    if (outcome !== "failed" || force) return;
    if (!(shell.actionError ?? "").includes(NOT_MERGED)) return;
    shell.actionError = null;
    shell.ask(shell.tr("dialog.forceDeleteBranch"), shell.tr("dialog.forceDeleteBranchBody"), () => void deleteBranchNow(shell, name, true, path), [], {
      subject: name,
      danger: true,
      confirmLabel: shell.tr("menu.forceDelete"),
    });
  }

export function removeBranch(shell: ShellState, name: string) {
    const path = shell.repoPath();
    shell.ask(shell.tr("dialog.deleteBranch"), shell.tr("dialog.deleteBranchBody"), () => void deleteBranchNow(shell, name, false, path), [], {
      subject: name,
      danger: true,
    });
  }

/** Cancel a running command and offer to clear an index.lock the kill left behind. */
export async function cancelOperation(shell: ShellState, path: string) {
    try {
      const lock = await invoke<string | null>("cancel_operation", { path });
      if (!lock) return;
      shell.ask(
        shell.tr("dialog.staleIndexLock"),
        shell.tr("dialog.staleIndexLockBody"),
        () => void invoke<boolean>("remove_index_lock", { path }).catch((error) => (shell.actionError = shell.message(error))),
        [],
        { subject: lock, danger: true, confirmLabel: shell.tr("menu.delete") },
      );
    } catch (error) {
      shell.actionError = shell.message(error);
    }
  }

export function hardReset(shell: ShellState) {
    shell.confirmReset(shell.draft || "HEAD", "hard", shell.draftExtra);
  }

export async function selectWorkspace(shell: ShellState) {
    void shell.savePrefs(false);
    const workspace = shell.settings.workspaces.find((item) => item.id === shell.settings.currentWorkspace);
    if (!workspace) return;
    const tabs = workspace.openTabs.length > 0 ? [...workspace.openTabs] : [...workspace.repositories];
    shell.repos = tabs;
    const path = tabs[Math.min(workspace.selectedTab, Math.max(0, tabs.length - 1))] ?? tabs[0];
    if (path) {
      await shell.openRepo(path);
      return;
    }
    shell.snapshot = null;
    shell.refs = null;
    shell.commitsLive = [];
    shell.selectedCommit = null;
    shell.mode = "error";
    shell.loadError = "";
  }

export async function switchWorkspace(shell: ShellState, id: string) {
    if (id === shell.settings.currentWorkspace) return;
    if (id === recentWorkspaceId) shell.syncRecentWorkspace();
    shell.settings = { ...shell.settings, currentWorkspace: id };
    await shell.selectWorkspace();
  }

export async function createWorkspace(shell: ShellState, name: string) {
    const label = name.trim();
    if (!label) return;
    let list = shell.settings.workspaces;
    const userWorkspaces = list.filter((item) => item.id !== recentWorkspaceId);
    if (userWorkspaces.length === 0 && shell.repos.length > 0) {
      list = [
        ...list.filter((item) => item.id === recentWorkspaceId),
        {
          id: `ws-default-${Date.now()}`,
          name: shell.tr("chrome.workspaceDefault"),
          repositories: [...shell.repos],
          openTabs: [...shell.repos],
          selectedTab: Math.max(0, shell.repos.indexOf(shell.snapshot?.path ?? "")),
          tabWidth: workspaceTabWidth(shell.repos.length),
        },
      ];
    }
    const id = `ws-${Date.now()}`;
    shell.settings = { ...shell.settings, workspaces: [...list, { id, name: label, repositories: [], openTabs: [], selectedTab: 0, tabWidth: workspaceTabWidth(0) }], currentWorkspace: id };
    await shell.selectWorkspace();
  }

export function renameWorkspace(shell: ShellState, id: string, name: string) {
    if (id === recentWorkspaceId) return;
    const label = name.trim();
    if (!label) return;
    shell.settings = { ...shell.settings, workspaces: shell.settings.workspaces.map((item) => (item.id === id ? { ...item, name: label } : item)) };
    void shell.savePrefs(false);
  }

export async function deleteWorkspace(shell: ShellState, id: string) {
    if (id === recentWorkspaceId) return;
    const rest = shell.settings.workspaces.filter((item) => item.id !== id);
    const wasCurrent = shell.settings.currentWorkspace === id;
    shell.settings = { ...shell.settings, workspaces: rest, currentWorkspace: wasCurrent ? (rest[0]?.id ?? "") : shell.settings.currentWorkspace };
    if (wasCurrent && rest[0]) await shell.selectWorkspace();
    else await shell.savePrefs(false);
  }

export function openRepoSettings(shell: ShellState) {
    shell.draft = shell.settings.authorName;
    shell.draftExtra = shell.settings.authorEmail;
    shell.draftUser = shell.refs?.signOffFormat || shell.settings.signOffFormat;
    shell.repoSignOff = shell.refs?.signOffSet ? !!shell.refs.signOff : shell.settings.signOff;
    shell.dialog = "repo";
  }

export async function keepPassphrase(shell: ShellState) {
    const user = shell.passUser, secret = shell.passphrase;
    await invoke("set_passphrase", { user, secret });
    if (shell.passUser === user && shell.passphrase === secret) shell.passphrase = "";
  }

export async function loadMergePreview(shell: ShellState) {
    const source = shell.draft.trim();
    const path = shell.repoPath(), openGen = shell.openGen, gen = ++shell.mergePreviewGen;
    const into = shell.snapshot?.branch || "HEAD";
    shell.mergeInto = into;
    if (shell.mode !== "live" || !source) {
      shell.mergeFiles = [];
      fillMergeText(shell, into, source);
      return;
    }
    const preview = await invoke<{ into: string; files: { status: string; path: string; previousPath?: string | null }[] }>("merge_preview", {
      path,
      name: source,
    }).catch(() => null);
    if (!shell.viewing(path) || shell.openGen !== openGen || shell.mergePreviewGen !== gen || shell.dialog !== "merge" || shell.draft.trim() !== source) return;
    shell.mergeInto = preview?.into || into;
    shell.mergeFiles = preview?.files ?? [];
    fillMergeText(shell, shell.mergeInto, source);
  }

export function refreshMergeSummary(shell: ShellState) {
    fillMergeText(shell, shell.mergeInto || shell.snapshot?.branch || "HEAD", shell.draft.trim());
  }

function fillMergeText(shell: ShellState, into: string, source: string) {
    const summary = shell.tr(shell.draftExtra === "squash" ? "dialog.mergeSquashTitle" : "dialog.mergeTitleLine", { source, into });
    if (shell.mergeSummary === shell.mergeAutoSummary) shell.mergeSummary = summary;
    shell.mergeAutoSummary = summary;
  }

export async function saveWindow(shell: ShellState) {
    if (!shell.inApp()) return;
    const win = getCurrentWindow();
    const factor = await win.scaleFactor();
    const size = await win.innerSize();
    const position = await win.outerPosition();
    const width = Math.round(size.width / factor);
    const height = Math.round(size.height / factor);
    const x = Math.round(position.x / factor);
    const y = Math.round(position.y / factor);
    shell.settings.windowWidth = width;
    shell.settings.windowHeight = height;
    shell.settings.windowX = x;
    shell.settings.windowY = y;
    // Send only the bounds. A whole-settings save here would write back the
    // list from before a long account sync finished.
    await invoke("save_window_bounds", { width, height, x, y }).catch(() => {});
  }
