import { onMount, tick, untrack } from "svelte";
import { pushState } from "$app/navigation";
import { invoke, traceOperation } from "../perf";
import { listen, emit } from "@tauri-apps/api/event";
import { LogicalPosition, LogicalSize } from "@tauri-apps/api/dpi";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { watchPatchDrops } from "./patch-drop";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commits, diffs, sampleConflictViews, sampleImages, sampleNotices, samplePulls, sampleReflog, sampleStagedSizes, staged as sampleStaged, unstaged as sampleUnstaged, type FileChange } from "../sample";
import { highlight } from "../highlight";
import { clipboardCloneUrl, cloneTarget, remoteNameFromUrl } from "../clonePath";
import { featuresPageUrl } from "../featuresPage";
import { CommitSelection, type CommitSelectionEvent } from "./commitSelection.svelte";
import { applyFont, loadFont, useDownloadedFont, type FontStatus, type FontOption, type FontProgress } from "../fonts";
import { fileAccessReport } from "../fileAccess";
import { resolveLocale, translate } from "../i18n";
import { broadcastLocale, onLocaleChange } from "../i18n/sync";
import { confirmAppearance, isAppearance, onAppearanceChange, pendingAppearance, rememberAppearance, resolveAppearance, type Appearance } from "../appearance";
import { commitTypesOf, isBuiltinCommitType, isCommentary, isCommitType, joinSubject, splitSubject, subjectFitsConvention, typeMessageKey, type CommitType } from "./commitMessage";
import { configureShortcuts, editing, shortcut, shortcutLabel, typing, type Shortcut } from "../keys";
import { branchGroup, changedRanges, commitHaystacks, commitHitIndexes, formatWhen, gravatarUrl, hitContains, markTokens, numberedDiff, orderRefNames, splitDiff, virtualLines, virtualSplit, windowSlice, type SplitRow } from "../view";
import { CommitGraph, expandedHistory, foldHistory, graphParents, mergeCollapsed, sameGraphPrefix, type MergeCollapse } from "../commitGraph";
import {
    badge,
    type AppInfo,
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
    type MergeState,
    type RefSnapshot,
    type ForkImport,
    type Settings,
    type StatusFile,
    type StatusSnapshot,
    type StagedFileSize,
    type SubmoduleRemoteRow,
    type Suggestion,
    type GitRuntime,
    type RepoScan,
    type AgentDesktop,
    type TerminalCli,
    type ToolRecord,
    type UpdateNotice,
    type UpdateProgress,
    type WorkspaceRecord,
    recentWorkspaceId,
    defaultRecentWorkspaceLimit,
    workspaceTabWidth,
    moveWorkspacePath,
  } from "../status";
import { branchItems, fileViewMenu, fileMenu, commitMenu, reflogMenu, viewItems, stashItems, appearanceItems, fileItems, repositoryItems, windowItems, helpItems, commitExtras, dirMenu, commandItems, workspaceItems, diffLineMenu, revisionFileMenu, baselineFileMenu, historyFileMenu, externalItems } from "./menus";
import { textColumns, cachedSplit, splitColumnsOf, sampleSplitOf, pickSplitSide, splitScroller, loadDiff, moveHunk, copyPatch, markedLine, patchOf, lineText, splitLineAt, selectDiffRange, toggleDiffLine, clickDiffLine, dragDiffLine, chosenDiffLines, hunkOf, hunkRanges, editorLineNo, removesOnApply, applyLineOps, showLineHistory, toggleAllDiffLines, fitImage, paintPixel, paint, selectFile, selectFolder, fileTargetRows, selectAllFiles, collapseFileSelection, selectAllHere, pathsForCopy, fullPath, diffSide, blockText, activeTextRoot, clearTextSelection, rememberPointer, discardableEntries, stageChosen, flipStage, stagePicked, unstagePicked, resolvePicked, pickedConflicts, discardPicked, deletePicked, confirmPicked, discardChosen, deleteChosen, pickedIn, showBlame, selectChangeFile, selectTreeFile, toggleDir, toggleCommitDir, setFolderFold, setLayout, setConflictsOnly, fileKind, expandParents, collapseTreeExcept, flatEntries, asTree, toRow, sampleRow, groupLabel, ignoreTargets, addIgnore, stageFolder, filesInDir, openStash, fileName, parentDir, folderName, normalPath, copyText, toggleFakeIgnore, openFileView, sampleBlob, tabText, tabDisplay, tabColor, pairSetting } from "./diff.svelte";
import { loadCommits, loadContext, selectCommit, pickCommitFile, ensurePatch, reloadHistoryPatches, togglePatch, toggleAllPatches, showReflog, openHistoryTab, selectSample, showFileHistory, scrollToCommit, locateRef, revealCommit, followCommitQuery, stepCommitMatch, locateStash, openHistory, revealHead, dropCommits, toggleDrop, trackPatch, whenLabel, commitSubject, commitAuthorName, commitWhenShort, commitRefs, mergeRoute, differentCommitter, resetCommitView, openTreeFile, exactRefs, soloBranch, toggleHistoryScope, clearHistoryFilter, isCommitUnpushed, branchRefLabels, plainRefLabels, refLabels, refKind, stashParts, forkWhen, forkWhenFull, linkParts, issueHref, avatarColor, searchContent, currentFilterRefs, compareDrops, previewCherry, showSideRefs, showSideSearch, queueCommitSearch, pickCommitSearch, pickCommitScope, queueHistoryFill, readErrorLog, writeErrorLog } from "./history.svelte";
import { broadcastHistoryScope, onHistoryScopeChange, onHistoryScopeRequest, requestHistoryScope as sendHistoryScopeRequest, type HistoryScope } from "./history-scope";
import { openBaseline as openBaselineView, closeBaseline as closeBaselineView, exitBaseline as exitBaselineView, loadBaselineFile as loadBaselineFileView, openBaselineFileHistory as openBaselineFileHistoryView, closeBaselineFileHistory as closeBaselineFileHistoryView, selectBaselineEntry as selectBaselineEntryView, patchSides as patchSidesView, baselineLocalChange as baselineLocalChangeView, scheduleBaselineRefresh as scheduleBaselineRefreshView, refreshBaseline as refreshBaselineView, reloadBaselineDiff, readBaselineFilter, saveBaselineFilter, type BaselineState, type BaselineHistory, type BaselineEntry, type BaselineCommit, type BaselineFilter } from "./baseline.svelte";
import { fileExtension } from "../fileType";
import type { MergeDocument } from "./mergeLayout";
import { selectPrefTab, openLaunch, closeLaunch, runLaunch, onLaunchKey, ask, savePrefs, browseFolder, withSourceRoots, sourceRootList, addSourceRoot, removeSourceRoot, setSourceAlias, beginClone, onCloneUrl, onCloneFolder, rememberCloneRoot, pathsMatch, finishCloneOpen, cancelClone, browseCloneRoot, startClone, startInit, openResolve, openTextMerge, loadTextMerge, closeTextMerge, applyTextMerge, applyFileMerge, applyExcelMerge, saveMergeDraft, hunkIncludes, chosenHunkText, openRebase, submitCommit, suggestMessage, testAiEndpoint, loadAiModels, togglePromptStyle, fillFromMessage, fillTemplate, splitConflicts, joinedPieces, saveAccount, saveCommand, removeCommand, runCommand, sendCommand, fillCommand, openCommandLog, showCommandFilter, placeCommandLog, confirmSync, beginOpen, loadMergePreview, refreshMergeSummary, readClipboardText, pastePatch, requestCheckout, quickCheckout, quick, openForge, pullRequestUrl, commitWeb, bisectMark, setRebaseVerb, moveStep, hardReset, removeBranch, cancelOperation, keepPassphrase, saveWindow, openRepoSettings, createWorkspace, renameWorkspace, deleteWorkspace, switchWorkspace, selectWorkspace, loadExternalTools, applyToolSettings, applyCommitTypes, addCommitType, renameCommitType, setCommitTypeField, removeCommitType, resetCommitTypes, openEditorImport, detectEditors, toggleEditorCandidate, importEditorCandidates, closeEditorImport, type EditorTool, type ExternalTool, type ToolKind, composeTool, browseSourceRoot, openSourceRoot, openLocal, reopenClosed, liveOnly, toolsOf, applicableTools, resolvedTool, defaultTool, selectedTool, selectTool, addTool, removeTool, moveTool, setToolExtensions, setToolField, toolTypeRows, assignToolType, removeToolType, renameToolType, setFallbackTool, browseToolPath, importTools, toolTemplate, toolLabel, toolExtensionLabel, openToolSettings, type ToolSource } from "./dialogs.svelte";
import type { Mode, Side, Row, Dialog, MergePiece, MergePick, RepoFacts, MenuItem, MenuItems, ConfirmAsk, TreeEntry, RepoEntry, CommandEntry, CommandFilter, RepoJob, PrefTab, LaunchItem, Place, SearchKey, StoredError, StatusNotice, StatusNoticeId, StatusNoticeAction, StatusTone, MergeFileEntry, AiMergeState, PaneId, DetachedPaneId, PatchSides } from "./types";
import { STATUS_NOTICE_ENTRY } from "./types";
import { statusPathBefore, type StatusFingerprint } from "../status";
import { mergeWatchNote, planStatusRefresh, sameFingerprint, STATUS_PATH_LIMIT, type StatusProbe, type WatchNote } from "./status-plan";
import { enqueueStage, projectStages, stageActions, type PendingStage } from "./staging";
import { areasFor, patchActions, repositoryKey, type RefreshArea } from "../operation-policy";
import { beginWorktree, finishWorktreeMutation, type WorktreeDialogState, type WorktreeHistory } from "./worktrees";
import { projectRefs, runTask, subscribeTasks, taskDone, taskRefsPending, type OperationTask } from "../tasks";
import { watchOperationTasks } from "./task-monitor";
import { cancelReads, HISTORY_READS, invalidateReads, isReadSuperseded } from "../read-scheduler";
import { subscribeUpdate } from "../update-loop";
import { mergeFields, mergeResponse } from "../reconcile";

const initialErrors = readErrorLog();

function withoutFound(found: Record<string, string> | null, id: string) {
  if (!found || !(id in found)) return found;
  const next = { ...found };
  delete next[id];
  return next;
}

function cliTarget(cli: TerminalCli) {
  return cli.path.trim() || cli.name.trim();
}

function desktopTarget(app: AgentDesktop) {
  const path = app.path?.trim();
  return path ? `file:${path}` : `url:${app.url.trim()}`;
}

function currentDetection<T extends { id: string }>(
  found: Record<string, string>, scanned: T[], current: T[], target: (item: T) => string,
) {
  const scannedTargets = new Map(scanned.map((item) => [item.id, target(item)]));
  return Object.fromEntries(current.filter((item) => scannedTargets.get(item.id) === target(item) && found[item.id])
    .map((item) => [item.id, found[item.id]]));
}

/** Compare staged size keys across platforms without folding case-sensitive paths together. */
function commitSizePath(path: string) {
  return path.replace(/[\\/]+$/, "").replaceAll("\\", "/");
}

/** Ids below this belong only to error rows. Notices use small negatives (-101…-106). */
const ERROR_ENTRY_ID = -1_000_000;

const GRAPH_INITIAL_ROWS = 256;

function standaloneView(): "" | "history" | "blob" | "merge" | "commits" | "commit" | "baseline" {
  if (typeof window === "undefined") return "";
  const view = new URLSearchParams(window.location.search).get("view");
  return view === "history" || view === "blob" || view === "merge" || view === "commits" || view === "commit" || view === "baseline" ? view : "";
}

type HistoryActionRequest = {
  action: "restore" | "save";
  repo: string;
  file: string;
  rev: string;
};

const AUTOMATIC_FETCH_INTERVAL_MS = 10 * 60 * 1000;
const AUTOMATIC_FETCH_FOCUS_STALE_MS = 5 * 60 * 1000;
const AUTOMATIC_FETCH_DELAY_MS = 350;
const AUTOMATIC_FETCH_BACKGROUND_REFRESH_DELAY_MS = 250;
const AUTOMATIC_FETCH_MAX_BACKOFF_MS = 30 * 60 * 1000;

type AutomaticFetchState = {
  lastAttemptAt: number;
  nextAttemptAt: number;
  failures: number;
  pending: boolean;
};

function sameStrings(left: readonly string[], right: readonly string[]): boolean {
  if (left === right) return true;
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    if (left[index] !== right[index]) return false;
  }
  return true;
}

function sameCommitRow(left: CommitRow, right: CommitRow): boolean {
  return (
    left.id === right.id &&
    left.shortId === right.shortId &&
    left.summary === right.summary &&
    left.author === right.author &&
    left.when === right.when &&
    left.lane === right.lane &&
    left.at === right.at &&
    left.email === right.email &&
    left.unpushed === right.unpushed &&
    left.remoteOnly === right.remoteOnly &&
    left.remoteMarksPending === right.remoteMarksPending &&
    sameStrings(left.parents, right.parents) &&
    sameStrings(left.refs, right.refs)
  );
}

function sameCommitRows(left: readonly CommitRow[], right: readonly CommitRow[]): boolean {
  if (left === right) return true;
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    if (!sameCommitRow(left[index]!, right[index]!)) return false;
  }
  return true;
}

function sameStatusFile(left: StatusFile, right: StatusFile): boolean {
  return left.path === right.path && left.kind === right.kind && left.previousPath === right.previousPath && left.submoduleDirty === right.submoduleDirty;
}

function sameStatusFiles(left: readonly StatusFile[], right: readonly StatusFile[]): boolean {
  if (left === right) return true;
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    if (!sameStatusFile(left[index]!, right[index]!)) return false;
  }
  return true;
}

function mergeStatusFiles(previous: StatusFile[], next: StatusFile[], scopes: Set<string>, touched: Set<string>) {
  const contains = (path: string) => {
    path = path.replaceAll("\\", "/");
    if (touched.has(path) || scopes.has(".") || scopes.has("")) return true;
    while (path) {
      if (scopes.has(path)) return true;
      const slash = path.lastIndexOf("/");
      if (slash < 0) break;
      path = path.slice(0, slash);
    }
    return false;
  };
  const files: StatusFile[] = [];
  let index = 0;
  for (const file of previous) {
    if (contains(file.path) || (file.previousPath && contains(file.previousPath))) continue;
    while (index < next.length && statusPathBefore(next[index]!.path, file.path)) files.push(next[index++]!);
    files.push(file);
  }
  while (index < next.length) files.push(next[index++]!);
  return files;
}

const directoryIndexes = new WeakMap<readonly Row[], { paths: Set<string>; totals: Map<string, number> }>();

/** Directory totals follow the file list; a click only counts the picked paths. */
function fullyPickedDirs(files: readonly Row[], picked: readonly string[]) {
  const dirs = new Set<string>();
  if (picked.length === 0) return dirs;
  let index = directoryIndexes.get(files);
  if (!index) {
    const totals = new Map<string, number>();
    const paths = new Set<string>();
    for (const file of files) {
      paths.add(file.path);
      const parts = file.path.split(/[/\\]/);
      let acc = "";
      for (let part = 0; part < parts.length - 1; part++) {
        acc = acc ? `${acc}/${parts[part]}` : (parts[part] ?? "");
        totals.set(acc, (totals.get(acc) ?? 0) + 1);
      }
    }
    index = { paths, totals };
    directoryIndexes.set(files, index);
  }
  const hits = new Map<string, number>();
  for (const path of new Set(picked)) {
    if (!index.paths.has(path)) continue;
    const parts = path.split(/[/\\]/);
    let acc = "";
    for (let part = 0; part < parts.length - 1; part++) {
      acc = acc ? `${acc}/${parts[part]}` : (parts[part] ?? "");
      hits.set(acc, (hits.get(acc) ?? 0) + 1);
    }
  }
  for (const [dir, count] of hits) {
    if (count === index.totals.get(dir)) dirs.add(dir);
  }
  return dirs;
}

function sameValue(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (typeof left !== "object" || typeof right !== "object" || left === null || right === null) return false;
  if (Array.isArray(left) || Array.isArray(right)) {
    if (!Array.isArray(left) || !Array.isArray(right) || left.length !== right.length) return false;
    const first = left[0] as Record<string, unknown> | undefined;
    const other = right[0] as Record<string, unknown> | undefined;
    if (first && other && typeof first === "object" && typeof other === "object") {
      if ("shortId" in first && "parents" in first && "shortId" in other) {
        return sameCommitRows(left as CommitRow[], right as CommitRow[]);
      }
      if ("kind" in first && "path" in first && "kind" in other) {
        return sameStatusFiles(left as StatusFile[], right as StatusFile[]);
      }
    }
    for (let index = 0; index < left.length; index += 1) {
      if (!sameValue(left[index], right[index])) return false;
    }
    return true;
  }
  const a = left as Record<string, unknown>;
  const b = right as Record<string, unknown>;
  const aKeys = Object.keys(a);
  if (aKeys.length !== Object.keys(b).length) return false;
  for (const key of aKeys) {
    if (!Object.prototype.hasOwnProperty.call(b, key) || !sameValue(a[key], b[key])) return false;
  }
  return true;
}

function boundedSetting(value: unknown, fallback: number, min: number, max: number) {
  const number = Number(value);
  return Number.isFinite(number) ? Math.min(max, Math.max(min, Math.round(number))) : fallback;
}

function boundedDecimalSetting(value: unknown, fallback: number, min: number, max: number, step = 0.1) {
  const number = Number(value);
  if (!Number.isFinite(number)) return fallback;
  const bounded = Math.min(max, Math.max(min, number));
  const precision = Math.max(0, (String(step).split(".")[1] ?? "").length);
  return Number((Math.round(bounded / step) * step).toFixed(precision));
}

export class ShellState {


  defaultSettings: Settings = {
    theme: "apple",
    pullRebase: false,
    excelAutoSaveOnPull: true,
    autostashIncludeUntracked: false,
    fetchPrune: true,
    diffStyle: "split",
    proxy: "",
    aiBaseUrl: "https://api.x.ai/v1",
    aiModel: "grok-4.7",
    aiApiKey: "",
    terminal: "",
    swapPanes: false,
    showEntireFile: false,
    linesHeight: "compact",
    uiScale: 14,
    seniorMode: false,
    uiFont: "",
    codeFont: "",
    uiFontWeight: 400,
    codeFontWeight: 400,
    commitRowHeight: 30,
    commitSubjectFontSize: 17,
    commitAuthorFontSize: 14,
    commitShaFontSize: 14,
    commitTimeFontSize: 15,
    changesRowHeight: 28,
    changesFontSize: 14,
    changesMetaFontSize: 11,
    changesIndentCh: 0.8,
    detailBodyFontSize: 14,
    detailTabFontSize: 13,
    detailMetaFontSize: 12,
    sidebarFontSize: 20,
    sidebarSectionFontSize: 16,
    dateRelative: true,
    dateFormat: "dd MMM yyyy",
    date24h: true,
    hiddenRefs: "",
    authorName: "",
    authorEmail: "",
    sslVerify: true,
    sslCaFile: "",
    proxyUser: "",
    proxyPassword: "",
    proxyEnabled: false,
    proxyType: "http",
    proxyHost: "",
    proxyPort: 0,
    signCommits: false,
    mergeNoFf: false,
    cloneDirectory: "",
    windowX: 0,
    windowY: 0,
    windowWidth: 0,
    windowHeight: 0,
    treeFiles: false,
    gravatar: false,
    signOff: false,
    signOffFormat: "Signed-off-by: %user <%email>",
    forceWithLease: true,
    killerPush: false,
    aiEnabled: true,
    aiLanguage: "zh",
    aiMaxChars: 12000,
    aiPrompt: "",
    aiMergePrompt: "",
    conflictPrompt: "",
    aiPromptStyle: "short",
    aiReasoningEffort: "medium",
    aiTemperature: 0,
    logDirectory: "",
    recent: [],
    recentWorkspaceLimit: defaultRecentWorkspaceLimit,
    recentRepoPins: [],
    workspaces: [],
    currentWorkspace: "",
    commands: [],
    shortcuts: {},
    flowMaster: "main",
    flowDevelop: "develop",
    flowFeature: "feature/",
    flowRelease: "release/",
    flowHotfix: "hotfix/",
    flowSupport: "support/",
    expandedGroups: [],
    locale: "system",
    diffTool: "",
    mergeTool: "",
    githubToken: "",
    gitlabToken: "",
    gitlabHost: "",
    showDiffMarks: false,
    diffFontSize: 13,
    disableSyntaxHighlight: false,
    commitSort: "date",
    fetchAutomatically: false,
    fetchTags: false,
    tabIndicator: true,
    updateSubmodulesOnCheckout: false,
    branchSpace: "-",
    pushOnCommit: false,
    compactBranchLabels: false,
    errorLogDays: 7,
    flowHistoryDays: 3,
    flowAutoOpen: true,
    flowAutoClose: false,
    messageLow: 50,
    messageHigh: 70,
    spellChecking: "disable",
    pageGuide: 72,
    highlightIssues: true,
    shellKind: "default",
    shellPath: "",
    shellArgs: "",
    fetchDialogs: true,
    pullDialogs: true,
    pushDialogs: true,
    terminalClis: [],
    terminalCliFound: null,
    agentDesktops: [],
    agentDesktopFound: null,
    diffToolName: "",
    diffToolPath: "",
    diffToolArgs: "",
    mergeToolName: "",
    mergeToolPath: "",
    mergeToolArgs: "",
    diffTools: [],
    mergeTools: [],
    editorTools: [],
    ignoreSpace: false,
    verticalTabs: false,
    pinnedRefs: [],
    sourceDirectories: [],
    groupNames: [],
    showWhitespace: false,
    fileLayout: "",
    fakeIgnore: true,
    tabLabels: [],
    tabColors: [],
    accounts: [],
    bitbucketToken: "",
    azureToken: "",
    azureOrg: "",
    oauthClientId: "",
    fetchAllRemotes: false,
    pushAllTags: false,
    checkoutAfterCreate: true,
    stashIncludeUntracked: false,
    diffWordWrap: false,
    diffContext: 3,
    statusInterval: 0,
    showWorktrees: true,
    showBranchStatusLabels: false,
    maxCommits: 500,
    rebaseUpdateRefs: false,
    applyStashDelete: false,
    pushTagOnCreate: false,
    workspaceShowTitle: false,
    scanDepth: 5,
    commitType: "feat",
    commitTypes: [],
    dismissedUpdate: "",
    silentInstall: true,
    featuresIntro: "seen",
    onboarding: "seen",
    recoveryNotice: "",
    showConflictPreview: false,
    excelMergeFocusMode: true,
    sizeWarningTotalMb: 10,
    sizeWarningFileMb: 5,
  };



  desktopApp = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;


  /** Browser scene page. The desktop app keeps using Tauri. */
  labPage = import.meta.env.DEV && typeof window !== "undefined" && !this.desktopApp && new URLSearchParams(window.location.search).has("scene");


  section = $state<"changes" | "history">("changes");


  selectedPath = $state<string | null>(this.desktopApp || this.labPage ? null : (sampleUnstaged[0]?.path ?? null));


  summary = $state("");


  commitType = $state<CommitType>("feat");


  description = $state("");


  amend = $state(false);


  signOff = $state(false);


  skipHooks = $state(false);


  repoSignOff = $state(false);


  selectedSide = $state<Side>("unstaged");


  mode = $state<Mode>(this.desktopApp || this.labPage ? "loading" : "sample");


  labSceneId = $state("");


  snapshot = $state.raw<StatusSnapshot | null>(null);


  loadError = $state<string | null>(null);


  actionErrorText = $state<string | null>(null);

  get actionError() {
    return this.actionErrorText;
  }

  set actionError(value: string | null) {
    this.actionErrorText = value;
    if (value) this.noteError(this.tr("chrome.errorTitle"), value);
  }


  /** The write a dirty work tree blocked, so the error banner can stash the changes and retry it. */
  stashRetry = $state<{ request: Record<string, unknown>; source: "user" | "background" } | null>(null);


  jobs = $state<Record<string, RepoJob>>({});

  backgroundJobs = $state<Record<string, RepoJob>>({});


  /** Repositories with an automatic fetch in flight. This does not count as busy. */
  backgroundFetch = new Set<string>();

  automaticFetchStates = new Map<string, AutomaticFetchState>();

  automaticFetchTimer: ReturnType<typeof setTimeout> | null = null;

  historyRefreshPending = $state(false);


  /** Set as soon as a tab is chosen, before that repository's status returns. */
  focusPath = $state<string | null>(null);
  openedFrom = "";


  openGen = 0;


  errorCopied = $state(false);


  diff = $state.raw<FileDiff | null>(null);


  diffError = $state<string | null>(null);


  diffToken = 0;

  /** Diffs the user agreed to load past the large-file cutoff, keyed by repo and side. */
  largeLoaded = new Set<string>();


  statusGen = 0;


  contextGen = 0;


  commitSearchGen = 0;


  commitSearchTimer = 0;


  commitQuerySearchGen = 0;


  commitQuerySearchTimer = 0;


  refreshing = false;


  refreshQueued: { scope: "status" | "full"; path: string } | null = null;


  /** A watcher event that arrived while a write was running. */
  watchQueued: "status" | "full" | null = null;
  watchRevision = 0;
  watchPaths: string[] | null = null;
  statusRevision = 0;
  statusObservedRevision = 0;
  contextRevision = $state(0);


  refs = $state<RefSnapshot | null>(null);

  submoduleRemote = $state.raw<{ repo: string; rows: SubmoduleRemoteRow[]; pending: boolean; error: string }>({
    repo: "", rows: [], pending: false, error: "",
  });
  submoduleRemoteRequest = 0;

  commitsLive = $state.raw<CommitRow[]>([]);

  /** The first history page has not arrived. An empty list is not "no commits" yet. */
  historyLoading = $state(false);


  progress = $state<InProgress | null>(null);


  selectedCommit = $state<string | null>(null);

  commitSelection = new CommitSelection();


  selectedCommitRow = $derived(this.mode === "live" && this.selectedCommit ? (this.commitsLive.find((row) => row.id === this.selectedCommit) ?? null) : null);


  commitFiles = $state.raw<StatusFile[]>([]);


  historyFile = $state<string | null>(null);


  historyDiff = $state.raw<FileDiff | null>(null);


  patchCache = $state.raw<Record<string, FileDiff>>({});
  /** Bumped when a patch is added in place, so readers do not copy the whole map. */
  patchVersion = $state(0);


  /** A cumulative view from one baseline commit to the working tree. */
  baseline = $state.raw<BaselineState | null>(null);

  baselineHistory = $state.raw<BaselineHistory | null>(null);

  /** Null means the cumulative diff; a commit or the uncommitted worktree selects one detail row. */
  baselineEntry = $state.raw<BaselineEntry | null>(null);

  /** File filters for the cumulative diff, remembered per repository. */
  baselineFilter = $state.raw<BaselineFilter>({ hideFakeignore: false, extensions: [] });

  baselineFilterOpen = $state(false);

  baselineTimer: ReturnType<typeof setTimeout> | null = null;

  baselineToken = 0;

  baselineHistoryToken = 0;

  /** Stable side descriptors so preview components do not refetch on every render. */
  patchSidesCache = new Map<string, PatchSides | null>();


  openPatches = $state.raw<string[]>([]);


  treeCollapsed = $state<string[]>([]);


  treePrepared = $state<string | null>(null);


  treeBinary = $state(false);
  treeTruncated = $state(false);


  blobTop = $state(0);


  patchGen = 0;


  historyFilter = $state("");


  historyTop = $state(0);


  commitNavTimer = 0;


  historyHeight = $state(0);


  blameLines = $state.raw<BlameLine[] | null>(null);

  blameGen = 0;


  settingsPath = $state("");

  uiFontStatus = $state<FontStatus>("system");
  codeFontStatus = $state<FontStatus>("system");
  fontDownloading = $state("");
  fontError = $state("");
  fontChoiceGeneration = 0;
  fontProgress = $state.raw<FontProgress | null>(null);

  beginFontProgress(id: string) {
    const requestId = traceOperation();
    let active = true;
    let reading: Promise<void> | null = null;
    this.fontProgress = { requestId, id, phase: "resolving", received: 0, total: 0, percent: null };
    const poll = (): Promise<void> => {
      if (!active) return Promise.resolve();
      if (reading) return reading;
      reading = invoke<FontProgress | null>("font_download_progress", { requestId }).then((next) => {
        const current = this.fontProgress;
        if (active && next && current?.requestId === requestId && (current.phase !== next.phase || current.received !== next.received || current.total !== next.total)) this.fontProgress = next;
      }).catch(() => { /* The download itself reports network errors. */ }).finally(() => { reading = null; });
      return reading;
    };
    const stopPolling = subscribeUpdate(poll, 250);
    return { requestId, finish: async (success: boolean) => {
      stopPolling();
      await poll();
      active = false;
      const current = this.fontProgress;
      if (current?.requestId === requestId) this.fontProgress = { ...current, phase: success ? "ready" : "error", percent: success ? 100 : current.percent, received: success && current.total > 0 ? current.total : current.received };
    } };
  }

  async importGoogleFont(name: string, kind: "ui" | "code") {
    if (this.fontDownloading) return;
    const generation = this.fontChoiceGeneration;
    const before = kind === "ui" ? this.settings.uiFont : this.settings.codeFont;
    this.fontDownloading = "google";
    this.fontError = "";
    const progress = this.beginFontProgress("google");
    let success = false;
    try {
      const result = await invoke<{ font: FontOption; dataUrl: string }>("download_google_font", { name, requestId: progress.requestId });
      await useDownloadedFont(result.font, result.dataUrl);
      success = true;
      if (generation === this.fontChoiceGeneration && before === (kind === "ui" ? this.settings.uiFont : this.settings.codeFont)) {
        if (kind === "ui") this.settings.uiFont = result.font.id;
        else this.settings.codeFont = result.font.id;
      }
    } catch (error) { this.fontError = this.message(error); }
    finally { await progress.finish(success); this.fontDownloading = ""; }
  }

  async downloadFont(kind: "ui" | "code") {
    const id = kind === "ui" ? this.settings.uiFont : this.settings.codeFont;
    if (!id || this.fontDownloading) return;
    this.fontDownloading = id;
    this.fontError = "";
    const progress = this.beginFontProgress(id);
    let success = false;
    try {
      const face = await loadFont(id, true, progress.requestId);
      success = !!face;
      const current = kind === "ui" ? this.settings.uiFont : this.settings.codeFont;
      if (face && current === id) {
        document.documentElement.style.setProperty(kind === "ui" ? "--font-user" : "--mono-user", `"AweGit ${id}",`);
        if (kind === "ui") this.uiFontStatus = "ready";
        else this.codeFontStatus = "ready";
      }
    } catch (error) {
      this.fontError = this.message(error);
    } finally { await progress.finish(success); this.fontDownloading = ""; }
  }


  forkImportNote = $state("");
  settingsBackupNote = $state("");
  exportingSettings = $state(false);


  settings = $state<Settings>(
    !import.meta.env.DEV || this.desktopApp
      ? { ...this.defaultSettings }
      : {
          ...this.defaultSettings,
          cloneDirectory: "D:\\work",
          sourceDirectories: ["D:\\work", "D:\\personal"],
          groupNames: ["D:\\work" + "\t" + "工作", "D:\\personal" + "\t" + "个人"],
        },
  );


  appliedTheme = $state<Appearance>("apple");


  repos = $state<string[]>([]);


  repoPickerOpen = $state(false);


  repoPickerRecentOpen = $state(true);


  repoPickerReposOpen = $state(true);


  repoPickerExpanded = $state<string[]>([]);


  repoPickerButton = $state<HTMLButtonElement | null>(null);


  repoPickerPos = $state({ x: 12, y: 72, maxHeight: 560 });


  scannedRepos = $state<string[]>([]);


  repoScanTruncated = $state(false);


  repoScanning = $state(false);


  gitRuntime = $state<GitRuntime | null>(null);


  repoScanToken = 0;


  commandLog = $state<CommandEntry[]>([]);


  commandLogOpen = $state(false);


  commandFilter = $state<CommandFilter>("all");


  errorLog = $state<StoredError[]>(initialErrors);


  errorSeq = initialErrors.reduce((max, item) => Math.max(max, item.id), 0);


  unseenErrors = $state(0);


  recentErrors = $derived.by(() => {
    const cutoff = Date.now() - this.errorDays() * 86_400_000;
    return this.errorLog.filter((item) => item.at >= cutoff);
  });


  commandPick = $state(0);


  commandButton = $state<HTMLButtonElement | null>(null);


  commandPos = $state({ x: 12, y: 80, width: 860, maxHeight: 460 });


  commandSeq = 0;


  private activeDialog = $state<Dialog>(null);

  get dialog() {
    return this.activeDialog;
  }

  set dialog(value: Dialog) {
    if (untrack(() => this.activeDialog) === value) return;
    this.activeDialog = value;
    // A closed read must stay obsolete even when another command reuses its dialog type.
    this.dialogLoadGen++;
    this.dialogLoading = null;
  }


  prefsSave = 0;
  prefsBaseline: Settings | null = null;


  draft = $state("");


  draftExtra = $state("");


  resetMode = $state<"soft" | "mixed" | "hard">("soft");


  /** The remote dialog edits an existing remote's URL instead of adding one. */
  remoteEdit = $state(false);
  refspecsBefore = $state.raw<import("./types").RemoteRefspecs | null>(null);
  patchFile = $state("");
  patchCommit = $state(false);
  pushRefsKind = $state<import("./types").PushRefsKind>("branches");
  pushRefsSelected = $state.raw(new Set<string>());
  pushRefsQuery = $state("");
  pushRefsUpstream = $state(false);
  repoInfoPath = $state("");


  mergeInto = $state("");


  aiMerge = $state<AiMergeState | null>(null);


  mergeSummary = $state("");


  mergeBody = $state("");


  mergeAutoSummary = $state("");


  mergeFiles = $state<{ status: string; path: string; previousPath?: string | null }[]>([]);


  mergeState = $state<MergeState | null>(null);


  /** True when the conflict dialog explains an autostash that could not return cleanly. */
  mergeConflictRestore = $state(false);


  /** Commit being replayed while a rebase is paused, shown in the continue dialog. */
  continueDetail = $state<{ author: string; summary: string } | null>(null);


  /** The continue dialog hides its message field until the user asks to edit it. */
  editContinue = $state(false);


  mergeProgressAutoSummary = $state("");


  /** Fetch, pull, and push dialog options. */
  syncAll = $state(false);


  syncTags = $state(false);


  syncRebase = $state(false);


  syncForce = $state(false);


  pushBranch = $state("");


  pushTo = $state("");
  pushCustom = $state<string | null>(null);


  cloneRoot = $state("");


  cloneFolder = $state("");


  cloneNameManual = $state(false);


  cloneIntent = $state<"clone" | "init">("clone");

  cloneFromClipboard = $state(false);
  cloneLargeRepo = $state(false);

  clipboardCloneUrls = new Set<string>();


  cloneJob = $state<{ name: string; destination: string; workspace: string } | null>(null);


  cloneDone = $state<string | null>(null);


  cloneCancel = false;


  cloneTargetPath = $derived(cloneTarget(this.cloneRoot, this.cloneFolder, this.draft));


  draftUser = $state("");


  draftSecret = $state("");


  launch = $state("");


  launchOpen = $state(false);


  launchIndex = $state(0);


  launchMode = $state<"commands" | "files">("commands");


  launchFiles = $state<string[]>([]);


  standalone = $state<"" | "history" | "blob" | "merge" | "commits" | "commit" | "baseline">(standaloneView());


  blobFile = $state("");


  blobRev = $state("");


  blobText = $state("");


  blobLoaded = $state(false);


  blobGen = 0;
  blobTruncated = $state(false);


  blobError = $state("");


  blobBinary = $state(false);


  blobPreview = $state<FilePreview | null>(null);


  launchList = $state<HTMLElement | null>(null);


  allBranches = $state(false);


  /** A located reference; explicit branch selections take precedence. */
  graphSolo = $state<string | null>(null);

  graphBranches = $state<string[]>([]);

  worktreeDialog = $state.raw<WorktreeDialogState>({ kind: "add" });
  worktreeHistory = $state.raw<WorktreeHistory | null>(null);
  worktreeHistoryRow = $derived(this.refs?.worktrees.find((row) => this.jobKey(row.path) === this.jobKey(this.worktreeHistory?.path)));
  worktreeHeads = $derived.by(() => {
    const byCommit = new Map<string, NonNullable<ShellState["refs"]>["worktrees"]>();
    for (const row of this.refs?.worktrees ?? []) {
      if (!row.head || (row.main && (this.refs?.worktrees.length ?? 0) < 2)) continue;
      const rows = byCommit.get(row.head);
      if (rows) rows.push(row);
      else byCommit.set(row.head, [row]);
    }
    return byCommit;
  });

  worktreePathsByBranch = $derived.by(() => {
    const byBranch = new Map<string, string[]>();
    for (const row of this.refs?.worktrees ?? []) {
      if (!row.branch) continue;
      const paths = byBranch.get(row.branch);
      if (paths) paths.push(row.path);
      else byBranch.set(row.branch, [row.path]);
    }
    return byBranch;
  });

  branchFilterSet = $derived(new Set(this.allBranches ? [] : this.graphBranches.length ? this.graphBranches : this.graphSolo ? [this.graphSolo] : []));

  storedHistoryFilter = "";

  historyFilterKey(path: string) {
    return `awegit.history-filter.${this.jobKey(path)}`;
  }

  restoreHistoryFilter(path: string) {
    let allBranches = false;
    let branches: string[] = [];
    let collapseAllMerges = false;
    try {
      const raw = localStorage.getItem(this.historyFilterKey(path));
      const saved = raw ? JSON.parse(raw) : null;
      collapseAllMerges = saved?.collapseAllMerges === true;
      if (saved && typeof saved.allBranches === "boolean" && Array.isArray(saved.branches)
        && saved.branches.every((name: unknown) => typeof name === "string")) {
        allBranches = saved.allBranches;
        if (!allBranches) branches = [...new Set<string>(saved.branches.filter((name: string) => name.length > 0))];
      }
    } catch { /* Missing or damaged view state keeps the default history scope. */ }
    this.allBranches = allBranches;
    this.graphBranches = branches;
    this.graphSolo = null;
    if (this.mergeCollapse.all !== collapseAllMerges) {
      this.mergeCollapse = collapseAllMerges ? { all: true, toggled: new Set() } : expandedHistory;
    }
  }

  rememberHistoryFilter() {
    const path = this.repoPath();
    if (!path || this.mode !== "live") return;
    const key = this.historyFilterKey(path);
    const branches = this.allBranches ? [] : this.graphBranches.length ? this.graphBranches : this.graphSolo ? [this.graphSolo] : [];
    const value = JSON.stringify({ allBranches: this.allBranches, branches, collapseAllMerges: this.mergeCollapse.all });
    const stored = `${key}\n${value}`;
    if (stored === this.storedHistoryFilter) return;
    try {
      localStorage.setItem(key, value);
      this.storedHistoryFilter = stored;
    } catch { /* Storage availability must not prevent changing the filter. */ }
  }


  commitQuery = $state("");


  /** Commit ids whose full message matched the history find query. */
  commitQueryMessageHits = $state<string[]>([]);

  commitQueryMessageHitSet = $derived(new Set(this.commitQueryMessageHits));

  /** Index into `commitMatchIndexes`, not into the history list. */
  commitMatchCursor = $state(0);


  drops = $state<string[]>([]);


  fileTop = $state(0);


  /** Combined staged+unstaged list scrolls as one virtual list. */
  combinedTop = $state(0);


  combinedHeight = $state(0);


  /** Commit-detail file list: scroll offset and measured patch heights. */
  commitScrollTop = $state(0);


  commitViewport = $state(0);


  commitListTop = $state(0);


  patchHeights = $state.raw<Record<string, number>>({});


  sideTop = $state(0);


  stagedTop = $state(0);


  patchView = $state<Record<string, { start: number; end: number }>>({});


  patchSplits = new Map<string, { lines: DiffLine[]; rows: SplitRow[]; columns: { left: number; right: number }; whitespace: boolean; marks: boolean }>();


  /** The graph owns plain rows so pagination can append without copying or proxying them. */
  private historyGraphCache: { items: CommitRow[]; collapse: MergeCollapse; sparse: boolean; graph: CommitGraph } | null = null;


  graphVersion = $state(0);


  /** Older history pages are still waiting even though the first page painted. */
  historyFillPending = false;


  commitNeedles: { rows: CommitRow[]; text: string[] } | null = null;


  diffTop = $state(0);


  diffHeight = $state(0);


  blameTop = $state(0);


  preview = $state<FilePreview | null>(null);


  updateNotice = $state<UpdateNotice | null>(null);

  pendingUpdate: UpdateNotice | null = null;

  updateBusy = $state(false);

  updatePhase = $state<"idle" | "checking" | "current" | "available" | "downloading" | "verifying" | "ready" | "cancelled" | "error">("idle");

  updateMessage = $state("");

  updatePercent = $state<number | null>(null);

  updateReceived = $state(0);

  updateTotal = $state(0);

  updateSpeed = $state<number | null>(null);

  updateCancelling = $state(false);

  updateCheckedAt = $state(0);
  private updateCheckGen = 0;
  private updateCheckTimer: ReturnType<typeof setTimeout> | null = null;
  private updateCheckDay = "";
  private updateCheckInFlight = false;

  updateReleaseUrl = $state("");

  updateSpeedAt = 0;

  updateSpeedBytes = 0;

  updateCancelRequested = false;

  appVersion = $state("2.1.7");

  appInfo = $state<AppInfo | null>(null);

  appBuildUtc() {
    return (this.appInfo?.build ?? "")
      .replace(/^AweGit-Build:/, "")
      .replace("T", " ")
      .replace(/Z$/, "");
  }

  appBuildLocal() {
    const stamp = (this.appInfo?.build ?? "").replace(/^AweGit-Build:/, "");
    const date = new Date(stamp);
    if (Number.isNaN(date.getTime())) return "";
    const pad = (value: number) => String(value).padStart(2, "0");
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
  }

  appBuildZone() {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "";
  }


  passphrase = $state("");


  passUser = $state("");


  launchEl = $state<HTMLInputElement | null>(null);


  historyEl = $state<HTMLElement | null>(null);


  selectedIndex = $state(0);


  sideQuery = $state("");


  sideView = $state<"refs" | "search">("refs");


  commitSearch = $state("");


  commitSearchField = $state<"message" | "author" | "path" | "diff">("message");


  commitSearchScope = $state<"repository" | "branch">("repository");


  commitSearchOpen = $state(false);


  commitSearchEl = $state<HTMLInputElement | null>(null);


  sideFilter = $state<HTMLInputElement | null>(null);


  fileQuery = $state("");


  detailQuery = $state("");


  recentQuery = $state("");


  searchOpen = $state({ recent: false, side: false, commit: false, file: false, detail: false });


  historyDiffTop = $state(0);


  picked = $state<string[]>([]);


  keyTarget: "unstaged" | "staged" | "combined" | "diff" | "blob" | "detail" | "commits" = "unstaged";


  textWhere = $state<null | "changes" | "blob" | "detail">(null);


  textFile = $state<string | null>(null);


  textSide = $state<"left" | "right" | "all">("all");


  selectRoot: HTMLElement | null = null;


  heldText: string | null = null;


  checkoutNewBranch = $state(true);


  pendingCheckout = $state("");


  mergeCollapse = $state.raw<MergeCollapse>(expandedHistory);


  contentHits = $state<{ id: string; shortId: string; summary: string }[] | null>(null);

  contentSearchGen = 0;


  activityLines = $state<string[]>([]);


  staleNames = $state<string[]>([]);


  stalePicked = $state<string[]>([]);

  dialogLoading = $state<Dialog>(null);

  dialogLoadGen = 0;


  compareWith = $state("");


  pendingCommand = $state<CommandRecord | null>(null);


  commandPrompt = $state("");


  hostForge = $state("github");


  editingAccount = $state("");


  commandShared = $state(true);


  sessionLog = $state<string[]>([]);


  fieldValues = $state<Record<string, string>>({});


  includeUntracked = $state(false);


  /** All paths shown in the stash dialog. */
  stashFiles = $state.raw<string[]>([]);

  /** Paths currently selected in the stash dialog. */
  stashSelectedFiles = $state.raw<string[]>([]);


  flowKind = $state("feature");


  privateRepo = $state(false);


  mergeResult = $state("");


  mergeDocument = $state.raw<MergeDocument | null>(null);


  textMerge = $state(false);

  mergeKind = $state<"text" | "file" | "excel">("text");

  /** Text merge above the auto-load limit waits for the user to ask for it. */
  mergeLarge = $state(false);
  /** Excel merge waits for a second confirmation before reading large workbooks. */
  mergeExcelNeedsConfirm = $state(false);
  mergeExcelLoadApproved = $state(false);


  mergeFile = $state("");
  mergeVersion = $state("");
  mergeDraftSaved = $state(false);
  /** Files resolved during the current workbench session, including lab sessions where Git is not mutated. */
  mergeResolvedFiles = $state<string[]>([]);
  /** Metadata loaded lazily for the file navigator. */
  mergeFileMeta = $state<Record<string, {
    binary?: boolean;
    conflictKind?: ConflictView["kind"];
    oursBytes?: number;
    theirsBytes?: number;
  }>>({});
  mergeDirty = $state(false);
  mergeEdited = $state(false);
  mergeEditing = $state(false);
  mergeManualReady = $state(false);
  mergeError = $state("");
  mergeLoading = $state(false);
  mergeApplying = $state(false);
  mergeGeneration = 0;
  commitMergeEdit?: () => void;


  mergeLeft = $state("");


  mergeRight = $state("");


  closedTabs = $state<string[]>([]);


  facts = $state<RepoFacts | null>(null);


  factsPath = "";


  showIgnored = $state(false);


  conflictsOnly = $state(false);


  hunkAt = $state(0);


  diffAnchor = 0;


  diffSelected = $state<number[]>([]);


  diffEl = $state<HTMLElement | null>(null);


  diffPicked = $derived(new Set(this.diffSelected));


  menu = $state<{ x: number; y: number; items: MenuItems; anchorTop?: number; anchorLeft?: number } | null>(null);


  submenu = $state<{ x: number; y: number; items: MenuItem[]; anchorTop?: number; anchorLeft?: number } | null>(null);


  menuOpener: HTMLElement | null = null;


  // File arrays are immutable snapshots. Editable revert options own their reactive state.
  confirmAsk = $state.raw<ConfirmAsk | null>(null);


  imageMode = $state<"side" | "swipe" | "onion" | "pixel">("side");


  imagePos = $state(50);


  imageOld = $state<string | null>(null);


  imageNew = $state<string | null>(null);


  pixelUrl = $state("");

  pixelStatus = $state<"idle" | "working" | "too-large" | "error">("idle");


  reflogOn = $state(false);


  treeOn = $state(false);


  reflogRows = $state<{ id: string; shortId: string; selector: string; summary: string }[]>([]);


  treePaths = $state.raw<string[]>([]);


  treeText = $state("");


  notices = $state<{ id: string; title: string; url: string; unread: boolean }[]>([]);


  pulls = $state<{ title: string; author: string; branch: string; url: string }[]>([]);


  forgeOpen = $state<"notes" | "pulls" | null>(null);


  repoStats = $state<{ branch: string; ahead: number; behind: number; commits: number; branches: number; lastSummary: string } | null>(null);


  rebaseConflictFiles = $state<string[]>([]);
  rebaseConflictKnown = $state(false);


  updateRefs = $state(false);


  lfsAvailable = $state(false);


  prefTab = $state<PrefTab>("general");


  prefSliderDragging = $state(false);


  prefPage = $state<HTMLElement | null>(null);



  async selectPrefTab(tab: PrefTab) {
    return selectPrefTab(this, tab);
  }


  commitDetail = $state<CommitDetail | null>(null);


  collapsedDirs = $state<string[]>([]);


  collapsedSide = $state<string[]>(["tags", "stashes", "submodules"]);


  sideSelected = $state<string | null>(null);


  commitCollapsed = $state<string[]>([]);



  aiModels = $state<string[]>([]);


  aiEndpointNote = $state("");


  aiEndpointBusy = $state<"" | "test" | "models">("");


  dragStep = $state<number | null>(null);


  rebasePicked = $state<string[]>([]);


  recentStats = $state<Record<string, { branch: string; ahead: number; behind: number; lastSummary: string }>>({});
  recentAsked = new Set<string>();


  commandOutput = $state("");


  conflict = $state<ConflictSides | null>(null);


  conflictPreview = $state<ConflictSides | null>(null);


  conflictView = $state<ConflictView | null>(null);


  logLimit = $state(500);


  rebaseSteps = $state<{ verb: string; rev: string; summary: string; message: string }[]>([]);


  comparePair = $state<[string, string] | null>(null);


  drafts = new Map<string, { summary: string; description: string; commitType?: CommitType }>();



  LAYOUT_KEY = "awegit.layout.settings";


  getStoredLayout(): {
    sidebarWidth?: number;
    sidebarCollapsed?: boolean;
    changesWidth?: number;
    unstagedHeight?: number;
    composerHeight?: number;
    historyDetailHeight?: number;
    detailTreeWidth?: number;
    historyTab?: "commit" | "changes" | "tree";
  } {
    try {
      const raw = typeof localStorage !== "undefined" ? localStorage.getItem(this.LAYOUT_KEY) : null;
      if (raw) return JSON.parse(raw);
    } catch {}
    return {};
  }



  saveLayoutState(partial: Record<string, unknown>) {
    try {
      const cur = this.getStoredLayout();
      localStorage.setItem(this.LAYOUT_KEY, JSON.stringify({ ...cur, ...partial }));
    } catch {}
  }



  initialLayout = this.getStoredLayout();


  sidebarWidth = $state<number>(this.initialLayout.sidebarWidth ?? 240);


  sidebarCollapsed = $state<boolean>(this.initialLayout.sidebarCollapsed ?? false);


  changesWidth = $state<number>(this.initialLayout.changesWidth ?? 300);


  unstagedHeight = $state<number>(this.initialLayout.unstagedHeight ?? 280);


  composerHeight = $state<number>(this.initialLayout.composerHeight ?? 170);


  historyDetailHeight = $state<number>(this.initialLayout.historyDetailHeight ?? 280);


  detailTreeWidth = $state<number>(this.initialLayout.detailTreeWidth ?? 280);


  historyTab = $state<"commit" | "changes" | "tree">(
    this.initialLayout.historyTab === "changes" || this.initialLayout.historyTab === "tree"
      ? this.initialLayout.historyTab
      : "commit",
  );


  /** The region currently taking the whole body, or null for the normal split. */
  maximizedPane = $state<PaneId | null>(null);


  /** The commit pane open in its own window, or null when both are docked. */
  detachedPane = $state<DetachedPaneId | null>(null);


  /** Last pane and repository sent to the detached window, so a repo switch navigates it once. */
  private lastDetachedSync = "";


  /** True while a selection from another window is being applied, which must not echo back. */
  private remoteCommitFocus = false;


  /** The region the pointer or keyboard last touched; Ctrl+M maximizes it. */
  activePane: PaneId = "history";


  markActivePane(pane: PaneId) {
    this.activePane = pane;
  }


  toggleMaximizedPane(pane?: PaneId) {
    // The shortcut only knows the three history panes and the shared sidebar;
    // in the changes view only the sidebar has a maximize control.
    if (!pane && this.section !== "history" && this.activePane !== "sidebar") return;
    const target = pane ?? this.activePane;
    if (this.maximizedPane === target) {
      this.maximizedPane = null;
      return;
    }
    if (target === "sidebar") this.sidebarCollapsed = false;
    this.dockDetachedPane();
    this.maximizedPane = target;
  }


  /** Open a pane in its own window, or dock the window that is already open. */
  async toggleDetachedPane(pane?: DetachedPaneId) {
    if (this.standalone === "commits" || this.standalone === "commit" || this.standalone === "baseline") {
      await this.closeStandaloneWindow();
      return;
    }
    if (this.section !== "history") return;
    if (this.detachedPane) {
      if (!pane || pane === this.detachedPane) {
        this.dockDetachedPane();
        return;
      }
      this.dockDetachedPane();
    }
    const target = pane ?? (this.activePane === "history" || this.activePane === "detail" ? this.activePane : null);
    if (!target) return;
    const repo = this.repoPath();
    if (!repo) return;
    this.maximizedPane = null;
    this.detachedPane = target;
    this.lastDetachedSync = `${target}\0${repo}`;
    try {
      await invoke("open_window", { view: target === "history" ? "commits" : "commit", repo, file: target === "history" ? this.historyFilter : "", rev: this.selectedCommit ?? "", base: this.baseline?.id ?? "" });
    } catch (error) {
      this.detachedPane = null;
      this.lastDetachedSync = "";
      this.actionError = this.message(error);
    }
  }


  /** The detached window closes on the dock event; this side only restores the split. */
  dockDetachedPane() {
    const pane = this.detachedPane;
    if (!pane) return;
    this.detachedPane = null;
    this.lastDetachedSync = "";
    if (this.inApp()) {
      void emit("awegit-pane-dock", { pane, repo: this.repoPath() }).catch(() => {});
    }
  }


  /** A repo switch while a pane is detached moves that window to the new repository. */
  syncDetachedWindow() {
    void (async () => {
      const pane = this.detachedPane;
      const repo = this.repoPath();
      if (!pane || !repo || !this.inApp()) return;
      const key = `${pane}\0${repo}`;
      if (this.lastDetachedSync === key) return;
      this.lastDetachedSync = key;
      try {
        await invoke("open_window", { view: pane === "history" ? "commits" : "commit", repo, file: pane === "history" ? this.historyFilter : "", rev: this.selectedCommit ?? "", focus: false, base: this.baseline?.id ?? "" });
      } catch (error) {
        this.lastDetachedSync = "";
        this.actionError = this.message(error);
      }
    })();
  }


  /** Close the window this shell runs in, telling the main window to dock the pane. */
  async closeStandaloneWindow() {
    if (!this.inApp()) return;
    const pane: DetachedPaneId | null = this.standalone === "commits" ? "history" : this.standalone === "commit" ? "detail" : null;
    if (pane) await emit("awegit-pane-docked", { pane }).catch(() => {});
    await getCurrentWindow().destroy().catch(() => {});
  }


  /** Tell the other window which commit is selected, so the list and detail stay together. */
  emitCommitFocus(id: string) {
    if (!this.inApp() || this.remoteCommitFocus || !id) return;
    if (!this.detachedPane && this.standalone !== "commits" && this.standalone !== "commit") return;
    void emit("awegit-commit-focus", { repo: this.repoPath(), id }).catch(() => {});
  }


  /** Apply a selection made in the other window without loading the detail twice. */
  async applyCommitFocus(repo: string, id: string) {
    if (!id || this.baseline || this.standalone === "baseline" || (repo && !this.pathsMatch(repo, this.repoPath() ?? "")) || this.selectedCommit === id) return;
    if (!this.standalone && !this.detachedPane) return;
    if (this.standalone === "commits") {
      this.highlightCommit(id);
      return;
    }
    this.remoteCommitFocus = true;
    try {
      await this.selectCommit(id);
    } finally {
      this.remoteCommitFocus = false;
    }
  }


  /** The filters the detached commit list mirrors while the sidebar stays in this window. */
  historyScope(): HistoryScope {
    const worktree = this.worktreeHistory;
    return {
      repo: this.repoPath() ?? "",
      allBranches: this.allBranches,
      branches: [...this.graphBranches],
      solo: this.graphSolo ?? "",
      file: this.historyFilter,
      worktree: worktree ? { path: worktree.path, base: worktree.base, baseName: worktree.baseName } : null,
    };
  }


  /** Send the current list filters to the window that shows the commit list. */
  pushHistoryScope() {
    if (this.standalone || this.mode !== "live" || !this.repoPath()) return;
    broadcastHistoryScope(this.historyScope(), "main");
  }


  /** A filter cleared inside the list window also clears it in the sidebar window. */
  shareHistoryScope() {
    if (this.standalone !== "commits" || this.mode !== "live" || !this.repoPath()) return;
    broadcastHistoryScope(this.historyScope(), "list");
  }


  /** Ask the sidebar window for its filters after opening or regaining focus. */
  requestHistoryScope() {
    if (this.standalone !== "commits") return;
    const repo = this.repoPath();
    if (repo) sendHistoryScopeRequest(repo);
  }


  /** Clearing the file filter from either window reloads the branch-scoped list. */
  clearHistoryFileFilter() {
    this.historyFilter = "";
    this.shareHistoryScope();
    if (this.mode === "live") void this.loadContext(undefined, { history: true, flow: true }, { cancel: this.standalone !== "commits" });
  }


  /** A filter click in the main window reloads the list window with the same scope. */
  async applyHistoryScope(scope: HistoryScope) {
    const repo = this.repoPath() ?? "";
    if (!repo || (scope.repo && !this.pathsMatch(scope.repo, repo))) return;
    const branches = [...new Set(scope.branches.filter((name) => name.length > 0))];
    const worktree = scope.worktree;
    const current = this.worktreeHistory;
    const sameWorktree = !worktree === !current
      && (!worktree || (!!current && current.path === worktree.path && current.base === worktree.base && current.baseName === worktree.baseName));
    if (this.allBranches === scope.allBranches && this.same(this.graphBranches, branches)
      && (this.graphSolo ?? "") === scope.solo && this.historyFilter === scope.file && sameWorktree) return;
    this.allBranches = scope.allBranches;
    this.graphBranches = branches;
    this.graphSolo = scope.solo || null;
    this.historyFilter = scope.file;
    this.worktreeHistory = worktree ? { ...worktree } : null;
    if (this.mode !== "live") return;
    try {
      await this.loadContext(undefined, { history: true, flow: false }, { cancel: false });
    } catch (error) {
      this.actionError = this.message(error);
    }
  }


  /** Selecting inside the list-only window moves the highlight and nothing else. */
  highlightCommit(id: string) {
    this.comparePair = null;
    this.closeBaseline();
    this.commitSelection.select(id, this.selectedCommit, this.historyItems);
    this.selectedCommit = id;
    const rowAt = this.historyItems.findIndex((row) => row.id === id);
    if (rowAt >= 0) this.selectedIndex = rowAt;
    this.blameLines = null;
    this.resetCommitView();
  }


  resetLayout() {
    this.sidebarWidth = 240;
    this.sidebarCollapsed = false;
    this.changesWidth = 300;
    this.unstagedHeight = 280;
    this.composerHeight = 170;
    this.historyDetailHeight = 280;
    this.detailTreeWidth = 280;
    this.maximizedPane = null;
    this.dockDetachedPane();
    this.handleLayoutChange();
  }



  handleLayoutChange() {
    this.saveLayoutState({
      sidebarWidth: this.sidebarWidth,
      sidebarCollapsed: this.sidebarCollapsed,
      changesWidth: this.changesWidth,
      unstagedHeight: this.unstagedHeight,
      composerHeight: this.composerHeight,
      historyDetailHeight: this.historyDetailHeight,
      detailTreeWidth: this.detailTreeWidth,
    });
  }



  messageHigh = $derived(this.settings.messageHigh > 0 ? this.settings.messageHigh : 70);


  messageLow = $derived(this.settings.messageLow > 0 ? this.settings.messageLow : 50);


  summaryRoom = $derived(Math.max(1, 200 - this.commitType.length - 2));


  fullSummary = $derived(joinSubject(this.commitType, this.summary));


  summaryTooLong = $derived(this.fullSummary.length > this.messageHigh);


  summaryTone = $derived(this.fullSummary.length > this.messageHigh ? "over" : this.fullSummary.length >= this.messageLow && this.summary.trim().length > 0 ? "warn" : "");


  summaryFitsConvention = $derived(subjectFitsConvention(this.fullSummary));

  commitMessageError = $derived(this.commitSubjectError(this.fullSummary) || (!this.skipHooks && !this.summaryFitsConvention ? this.tr("chrome.commitConvention") : ""));

  commitSubjectError(value: string) {
    const subject = value.trim();
    if (!subject) return this.tr("chrome.commitSubjectRequired");
    if (subject.length > this.messageHigh) return this.tr("chrome.commitSubjectTooLong", {
      count: String(subject.length), limit: String(this.messageHigh), excess: String(subject.length - this.messageHigh),
    });
    return "";
  }


  descriptionIsGuide = $derived(isCommentary(this.description));


  sampleRow(file: FileChange): Row {
    return sampleRow(this, file);
  }


  selectedDiff = $derived(this.mode === "sample" && this.selectedPath ? (diffs[this.selectedPath] ?? []) : []);


  pendingStages = $state.raw<PendingStage[]>([]);
  stageStatusUnverified = $state(false);
  repoStagePending = $derived(this.pendingStages.some((stage) => stage.repo === this.jobKey(this.repoPath())));
  stageView = $derived(projectStages(this.snapshot, this.pendingStages));
  pendingStageActions = $derived(stageActions(this.pendingStages, this.snapshot?.path ?? ""));

  pendingStage(path: string) {
    return this.pendingStageActions.get(path.replaceAll("\\", "/"));
  }

  stagedFiles = $derived(this.stageView.staged);
  unstagedFiles = $derived(this.stageView.unstaged);

  staged = $derived<Row[]>(
    this.mode === "live" ? this.stagedFiles.map(this.toRow.bind(this)) : this.mode === "sample" ? sampleStaged.map(this.sampleRow.bind(this)) : [],
  );


  unstaged = $derived<Row[]>(this.mode === "live" ? this.unstagedFiles.map(this.toRow.bind(this)) : sampleUnstaged.map(this.sampleRow.bind(this)));


  /** Index sizes of the staged paths. Filled after a short delay so status stays fast. */
  stagedSizes = $state.raw<{ repo: string; key: string; bytes: Record<string, number> } | null>(null);
  stagedSizeFailed = $state(false);
  private stagedSizeGen = 0;
  private stagedSizeRead: Promise<void> | null = null;

  /** Staged content that the next commit will contain. Missing paths count as zero. */
  stagedSizeKey = $derived(
    this.staged
      .filter((row) => row.letter !== "D")
      .map((row) => commitSizePath(row.path))
      .join("\0"),
  );

  stagedSizeReport = $derived.by(() => {
    const rows = this.staged;
    if (rows.length === 0) return null;
    const entries: Array<{ path: string; bytes: number }> = [];
    if (this.mode === "sample") {
      for (const row of rows) {
        if (row.letter === "D") continue;
        entries.push({ path: row.path, bytes: sampleStagedSizes[row.path] ?? 0 });
      }
    } else {
      if (!this.stagedSizeKey) return { entries, totalBytes: 0 };
      const record = this.stagedSizes;
      if (!record || record.repo !== this.repoPath() || record.key !== this.stagedSizeKey) return null;
      for (const row of rows) {
        if (row.letter === "D") continue;
        entries.push({ path: row.path, bytes: record.bytes[commitSizePath(row.path)] ?? 0 });
      }
    }
    return { entries, totalBytes: entries.reduce((sum, entry) => sum + entry.bytes, 0) };
  });

  stagedSizeLimits = $derived({
    totalBytes: Math.max(0, Number(this.settings.sizeWarningTotalMb) || 0) * 1024 * 1024,
    fileBytes: Math.max(0, Number(this.settings.sizeWarningFileMb) || 0) * 1024 * 1024,
  });

  /** Null means the commit size is within the configured warning limits. */
  stagedSizeWarning = $derived.by(() => {
    const report = this.stagedSizeReport;
    if (!report) return null;
    const limits = this.stagedSizeLimits;
    const files = limits.fileBytes > 0 ? report.entries.filter((entry) => entry.bytes > limits.fileBytes) : [];
    const overTotal = limits.totalBytes > 0 && report.totalBytes > limits.totalBytes;
    return overTotal || files.length > 0 ? { report, limits, overTotal, files } : null;
  });


  branchLabel = $derived(
    this.mode === "sample" ? "main" : (this.snapshot?.branch ?? (this.mode === "loading" ? "…" : "HEAD")),
  );


  tabLabel = $derived(this.mode === "live" && this.snapshot ? this.folderName(this.snapshot.path) : "AweGit");


  changeCount = $derived(
    this.mode === "live" || this.mode === "sample" ? this.staged.length + this.unstaged.length : 0,
  );


  conflictCount = $derived.by(() => {
    let count = 0;
    for (const file of this.snapshot?.staged ?? []) if (file.kind === "conflict") count += 1;
    for (const file of this.snapshot?.unstaged ?? []) if (file.kind === "conflict") count += 1;
    return count;
  });

  /** Conflict files shown by the workbench. The list is cheap to derive and does not load file contents. */
  conflictFiles = $derived.by<MergeFileEntry[]>(() => {
    const entries = new Map<string, MergeFileEntry>();
    const resolved = new Set(this.mergeResolvedFiles);
    if (this.mode === "sample") {
      for (const path of Object.keys(sampleConflictViews)) {
        const meta = this.mergeFileMeta[path];
        entries.set(path, {
          path,
          kind: resolved.has(path) ? "resolved" : path === this.mergeFile && this.mergeDraftSaved ? "draft" : "conflict",
          binary: meta?.binary ?? sampleConflictViews[path]?.binary,
          conflictKind: meta?.conflictKind,
        });
      }
    } else {
      for (const file of [...(this.snapshot?.staged ?? []), ...(this.snapshot?.unstaged ?? [])]) {
        if (file.kind !== "conflict") continue;
        const current = entries.get(file.path);
        const meta = this.mergeFileMeta[file.path];
        const flowFile = this.mergeState?.files.find((item) => item.path === file.path);
        entries.set(file.path, {
          path: file.path,
          previousPath: file.previousPath ?? current?.previousPath ?? flowFile?.previousPath,
          kind: resolved.has(file.path) ? "resolved" : file.path === this.mergeFile && this.mergeDraftSaved ? "draft" : current?.kind ?? "conflict",
          binary: meta?.binary ?? current?.binary,
          conflictKind: meta?.conflictKind,
        });
      }
    }
    for (const path of this.mergeResolvedFiles) {
      if (!entries.has(path)) {
        const meta = this.mergeFileMeta[path];
        entries.set(path, { path, kind: "resolved", binary: meta?.binary, conflictKind: meta?.conflictKind });
      }
    }
    if (this.mergeFile && !entries.has(this.mergeFile)) {
      const meta = this.mergeFileMeta[this.mergeFile];
      entries.set(this.mergeFile, {
        path: this.mergeFile,
        kind: resolved.has(this.mergeFile) ? "resolved" : "draft",
        binary: meta?.binary,
        conflictKind: meta?.conflictKind,
      });
    }
    return [...entries.values()].sort((left, right) => {
      if (statusPathBefore(left.path, right.path)) return -1;
      if (statusPathBefore(right.path, left.path)) return 1;
      return 0;
    });
  });


  conflicted = $derived(this.conflictCount > 0);


  selectedConflict = $derived.by(() => {
    if (!this.selectedPath) return false;
    if (this.mode === "sample") return this.selectedSide === "unstaged" && !!sampleConflictViews[this.selectedPath];
    return (
      this.mode === "live" &&
      (this.selectedSide === "staged" ? this.snapshot?.staged : this.snapshot?.unstaged)?.some((file) => file.path === this.selectedPath && file.kind === "conflict") === true
    );
  });


  activeConflict = $derived<ConflictView | null>(
    this.mode === "sample" ? (this.selectedPath ? (sampleConflictViews[this.selectedPath] ?? null) : null) : this.conflictView,
  );


  jobKey(path: string | null | undefined) {
    return repositoryKey(path ?? "");
  }


  viewing(path: string | null | undefined) {
    const key = this.jobKey(path);
    if (!key) return false;
    if (!this.snapshot) return key === this.jobKey(this.focusPath);
    return key === this.jobKey(this.snapshot.path) || key === this.jobKey(this.openedFrom);
  }


  /** Counts writes for reconciliation; task dependencies preserve repeated clicks. */
  userWrites = $state(0);


  switching = $derived(!!this.focusPath && this.jobKey(this.focusPath) !== this.jobKey(this.snapshot?.path));


  meterPath = $derived(this.switching ? this.focusPath : (this.snapshot?.path ?? null));


  currentJob = $derived(this.meterPath ? this.jobs[this.jobKey(this.meterPath)] ?? this.backgroundJobs[this.jobKey(this.meterPath)] : undefined);


  busy = $derived(this.switching || (this.jobs[this.jobKey(this.snapshot?.path)]?.depth ?? 0) > 0);

  operationTasks = $state.raw<OperationTask[]>([]);
  refView = $derived(projectRefs(this.refs, this.operationTasks, this.repoPath() ?? "", this.contextRevision));
  writeBlocked = $derived(this.switching || this.mode !== "live");
  patchImportBlocked = $derived(this.writeBlocked || !!this.progress || this.conflicted);
  commitPending = $derived(this.operationTasks.some((task) => !taskDone(task) && task.action === "commit_changes" && this.jobKey(task.path) === this.jobKey(this.repoPath())));
  flowPending = $derived(this.writeBlocked || this.operationTasks.some((task) => !taskDone(task) && ["merge", "mergeWorktree", "rebase", "rebaseInteractive", "cherryPick", "revert", "abort", "continue", "skip", "bisect"].includes(task.action) && this.jobKey(task.path) === this.jobKey(this.repoPath())));
  aiPending = $derived(this.operationTasks.some((task) => !taskDone(task) && task.action === "suggest_commit_message"));

  pendingPaths = $derived.by(() => {
    const exact = new Set<string>();
    const targets = new Set<string>();
    let all = false;
    for (const task of this.operationTasks) {
      if (task.kind === "service" || taskDone(task) || this.jobKey(task.path) !== this.jobKey(this.repoPath())) continue;
      if (!areasFor(task.action).some((area) => area === "worktree" || area === "index")) continue;
      if (!task.targets.length || (task.targetCount ?? 0) > task.targets.length || ["checkout", "checkoutRemote", "pull", "pullRef", "merge", "mergeWorktree", "rebase", "rebaseInteractive", "cherryPick", "revert", "reset", "abort", "continue", "skip", "stash", "stashPop", "stashApply", "stashBranch", "gitFlowStart", "gitFlowFinish", "custom", "lfsPull"].includes(task.action)) all = true;
      for (const target of task.targets) {
        let parent = target.replaceAll("\\", "/");
        targets.add(parent);
        while (parent) { exact.add(parent); const slash = parent.lastIndexOf("/"); if (slash < 0) break; parent = parent.slice(0, slash); }
      }
    }
    return { exact, targets, all };
  });

  pendingReferences = $derived.by(() => {
    const names = new Set<string>();
    for (const task of this.operationTasks) {
      if (this.jobKey(task.path) !== this.jobKey(this.repoPath()) || !taskRefsPending(task, this.contextRevision)) continue;
      for (const name of [...task.targets, ...Object.values(task.preview ?? {})]) names.add(name);
    }
    return names;
  });

  pathPending(file: string) {
    if (this.pendingPaths.all) return true;
    if (this.pendingPaths.exact.has(file)) return true;
    while (file) { if (this.pendingPaths.targets.has(file)) return true; const slash = file.lastIndexOf("/"); if (slash < 0) break; file = file.slice(0, slash); }
    return false;
  }

  pendingReference(name: string) {
    return this.pendingReferences.has(name);
  }

  taskLabel(action: string) {
    const labels: Record<string, string> = {
      createBranch: "menu.createBranch", deleteBranch: "dialog.deleteBranch", renameBranch: "menu.rename", setUpstream: "chrome.repoSettings",
      pushRefs: "chrome.push", importPatch: "menu.importPatch", setRemoteRefspecs: "menu.editRefspecs",
      tag: "menu.createTag", deleteTag: "menu.delete", deleteRemoteTag: "menu.deleteRemoteTag", deleteRemoteBranch: "menu.deleteRemote",
      addRemote: "chrome.remotes", removeRemote: "menu.remove", setRemoteUrl: "chrome.remotes",
      stash: "chrome.stash", stashPaths: "chrome.stash", stashRename: "menu.renameStash", stashPatch: "menu.stashPatch",
      stageHunk: "menu.stageHunk", stageLine: "menu.stageLine", stageLines: "menu.stageLines", stagePaths: "menu.stage",
      discardHunk: "menu.discardHunk", discardLine: "menu.discardLine", discardLines: "menu.discardLines", discard: "chrome.discardSelected", discardPaths: "chrome.discardSelected", discardStaged: "chrome.discardSelected", discardUnstaged: "chrome.discardSelected",
      delete: "chrome.deleteSelected", deletePaths: "chrome.deleteSelected", restoreFile: "menu.restoreFile", reword: "dialog.rewordAction", bisect: "chrome.bisect",
      appendIgnore: "dialog.gitignore", writeGitignore: "dialog.gitignore", writeMailmap: "chrome.mailmap", applyPatch: "flow.applyPatch",
      abort: "chrome.abort", continue: "chrome.continueAction", skip: "chrome.skip", resolve: "flow.resolveFile", resolvePaths: "flow.resolvePaths",
      addWorktree: "worktree.add", removeWorktree: "worktree.remove", setWorktreeLock: "worktree.lock",
      moveWorktree: "worktree.move", repairWorktree: "worktree.repair", pruneWorktrees: "worktree.prune",
      submoduleAdd: "chrome.submodules", submoduleRemove: "chrome.submodules",
      submoduleInit: "chrome.submodules", submoduleSync: "chrome.submodules", submoduleUpdate: "chrome.submodules", submoduleUpdatePath: "chrome.submodules",
      gitFlowInit: "menu.initialize", gitFlowStart: "shortcuts.branch", gitFlowFinish: "flow.gitFlowFinish", lfsPull: "dialog.lfsPull", lfsPush: "dialog.lfsPush", lfsLock: "menu.lfsLock", lfsUnlock: "menu.lfsUnlock",
      setHidden: "chrome.repoSettings", setExpanded: "chrome.repoSettings", setSignOff: "chrome.repoSettings", custom: "chrome.activity",
      clone: "chrome.clone", init: "chrome.newRepo", commit: "chrome.commit", save_settings: "chrome.preferences",
      save_hidden_refs: "chrome.repoSettings", save_expanded_groups: "chrome.repoSettings", save_sign_off: "chrome.repoSettings", set_repo_author: "chrome.author", save_remote_account: "chrome.accounts", approve_credential: "chrome.accounts",
      remove_index_lock: "menu.delete", remove_stale_lock: "menu.delete", write_ssh_config: "chrome.sshConfig", read_ssh_config: "chrome.sshConfig",
      commit_changes: "chrome.commit", stage_path: "chrome.stagePending", stage_all: "chrome.stagePending",
      unstage_path: "chrome.unstagePending", unstage_all: "chrome.unstagePending",
      suggest_commit_message: "chrome.suggestGenerating", review_branch: "menu.review",
      browser_login: "dialog.accountsBrowserWait", test_account: "dialog.accountsTesting", sync_accounts: "dialog.accountsSync",
      scan_repositories: "chrome.reading", repository_inspection: "menu.repoInfo", launch_tool: "menu.externalDiff",
      check_for_update: "chrome.checkUpdate", download_update: "dialog.update", download_font: "dialog.fontDownloading",
    };
    if (labels[action]) return this.tr(labels[action]);
    if (["fetch", "pull", "pullRef", "push", "pushRef", "checkout", "checkoutRemote", "merge", "rebase", "rebaseInteractive", "cherryPick", "revert", "reset", "stashApply", "stashPop", "stashBranch", "stashDrop", "squash"].includes(action)) return this.tr(`flow.${action}`);
    return this.tr("chrome.working");
  }

  patchExpectation(file = this.selectedPath) {
    if (!file || file !== this.selectedPath || !this.diff?.version) return undefined;
    return { file, version: this.diff.version, staged: this.selectedSide === "staged",
      unified: this.settings.showEntireFile ? 100000 : (this.settings.diffContext ?? 3),
      ignoreSpace: this.settings.ignoreSpace, load: this.largeLoaded.has(`${this.repoPath()}\0${this.selectedSide}\0${file}`) };
  }

  bindMutation(request: Record<string, unknown>) {
    const path = this.repoPath(), expected = this.patchExpectation(String(request.file ?? ""));
    const branch = this.snapshot?.branch;
    const captured = structuredClone(request);
    return () => this.mutate(captured, "user", false, path, expected, branch);
  }


  /** Writes affect reconciliation without locking browsing or input. */
  writing = $derived(this.userWrites > 0);

  stageDisabled = $derived(this.writeBlocked || this.commitPending);


  syncDisabled(kind: "fetch" | "pull" | "push") {
    return this.writeBlocked || !this.snapshot
      || (kind !== "fetch" && (!!this.progress || this.conflicted));
  }


  repositoryTask(path: string | null | undefined) {
    if (!path) return undefined;
    const key = this.jobKey(path);
    const tasks = this.operationTasks.filter((task) => task.kind !== "service" && !taskDone(task) && this.jobKey(task.path) === key);
    return tasks.find((task) => task.state !== "queued") ?? tasks[0];
  }

  currentTask = $derived(this.repositoryTask(this.meterPath));

  busyLabel = $derived(this.currentJob?.label ?? (this.currentTask ? this.currentTask.label || this.taskLabel(this.currentTask.action) : ""));


  showingClone = $derived(
    !!this.cloneJob &&
      (this.cloneJob.workspace || "") === (this.settings.currentWorkspace || "") &&
      (this.currentJob?.depth ?? 0) === 0 && !this.currentTask,
  );


  workDepth = $derived.by(() => {
    if ((this.currentJob?.depth ?? 0) > 0) return this.currentJob?.depth ?? 0;
    if (this.currentTask) return 1;
    if (!this.showingClone || !this.cloneJob) return 0;
    const depth = this.jobs[this.jobKey(this.cloneJob.destination)]?.depth ?? 0;
    return depth > 0 ? depth : 1;
  });


  workTask = $derived.by(() => {
    return this.currentTask ?? (this.showingClone ? this.repositoryTask(this.cloneJob?.destination) : undefined);
  });

  workTransfer = $derived(this.workTask?.state === "running" ? this.workTask.transfer : null);

  workPercent = $derived.by(() => {
    if (this.workDepth <= 0) return null;
    if (this.workTransfer) return this.workTransfer.percent;
    if (this.workTask?.percent != null) return this.workTask.percent;
    if (this.workTask?.state === "queued") return 0;
    if ((this.currentJob?.depth ?? 0) > 0) return this.currentJob?.percent ?? 0;
    return this.jobs[this.jobKey(this.cloneJob?.destination)]?.percent ?? 0;
  });

  workPhaseLabel = $derived.by(() => {
    const task = this.workTask;
    if (!task) return "";
    if (task.state === "queued") return this.tr("chrome.taskQueued");
    if (task.state === "verifying") return this.tr("chrome.taskVerifying");
    if (task.state === "cancelling") return this.tr("chrome.taskCancelling");
    const transfer = this.workTransfer;
    if (transfer) {
      const detail = transfer.throughput || `${transfer.current}/${transfer.total}`;
      return `${this.tr(`flow.phase-${transfer.stage}`)} · ${detail}`;
    }
    return task.phase ? this.tr(`flow.phase-${task.phase}`) : "";
  });


  /** Live banners formerly in notice-stack, ordered by priority. */
  statusNotices = $derived.by((): StatusNotice[] => {
    const items: StatusNotice[] = [];
    const live = this.mode === "live";
    const route = this.mergeRouteLabel();
    if (live && this.conflictCount > 0) {
      const actions: StatusNoticeAction[] = [];
      if (this.progress && this.progress !== "merge") {
        actions.push({ id: "continue", label: this.tr("chrome.continueAction"), disabled: this.flowPending || this.conflicted });
        actions.push({ id: "skip", label: this.tr("chrome.skip"), disabled: this.flowPending });
      }
      actions.push({ id: "abort", label: this.tr("chrome.abort"), disabled: this.flowPending });
      const unmerged = this.conflictCount === 1 ? this.tr("chrome.unmergedOne") : this.tr("chrome.unmergedMany", { count: String(this.conflictCount) });
      items.push({
        id: "conflicts",
        priority: 0,
        tone: "conflict",
        title: route ? `${unmerged} · ${route}` : unmerged,
        detail: route || (this.progress ? this.tr("chrome.inProgress", { name: this.progressLabel(this.progress) }) : ""),
        dataLayer: "conflicts",
        floor: true,
        actions,
      });
    } else if (live && this.progress) {
      const progress = this.tr("chrome.inProgress", { name: this.progressLabel(this.progress) });
      items.push({
        id: "progress",
        priority: 1,
        tone: "progress",
        title: route ? `${progress} · ${route}` : progress,
        detail: route,
        dataLayer: "progress",
        floor: true,
        actions: [
          { id: "abort", label: this.tr("chrome.abort"), disabled: this.flowPending },
          { id: "continue", label: this.tr("chrome.continueAction"), disabled: this.flowPending || this.conflicted },
          { id: "skip", label: this.tr("chrome.skip"), disabled: this.flowPending || this.progress === "merge" },
        ],
      });
    }
    if (live && this.facts?.bisectActive) {
      items.push({
        id: "bisect",
        priority: 1,
        tone: "progress",
        title: this.tr("chrome.bisect"),
        detail: "",
        dataLayer: "bisect",
        floor: true,
        actions: [
          { id: "good", label: this.tr("chrome.good"), disabled: this.flowPending },
          { id: "bad", label: this.tr("chrome.bad"), disabled: this.flowPending },
          { id: "skip", label: this.tr("chrome.skip"), disabled: this.flowPending },
          { id: "abort", label: this.tr("chrome.abort"), disabled: this.flowPending },
        ],
      });
    }
    if (this.actionError) {
      const accessReport = fileAccessReport(this.actionError);
      const actions: StatusNoticeAction[] = [];
      if (this.stashRetry) actions.push({ id: "stash", label: this.tr("chrome.stashAndRetry"), disabled: this.writeBlocked });
      if (/index\.lock/i.test(this.actionError)) actions.push({ id: "removeLock", label: this.tr("chrome.removeIndexLock"), disabled: this.writeBlocked });
      actions.push({ id: "close", label: this.tr("chrome.close") });
      items.push({
        id: "error",
        priority: 3,
        tone: "error",
        title: accessReport ? this.tr("chrome.fileAccessError") : this.actionError,
        detail: accessReport ? this.actionError : "",
        dataLayer: "error",
        floor: true,
        actions,
      });
    }
    if (this.cloneDone) {
      items.push({
        id: "clone-done",
        priority: 4,
        tone: "info",
        title: this.tr("chrome.cloneReady", { name: this.folderName(this.cloneDone) }),
        detail: this.cloneDone,
        dataLayer: "clone-done",
        floor: false,
        actions: [{ id: "open", label: this.tr("chrome.open") }],
      });
    }
    if (this.updateNotice) {
      items.push({
        id: "update",
        priority: 4,
        tone: "info",
        title: this.tr("chrome.updateAvailable", { name: `AweGit ${this.updateNotice.appVersion}` }),
        detail: this.updateNotice.notes,
        dataLayer: "update",
        floor: false,
        actions: [{ id: "open", label: this.tr("chrome.updateOpenPanel") }],
      });
    }
    return items.sort((left, right) => left.priority - right.priority || left.id.localeCompare(right.id));
  });


  /** Highest-priority notice that may occupy the identity floor (P0–P3). Busy workDepth stays separate. */
  floorNotice = $derived(this.statusNotices.find((item) => item.floor) ?? null);


  identityTone = $derived.by((): StatusTone | null => {
    if (this.floorNotice) return this.floorNotice.tone;
    if (this.workDepth > 0) return "busy";
    return null;
  });


  floorNoticeAction(notice: StatusNotice): StatusNoticeAction | null {
    const prefer =
      notice.id === "conflicts" || notice.id === "bisect"
        ? "abort"
        : notice.id === "progress"
          ? "continue"
          : notice.id === "error"
            ? notice.actions.some((item) => item.id === "removeLock")
              ? "removeLock"
              : this.stashRetry
                ? "stash"
                : "close"
            : notice.actions[0]?.id;
    if (!prefer) return null;
    return notice.actions.find((item) => item.id === prefer) ?? notice.actions[0] ?? null;
  }


  commitBlockReason = $derived.by(() => {
    if (this.writeBlocked) return this.tr(this.switching ? "chrome.commitWait" : "chrome.commitNeedRepository");
    if (this.commitMessageError) return this.commitMessageError;
    if (this.commitPending) return this.tr("chrome.commitWait");
    if (this.repoStagePending || this.stageStatusUnverified) return this.tr("chrome.commitWaitForStage");
    if (this.conflicted) return this.tr("chrome.commitResolveConflicts");
    if (this.progress) return this.tr("chrome.finishFlowFirst");
    if (this.staged.length === 0 && !this.amend) return this.tr("chrome.commitNeedStaged");
    return "";
  });

  continueBlockReason = $derived.by(() => {
    if (this.writeBlocked) return this.tr(this.switching ? "chrome.commitWait" : "chrome.commitNeedRepository");
    if (this.flowPending || this.commitPending) return this.tr("chrome.commitWait");
    if (this.repoStagePending || this.stageStatusUnverified) return this.tr("chrome.commitWaitForStage");
    if (this.conflicted) return this.tr("chrome.commitResolveConflicts");
    return "";
  });

  composerBlockReason = $derived(this.progress ? this.continueBlockReason : this.commitBlockReason);

  composerValidationError = $state("");

  reportComposerBlock(reason: string) {
    this.composerValidationError = reason;
    this.actionError = reason;
  }

  clearComposerValidation() {
    if (this.composerValidationError && this.actionError === this.composerValidationError) this.actionError = null;
    this.composerValidationError = "";
  }

  canCommit = $derived(!this.commitBlockReason);


  effectiveUiScale = $derived(Math.max(this.settings.uiScale || 14, this.settings.seniorMode ? 18 : 0));


  effectiveDiffFontSize = $derived(Math.max(this.settings.diffFontSize || 13, this.settings.seniorMode ? 16 : 0));


  effectiveUiFontWeight = $derived(Math.max(this.settings.uiFontWeight || 400, this.settings.seniorMode ? 600 : 0));


  effectiveCodeFontWeight = $derived(Math.max(this.settings.codeFontWeight || 400, this.settings.seniorMode ? 500 : 0));


  rowCommit = $derived(boundedSetting(this.settings.commitRowHeight, 30, 20, 80));


  rowFile = $derived(boundedSetting(this.settings.changesRowHeight, 28, 20, 80));


  rowTree = $derived(this.rowHeight(this.settings.linesHeight === "spaced" ? 28 : 24, 1.8));


  rowSide = $derived(this.rowHeight(this.settings.linesHeight === "spaced" ? 32 : 28, 2));


  rowHeight(base: number, factor: number) {
    return Math.max(base, Math.ceil(this.effectiveUiScale * factor));
  }


  activeLocale = $derived(resolveLocale(this.settings.locale));


  tr(key: string, vars: Record<string, string> = {}) {
    return translate(this.activeLocale, key, vars);
  }


  sampleRows = $derived([
    { id: "stash@{0}", summary: "WIP before the palette", author: "", when: "", badges: ["stash"], parents: [commits[0]?.id ?? ""], files: [] as (typeof commits)[number]["files"], unpushed: true },
    ...commits,
  ]);


  sampleFold = $derived(foldHistory(this.sampleRows, this.mergeCollapse));


  sampleShown = $derived.by(() => {
    const open = this.sampleFold.rows;
    const query = this.sideView === "search" ? this.commitSearch.trim().toLowerCase() : "";
    if (!query) return open;
    const rows = this.commitSearchScope === "branch" ? open.filter((row) => row.badges.includes("main")) : open;
    return rows.filter((row) => {
      if (this.commitSearchField === "author") return row.author.toLowerCase().includes(query);
      if (this.commitSearchField === "path") return row.files.some((file) => file.path.toLowerCase().includes(query));
      if (this.commitSearchField === "diff") return false;
      return row.summary.toLowerCase().includes(query) || row.id.toLowerCase().startsWith(query);
    });
  });


  sampleShownGraph = $derived.by(() => {
    const items = this.sampleShown;
    const graph = new CommitGraph();
    graph.extend(items, items.length, graphParents(items, this.mergeCollapse, this.sideView === "search"));
    return graph;
  });


  sampleTree = $derived([...new Set(commits.flatMap((commit) => commit.files.map((file) => file.path)))]);


  detailFiltering = $derived(this.detailQuery.trim().length > 0);


  commitShown = $derived(this.detailFiltering ? this.commitFiles.filter((file) => this.matchesQuery(file.path, this.detailQuery)) : this.commitFiles);


  /** The cumulative diff narrows the search results by the picked file extensions. */
  baselineShown = $derived.by(() => {
    if (!this.baseline || this.baselineFilter.extensions.length === 0) return this.commitShown;
    const picked = new Set(this.baselineFilter.extensions);
    return this.commitShown.filter((file) => picked.has(fileExtension(file.path)));
  });


  baselineExtensions = $derived.by(() => {
    const seen = new Set<string>();
    for (const file of this.commitFiles) seen.add(fileExtension(file.path));
    for (const extension of this.baselineFilter.extensions) seen.add(extension);
    return [...seen].sort((left, right) => (left || "￿").localeCompare(right || "￿"));
  });


  baselineFiltering = $derived(this.baselineFilter.hideFakeignore || this.baselineFilter.extensions.length > 0);


  changeTree = $derived(this.asTree(this.baselineShown.map((file) => this.toRow(file)), this.detailFiltering || (!!this.baseline && this.baselineFilter.extensions.length > 0) ? [] : this.commitCollapsed));


  repoTree = $derived(this.asTree((this.mode === "live" ? this.treePaths : this.sampleTree).filter((path) => this.matchesQuery(path, this.detailQuery)).map((path) => ({ path, letter: "", tone: "modified" as const })), this.detailFiltering ? [] : this.treeCollapsed));


  selectedTreeFile = $derived.by(() => {
    const file = this.historyFile;
    const paths = this.mode === "live" ? this.treePaths : this.sampleTree;
    return file && paths.includes(file) ? file : null;
  });


  openPatchSet = $derived(new Set(this.openPatches));


  allPatchesOpen = $derived(this.commitShown.length > 0 && this.commitShown.every((file) => this.openPatchSet.has(file.path)));


  /** Measured height wins; the estimate only positions rows before they first mount. */
  commitPatchHeight(path: string) {
    this.patchVersion;
    const measured = this.patchHeights[path];
    if (measured) return measured;
    const cached = this.patchCache[path];
    if (!cached || cached.binary || cached.lines.length === 0) return 34;
    const stride = this.settings.diffStyle === "split" ? this.splitRowHeight : this.diffRowHeight;
    return Math.max(34, cached.lines.length * stride + (cached.truncated ? 22 : 2));
  }


  commitRows = $derived.by(() => {
    const open = this.openPatchSet;
    const rows: { key: string; kind: "file" | "patch"; path: string; file: StatusFile; top: number; height: number }[] = [];
    let top = 0;
    for (const file of this.commitShown) {
      rows.push({ key: `f:${file.path}`, kind: "file", path: file.path, file, top, height: 30 });
      top += 30;
      if (open.has(file.path)) {
        const height = this.commitPatchHeight(file.path);
        rows.push({ key: `p:${file.path}`, kind: "patch", path: file.path, file, top, height });
        top += height;
      }
    }
    return { rows, total: top };
  });


  commitWindow = $derived.by(() => {
    const { rows, total } = this.commitRows;
    if (rows.length <= 80) return { rows, topSpacer: 0, bottomSpacer: 0 };
    const offset = Math.max(0, this.commitScrollTop - this.commitListTop);
    const viewport = this.commitViewport || 600;
    const from = Math.max(0, offset - 200);
    const to = offset + viewport + 400;
    let low = 0;
    let high = rows.length;
    while (low < high) {
      const middle = (low + high) >>> 1;
      const row = rows[middle]!;
      if (row.top + row.height < from) low = middle + 1;
      else high = middle;
    }
    const start = Math.min(low, rows.length - 1);
    low = start;
    high = rows.length;
    while (low < high) {
      const middle = (low + high) >>> 1;
      if (rows[middle]!.top < to) low = middle + 1;
      else high = middle;
    }
    const end = Math.min(rows.length, Math.max(low, start + 1));
    const first = rows[start]!;
    const last = rows[end - 1]!;
    return {
      rows: rows.slice(start, end),
      topSpacer: first.top,
      bottomSpacer: Math.max(0, total - (last.top + last.height)),
    };
  });


  trackCommitScroll(node: HTMLElement) {
    let frame = 0;
    const read = () => {
      frame = 0;
      this.commitScrollTop = node.scrollTop;
      this.commitViewport = node.clientHeight;
    };
    const schedule = () => {
      if (frame) return;
      frame = requestAnimationFrame(read);
    };
    node.addEventListener("scroll", schedule, { passive: true });
    const resize = new ResizeObserver(schedule);
    resize.observe(node);
    read();
    return {
      destroy() {
        if (frame) cancelAnimationFrame(frame);
        node.removeEventListener("scroll", schedule);
        resize.disconnect();
      },
    };
  }


  trackCommitList(node: HTMLElement) {
    const scroller = node.closest(".detail-scroll");
    if (!(scroller instanceof HTMLElement)) return;
    const measure = () => {
      this.commitListTop = node.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
    };
    const resize = new ResizeObserver(measure);
    resize.observe(node);
    if (node.parentElement) {
      resize.observe(node.parentElement);
      // The commit card above the list grows when its body arrives; observe it too.
      for (const sibling of Array.from(node.parentElement.children)) {
        if (sibling !== node) resize.observe(sibling);
      }
    }
    resize.observe(scroller);
    measure();
    return {
      destroy() {
        resize.disconnect();
      },
    };
  }


  measureCommitPatch(node: HTMLElement, path: string) {
    let current = path;
    let last = 0;
    const measure = () => {
      const height = Math.ceil(node.getBoundingClientRect().height);
      if (height <= 0 || Math.abs(height - last) <= 1) return;
      last = height;
      this.patchHeights = { ...this.patchHeights, [current]: height };
    };
    const resize = new ResizeObserver(measure);
    resize.observe(node);
    measure();
    return {
      update(next: string) {
        current = next;
        last = 0;
        measure();
      },
      destroy() {
        resize.disconnect();
      },
    };
  }


  loadCommitPatch(node: HTMLElement, path: string) {
    let current = path;
    const load = (file: string) => {
      if (!this.patchCache[file]) this.requestPatch(file);
    };
    load(current);
    return {
      update(next: string) {
        if (next === current) return;
        current = next;
        load(current);
      },
    };
  }


  /** Patches loading for on-screen rows. Four at a time keeps a fast scroll from
   * spawning dozens of git processes. */
  private patchQueue: string[] = [];
  private patchLoading = new Set<string>();

  requestPatch(file: string) {
    if (this.patchCache[file] || this.patchLoading.has(`${this.patchGen}:${file}`) || this.patchQueue.includes(file)) return;
    this.patchQueue.push(file);
    this.pumpPatches();
  }

  private pumpPatches() {
    while (this.patchLoading.size < 4 && this.patchQueue.length > 0) {
      const file = this.patchQueue.shift();
      if (!file || this.patchCache[file]) continue;
      const key = `${this.patchGen}:${file}`;
      this.patchLoading.add(key);
      void this.ensurePatch(file).finally(() => {
        this.patchLoading.delete(key);
        this.pumpPatches();
      });
    }
  }

  clearPatchQueue() {
    this.patchQueue = [];
    // In-flight reads still occupy their slots until they settle. A reset only drops queued work.
  }


  blobLines = $derived.by(() => {
    const text = this.mode === "live" ? this.treeText : this.sampleBlob(this.historyFile ?? "");
    return text ? text.split("\n") : [];
  });


  blobWindow = $derived.by(() => {
    if (this.blobLines.length <= 400) return { start: 0, rows: this.blobLines };
    const start = Math.max(0, Math.floor(this.blobTop / 18) - 30);
    return { start, rows: this.blobLines.slice(start, start + 140) };
  });


  shownCommits = $derived(this.commitsLive);


  liveFold = $derived(foldHistory(this.commitsLive, this.mergeCollapse));


  historyItems = $derived.by(() => {
    const rows = this.liveFold.rows;
    const stashes = this.refs?.stashes ?? [];
    if (stashes.length === 0 || rows.length === 0) return rows;
    const byParent = new Map<string, CommitRow[]>();
    const idLength = rows[0].id.length;
    const resolvedParents = new Map<string, string>();
    for (const stash of stashes) {
      const sha = stash.parent;
      let parent: string | undefined;
      if (sha) {
        if (sha.length < idLength) {
          parent = resolvedParents.get(sha);
          if (parent === undefined) {
            parent = rows.find((row) => row.id.startsWith(sha))?.id;
            resolvedParents.set(sha, parent ?? "");
          }
          if (!parent) parent = undefined;
        } else {
          parent = sha;
        }
      }
      if (!parent) continue;
      const siblings = byParent.get(parent) ?? [];
      siblings.push({ id: stash.id || stash.name, shortId: stash.name, summary: stash.summary, author: "", when: "", parents: [parent], refs: ["stash"], lane: 0, at: 0, email: "", unpushed: true });
      byParent.set(parent, siblings);
    }
    const visible: CommitRow[] = [];
    for (const row of rows) {
      const siblings = byParent.get(row.id);
      if (siblings) for (const stash of siblings) visible.push(stash);
      visible.push(row);
    }
    return visible;
  });


  historyWindow = $derived(windowSlice(this.historyItems, this.historyTop, this.rowCommit, 80, this.windowRows(this.historyHeight, this.rowCommit)));


  historyStart = $derived(this.historyWindow.start);


  historyRows = $derived(this.historyWindow.rows);

  /** Match indexes for the rows on screen. The full list stays mounted; only this list changes while typing. */
  commitMatchIndexes = $derived.by(() => {
    const query = this.commitQuery;
    if (this.mode === "sample") return commitHitIndexes(this.sampleShown, query);
    const needle = query.trim().toLowerCase();
    if (!needle || needle.startsWith("s:") || needle.startsWith("g:")) return commitHitIndexes([], query);
    const rows = this.historyItems;
    let cached = this.commitNeedles;
    if (!cached || cached.rows !== rows) {
      cached = { rows, text: commitHaystacks(rows) };
      this.commitNeedles = cached;
    }
    return commitHitIndexes(rows, query, cached.text, this.commitQueryMessageHitSet);
  });

  commitMatchCurrent = $derived.by(() => {
    const hits = this.commitMatchIndexes;
    const total = hits.length;
    if (total === 0) return -1;
    const cursor = this.commitMatchCursor;
    const at = cursor < 0 || cursor >= total ? 0 : cursor;
    return hits[at] ?? -1;
  });


  shownUnstaged = $derived(this.filterStatusRows(this.unstaged));


  shownStaged = $derived(this.filterStatusRows(this.staged));

  filterStatusRows(files: Row[]) {
    const needle = this.fileQuery.trim().toLowerCase();
    const conflictsOnly = this.conflictsOnly;
    if (!needle && !conflictsOnly) return files;
    return files.filter((file) => (!conflictsOnly || file.letter === "C") && (!needle || file.path.toLowerCase().includes(needle)));
  }


  pickedUnstagedDirs = $derived(fullyPickedDirs(this.shownUnstaged, this.picked));


  pickedStagedDirs = $derived(fullyPickedDirs(this.shownStaged, this.picked));


  combinedRows = $derived.by(() => [
    ...this.shownStaged.map((file) => ({ key: `s:${file.path}`, file, side: "staged" as Side })),
    ...this.shownUnstaged.map((file) => ({ key: `u:${file.path}`, file, side: "unstaged" as Side })),
  ]);


  combinedWindow = $derived(windowSlice(this.combinedRows, this.combinedTop, this.rowFile, 80, this.windowRows(this.combinedHeight, this.rowFile)));


  fileLayout = $derived(this.settings.fileLayout || (this.settings.treeFiles ? "tree" : "list"));


  unstagedTree = $derived(this.fileLayout === "tree" ? this.asTree(this.shownUnstaged, this.collapsedDirs) : this.flatEntries(this.shownUnstaged));


  fileStride = $derived(this.rowFile);


  fileWindow = $derived(windowSlice(this.unstagedTree, this.fileTop, this.fileStride));


  stagedTree = $derived(this.fileLayout === "tree" ? this.asTree(this.shownStaged) : this.flatEntries(this.shownStaged));


  stagedWindow = $derived(windowSlice(this.stagedTree, this.stagedTop, this.fileStride));


  ignoredWindow = $derived(windowSlice(this.facts?.ignored ?? [], this.fileTop, this.fileStride));


  diffLines = $derived(this.diff?.lines ?? []);


  /** Wrapped diffs draw every line, so large ones stay plain text instead of highlighting each one. */
  heavyWrap = $derived.by(() => {
    if (!this.settings.diffWordWrap) return false;
    this.patchVersion;
    if (this.section === "changes") return this.diffLines.length > 300;
    if (this.openPatches.length > 500) return true;
    for (const file of this.openPatches) {
      const lines = this.patchCache[file]?.lines.length ?? (this.historyDiff?.path === file ? this.historyDiff.lines.length : 0);
      if (lines > 300) return true;
    }
    return false;
  });



  discardableEntries(indexes: number[]) {
    return discardableEntries(this, indexes);
  }



  discardableSelected = $derived(this.discardableEntries(this.diffSelected));


  shownDiffLines = $derived(numberedDiff(this.diffLines));


  historyGraphSparse = $derived(Boolean(this.historyFilter || this.worktreeHistory?.base || (this.sideView === "search" && this.commitSearch.trim())));


  liveGraph = $derived.by(() => {
    const items = this.historyItems;
    const collapse = this.mergeCollapse;
    const sparse = this.historyGraphSparse;
    const previous = this.historyGraphCache;
    const reuse = previous && previous.collapse === collapse && previous.sparse === sparse
      && (previous.items === items || (!sparse && sameGraphPrefix(previous.items, items, previous.graph.rows.length)));
    const graph = reuse ? previous.graph : new CommitGraph();
    const parents = graphParents(items, collapse, sparse);
    graph.extend(items, Math.min(GRAPH_INITIAL_ROWS, items.length), parents);
    this.historyGraphCache = { items, collapse, sparse, graph };
    return { items, graph, parents };
  });


  minimapMarks = $derived.by(() => {
    const lines = this.diff?.lines ?? [];
    const total = lines.length;
    if (total === 0) return [];
    const slots = Math.min(120, total);
    const marks: { index: number; kind: string; top: number }[] = [];
    for (let slot = 0; slot < slots; slot++) {
      const from = Math.floor((slot * total) / slots);
      const to = slot === slots - 1 ? total : Math.floor(((slot + 1) * total) / slots);
      for (let index = from; index < to; index++) {
        const line = lines[index];
        if (line && (line.kind === "add" || line.kind === "delete" || line.kind === "hunk")) {
          marks.push({ index, kind: line.kind, top: (index / total) * 100 });
          break;
        }
      }
    }
    return marks;
  });


  diffRowHeight = $derived(Math.max(18, Math.ceil(this.effectiveDiffFontSize * 1.45)));


  diffWindow = $derived(virtualLines(this.diffLines, this.diffTop, this.diffRowHeight, this.windowRows(this.diffHeight, this.diffRowHeight), this.settings.diffWordWrap));


  blameWindow = $derived(windowSlice(this.blameLines ?? [], this.blameTop, this.diffRowHeight, 80, this.windowRows(this.diffHeight, this.diffRowHeight)));


  historyDiffWindow = $derived(virtualLines(this.historyDiff?.lines ?? [], this.historyDiffTop, this.diffRowHeight, this.windowRows(this.historyDetailHeight, this.diffRowHeight), this.settings.diffWordWrap));


  splitRows = $derived(this.settings.diffStyle === "split" ? splitDiff(this.diffLines) : []);


  splitRowHeight = $derived(this.diffRowHeight);


  splitWindow = $derived(virtualSplit(this.splitRows, this.diffTop, this.splitRowHeight, this.diffHeight, this.settings.diffWordWrap));


  splitColumns = $derived(splitColumnsOf(this, this.splitRows));


  textColumns(text: string) {
    return textColumns(this, text);
  }


  cachedSplit(file: string, lines: DiffLine[]) {
    return cachedSplit(this, file, lines);
  }


  splitColumnsOf(rows: SplitRow[]) {
    return splitColumnsOf(this, rows);
  }


  trackPatch(node: HTMLElement, spec: { file: string; count: number; rowHeight: number }) {
    return trackPatch(this, node, spec);
  }


  sampleSplitOf(lines: string[]) {
    return sampleSplitOf(this, lines);
  }


  sampleSplit = $derived(this.sampleSplitOf(this.selectedDiff));


  splitPick = $state<"left" | "right">("left");


  pickSplitSide(event: MouseEvent) {
    return pickSplitSide(this, event);
  }


  /** `columns` is the widest line per side, for a virtual list that only renders some of its rows. */
  splitScroller(node: HTMLElement, columns?: { left: number; right: number }) {
    return splitScroller(this, node, columns);
  }


  filterNames = $derived.by(() => {
    if (this.historyFilter) return [this.historyFilter];
    if (this.allBranches) return [];
    if (this.graphBranches.length) return this.graphBranches;
    if (this.mode === "sample") return this.graphSolo ? [this.graphSolo] : ["main", "origin/main"];
    return this.exactRefs().map((name) => name.replace(/^refs\/(?:heads|remotes)\//, ""));
  });


  pinnedHere = $derived(
    new Set(
      this.settings.pinnedRefs
        .filter((item) => item.startsWith(`${this.snapshot?.path ?? ""}\t`))
        .map((item) => item.slice(item.indexOf("\t") + 1)),
    ),
  );


  visibleBranches = $derived.by(() => {
    const rows = (this.refView?.branches ?? []).filter((branch) => (branch.current || !this.refHidden(branch.name)) && this.matchesQuery(branch.name, this.sideQuery));
    const order = new Map(orderRefNames(rows.map((branch) => branch.name), this.pinnedHere).map((name, index) => [name, index]));
    return rows.slice().sort((a, b) => (order.get(a.name) ?? 0) - (order.get(b.name) ?? 0));
  });


  currentBranch = $derived(this.refs?.branches.find((branch) => branch.current) ?? null);


  localBranchNames = $derived(new Set((this.refs?.branches ?? []).map((branch) => branch.name)));


  remoteBranchNames = $derived.by(() => {
    const names = new Set<string>();
    for (const remote of this.refs?.remotes ?? []) for (const branch of remote.branches) names.add(branch);
    return names;
  });


  visibleTags = $derived.by(() => {
    const rows = (this.refView?.tags ?? []).filter((tag) => !this.refHidden(tag.name) && this.matchesQuery(tag.name, this.sideQuery));
    if (!rows.some((tag) => tag.name.includes("/"))) return rows;
    // Git returns newest first. Keep that order within folders and place each folder
    // at its newest tag, in one linear pass instead of sorting names on the UI thread.
    const groups = new Map<string, typeof rows>();
    for (const tag of rows) {
      const group = branchGroup(tag.name);
      const key = group ? `${group}/` : tag.name;
      const bucket = groups.get(key);
      if (bucket) bucket.push(tag);
      else groups.set(key, [tag]);
    }
    return Array.from(groups.values()).flat();
  });


  navBack: Place[] = [];


  navForward: Place[] = [];


  navLock = 0;

  navGen = 0;


  lastPlace: Place | null = null;


  navStamp = 0;



  matches = $derived.by(() => {
    const query = this.launch.trim().toLowerCase();
    const action = this.tr("chrome.groupAction");
    const repoGroup = this.tr("chrome.groupRepo");
    // The list shows the active language; keep the other one searchable.
    const alt = (key: string) => translate(this.activeLocale === "zh" ? "en" : "zh", key);
    const cmd = (key: string, run: () => void, stay = false): LaunchItem => ({ label: this.tr(key), keywords: alt(key), group: action, run, stay });
    if (query.startsWith("!")) {
      const command = query.slice(1);
      return [{ label: command ? `! ${command}` : "!", group: action, run: () => this.mutate({ action: "custom", command }) }];
    }
    if (this.launchMode === "files") {
      const files: LaunchItem[] = [];
      for (const path of this.launchFiles) {
        if (query && !path.toLowerCase().includes(query)) continue;
        const name = path.split("/").pop() || path;
        files.push({
          label: name,
          group: path,
          run: () => void invoke("open_window", { view: "history", repo: this.repoPath(), file: path }),
        });
        if (files.length >= 40) break;
      }
      return files;
    }
    const items: LaunchItem[] = [
      cmd("chrome.fetch", () => void this.doFetch()),
      cmd("chrome.fetchAll", () => void this.mutate({ action: "fetch", remote: null, prune: this.settings.fetchPrune, tags: this.settings.fetchTags })),
      cmd("chrome.pull", () => void this.doPull()),
      cmd("dialog.fastForward", () => { this.settings.pullRebase = false; void this.doPull(); }),
      cmd("chrome.push", () => void this.doPush()),
      cmd("menu.createTag", () => { this.draft = ""; this.draftExtra = "HEAD"; this.draftUser = ""; this.dialog = "tag"; }),
      cmd("chrome.pushTags", () => void this.mutate({ action: "push", remote: null, setUpstream: true, tags: true, forceWithLease: this.settings.forceWithLease, killerPush: this.settings.killerPush, rebase: this.settings.pullRebase })),
      cmd("chrome.stash", () => this.openStash([])),
      cmd("chrome.pop", () => this.confirmPopStash()),
      cmd("chrome.refresh", () => void this.refresh()),
      cmd("worktree.add", () => beginWorktree(this)),
      cmd("worktree.manage", () => beginWorktree(this, { kind: "manage" })),
      cmd("chrome.stageAll", () => void this.runChange("stage_all")),
      cmd("chrome.commit", () => void this.submitCommit(false)),
      cmd("chrome.commitAndPush", () => void this.submitCommit(true)),
      cmd("chrome.preferences", () => { this.dialog = "prefs"; }),
      cmd("chrome.terminal", () => void invoke("open_terminal", { path: this.repoPath() })),
      cmd("chrome.explorer", () => { if (this.snapshot) void this.openLocal(this.snapshot.path); }),
      cmd("chrome.flow", () => { this.draft = ""; this.dialog = "flow"; }),
      cmd("chrome.about", () => { this.dialog = "about"; }),
      cmd("chrome.open", () => this.beginOpen()),
      cmd("chrome.workspace", () => { this.draft = ""; this.dialog = "workspace"; }),
      cmd("chrome.clone", () => void this.beginClone("clone")),
      cmd("chrome.newRepo", () => void this.beginClone("init")),
      cmd("chrome.notifications", () => this.openForge("notes")),
      cmd("chrome.pulls", () => this.openForge("pulls")),
      cmd("chrome.changes", () => { this.section = "changes"; }),
      cmd("chrome.commits", () => { this.section = "history"; }),
      ...this.settings.workspaces.map((workspace) => ({
        label: this.workspaceName(workspace),
        group: this.tr("chrome.workspace"),
        run: () => void this.switchWorkspace(workspace.id),
      })),
      ...[...new Set([...this.repos, ...this.settings.recent])].map((path) => ({
        label: this.folderName(path),
        group: repoGroup,
        run: () => void this.openRepo(path),
      })),
    ];
    if (this.mode === "live") {
      items.push(
        cmd("chrome.fileHistory", () => { this.launchMode = "files"; this.launch = ""; this.launchIndex = 0; void this.loadLaunchFiles(); }, true),
        ...this.settings.commands.map((command) => ({ label: command.name, group: action, run: () => this.runCommand(command) })),
        ...(this.refs?.branches ?? []).map((branch) => ({
          label: `${this.tr("menu.checkout")} ${branch.name}`,
          keywords: `${alt("menu.checkout")} ${branch.name}`,
          group: this.tr("chrome.groupBranch"),
          run: () => void this.mutate({ action: "checkout", name: branch.name }),
        })),
        ...(this.refs?.tags ?? []).map((tag) => ({
          label: tag.name,
          group: this.tr("chrome.groupTag"),
          run: () => void this.mutate({ action: "checkout", name: `refs/tags/${tag.name}` }),
        })),
        ...(this.refs?.remotes ?? []).map((remote) => ({
          label: remote.name,
          group: this.tr("chrome.groupRemote"),
          run: () => void this.mutate({ action: "fetch", remote: remote.name, prune: this.settings.fetchPrune, tags: this.settings.fetchTags }),
        })),
        ...(this.refs?.stashes ?? []).map((stash) => ({
          label: stash.summary || stash.name,
          group: this.tr("chrome.groupStash"),
          run: () => this.confirmPopStash(stash.name),
        })),
      );
    }
    const seen = new Set<string>();
    const unique: LaunchItem[] = [];
    for (const item of items) {
      const key = `${item.group}\0${item.label}`;
      if (seen.has(key)) continue;
      if (query && !this.fuzzy(query, item.keywords ? `${item.label} ${item.keywords}` : item.label)) continue;
      seen.add(key);
      unique.push(item);
    }
    return unique.slice(0, query ? 30 : 60);
  });



  fuzzy(query: string, label: string) {
    const text = label.toLowerCase();
    if (text.includes(query)) return true;
    let at = 0;
    for (const char of query) {
      const found = text.indexOf(char, at);
      if (found < 0) return false;
      at = found + 1;
    }
    return query.length > 0;
  }



  async openLaunch() {
    return openLaunch(this);
  }


  async loadLaunchFiles() {
    if (this.mode !== "live") {
      this.launchFiles = [];
      return;
    }
    try {
      this.launchFiles = await invoke<string[]>("commit_tree", { path: this.repoPath(), rev: "HEAD" });
    } catch (error) {
      this.launchFiles = [];
      this.actionError = this.message(error);
    }
  }


  commitSearchEnter(event?: Pick<KeyboardEvent, "shiftKey">) {
    const query = this.commitQuery.trim();
    if (/^[sg]:/i.test(query)) {
      void this.searchContent(query[0] ?? "S", query.slice(2).trim());
      return;
    }
    if (this.commitMatchIndexes.length > 0) {
      this.stepCommitMatch(event?.shiftKey ? -1 : 1);
      return;
    }
    if (/^[0-9a-f]{4,}$/i.test(query)) void this.revealCommit(query);
  }

  followCommitQuery() {
    return followCommitQuery(this);
  }

  stepCommitMatch(delta: number) {
    return stepCommitMatch(this, delta);
  }

  commitHit(index: number) {
    return hitContains(this.commitMatchIndexes, index);
  }

  commitMatchLabel() {
    const total = this.commitMatchIndexes.length;
    if (total === 0) return "0";
    const cursor = this.commitMatchCursor;
    const at = cursor < 0 || cursor >= total ? 0 : cursor;
    return this.tr("chrome.matchCount", { current: String(at + 1), total: String(total) });
  }

  async revealCommit(id: string) {
    return revealCommit(this, id);
  }

  async revealCommitIn(repo: string, id: string) {
    if (this.standalone || !id) return;
    if (repo && !this.viewing(repo)) {
      await this.openRepo(repo);
      if (!this.viewing(repo)) return;
    }
    if (this.inApp()) {
      try {
        const win = getCurrentWindow();
        await win.unminimize();
        await win.show();
        await win.setFocus();
      } catch {
        /* the browser lab has no native window */
      }
    }
    await revealCommit(this, id);
  }


  revisionFileMenu(file: string): MenuItem[] {
    return revisionFileMenu(this, file);
  }


  baselineFileMenu(file: string): MenuItem[] {
    return baselineFileMenu(this, file);
  }


  historyFileMenu(commit: CommitRow): MenuItem[] {
    return historyFileMenu(this, commit);
  }


  requestHistoryAction(action: HistoryActionRequest["action"], rev: string, file: string) {
    const repo = this.repoPath();
    if (!repo || !file || !rev) return;
    const request = { action, repo, file, rev } satisfies HistoryActionRequest;
    if (this.standalone === "history" && this.inApp()) {
      if (action === "restore") {
        this.ask(this.tr("menu.resetAtCommit"), this.tr("dialog.restoreFileBody"), () => void this.sendHistoryAction(request), [], { subject: file, danger: true });
      } else {
        void this.sendHistoryAction(request);
      }
      return;
    }
    if (action === "restore") {
      this.ask(this.tr("menu.resetAtCommit"), this.tr("dialog.restoreFileBody"), this.bindMutation({ action: "restoreFile", rev, file }), [], { subject: file, danger: true });
      return;
    }
    void invoke("save_revision", { path: repo, rev, file }).catch((error) => (this.actionError = this.message(error)));
  }


  private async sendHistoryAction(request: HistoryActionRequest) {
    try {
      await invoke("request_history_action", request);
    } catch (error) {
      this.actionError = this.message(error);
    }
  }


  private async applyHistoryAction(request: HistoryActionRequest) {
    if (this.standalone || !request?.repo || !request.file || !request.rev) return;
    if (!this.viewing(request.repo)) await this.openRepo(request.repo);
    if (!this.viewing(request.repo) || this.mode !== "live") return;
    try {
      const window = getCurrentWindow();
      await window.show();
      await window.setFocus();
    } catch {
      /* Focusing the main window is best effort before a native dialog or write. */
    }
    if (request.action === "restore") {
      void this.bindMutation({ action: "restoreFile", rev: request.rev, file: request.file })();
    } else {
      void invoke("save_revision", { path: request.repo, rev: request.rev, file: request.file })
        .catch((error) => (this.actionError = this.message(error)));
    }
  }


  async loadBlobPane() {
    if (!this.blobFile) return;
    const file = this.blobFile;
    const rev = this.blobRev || "HEAD";
    const path = this.repoPath();
    const gen = ++this.blobGen;
    const current = () => gen === this.blobGen && this.blobFile === file && (!path || this.viewing(path));
    this.blobLoaded = false;
    this.blobError = "";
    try {
      const view = await invoke<{ binary: boolean; text: string; preview: FilePreview | null; truncated?: boolean }>("blob_view", { path, rev, file });
      if (!current()) return;
      this.blobBinary = view.binary && !view.preview && !view.text;
      this.blobPreview = view.preview;
      this.blobText = view.text;
      this.blobTruncated = view.truncated === true;
      if (this.inApp()) await getCurrentWindow().setTitle(this.fileName(file)).catch(() => {});
    } catch (error) {
      if (!current()) return;
      this.actionError = this.message(error);
      this.blobError = this.message(error);
      this.blobText = "";
      this.blobPreview = null;
      this.blobBinary = false;
      this.blobTruncated = false;
    } finally {
      if (current()) this.blobLoaded = true;
    }
  }


  async applyWindowNav(nav: { view: string; repo: string; file: string; rev: string; base?: string }) {
    const label = this.inApp() ? getCurrentWindow().label : "";
    if (nav.view === "history") {
      if (label && label !== "history") return;
      this.standalone = "history";
      if (nav.file) this.historyFilter = nav.file;
      if (nav.repo && nav.repo !== this.repoPath()) await this.openRepo(nav.repo);
      if (nav.file) await this.showFileHistory(nav.file);
      return;
    }
    if (nav.view === "blob") {
      if (label && label !== "blob") return;
      this.standalone = "blob";
      this.blobFile = nav.file;
      this.blobRev = nav.rev;
      if (nav.repo && nav.repo !== this.repoPath()) await this.openRepo(nav.repo);
      await this.loadBlobPane();
      return;
    }
    if (nav.view === "commits") {
      if (label && label !== "commits") return;
      this.standalone = "commits";
      this.section = "history";
      if (nav.repo && !this.pathsMatch(nav.repo, this.repoPath() ?? "")) await this.openRepo(nav.repo);
      if (nav.file !== this.historyFilter) {
        this.historyFilter = nav.file;
        if (this.mode === "live") await this.loadContext(undefined, { history: true, flow: false }, { cancel: false });
      }
      if (nav.rev) this.highlightCommit(nav.rev);
      this.requestHistoryScope();
      return;
    }
    if (nav.view === "commit") {
      if (label && label !== "commit") return;
      this.standalone = "commit";
      this.section = "history";
      if (nav.repo && !this.pathsMatch(nav.repo, this.repoPath() ?? "")) await this.openRepo(nav.repo);
      if (nav.base) {
        await this.openBaseline({ id: nav.base });
      } else if (this.baseline && (!nav.rev || nav.rev === this.baseline.id)) {
        this.exitBaseline();
      } else if (nav.rev) {
        await this.applyCommitFocus(nav.repo, nav.rev);
      }
      return;
    }
    if (nav.view === "baseline") {
      if (label && label !== "baseline") return;
      this.standalone = "baseline";
      this.section = "history";
      if (nav.repo && !this.pathsMatch(nav.repo, this.repoPath() ?? "")) await this.openRepo(nav.repo);
      if (nav.base) await this.openBaseline({ id: nav.base });
      return;
    }
    if (nav.view === "merge") {
      if (label && label !== "merge") return;
      if (this.textMerge && nav.file === this.mergeFile && (!nav.repo || this.pathsMatch(nav.repo, this.repoPath() ?? ""))) return;
      if (this.mergeApplying) return;
      this.guardMerge(() => { void (async () => {
        this.textMerge = false;
        this.standalone = "merge";
        if (nav.repo && !this.pathsMatch(nav.repo, this.repoPath() ?? "")) {
          await this.openRepo(nav.repo);
          if (!this.pathsMatch(nav.repo, this.repoPath() ?? "")) return;
        }
        if (nav.file) await this.openTextMerge(nav.file);
      })().catch((error) => { this.mergeError = this.message(error); }); });
    }
  }



  closeLaunch() {
    return closeLaunch(this);
  }



  runLaunch(item: LaunchItem) {
    return runLaunch(this, item);
  }



  onLaunchKey(event: KeyboardEvent) {
    return onLaunchKey(this, event);
  }



  snapshotPlace(): Place {
    return {
      section: this.section,
      path: this.selectedPath,
      side: this.selectedSide,
      commit: this.selectedCommit,
      blame: this.blameLines != null,
      tree: this.treeOn,
      historyFilter: this.historyFilter,
    };
  }



  samePlace(a: Place, b: Place) {
    return (
      a.section === b.section &&
      a.path === b.path &&
      a.side === b.side &&
      a.commit === b.commit &&
      a.blame === b.blame &&
      a.tree === b.tree &&
      a.historyFilter === b.historyFilter
    );
  }



  async restorePlace(place: Place) {
    const path = this.repoPath();
    const openGen = this.openGen;
    const gen = ++this.navGen;
    this.navLock += 1;
    this.section = place.section;
    this.selectedSide = place.side;
    this.selectedPath = place.path;
    this.selectedCommit = place.commit;
    this.treeOn = place.tree;
    const filterChanged = this.historyFilter !== place.historyFilter;
    this.historyFilter = place.historyFilter;
    if (!place.blame) this.blameLines = null;
    const current = () => gen === this.navGen && openGen === this.openGen && this.repoPath() === path
      && this.section === place.section && this.selectedPath === place.path && this.selectedSide === place.side
      && this.selectedCommit === place.commit && this.treeOn === place.tree && this.historyFilter === place.historyFilter;
    try {
      if (this.mode === "live" && filterChanged) {
        if (place.historyFilter) {
          const contextGen = ++this.contextGen;
          const rows = await invoke<CommitRow[]>("file_history", { path, file: place.historyFilter, limit: 200 });
          if (!current() || contextGen !== this.contextGen) return;
          this.commitsLive = rows;
        } else {
          await this.loadContext();
        }
      }
      if (!current()) return;
      if (this.mode === "live" && place.section === "history" && place.commit) await this.selectCommit(place.commit);
      if (!current()) return;
      if (place.blame && place.path && this.mode === "live") await this.showBlame(place.path);
      if (!current()) return;
      if (place.tree && place.commit && this.mode === "live") {
        const paths = await invoke<string[]>("commit_tree", { path, rev: place.commit });
        if (!current()) return;
        this.treePaths = paths;
      }
      if (!current()) return;
      if (this.mode === "live" && place.section === "changes" && place.path) await this.loadDiff();
    } catch (error) {
      if (current()) this.actionError = this.message(error);
    } finally {
      if (current()) this.lastPlace = this.snapshotPlace();
      this.navLock -= 1;
    }
  }



  goBack() {
    const now = Date.now();
    if (now - this.navStamp < 150) return;
    this.navStamp = now;
    if (this.navBack.length === 0) return;
    const previous = this.navBack[this.navBack.length - 1];
    this.navForward = [this.snapshotPlace(), ...this.navForward].slice(0, 50);
    this.navBack = this.navBack.slice(0, -1);
    void this.restorePlace(previous);
  }



  goForward() {
    const now = Date.now();
    if (now - this.navStamp < 150) return;
    this.navStamp = now;
    if (this.navForward.length === 0) return;
    const next = this.navForward[0];
    this.navBack = [...this.navBack, this.snapshotPlace()].slice(-50);
    this.navForward = this.navForward.slice(1);
    void this.restorePlace(next);
  }



  inApp() {
    return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  }



  /** Desktop commands, or the browser lab when a scene is open. */
  backend() {
    return this.inApp() || this.labPage;
  }



  async bootLab() {
    if (!import.meta.env.DEV) return;
    const params = new URLSearchParams(window.location.search);
    const id = params.get("scene") ?? "";
    try {
      const { sceneById } = await import("../lab/scenes");
      const { applyLabScene } = await import("../lab/apply");
      const item = sceneById(id);
      if (!item) throw new Error(`未知场景 ${id}`);
      const layout = await invoke<Record<string, string>>("lab_layout");
      const settings = await invoke<Settings>("load_settings");
      const shelfRecent = (layout.recentList ?? "").split(/\r?\n/).map((path) => path.trim()).filter(Boolean);
      const recent = shelfRecent.length > 0
        ? shelfRecent
        : [layout.full, layout.ahead, layout.conflict, layout.even].filter((path) => !!path);
      const sourceDirectories = layout.repos ? [layout.repos] : settings.sourceDirectories;
      const commands = Array.from({ length: 24 }, (_, index) => {
        const n = String(index + 1).padStart(2, "0");
        return {
          id: `lab-${n}`,
          name: `实验室命令 ${n}`,
          target: "repository",
          command: `git status --short # ${n}`,
          prompt: "",
          shared: true,
          repo: "",
        };
      });
      const accounts = Array.from({ length: 24 }, (_, index) => {
        const n = String(index + 1).padStart(2, "0");
        const github = index % 2 === 0;
        return {
          id: `lab-acct-${n}`,
          forge: github ? "github" : "gitlab",
          label: `lab-${n}`,
          token: `lab-token-${n}`,
          host: github ? "github.com" : "gitlab.com",
          clientId: `lab-client-${n}`,
          login: `lab-${n}`,
          name: `Lab ${n}`,
          email: `lab${n}@example.com`,
          avatarUrl: "",
          defaultForHost: index < 2,
        };
      });
      const workspaces = Array.from({ length: 24 }, (_, index) => {
        const n = String(index + 1).padStart(2, "0");
        return {
          id: `lab-ws-${n}`,
          name: `实验室工作区 ${n}`,
          repositories: recent.slice(0, Math.min(3, recent.length)),
          openTabs: [],
          selectedTab: 0,
          tabsSeeded: true,
        };
      });
      this.adoptSettings({
        ...settings,
        locale: params.get("locale") === "en" ? "en" : params.get("locale") === "zh" ? "zh" : settings.locale,
        theme: isAppearance(params.get("theme")) ? params.get("theme")! : settings.theme,
        authorName: settings.authorName || "AweGit Lab",
        authorEmail: settings.authorEmail || "lab@example.com",
        recent,
        sourceDirectories,
        groupNames: sourceDirectories.map((path) => `${path}\t实验室仓库`),
        cloneDirectory: layout.repos || settings.cloneDirectory,
        commands,
        accounts,
        workspaces,
        currentWorkspace: "",
        fetchAutomatically: false,
        statusInterval: 0,
        fileLayout: "list",
      });
      this.collapsedSide = [];
      this.allBranches = true;
      this.mergeTools = Array.from({ length: 24 }, (_, index) => {
        const n = String(index + 1).padStart(2, "0");
        return { name: `Merge Tool ${n}`, path: `C:\\Tools\\merge-${n}.exe`, args: "$LOCAL $REMOTE $MERGED", primary: index === 0 };
      });
      this.diffTools = Array.from({ length: 24 }, (_, index) => {
        const n = String(index + 1).padStart(2, "0");
        return { name: `Diff Tool ${n}`, path: `C:\\Tools\\diff-${n}.exe`, args: "$LOCAL $REMOTE", primary: index === 0 };
      });
      this.aiModels = Array.from({ length: 24 }, (_, index) => `lab-model-${String(index + 1).padStart(2, "0")}`);
      void invoke<AppInfo>("app_info").then((value) => {
        this.appInfo = value;
        if (value?.version) this.appVersion = value.version;
      }).catch(() => {});
      void invoke<string>("update_release_page").then((value) => { if (value) this.updateReleaseUrl = value; }).catch(() => {});
      if (item.repo) {
        const path = layout[item.repo];
        if (!path) throw new Error(`场景 ${item.id} 没有仓库 ${item.repo}`);
        if (["conflict", "merge", "rebase", "cherry", "revert", "bisect"].includes(item.repo)) {
          const progress = await invoke<string | null>("in_progress", { path }).catch(() => null);
          const facts = await invoke<{ bisectActive?: boolean }>("repo_facts", { path, full: false }).catch(() => null);
          const status = await invoke<{ staged?: { kind: string }[]; unstaged?: { kind: string }[] }>("workspace_status", { path }).catch(() => null);
          const conflicts = [...(status?.staged ?? []), ...(status?.unstaged ?? [])].some((file) => file.kind === "conflict");
          const need = item.repo === "conflict"
            ? !conflicts
            : item.repo === "bisect"
              ? !facts?.bisectActive
              : !progress;
          if (need) await invoke("lab_restore", { name: item.repo });
        }
        const file = ["file-history", "file-history-unity", "file-history-excel"].includes(item.id) ? params.get("file") : null;
        await this.openRepo(path, { file, waitForHistory: true });
        if (!this.snapshot) throw new Error(this.actionError || `打不开 ${item.repo}`);
        // The standalone merge scene opens its workbench before the initial
        // conflict preview finishes, so a gated conflict_sides read cannot
        // prevent the scene from becoming editable.
        if (item.id !== "text-merge-window") await this.loadDiff();
      } else {
        this.snapshot = null;
        this.mode = "error";
        this.loadError = "";
      }
      const runtime = await invoke<GitRuntime>("git_runtime").catch(() => null);
      if (runtime) this.gitRuntime = runtime;
      if (!isAppearance(params.get("theme"))) this.restoreAppearance(settings.theme);
      const locale = params.get("locale");
      if (item.dialog === "remote") this.settings.accounts = accounts;
      if (locale === "en" || locale === "zh") this.settings.locale = locale;
      await applyLabScene(this, item);
      if (locale === "en" || locale === "zh") this.settings.locale = locale;
      this.labSceneId = item.id;
    } catch (error) {
      const text = this.message(error);
      this.loadError = text;
      if (!this.snapshot) this.mode = "error";
      console.error(text);
    }
  }



  repoPath() {
    // While a switch has cleared the previous snapshot, history still needs the selected path.
    return this.snapshot?.path ?? (this.focusPath || undefined);
  }



  startWork(label: string, path = this.repoPath() ?? "") {
    const key = this.jobKey(path);
    if (!key) return;
    const current = this.jobs[key];
    if (current && current.depth > 0) {
      this.jobs[key] = { ...current, depth: current.depth + 1 };
      return;
    }
    this.jobs[key] = { label, percent: null, depth: 1 };
  }



  stopWork(path = this.repoPath() ?? "") {
    const key = this.jobKey(path);
    const current = key ? this.jobs[key] : undefined;
    if (!current) return;
    if (current.depth <= 1) delete this.jobs[key];
    else this.jobs[key] = { ...current, depth: current.depth - 1 };
    this.releaseWriteWaiters();
  }


  /** User writes wait for background reads instead of being dropped. */
  writeWaiters: Array<() => void> = [];


  async waitForWriteSlot(duringRead = false) {
    while (this.busy && !(duringRead && this.onlyDiffReads())) {
      await new Promise<void>((resolve) => this.writeWaiters.push(resolve));
    }
  }

  /** Preview reads do not own the index, even if an overlapping write set the job label. */
  diffReads = $state<Record<string, number>>({});

  onlyDiffReads() {
    const key = this.jobKey(this.repoPath());
    const depth = this.currentJob?.depth ?? 0;
    return !this.switching && depth > 0 && this.diffReads[key] === depth;
  }


  releaseWriteWaiters() {
    if (this.writeWaiters.length === 0 || (this.busy && !this.onlyDiffReads())) return;
    const waiting = this.writeWaiters;
    this.writeWaiters = [];
    for (const resolve of waiting) resolve();
  }



  aliasJob(from: string, to: string) {
    const left = this.jobKey(from);
    const right = this.jobKey(to);
    if (!left || left === right) return;
    const job = this.jobs[left];
    if (!job) return;
    if (!this.jobs[right]) this.jobs[right] = job;
    delete this.jobs[left];
  }



  noteProgress(path: string, percent: number) {
    // Repository tasks carry their own Git meter, including stage resets.
    if (this.repositoryTask(path)?.percent != null) return;
    const key = this.jobKey(path);
    const background = this.backgroundJobs[key];
    if (background) {
      if (background.percent !== percent) this.backgroundJobs[key] = { ...background, percent };
      return;
    }
    const current = this.jobs[key];
    if (current) {
      if (current.percent !== percent) this.jobs[key] = { ...current, percent };
      return;
    }
    if (!this.cloneJob) return;
    const dest = this.jobKey(this.cloneJob.destination);
    const cloning = this.jobs[dest];
    if (cloning && cloning.percent !== percent) this.jobs[dest] = { ...cloning, percent };
  }

  noteTaskProgress(task: OperationTask) {
    if (task.percent == null || task.state === "queued") return;
    const percent = task.state === "running" && task.transfer ? task.transfer.percent : task.percent;
    const key = this.jobKey(task.path);
    const jobs = this.backgroundJobs[key] ? this.backgroundJobs : this.jobs;
    const job = jobs[key];
    if (job && job.percent !== percent) jobs[key] = { ...job, percent };
  }



  rawError(error: unknown) {
    return (error instanceof Error ? error.message : String(error)).trim();
  }

  message(error: unknown) {
    if (isReadSuperseded(error)) return "";
    const raw = this.rawError(error);
    if (raw === "agent-launch-environment") return this.tr("dialog.agentLaunchBadEnvironment");
    if (raw.startsWith("agent-launch-variable:")) {
      return this.tr("dialog.agentLaunchMissingVariable", { name: raw.slice("agent-launch-variable:".length) });
    }
    const coded = /^awegit:([a-z]+):(.*)$/i.exec(raw);
    if (coded) {
      const code = (coded[1] ?? "").toLowerCase();
      const detail = (coded[2] ?? "").trim();
      const known = code === "network" || code === "auth" || code === "update" || code === "git" || code === "cancelled" || code === "settings" || code === "font";
      const sentence = known ? this.tr(`error.${code}`) : raw;
      return detail && known ? `${sentence} ${detail}` : sentence;
    }
    if (/unable to update url base from redirection|could not read (?:username|password) for '/i.test(raw)) return this.tr("error.signIn");
    if (/^could not start git/i.test(raw)) return this.tr("chrome.gitMissing");
    const open = /^could not open repository at (.+)$/i.exec(raw);
    if (open) {
      const path = (open[1] ?? "").replace(/: missing$/i, "").trim();
      return this.tr("dialog.errorOpenRepo", { path });
    }
    if (/^not a git repository/i.test(raw)) return this.tr("dialog.errorNotRepo");
    return raw;
  }



  /** Unchanged data keeps its old object so lists and diffs are not rendered again. */
  same(left: unknown, right: unknown) {
    return sameValue(left, right);
  }


  windowRows(height: number, rowHeight: number) {
    return Math.max(72, Math.ceil(Math.max(height, 0) / Math.max(rowHeight, 1)) + 48);
  }



  applySnapshot(value: StatusSnapshot, verifyDelay?: number) {
    const revision = value.revision ?? 0;
    const partialUpdate = !!value.statusPaths;
    const previousSelection = this.selectedPath;
    const previousSide = this.selectedSide;
    const previous = this.snapshot?.path === value.path ? this.snapshot : null;
    if (this.viewing(value.path) && value.revision != null && revision < Math.max(this.statusRevision, this.statusObservedRevision)) {
      // A late delta can cover an unrelated path; reconcile without rolling the list backward.
      this.scheduleStageRefresh(verifyDelay);
      return;
    }
    if (value.statusPaths) {
      // A path-limited read cannot claim to cover external changes elsewhere.
      if (!this.snapshot || this.snapshot.path !== value.path) return;
      const { statusPaths, ...partial } = value;
      const scopes = new Set(statusPaths.map((path) => path.replaceAll("\\", "/").replace(/\/+$/, "")));
      const touched = new Set<string>();
      for (const file of [...value.staged, ...value.unstaged]) {
        touched.add(file.path.replaceAll("\\", "/"));
        if (file.previousPath) touched.add(file.previousPath.replaceAll("\\", "/"));
      }
      value = { ...partial, revision: this.statusRevision, commitIntent: this.snapshot.commitIntent,
        fingerprint: this.snapshot.fingerprint,
        staged: mergeStatusFiles(this.snapshot.staged, value.staged, scopes, touched),
        unstaged: mergeStatusFiles(this.snapshot.unstaged, value.unstaged, scopes, touched),
      };
      this.scheduleStageRefresh(verifyDelay);
    } else if (this.stageRefreshTimer != null) {
      clearTimeout(this.stageRefreshTimer);
      this.stageRefreshTimer = null;
    }
    if (!previous && !this.viewing(value.path)) {
      this.contextRevision = 0;
      this.statusObservedRevision = 0;
      this.watchQueued = null;
      this.watchRevision = 0;
      this.watchPaths = null;
    }
    if (!partialUpdate) {
      this.statusRevision = revision;
      const notes = this.repoWatchNotes;
      if (notes) {
        const key = this.jobKey(value.path);
        const noted = notes.get(key);
        if (noted && noted.revision <= revision && (noted.scope === "status" || noted.revision <= this.contextRevision)) notes.delete(key);
      }
    }
    this.stageStatusUnverified = partialUpdate;
    if (revision > 0) this.statusObservedRevision = revision;
    this.statusGen += 1;
    if (!previous) {
      this.snapshot = value;
    } else {
      const staged = sameStatusFiles(previous.staged, value.staged) ? previous.staged : value.staged;
      const unstaged = sameStatusFiles(previous.unstaged, value.unstaged) ? previous.unstaged : value.unstaged;
      const fingerprint = sameFingerprint(previous.fingerprint, value.fingerprint) ? previous.fingerprint : value.fingerprint;
      if (staged !== previous.staged || unstaged !== previous.unstaged || fingerprint !== previous.fingerprint
        || previous.branch !== value.branch
        || previous.commitIntent?.head !== value.commitIntent?.head || previous.commitIntent?.index !== value.commitIntent?.index) {
        this.snapshot = { ...value, staged, unstaged, fingerprint };
      }
    }
    this.mode = "live";
    this.loadError = "";
    if (this.baseline) this.scheduleBaselineRefresh();
    const tabKey = this.jobKey(value.path);
    if (tabKey && !this.repos.some((path) => this.jobKey(path) === tabKey)) this.repos = [...this.repos, value.path];
    const visible = this.pendingStages?.length ? this.stageView : value;
    const sameSide = this.selectedSide === "staged" ? visible.staged : visible.unstaged;
    if (this.selectedPath && sameSide.some((file) => file.path === this.selectedPath)) return;
    const otherSide: Side = this.selectedSide === "staged" ? "unstaged" : "staged";
    const other = otherSide === "staged" ? visible.staged : visible.unstaged;
    if (this.selectedPath && other.some((file) => file.path === this.selectedPath)) {
      this.selectedSide = otherSide;
      return;
    }
    if (previous && previousSelection) {
      const query = this.fileQuery?.trim().toLowerCase() ?? "";
      const shown = (files: readonly StatusFile[]) => files.filter((file) =>
        (!query || file.path.toLowerCase().includes(query)) && (!this.conflictsOnly || file.kind === "conflict"));
      const previousRows = shown(previousSide === "staged" ? previous.staged : previous.unstaged);
      const previousIndex = previousRows.findIndex((file) => file.path === previousSelection);
      if (previousIndex >= 0) {
        const adjacent = shown(previousSide === "staged" ? visible.staged : visible.unstaged);
        const index = Math.min(previousIndex, adjacent.length - 1);
        const next = adjacent[index];
        if (next) {
          this.selectedSide = previousSide;
          this.selectedPath = next.path;
          this.selectedIndex = index;
          return;
        }
      }
    }
    const conflict = visible.unstaged.find((file) => file.kind === "conflict");
    if (conflict) {
      this.selectedSide = "unstaged";
      this.selectedPath = conflict.path;
    } else if (visible.unstaged[0]) {
      this.selectedSide = "unstaged";
      this.selectedPath = visible.unstaged[0].path;
    } else if (visible.staged[0]) {
      this.selectedSide = "staged";
      this.selectedPath = visible.staged[0].path;
    } else {
      this.selectedPath = null;
    }
  }



  async loadDiff(loadLarge = false, watchRevision?: number) {
    return loadDiff(this, loadLarge, watchRevision);
  }

  /** Read staged blob sizes after the list settles. A stale header never blocks staging. */
  async loadStagedSizes(gen: number, repo: string, files: string[], key: string) {
    // A refresh may arrive while Git is still reading the previous index.
    // Only the latest settled selection may start another read.
    if (this.stagedSizeRead) await this.stagedSizeRead;
    if (gen !== this.stagedSizeGen) return;
    const read = this.readStagedSizes(gen, repo, files, key);
    this.stagedSizeRead = read;
    try { await read; }
    finally { if (this.stagedSizeRead === read) this.stagedSizeRead = null; }
  }

  private async readStagedSizes(gen: number, repo: string, files: string[], key: string) {
    try {
      const rows = await invoke<StagedFileSize[]>("staged_sizes", { path: repo, files });
      if (gen !== this.stagedSizeGen) return;
      const bytes: Record<string, number> = {};
      for (const row of rows) bytes[commitSizePath(row.path)] = row.bytes;
      this.stagedSizes = { repo, key, bytes };
      this.stagedSizeFailed = false;
    } catch {
      if (gen === this.stagedSizeGen) {
        this.stagedSizes = null;
        this.stagedSizeFailed = true;
      }
    }
  }

  setDiffContext(value: number) {
    const next = Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 3;
    this.settings.diffContext = next;
    void this.savePrefs(false);
  }

  toggleShowEntireFile() {
    this.settings.showEntireFile = !this.settings.showEntireFile;
    void this.savePrefs(false);
  }

  toggleDiffWordWrap() {
    this.settings.diffWordWrap = !this.settings.diffWordWrap;
    void this.savePrefs(false);
  }

  toggleIgnoreSpace() {
    this.settings.ignoreSpace = !this.settings.ignoreSpace;
    void this.savePrefs(false);
  }

  setDiffStyle(style: "split" | "unified") {
    if (this.settings.diffStyle === style) return;
    this.settings.diffStyle = style;
    void this.savePrefs(false);
  }



  currentFilterRefs() {
    return currentFilterRefs(this);
  }



  async loadCommits(path: string | undefined, operation?: string, offset = 0, limit = this.logLimit, background = false) {
    return loadCommits(this, path, operation, offset, limit, background);
  }



  async loadContext(operation?: string, parts: { history: boolean; flow: boolean; deferHistory?: boolean } = { history: true, flow: true }, options: { cancel?: boolean } = {}) {
    if (parts.history) this.historyRefreshPending = false;
    return loadContext(this, operation, parts, options);
  }

  refreshPendingHistory() {
    const visible = this.section === "history" || this.standalone === "history";
    const path = this.repoPath();
    if (!visible || this.mode !== "live" || this.busy || this.refreshing || !path
      || this.backgroundFetch.has(this.jobKey(path))) return;
    if (!this.historyRefreshPending) {
      queueHistoryFill(this);
      return;
    }
    void this.loadContext(undefined, { history: true, flow: false }).catch((error) => {
      if (this.viewing(path)) this.actionError = this.message(error);
    });
  }

  watchCovered(scope: "status" | "full", revision: number) {
    return revision > 0 && revision <= this.statusRevision && (scope === "status" || revision <= this.contextRevision);
  }

  stageRefreshTimer: ReturnType<typeof setTimeout> | null = null;

  /** Coalesce full validation after a burst of path-limited stage responses. */
  scheduleStageRefresh(delay = 250) {
    if (this.stageRefreshTimer !== null) clearTimeout(this.stageRefreshTimer);
    const path = this.repoPath(), gen = this.openGen;
    this.stageRefreshTimer = setTimeout(() => {
      this.stageRefreshTimer = null;
      if (gen !== this.openGen || !this.viewing(path)) return;
      this.queueWatch("status", 0);
      this.replayWatch();
    }, delay);
  }

  queueWatch(scope: "status" | "full", revision: number, paths: string[] | null = null) {
    // An unversioned event cannot be proved covered by a later snapshot.
    this.watchRevision = this.watchQueued === null ? revision :
      this.watchRevision > 0 && revision > 0 ? Math.max(this.watchRevision, revision) : 0;
    this.watchPaths = scope === "status" && paths?.length && paths.length <= STATUS_PATH_LIMIT
      ? (this.watchQueued === null ? paths : this.watchPaths && [...new Set([...this.watchPaths, ...paths])])
      : null;
    if ((this.watchPaths?.length ?? 0) > STATUS_PATH_LIMIT) this.watchPaths = null;
    if (this.watchQueued !== "full") this.watchQueued = scope;
  }

  replayWatch() {
    if (!this.watchQueued || this.refreshing || (this.busy && !this.onlyDiffReads())
      || this.backgroundFetch.has(this.jobKey(this.repoPath()))) return;
    const scope = this.watchQueued, revision = this.watchRevision;
    const paths = this.watchPaths;
    this.watchQueued = null;
    this.watchRevision = 0;
    this.watchPaths = null;
    if (!this.watchCovered(scope, revision)) void this.refresh(scope, true, paths);
  }

  onRepositoryChange(change: { refs?: boolean; path?: string; revision?: number; paths?: string[] | null } | null) {
    const { path, refs, revision = 0, paths } = change ?? {};
    const scope = refs === false ? "status" : "full";
    const current = !path || this.viewing(path);
    if (current && this.watchCovered(scope, revision)) return;
    if (path) this.noteRepoWatch(path, scope, revision, paths);
    if (!current) return;

    const writing = this.writing || this.repoStagePending || (this.busy && !this.onlyDiffReads())
      || this.backgroundFetch.has(this.jobKey(this.repoPath()));
    if (writing || this.refreshing) {
      this.queueWatch(scope, revision, paths);
      // The open diff can read alongside a worktree scan without waiting for the index turn.
      const selected = this.selectedPath;
      if (!writing && scope === "status" && this.selectedSide === "unstaged" && selected
        && paths?.some((file) => file === selected || selected.startsWith(file + "/"))) {
        void this.loadDiff(false, revision);
      }
      return;
    }
    void this.refresh(scope, true, paths);
  }



  /** `status` reads the work tree and the open diff only; `full` also reloads branches and history. */
  async refresh(scope: "status" | "full" = "full", silent = false, paths: string[] | null = null) {
    const path = this.repoPath();
    if (!this.backend() || !path) return;
    const files = scope === "status" && paths?.length && paths.length <= STATUS_PATH_LIMIT && this.snapshot
      ? paths : null;
    if (this.writing || this.repoStagePending || this.backgroundFetch.has(this.jobKey(path))) {
      this.queueWatch(scope, 0, files); return;
    }
    if (this.refreshing) {
      const queued = this.refreshQueued;
      const sameRepo = !!queued && this.jobKey(queued.path) === this.jobKey(path);
      const scopeNow = sameRepo && (queued.scope === "full" || scope === "full") ? "full" : scope;
      this.refreshQueued = { scope: scopeNow, path };
      return;
    }
    this.refreshing = true;
    const openGen = this.openGen, statusGen = this.statusGen;
    const stillCurrent = () => openGen === this.openGen && statusGen === this.statusGen && this.viewing(path);
    const selected = this.selectedPath;
    const affectsSelection = () => files?.some((file) => file === selected || selected?.startsWith(file + "/"));
    // The open conflict read is the merge panel body. Cancelling it leaves the
    // headers up and the center on "no changes": the failure is "Preview superseded",
    // and message() turns that into an empty string.
    // A status scan must not cancel history that is already loading for this repository.
    const keep = scope === "status" ? [...HISTORY_READS] : [];
    if (files && !affectsSelection()) keep.push("file_diff", "file_preview");
    if (this.textMerge) keep.push("conflict_view", "conflict_sides");
    invalidateReads(path, keep);
    try {
      let value: StatusSnapshot;
      if (files) {
        try {
          value = await invoke<StatusSnapshot>("workspace_status_paths", { path, files });
        } catch {
          if (!stillCurrent()) return;
          value = await invoke<StatusSnapshot>("workspace_status", { path });
        }
      } else {
        value = await invoke<StatusSnapshot>("workspace_status", { path });
      }
      if (stillCurrent()) {
        // Let successive watcher batches update their paths before verifying the whole list.
        this.applySnapshot(value, files ? 1_000 : undefined);
        if (scope === "full") this.scheduleAuxiliary(["refs", "history", "flow"]);
        if (!value.statusPaths || selected !== this.selectedPath || affectsSelection()) void this.loadDiff();
      }
    } catch (error) {
      if (openGen === this.openGen && statusGen === this.statusGen && this.viewing(path)) {
        const named = this.missingRepoPath(this.rawError(error));
        const text = this.message(error);
        this.actionError = text;
        if (named) await this.dropMissingRepo(path, text, named);
      }
    } finally {
      this.refreshing = false;
      const next = this.refreshQueued;
      this.refreshQueued = null;
      if (next && this.viewing(next.path)) await this.refresh(next.scope, silent);
      else this.replayWatch();
    }
  }



  async withWork<T>(label: string, body: () => Promise<T>): Promise<T> {
    const path = this.repoPath() ?? "";
    const key = this.jobKey(path);
    const reading = label === this.tr("chrome.readingFile");
    if (reading) this.diffReads[key] = (this.diffReads[key] ?? 0) + 1;
    this.startWork(label, path);
    try {
      return await body();
    } finally {
      if (reading) {
        const count = (this.diffReads[key] ?? 1) - 1;
        if (count > 0) this.diffReads[key] = count;
        else delete this.diffReads[key];
      }
      this.stopWork(path);
    }
  }



  async runChange(command: string, extra: Record<string, unknown> = {}, duringRead = false) {
    if (["stage_path", "unstage_path", "stage_all", "unstage_all"].includes(command) && !this.progress && !this.conflicted) {
      return enqueueStage(this, command, extra);
    }
    const path = this.repoPath();
    const openGen = this.openGen;
    const allowReads = duringRead || ["stage_path", "unstage_path", "stage_all", "unstage_all"].includes(command);
    const reading = allowReads && this.onlyDiffReads();
    if (this.mode !== "live" || !path) return undefined;
    this.actionError = null;
    this.stashRetry = null;
    const stageRequest = Array.isArray(extra.files) ? { action: "stagePaths", files: extra.files, unstage: command === "unstage_path" } : null;
    const described = stageRequest ? this.describeRequest(stageRequest) : null;
    this.startWork(this.tr("chrome.working"), path);
    let refreshDiff = false;
    try {
      const incremental = command === "stage_path" || command === "unstage_path";
      const value = await invoke<StatusSnapshot & { log?: string }>(command, { path, ...extra, __taskLabel: command === "commit_changes" ? this.tr("chrome.commit") : this.tr("chrome.working"), ...(incremental ? { incremental: true } : {}) });
      if (described) this.recordCommand("stagePaths", described, value.log ?? "", true, "user");
      if (openGen === this.openGen && this.viewing(path)) {
        this.applySnapshot(value);
        if (this.refs?.submodules.length && ["stage_path", "unstage_path", "stage_all", "unstage_all"].includes(command)) {
          this.scheduleAuxiliary(["refs"]);
        }
        if (allowReads) refreshDiff = true;
        else refreshDiff = true;
      }
      return value;
    } catch (error) {
      if (described) this.recordCommand("stagePaths", described, this.message(error), false, "user");
      if (allowReads && this.viewing(path)) this.scheduleStageRefresh();
      if (openGen === this.openGen && this.viewing(path)) {
        this.actionError = this.message(error);
        if (command === "commit_changes") this.queueWatch("full", 0);
      }
      return null;
    } finally {
      this.stopWork(path);
      if (refreshDiff && this.viewing(path)) void this.loadDiff();
      if (this.viewing(path)) this.replayWatch();
    }
  }



  quietGit = new Set(["stageHunk", "stageLine", "stageLines", "discardHunk", "discardLine", "discardLines", "setExpanded", "setHidden", "setSignOff"]);


  /** Writes that can move refs or history. Everything else only needs the status snapshot. */
  contextActions = new Set([
    "fetch", "pull", "push", "checkout", "checkoutRemote", "createBranch", "deleteBranch", "renameBranch",
    "merge", "rebase", "rebaseInteractive", "abort", "continue", "skip", "reset", "cherryPick", "revert",
    "reword", "tag", "deleteTag", "deleteRemoteTag", "stash", "stashPop", "stashApply", "stashDrop",
    "stashRename", "stashBranch", "stashPaths", "pushRef", "pullRef", "setUpstream", "deleteRemoteBranch",
    "addRemote", "removeRemote", "setRemoteUrl", "submoduleUpdate", "submoduleUpdatePath", "submoduleAdd", "submoduleInit", "submoduleSync", "submoduleRemove",
    "gitFlowInit", "gitFlowStart", "gitFlowFinish", "squash", "clone", "init", "setHidden", "setExpanded",
  ]);


  needsContext(action: string) {
    return areasFor(action).some((area) => ["refs", "history", "stashes", "config", "flow"].includes(area));
  }

  auxiliaryTimer: ReturnType<typeof setTimeout> | null = null;
  auxiliaryAreas = new Set<RefreshArea>();
  auxiliaryDeferHistory = false;

  /** Reconcile lists first. History, previews and statistics cannot own a write slot. */
  scheduleAuxiliary(areas: readonly RefreshArea[], operation?: string, deferHistory = false) {
    for (const area of areas) this.auxiliaryAreas.add(area);
    this.auxiliaryDeferHistory = deferHistory;
    if (this.auxiliaryTimer !== null) clearTimeout(this.auxiliaryTimer);
    const path = this.repoPath(), openGen = this.openGen;
    const delay = deferHistory ? AUTOMATIC_FETCH_BACKGROUND_REFRESH_DELAY_MS : 0;
    this.auxiliaryTimer = setTimeout(() => {
      this.auxiliaryTimer = null;
      const changed = this.auxiliaryAreas;
      this.auxiliaryAreas = new Set();
      const delayedHistory = this.auxiliaryDeferHistory;
      this.auxiliaryDeferHistory = false;
      if (openGen !== this.openGen || !this.viewing(path)) return;
      const scopedHistory = !!(this.graphSolo || this.graphBranches?.length || this.historyFilter
        || (this.sideView === "search" && this.commitSearch.trim()));
      const history = changed.has("history") || (changed.has("refs") && (scopedHistory || delayedHistory && !this.allBranches));
      const historyVisible = this.section === "history" || this.standalone === "history";
      const loadHistory = history && !(delayedHistory && !historyVisible);
      if (history && !loadHistory) this.historyRefreshPending = true;
      void this.loadContext(operation, { history: loadHistory, flow: changed.has("flow"), deferHistory: history && !loadHistory }).catch((error) => {
        if (openGen === this.openGen && this.viewing(path)) this.actionError = this.message(error);
      });
      if (changed.has("config")) { this.facts = null; this.factsPath = ""; }
    }, delay);
  }



  shellArg(value: string) {
    return /^[A-Za-z0-9_./:@+=,-]+$/.test(value) ? value : `'${value.replaceAll("'", "'\\''")}'`;
  }



  gitLine(args: string[]) {
    return `git ${args.filter(Boolean).map(this.shellArg.bind(this)).join(" ")}`;
  }



  commandExcerpt(text: string) {
    const lines = text.split(/\r?\n/).map((item) => item.trim());
    const line = lines.findLast((item) => item.startsWith("[AweGit]")) ?? lines.find((item) => item.length > 0) ?? "";
    return line.length > 140 ? `${line.slice(0, 137)}…` : line;
  }



  describeRequest(request: Record<string, unknown>) {
    const action = String(request.action ?? "");
    const text = (key: string) => (typeof request[key] === "string" ? String(request[key]) : "");
    const remote = text("remote");
    const branch = this.snapshot?.branch || "HEAD";
    switch (action) {
      case "fetch":
        return {
          title: this.tr("chrome.commandFetchFrom", { name: remote || this.tr("dialog.allRemotes") }),
          command: this.gitLine(["fetch", request.prune ? "--prune" : "", request.tags ? "--tags" : "", remote || "--all"]),
        };
      case "pull":
        return { title: this.tr("chrome.pull"), command: this.gitLine(["pull", "--no-autostash", request.rebase ? "--rebase" : "--no-rebase"]) };
      case "push":
        return {
          title: remote ? this.tr("chrome.commandPushTo", { branch, remote }) : this.tr("chrome.push"),
          command: this.gitLine(["push", request.setUpstream ? "--set-upstream" : "", request.tags ? "--tags" : "", request.force ? "--force" : request.forceWithLease ? "--force-with-lease" : "", remote, request.setUpstream ? "HEAD" : ""]),
        };
      case "pullRef":
        return { title: `${this.tr("chrome.pull")} ${remote}/${text("branch")}`, command: this.gitLine(["pull", "--no-autostash", request.rebase ? "--rebase" : "--no-rebase", remote, text("branch")]) };
      case "pushRef": {
        const source = text("sourceCommit") || `refs/heads/${text("branch")}`;
        const target = text("remoteRef") || `refs/heads/${text("remoteBranch") || text("branch")}`;
        return {
          title: this.tr("chrome.commandPushTo", { branch: text("branch"), remote }),
          command: this.gitLine(["push", request.setUpstream ? "--set-upstream" : "", request.tags ? "--tags" : "", request.force ? "--force" : request.forceWithLease ? "--force-with-lease" : "", remote, `${source}:${target}`]),
        };
      }
      case "pushRefs": {
        const tags = request.kind === "tags";
        return { title: this.tr(tags ? "menu.pushSelectedTags" : "menu.pushSelectedBranches"), command: this.gitLine(["push", remote]) };
      }
      case "importPatch": {
        const file = (request.source as { file?: string } | undefined)?.file;
        return { title: this.tr("flow.importPatch"), command: this.gitLine([
          request.createCommits ? "am" : "apply", request.createCommits ? "--3way" : "--index", file ? "--" : "", file ?? "",
        ]) };
      }
      case "checkout":
        return { title: `${this.tr("menu.checkout")} ${text("name")}`, command: this.gitLine(["checkout", text("name")]) };
      case "checkoutRemote":
        return { title: `${this.tr("menu.checkout")} ${remote}/${text("branch")}`, command: "" };
      case "merge":
        return { title: `${this.tr("menu.merge")} ${text("name")}`, command: this.gitLine(["merge", request.squash ? "--squash" : "", request.noFf ? "--no-ff" : "", text("summary") ? "-m" : "", text("summary"), text("name")]) };
      case "mergeWorktree":
        return { title: this.tr("worktree.mergeInto", { branch: text("into") }), command: this.gitLine(["merge", request.noFf ? "--no-ff" : "", "-m", text("summary"), text("head")]) };
      case "revert":
        return { title: this.tr("dialog.revert"), command: this.gitLine(["revert", request.noCommit ? "--no-commit" : "", text("rev")]) };
      case "discard":
        return { title: this.tr("chrome.discardSelected"), command: this.gitLine(["restore", "--staged", "--worktree", "--source=HEAD", "--no-recurse-submodules", "--", text("file")]) };
      case "discardPaths":
      case "discardStaged":
      case "discardUnstaged": {
        const files = Array.isArray(request.files) ? request.files.map((file) => String(file)) : [];
        const source = action === "discardUnstaged" ? [] : ["--staged", "--source=HEAD", "--no-recurse-submodules"];
        return { title: this.tr("chrome.discardSelected"), command: this.gitLine(["restore", "--worktree", ...source, "--", ...files.slice(0, 8)]) };
      }
      case "resolvePaths": {
        const files = Array.isArray(request.files) ? request.files.map((file) => String(file)) : [];
        const ours = text("side") === "ours";
        return {
          title: `${this.tr(ours ? "dialog.useOurs" : "dialog.useTheirs")} (${files.length})`,
          command: this.gitLine(["checkout", ours ? "--ours" : "--theirs", "--", ...files.slice(0, 8)]),
        };
      }
      case "stash":
        return { title: this.tr("chrome.stash"), command: this.gitLine(["stash", "push", text("message") ? "-m" : "", text("message")]) };
      case "stashPop":
        return { title: this.tr("chrome.pop"), command: this.gitLine(["stash", "pop", text("name")]) };
      case "clone":
        return { title: `${this.tr("chrome.clone")} ${text("url")}`, command: this.gitLine(["clone", "--recurse-submodules", text("url"), text("destination")]) };
      case "init":
        return { title: this.tr("chrome.newRepo"), command: this.gitLine(["init", "-b", "main", text("destination")]) };
      case "custom":
        return { title: text("command").split("\n")[0] || this.tr("chrome.activity"), command: text("command") };
      case "submoduleUpdate":
        return { title: this.tr("chrome.submodules"), command: this.gitLine(["submodule", "update", "--init", "--recursive"]) };
      case "submoduleUpdatePath":
        return { title: `${this.tr("menu.update")} ${text("path")}`, command: this.gitLine(["submodule", "update", "--init", "--recursive", "--", text("path")]) };
      case "abort": {
        const command = this.progress === "cherryPick" ? "cherry-pick" : this.progress;
        return this.progress
          ? { title: this.tr("chrome.abort"), command: this.gitLine([command ?? "", "--abort"]) }
          : { title: this.tr("chrome.abort"), command: this.gitLine(["reset", "--merge"]) };
      }
      default:
        return { title: this.taskLabel(action), command: this.gitLine([action, text("name"), text("rev")]) };
    }
  }



  recordCommand(action: string, described: { title: string; command: string }, output: string, ok: boolean, source: "user" | "background") {
    if (this.quietGit.has(action)) return;
    const text = output.trim();
    const item: CommandEntry = {
      id: ++this.commandSeq,
      title: described.title,
      command: described.command,
      output: text,
      summary: this.commandExcerpt(text) || (ok ? this.tr("chrome.commandSucceeded") : this.tr("chrome.commandFailed")),
      ok,
      at: Date.now(),
      source,
    };
    this.commandLog = [item, ...this.commandLog].slice(0, 80);
    if (!this.commandLogOpen) this.commandPick = item.id;
    if (!ok) this.noteError(described.title, text || this.tr("chrome.commandFailed"), described.command);
  }


  errorDays() {
    const days = Number(this.settings.errorLogDays);
    if (!Number.isFinite(days)) return 7;
    return Math.min(90, Math.max(1, Math.round(days)));
  }


  noteError(title: string, text: string, command = "") {
    const body = text.trim();
    if (!body) return;
    const latest = this.errorLog[0];
    if (latest && Date.now() - latest.at < 2000 && (latest.text === body || latest.text.startsWith(body) || body.startsWith(latest.text))) {
      if (body.length > latest.text.length || (command && !latest.command)) {
        const revised = { ...latest, title: title || latest.title, text: body.length >= latest.text.length ? body : latest.text, command: command || latest.command, at: Date.now() };
        this.errorLog = this.keptErrors([revised, ...this.errorLog.slice(1)]);
        writeErrorLog(this.errorLog);
      }
      return;
    }
    const entry: StoredError = { id: ++this.errorSeq, at: Date.now(), title, text: body, command };
    this.errorLog = this.keptErrors([entry, ...this.errorLog]);
    writeErrorLog(this.errorLog);
    if (!this.commandLogOpen) this.unseenErrors += 1;
  }


  keptErrors(items: StoredError[]) {
    const cutoff = Date.now() - this.errorDays() * 86_400_000;
    return items.filter((item) => item.at >= cutoff).slice(0, 200);
  }


  pruneErrorLog() {
    const next = this.keptErrors(this.errorLog);
    if (next.length !== this.errorLog.length) {
      this.errorLog = next;
      writeErrorLog(next);
    }
    if (next.length === 0) this.unseenErrors = 0;
  }


  copyNoted(text: string) {
    if (!text) return;
    this.copyText(text);
    this.errorCopied = true;
    window.setTimeout(() => (this.errorCopied = false), 1500);
  }


  visibleCommands(): CommandEntry[] {
    if (this.commandFilter === "notices") {
      return this.statusNotices.map((item) => this.noticeAsCommand(item));
    }
    if (this.commandFilter === "errors") {
      return this.recentErrors.map((item): CommandEntry => ({
        // Saved errors count from 1 on their own, so they take a separate id band.
        // Otherwise a stale command id could select an old error and open scrolled down.
        id: ERROR_ENTRY_ID - item.id,
        title: item.title || this.tr("chrome.errorTitle"),
        command: item.command,
        output: item.text,
        summary: this.commandExcerpt(item.text) || this.tr("chrome.commandFailed"),
        ok: false,
        at: item.at,
        source: "user",
      }));
    }
    return this.commandFilter === "all" ? this.commandLog : this.commandLog.filter((item) => item.source === this.commandFilter);
  }


  noticeAsCommand(item: StatusNotice): CommandEntry {
    return {
      id: STATUS_NOTICE_ENTRY[item.id],
      title: item.title,
      summary: item.detail || item.actions.map((action) => action.label).join(" · ") || this.tr("chrome.commandNotices"),
      command: "",
      output: item.detail,
      ok: item.tone !== "error",
      at: Date.now(),
      source: "user",
      noticeId: item.id,
    };
  }


  pickedCommand() {
    return this.visibleCommands().find((item) => item.id === this.commandPick);
  }


  pickedNotice(): StatusNotice | null {
    const pick = this.pickedCommand();
    if (!pick?.noticeId) return null;
    return this.statusNotices.find((item) => item.id === pick.noticeId) ?? null;
  }


  statusNotice(id: StatusNoticeId) {
    return this.statusNotices.find((item) => item.id === id) ?? null;
  }


  runStatusNoticeAction(id: StatusNoticeId, action: string) {
    if (id === "conflicts" || id === "progress") {
      if (action === "abort") void this.mutate({ action: "abort" });
      else if (action === "skip") void this.mutate({ action: "skip" });
      else if (action === "continue") {
        if (this.progress === "rebase") void this.openContinue();
        else void this.mutate({ action: "continue" });
      }
      return;
    }
    if (id === "bisect") {
      const verb = action === "abort" ? "reset" : action;
      if (verb === "good" || verb === "bad" || verb === "skip" || verb === "reset") {
        void this.mutate({ action: "bisect", verb, rev: "" }).then(() => this.loadFacts(true));
      }
      return;
    }
    if (id === "error") {
      if (action === "close") this.closeError();
      else if (action === "stash") void this.stashAndRetry();
      else if (action === "removeLock") void this.removeIndexLockFromError();
      return;
    }
    if (id === "clone-done" && action === "open") {
      const path = this.cloneDone;
      this.cloneDone = null;
      if (path) void this.openRepo(path);
      return;
    }
    if (id === "update" && action === "open") {
      this.openUpdatePanel(false);
    }
  }



  commandClock(at: number) {
    return new Date(at).toLocaleTimeString(this.activeLocale === "zh" ? "zh-CN" : "en-GB", { hour: "2-digit", minute: "2-digit", hour12: false });
  }



  commandStamp(at: number) {
    return new Date(at).toLocaleString(this.activeLocale === "zh" ? "zh-CN" : "en-GB", { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
  }



  seedSampleCommands() {
    if (this.inApp() || this.labPage || this.commandLog.length > 0) return;
    const now = Date.now();
    const samples: Array<Omit<CommandEntry, "id">> = [
      { title: this.tr("chrome.commandFetchFrom", { name: "origin" }), summary: "Already up to date", command: "git fetch --prune origin", output: "Already up to date", ok: true, at: now - 4 * 60 * 1000, source: "user" },
      { title: this.tr("chrome.commandPushTo", { branch: "rewrite/tauri", remote: "origin" }), summary: "Updated 'origin/rewrite/tauri'", command: "git push --force-with-lease origin", output: "To github.com:example/awegit.git\n   abc1234..def5678  rewrite/tauri -> rewrite/tauri", ok: true, at: now - 12 * 60 * 1000, source: "user" },
      { title: this.tr("chrome.commandFetchFrom", { name: "origin" }), summary: "Already up to date", command: "git fetch --prune origin", output: "Already up to date", ok: true, at: now - 40 * 60 * 1000, source: "background" },
    ];
    this.commandLog = samples.map((item) => ({ ...item, id: ++this.commandSeq }));
    this.commandPick = this.commandLog[0]?.id ?? 0;
  }



  placeCommandLog() {
    return placeCommandLog(this);
  }



  branchItems(): MenuItem[] {
    return branchItems(this);
  }



  openCommandLog(prefer?: CommandFilter | StatusNoticeId) {
    return openCommandLog(this, prefer);
  }



  showCommandFilter(next: CommandFilter) {
    return showCommandFilter(this, next);
  }



  async mutate(request: Record<string, unknown>, source: "user" | "background" = "user", retryStash = false, targetPath = this.repoPath(), expectedDiff = this.patchExpectation(String(request.file ?? "")), expectedBranch = this.snapshot?.branch) {
    request = JSON.parse(JSON.stringify(request));
    if (["stashPop", "stashApply", "stashDrop", "stashRename", "stashBranch", "stashPatch"].includes(String(request.action))) {
      const selected = this.refs?.stashes.find((stash) => stash.name === request.name || (!request.name && stash.name === "stash@{0}"));
      if (selected?.id) request.name = selected.id;
    }
    if (request.action === "stagePaths" && !this.progress && !this.conflicted) {
      const value = await enqueueStage(this, "mutate", { request }, source);
      return value ? "completed" as const : "failed" as const;
    }
    if (request.action === "stashPatch") {
      const path = targetPath, name = String(request.name ?? ""), openGen = this.openGen;
      const gen = ++this.dialogLoadGen;
      this.dialog = "output";
      this.commandOutput = this.tr("chrome.reading");
      this.dialogLoading = "output";
      const current = () => this.viewing(path) && this.openGen === openGen && this.dialogLoadGen === gen && this.dialog === "output";
      try {
        const output = await invoke<string>("stash_patch", { path, rev: name });
        if (current()) this.commandOutput = output;
      } catch (error) { if (current()) this.actionError = this.message(error); }
      finally { if (this.dialogLoadGen === gen) this.dialogLoading = null; }
      return;
    }
    const operation = traceOperation();
    const path = targetPath;
    const openGen = this.openGen;
    const current = () => openGen === this.openGen && this.viewing(path);
    if (!this.backend() || !path) return;
    const background = source === "background";
    const action = String(request.action ?? "");
    let refreshStageDiff = false;
    if (!background && ["fetch", "pull", "pullRef"].includes(action)) this.cancelAutomaticFetch();
    // Menus and shortcuts obey the same restrictions as the sync toolbar.
    if (["fetch", "pull", "pullRef", "push", "pushRef", "pushRefs"].includes(action)) {
      const kind = action === "pullRef" ? "pull" : action === "pushRef" || action === "pushRefs" ? "push" : action as "fetch" | "pull" | "push";
      if (this.viewing(path) && this.syncDisabled(kind)) return;
    }
    if (!background && this.viewing(path) && this.progress && this.startsFlow(action)) {
      // A paused rebase, merge, cherry-pick, or revert owns HEAD until it ends.
      this.actionError = this.tr("chrome.finishFlowFirst");
      return;
    }
    if (!background) {
      this.userWrites += 1;
    }
    const startedAt = performance.now();
    let started = false;
    try {
      if (background && this.busy) return;
      if (!background) this.actionError = null;
      if (!background) this.stashRetry = null;
      if (!background) this.mergeConflictRestore = false;
      const described = this.describeRequest(request);
      const dialogBefore = this.dialog;
      if (!background && dialogBefore && dialogBefore !== "prefs" && dialogBefore !== "worktree"
          && !(dialogBefore === "remoteRefspecs" && action === "setRemoteRefspecs")) this.dialog = null;
      const dialogAfter = this.dialog;
      const refreshContext = this.needsContext(action);
      const followSubmodules = this.settings.updateSubmodulesOnCheckout && (action === "checkout" || action === "checkoutRemote") && (this.refs?.submodules.length ?? 0) > 0;
      if (!background) {
        this.startWork(described.title, path);
        started = true;
      } else {
        this.backgroundJobs[this.jobKey(path)] = { label: described.title, percent: null, depth: 1 };
      }
      let report: (StatusSnapshot & import("../operation-flow").MutationResult) | null = null;
      const backendStarted = performance.now();
      let backendFinished = 0;
      const executionLog = (output: string) => {
        const now = performance.now();
        const backend = Math.round((backendFinished || now) - backendStarted);
        const refresh = backendFinished ? Math.round(now - backendFinished) : 0;
        return `${output.trim()}\n\n[AweGit] backend=${backend} ms; refresh=${refresh} ms; wait=${Math.round(backendStarted - startedAt)} ms; total=${Math.round(now - startedAt)} ms`.trim();
      };
      try {
        report = await invoke<StatusSnapshot & import("../operation-flow").MutationResult>("mutate", { path, request, retryStash, __taskLabel: described.title,
          ...(["push", "pull", "importPatch", "applyPatch"].includes(action) ? { __branch: expectedBranch } : {}),
          ...(patchActions.has(action) ? { __expectedDiff: expectedDiff } : {}),
            ...(action === "resolve" && request.side === "text" ? (() => {
              const file = String(request.file ?? "");
              const version = this.mergeFile === file ? this.mergeVersion : this.selectedPath === file ? this.conflictPreview?.version ?? "" : "";
              return version ? { __expectedConflict: { file: request.file, version } } : {};
            })() : {}) }, undefined, operation);
        backendFinished = performance.now();
        const value = report;
        const output = value.output ?? "";
        // A foreground write started while this was running will paint the later status itself.
        const superseded = background && this.busy;
        if (current() && !superseded) {
          if (value.path && value.staged && value.unstaged) this.applySnapshot(value);
          if (refreshContext && value.refreshScope !== "status") {
            const deferHistory = background && action === "fetch";
            this.scheduleAuxiliary(value.refreshAreas ?? areasFor(action), operation, deferHistory);
          }
          if (!background && this.viewing(path)) {
            if (action === "stagePaths") refreshStageDiff = true;
            else refreshStageDiff = areasFor(action).some((area) => area === "worktree" || area === "index");
          }
        }
        // Only a Git error from this action fails it.
        if (value.outcome === "failed" || (value.outcome === "conflict" && value.error)) throw new Error(value.error || value.log || "Git conflict");
        if (current() && ["fetch", "pull", "pullRef"].includes(action)) void this.checkSubmoduleRemote();
        if (current() && ["addRemote", "removeRemote", "setRemoteUrl", "setUpstream"].includes(action)) {
          ++this.submoduleRemoteRequest;
          this.submoduleRemote = { repo: "", rows: [], pending: false, error: "" };
        }
        if (followSubmodules) {
          const follow = await invoke<StatusSnapshot & import("../operation-flow").MutationResult>("mutate", { path, request: { action: "submoduleUpdate" } }, undefined, operation);
          if (follow.outcome === "failed") {
            // Keep a submodule lock report so the same confirmation can remove
            // it and retry the checkout that triggered the automatic update.
            if (follow.staleLock) report = follow;
            throw new Error(follow.error || follow.log);
          }
          if (this.viewing(path)) {
            this.applySnapshot(follow);
            if (follow.refreshScope !== "status") this.scheduleAuxiliary(follow.refreshAreas ?? areasFor("submoduleUpdate"), operation);
          }
          this.recordCommand("submoduleUpdate", this.describeRequest({ action: "submoduleUpdate" }), follow.log ?? "", true, "background");
        }
        this.noteActivity(`${action}${output ? " output" : " ok"}`);
        this.recordCommand(action, described, executionLog(value.log || output), true, source);
        const restoreConflict = !background && this.viewing(path) && !superseded && this.conflictCount > 0 && this.flowConflictAction(action);
        if (!background && current() && this.dialog === dialogAfter) {
          if (restoreConflict) {
            // The operation finished, but the local changes it kept conflict with the result.
            this.mergeConflictRestore = true;
            this.commandOutput = (value.log ?? "").trim();
            this.dialog = "mergeConflict";
            this.actionError = null;
            this.stashRetry = null;
          } else if (dialogBefore === "prefs" || (dialogBefore === "worktree" && !(action === "removeWorktree" && output))) {
            // Dialogs with their own action flows keep their current form.
          } else if (output) {
            this.commandOutput = output;
            this.dialog = "output";
          } else {
            this.dialog = null;
          }
        }
        finishWorktreeMutation(this, request, value, current() && this.dialog === dialogAfter);
        return "completed" as const;
      } catch (error) {
        if (!backendFinished) backendFinished = performance.now();
        const text = this.message(error);
        this.noteActivity(`${String(request.action ?? "")} failed`);
        if (current() && !(background && this.busy)) {
          try {
            const status = await invoke<StatusSnapshot>("workspace_status", { path }, undefined, operation);
            if (!current()) return "failed" as const;
            this.applySnapshot(status);
            if (refreshContext) this.scheduleAuxiliary(areasFor(action), operation);
          } catch {
            /* keep the action error */
          }
          if (report?.staleLock) {
            // A killed Git process left index.lock; offer to remove it and retry.
            this.confirmStaleLock(path, report.staleLock, () => this.mutate(request, source, retryStash));
          } else if (this.shouldShowMergeConflict(action, text)) {
            this.mergeConflictRestore = false;
            this.commandOutput = text.trim();
            this.dialog = "mergeConflict";
            this.actionError = null;
            this.stashRetry = null;
          } else {
            this.actionError = text;
            this.stashRetry = this.stashBlocked(action, text) ? { request, source } : null;
            if (action === "stageHunk" && this.settings.ignoreSpace) this.actionError = `${this.actionError} ${this.tr("dialog.spaceHint")}`;
          }
        }
        this.recordCommand(action, described, executionLog([text, report?.log].filter(Boolean).join("\n\n")), false, source);
        return this.conflictCount > 0 ? "conflict" as const : "failed" as const;
      } finally {
        if (started) this.stopWork(path);
        if (background) delete this.backgroundJobs[this.jobKey(path)];
      }
    } finally {
      if (!background) this.userWrites -= 1;
      if (refreshStageDiff && this.viewing(path)) void this.loadDiff();
    }
  }



  closeError() {
    this.actionError = null;
    this.stashRetry = null;
    this.errorCopied = false;
  }



  copyError() {
    if (!this.actionError) return;
    this.copyText(this.actionError);
    this.errorCopied = true;
    window.setTimeout(() => (this.errorCopied = false), 1500);
  }


  /** True when git refused a write because the work tree has changes it would overwrite. */
  stashBlocked(action: string, text: string) {
    const retryable = ["checkout", "checkoutRemote", "merge", "mergeWorktree", "pull", "pullRef", "rebase", "rebaseInteractive", "cherryPick", "revert", "stashApply", "stashPop", "applyPatch", "continue", "gitFlowFinish"];
    if (!retryable.includes(action)) return false;
    const lower = text.toLowerCase();
    return lower.includes("would be overwritten") || lower.includes("please commit your changes") || lower.includes("please move or remove");
  }


  /** Stash what blocked the last write, then run that write again. */
  async stashAndRetry() {
    const pending = this.stashRetry;
    if (!pending) return;
    this.stashRetry = null;
    const request = { ...pending.request };
    // A new stash renumbers stash@{n}, so pin the entry this write targeted by commit id.
    const name = typeof request.name === "string" ? request.name : "";
    if (name.startsWith("stash@{") && (request.action === "stashApply" || request.action === "stashPop")) {
      const stash = (this.refs?.stashes ?? []).find((item) => item.name === name);
      if (stash?.id) request.name = stash.id;
    }
    await this.mutate(request, pending.source, true);
  }



  confirmStaleLock(path: string, lock: { path: string; ageSecs: number }, retry: () => unknown) {
    this.actionError = null;
    this.stashRetry = null;
    this.ask(this.tr("dialog.staleLockBlocked"), this.tr("dialog.staleLockBlockedBody"),
      () => void this.removeStaleLock(path, lock.path, retry), [], {
        subject: lock.path,
        detail: this.tr("dialog.staleLockAge", { seconds: String(lock.ageSecs) }),
        danger: true,
        confirmLabel: this.tr("dialog.removeLockAndRetry"),
      });
  }

  /** Remove the index.lock a killed Git command left, then run the blocked write again. */
  async removeStaleLock(path: string, lock: string, retry: () => unknown) {
    try {
      await invoke("remove_stale_lock", { path, lock });
    } catch (error) {
      this.actionError = this.message(error);
      return;
    }
    await retry();
  }


  /** Name the lock a failed action hit, even when it is too recent for the automatic prompt. */
  async removeIndexLockFromError() {
    const path = this.repoPath();
    const error = this.actionError;
    if (!path || !error) return;
    let lock: { path: string; ageSecs: number } | null;
    try {
      lock = await invoke<{ path: string; ageSecs: number } | null>("stale_index_lock", { path, error, allowActive: true });
    } catch (cause) {
      this.actionError = this.message(cause);
      return;
    }
    if (!lock) {
      this.actionError = this.tr("dialog.noIndexLock");
      return;
    }
    const found = lock;
    this.actionError = null;
    this.stashRetry = null;
    this.ask(this.tr("dialog.indexLockRemove"), this.tr("dialog.indexLockRemoveBody"),
      () => void this.removeIndexLock(path, found.path), [], {
        subject: found.path,
        detail: this.tr("dialog.staleLockAge", { seconds: String(found.ageSecs) }),
        danger: true,
        confirmLabel: this.tr("dialog.removeLock"),
      });
  }

  /** Remove a lock the user named, independent of the write that failed. */
  async removeIndexLock(path: string, lock: string) {
    try {
      await invoke("remove_stale_lock", { path, lock, allowActive: true });
    } catch (error) {
      this.actionError = this.message(error);
      return;
    }
    await this.refresh("status", true);
  }



  automaticFetchState(key: string) {
    let state = this.automaticFetchStates.get(key);
    if (!state) {
      state = { lastAttemptAt: 0, nextAttemptAt: 0, failures: 0, pending: false };
      this.automaticFetchStates.set(key, state);
      while (this.automaticFetchStates.size > 32) this.automaticFetchStates.delete(this.automaticFetchStates.keys().next().value!);
    }
    return state;
  }

  automaticFetchRemote(): string | null | undefined {
    const refs = this.refs;
    if (!refs || refs.remotes.length === 0) return undefined;
    if (this.settings.fetchAllRemotes) return null;
    const current = refs.branches.find((branch) => branch.current);
    const upstream = current?.upstream ?? "";
    const upstreamRemote = [...refs.remotes]
      .sort((left, right) => right.name.length - left.name.length)
      .find((remote) => upstream.startsWith(`${remote.name}/`));
    return upstreamRemote?.name ?? refs.remotes[0]?.name;
  }

  automaticFetchBackoff(failures: number) {
    return Math.min(AUTOMATIC_FETCH_MAX_BACKOFF_MS, 60 * 1000 * 2 ** Math.max(0, failures - 1));
  }

  noteAutomaticFetchAttempt(key: string) {
    const state = this.automaticFetchState(key);
    state.lastAttemptAt = Date.now();
    state.pending = false;
  }

  noteAutomaticFetchResult(key: string, result: unknown) {
    const state = this.automaticFetchState(key);
    if (state.lastAttemptAt === 0) state.lastAttemptAt = Date.now();
    state.pending = false;
    if (result === "completed") {
      state.failures = 0;
      state.nextAttemptAt = 0;
      return;
    }
    state.failures = Math.min(8, state.failures + 1);
    const delay = this.automaticFetchBackoff(state.failures);
    state.nextAttemptAt = Date.now() + delay;
    state.pending = true;
    if (this.settings.fetchAutomatically && this.mode === "live" && this.jobKey(this.repoPath()) === key && this.automaticFetchTimer === null) {
      this.scheduleAutomaticFetch(delay);
    }
  }

  requestAutomaticFetch(reason: "ready" | "focus" | "periodic" | "idle" = "ready") {
    if (!this.settings.fetchAutomatically || this.mode !== "live") return;
    const path = this.repoPath();
    const key = this.jobKey(path);
    if (!path || !key || !this.snapshot) return;
    const state = this.automaticFetchState(key);
    if (reason === "idle" && !state.pending) return;
    const now = Date.now();
    if (state.nextAttemptAt > now) {
      if (this.automaticFetchTimer === null && this.jobKey(this.repoPath()) === key) {
        this.scheduleAutomaticFetch(state.nextAttemptAt - now);
      }
      return;
    }
    const minimum = reason === "focus" || (reason === "ready" && state.lastAttemptAt > 0) ? AUTOMATIC_FETCH_FOCUS_STALE_MS
      : reason === "periodic" ? AUTOMATIC_FETCH_INTERVAL_MS : 0;
    if (state.lastAttemptAt > 0 && now - state.lastAttemptAt < minimum) return;
    if (!this.refs || this.automaticFetchRemote() === undefined) {
      state.pending = true;
      return;
    }
    if (this.busy || this.refreshing || this.userWrites > 0 || this.dialog === "pull" || this.backgroundFetch.has(key)) {
      state.pending = true;
      return;
    }
    if (this.automaticFetchTimer === null) this.scheduleAutomaticFetch();
  }

  doFetch(source: "user" | "background" = "user") {
    const path = this.repoPath();
    const key = this.jobKey(path);
    const remote = source === "background" ? this.automaticFetchRemote() : this.settings.fetchAllRemotes ? null : this.refs?.remotes[0]?.name ?? null;
    if (source === "background" && remote === undefined) {
      if (key) this.automaticFetchState(key).pending = true;
      return;
    }
    const request = { action: "fetch", remote: remote ?? null, prune: this.settings.fetchPrune, tags: this.settings.fetchTags };
    if (source !== "background") {
      return this.mutate(request, source).then((result) => {
        if (key && result !== undefined) this.noteAutomaticFetchResult(key, result);
        return result;
      }, (error) => {
        if (key) this.noteAutomaticFetchResult(key, "failed");
        throw error;
      });
    }
    if (!key || this.backgroundFetch.has(key) || this.busy || this.refreshing || this.userWrites > 0 || this.dialog === "pull") {
      if (key) this.automaticFetchState(key).pending = true;
      return;
    }
    this.noteAutomaticFetchAttempt(key);
    this.backgroundFetch.add(key);
    return this.mutate(request, source).then((result) => {
      this.noteAutomaticFetchResult(key, result);
      return result;
    }, (error) => {
      this.noteAutomaticFetchResult(key, "failed");
      throw error;
    }).finally(() => {
      this.backgroundFetch.delete(key);
      if (this.viewing(path)) {
        this.replayWatch();
        this.requestAutomaticFetch("idle");
      }
    });
  }

  async checkSubmoduleRemote(submodule?: string) {
    const path = this.repoPath();
    if (!path || !this.backend() || this.refs?.submodules.length === 0) return;
    const repo = this.jobKey(path);
    const openGen = this.openGen;
    const previous = this.submoduleRemote.repo === repo ? this.submoduleRemote.rows : [];
    const request = ++this.submoduleRemoteRequest;
    const current = () => request === this.submoduleRemoteRequest && openGen === this.openGen && this.viewing(path);
    this.submoduleRemote = { repo, rows: previous, pending: true, error: "" };
    try {
      const rows = await invoke<SubmoduleRemoteRow[]>("submodule_remote_status", { path, submodule });
      if (!current()) return;
      this.submoduleRemote = {
        repo, rows: submodule ? [...previous.filter((row) => row.path !== submodule), ...rows] : rows, pending: false, error: "",
      };
    } catch (error) {
      if (current()) {
        this.submoduleRemote = { repo, rows: submodule ? previous.filter((row) => row.path !== submodule) : [], pending: false, error: this.message(error) };
      }
    } finally {
      if (request === this.submoduleRemoteRequest && this.submoduleRemote.pending) {
        this.submoduleRemote = { ...this.submoduleRemote, pending: false };
      }
    }
  }

  cancelAutomaticFetch() {
    if (this.automaticFetchTimer !== null) clearTimeout(this.automaticFetchTimer);
    this.automaticFetchTimer = null;
  }

  scheduleAutomaticFetch(delay = AUTOMATIC_FETCH_DELAY_MS) {
    if (this.automaticFetchTimer !== null) return;
    const path = this.repoPath();
    const gen = this.openGen;
    this.automaticFetchTimer = setTimeout(() => {
      this.automaticFetchTimer = null;
      if (gen === this.openGen && this.viewing(path) && this.settings.fetchAutomatically) void this.doFetch("background");
    }, delay);
  }


  doPull() {
    return this.mutate({ action: "pull", rebase: this.settings.pullRebase, autostash: true });
  }


  /** Pull/merge-style writes that leave unmerged paths get Fork-style conflict dialog. */
  shouldShowMergeConflict(action: string, text: string) {
    if (action === "mergeWorktree") return this.conflictCount > 0;
    const ops = new Set(["pull", "pullRef", "merge", "rebase", "rebaseInteractive", "cherryPick", "revert", "stashPop", "stashApply", "continue", "skip", "gitFlowFinish"]);
    if (!ops.has(action)) return false;
    if (this.conflictCount > 0) return true;
    const lower = text.toLowerCase();
    // Git mentions "conflict resolution" when a pick becomes empty. That is
    // guidance about a possible cause, not evidence of an unmerged index.
    if (lower.includes("the previous cherry-pick is now empty")) return false;
    return /conflict|fix conflicts|merge failed|could not apply|needs merge|unmerged (paths|files)|merging is not possible|自动合并失败/.test(lower);
  }


  /** Label for the composer button while an operation is paused. */
  flowLabel() {
    if (this.progress === "rebase") return this.tr("chrome.continueRebase");
    if (this.progress === "merge") return this.tr("chrome.finishMerge");
    if (this.progress === "cherryPick") return this.tr("chrome.continueCherryPick");
    if (this.progress === "revert") return this.tr("chrome.continueRevert");
    if (this.progress === "am") return this.tr("dialog.continuePatchImport");
    return this.tr("chrome.commit");
  }


  /** Continue the paused operation instead of creating a separate commit. */
  continueFlow() {
    if (!this.progress) return;
    if (this.continueBlockReason) {
      this.reportComposerBlock(this.continueBlockReason);
      return;
    }
    if (this.progress === "rebase") return this.openContinue();
    return this.mutate({ action: "continue" });
  }


  /** Show which commit the paused rebase is replaying before asking for a message. */
  async openContinue() {
    if (this.continueBlockReason) {
      this.reportComposerBlock(this.continueBlockReason);
      return;
    }
    this.draft = "";
    this.editContinue = false;
    this.continueDetail = null;
    this.dialog = "continue";
    if (this.mode !== "live") return;
    const path = this.repoPath();
    if (!path) return;
    try {
      const detail = await invoke<CommitDetail>("commit_detail", { path, id: "REBASE_HEAD" });
      if (this.dialog === "continue" && this.viewing(path)) {
        this.continueDetail = { author: detail.author, summary: detail.summary };
      }
    } catch {
      /* a rebase without REBASE_HEAD has no commit to show */
    }
  }


  /** Writes that start a new flow; a paused flow owns HEAD until it ends. */
  startsFlow(action: string) {
    return ["pull", "pullRef", "merge", "mergeWorktree", "rebase", "rebaseInteractive", "cherryPick", "revert", "checkout", "checkoutRemote", "reset", "reword", "squash", "stashBranch", "gitFlowStart", "gitFlowFinish", "importPatch"].includes(action);
  }


  /** Writes whose autostash can conflict after the operation itself finished. */
  flowConflictAction(action: string) {
    return ["pull", "pullRef", "merge", "mergeWorktree", "rebase", "rebaseInteractive", "checkout", "checkoutRemote", "cherryPick", "revert", "continue", "skip", "abort", "squash", "gitFlowFinish"].includes(action);
  }


  doPush() {
    const current = this.refs?.branches.find((branch) => branch.current);
    const remote = this.refs?.remotes[0]?.name ?? null;
    return this.mutate({
      action: "push",
      remote,
      setUpstream: !current?.upstream,
      tags: this.settings.pushAllTags,
      forceWithLease: this.settings.forceWithLease,
      killerPush: this.settings.killerPush,
      rebase: this.settings.pullRebase,
    });
  }



  async applyStash(name: string) {
    const pinned = this.refs?.stashes.find((stash) => stash.name === name || stash.id === name)?.id ?? name;
    // Git pop drops only after a successful apply; a conflicted entry stays intact.
    return this.mutate({ action: this.settings.applyStashDelete ? "stashPop" : "stashApply", name: pinned });
  }


  confirmApplyStash(name: string, summary: string) {
    const pinned = this.refs?.stashes.find((stash) => stash.name === name || stash.id === name)?.id ?? name;
    const apply = this.bindMutation({ action: this.settings.applyStashDelete ? "stashPop" : "stashApply", name: pinned });
    const note = this.settings.applyStashDelete
      ? this.tr("dialog.applyStashDeleteNote")
      : this.tr("dialog.applyStashKeepNote");
    this.ask(this.tr("dialog.applyStash"), this.tr("dialog.applyStashBody"), () => void apply(), [], { subject: summary, detail: note });
  }


  confirmPopStash(name?: string) {
    const stash = name ? this.refs?.stashes.find((item) => item.name === name || item.id === name) : this.refs?.stashes[0];
    if (!stash && !name) {
      void this.mutate({ action: "stashPop" });
      return;
    }
    const summary = stash?.summary || name || "";
    const pop = this.bindMutation({ action: "stashPop", name: stash?.id ?? name });
    this.ask(this.tr("dialog.popStash"), this.tr("dialog.popStashBody"), () => void pop(), [], { subject: summary });
  }


  openReset(rev: string, summary = "") {
    this.draft = rev;
    this.draftExtra = summary;
    this.resetMode = "soft";
    this.dialog = "reset";
  }


  confirmReset(rev: string, mode: "soft" | "mixed" | "hard", summary = "") {
    const short = rev.slice(0, 7);
    const target = summary ? `${short} "${summary}"` : short;
    const title = this.tr(`dialog.${mode}Reset`);
    const body = this.tr(`dialog.${mode}ResetBody`);
    const reset = this.bindMutation({ action: "reset", rev, mode });
    this.ask(title, body, () => void reset(), [], { subject: target, danger: mode === "hard" });
  }



  confirmRevert(id: string, summary: string) {
    const subject = `${id.slice(0, 7)} ${summary}`.trim();
    const options = $state({ commit: true, message: `revert: ${summary}\n\nThis reverts commit ${id}.` });
    const path = this.repoPath();
    this.ask(this.tr("dialog.revert"), this.tr("dialog.revertBody"), () => void this.mutate({
      action: "revert", rev: id, noCommit: !options.commit, message: options.message,
    }, "user", false, path), [], { subject, revert: options, confirmLabel: this.tr("menu.revert") });
  }



  adoptSettings(value: Settings, resetHistory = false) {
    this.prefsBaseline = value;
    const recovery = value.recoveryNotice === "recovered-backup"
      ? "chrome.settingsRecovered"
      : value.recoveryNotice === "reset-corrupt" ? "chrome.settingsResetCorrupt" : "";
    this.settings = this.withSourceRoots({
      ...this.defaultSettings,
      ...value,
      recent: value.recent ?? [],
      recentRepoPins: value.recentRepoPins ?? [],
      workspaces: (value.workspaces ?? []).map((item) => {
        const savedTabs = item.openTabs?.length ? item.openTabs : item.repositories ?? [];
        const selected = savedTabs[Math.min(item.selectedTab, savedTabs.length - 1)];
        const repositories = this.dedupeRepos(item.repositories ?? []);
        const openTabs = this.dedupeRepos(item.openTabs ?? []);
        const tabs = openTabs.length ? openTabs : repositories;
        return {
          ...item,
          repositories,
          openTabs,
          selectedTab: Math.max(0, tabs.findIndex((path) => this.jobKey(path) === this.jobKey(selected))),
          tabWidth: item.tabWidth || workspaceTabWidth(repositories.length || openTabs.length),
        };
      }),
      commands: (value.commands ?? []).map((item) => ({ ...item, prompt: item.prompt ?? "", shared: item.shared !== false, repo: item.repo ?? "" })),
      shortcuts: value.shortcuts ?? {},
      expandedGroups: value.expandedGroups ?? [],
      accounts: (value.accounts ?? []).map((item) => ({
        ...item,
        login: item.login ?? "",
        name: item.name ?? "",
        email: item.email ?? "",
        avatarUrl: item.avatarUrl ?? "",
        defaultForHost: item.defaultForHost ?? false,
      })),
      tabLabels: value.tabLabels ?? [],
      tabColors: value.tabColors ?? [],
      pinnedRefs: value.pinnedRefs ?? [],
      sourceDirectories: value.sourceDirectories ?? [],
      groupNames: value.groupNames ?? [],
    });
    configureShortcuts(this.settings.shortcuts);
    applyCommitTypes(this);
    this.syncRecentWorkspace();
    if (recovery) this.settings = { ...this.settings, recoveryNotice: "" };
    if (!this.settings.dateFormat.trim()) this.settings = { ...this.settings, dateFormat: "dd MMM yyyy" };
    if (!this.settings.proxyType) this.settings = { ...this.settings, proxyType: "http" };
    if (this.settings.aiLanguage !== "zh" && this.settings.aiLanguage !== "en") {
      const legacy = this.settings.aiLanguage.trim();
      this.settings = { ...this.settings, aiLanguage: /^(en|english)$/i.test(legacy) ? "en" : "zh" };
    }
    if (this.settings.aiPromptStyle !== "long") this.settings = { ...this.settings, aiPromptStyle: "short" };
    if (!isCommitType(this.settings.commitType)) this.settings = { ...this.settings, commitType: this.preferredCommitType() };
    if (!this.settings.errorLogDays) this.settings = { ...this.settings, errorLogDays: 7 };
    this.settings = {
      ...this.settings,
      commitRowHeight: boundedSetting(this.settings.commitRowHeight, 30, 20, 80),
      commitSubjectFontSize: boundedSetting(this.settings.commitSubjectFontSize, 17, 8, 32),
      commitAuthorFontSize: boundedSetting(this.settings.commitAuthorFontSize, 14, 8, 24),
      commitShaFontSize: boundedSetting(this.settings.commitShaFontSize, 14, 8, 24),
      commitTimeFontSize: boundedSetting(this.settings.commitTimeFontSize, 15, 8, 24),
      changesRowHeight: boundedSetting(this.settings.changesRowHeight, 28, 20, 80),
      changesFontSize: boundedSetting(this.settings.changesFontSize, 14, 8, 32),
      changesMetaFontSize: boundedSetting(this.settings.changesMetaFontSize, 11, 8, 24),
      changesIndentCh: boundedDecimalSetting(this.settings.changesIndentCh, 0.8, 0.2, 4),
      detailBodyFontSize: boundedSetting(this.settings.detailBodyFontSize, 14, 8, 32),
      detailTabFontSize: boundedSetting(this.settings.detailTabFontSize, 13, 8, 32),
      detailMetaFontSize: boundedSetting(this.settings.detailMetaFontSize, 12, 8, 24),
      sidebarFontSize: boundedSetting(this.settings.sidebarFontSize, 20, 8, 32),
      sidebarSectionFontSize: boundedSetting(this.settings.sidebarSectionFontSize, 16, 8, 24),
    };
    this.pruneErrorLog();
    if (!this.snapshot && isCommitType(this.settings.commitType)) this.commitType = this.settings.commitType;
    const limit = Math.min(100000, Math.max(1, this.settings.maxCommits || 500));
    if (resetHistory || this.logLimit === 500) this.logLimit = limit;
    this.signOff = this.settings.signOff;
    this.showPendingUpdate(false);
    if (recovery && !this.actionError) this.actionError = this.tr(recovery);
  }

  showPendingUpdate(force: boolean) {
    const value = this.pendingUpdate;
    if (!value) {
      if (force) this.updateNotice = null;
      return;
    }
    if (!force && value.appVersion && value.appVersion === this.settings.dismissedUpdate) {
      this.updateNotice = null;
      if (this.updatePhase === "available") this.updatePhase = "idle";
      return;
    }
    if (this.updateNotice && (this.updateNotice.appVersion !== value.appVersion || this.updateNotice.downloadUrl !== value.downloadUrl)) {
      this.updatePercent = null;
      this.updateReceived = 0;
      this.updateTotal = 0;
      this.updateSpeed = null;
    }
    this.updateNotice = value;
    if (this.updatePhase === "idle") this.updatePhase = "available";
  }

  private updateDay(value = new Date()) {
    return `${value.getFullYear()}-${value.getMonth()}-${value.getDate()}`;
  }

  private scheduleDailyUpdateCheck() {
    if (this.updateCheckTimer !== null) clearTimeout(this.updateCheckTimer);
    const now = new Date();
    const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
    const delay = Math.max(1000, next.getTime() - now.getTime());
    this.updateCheckTimer = setTimeout(() => {
      this.updateCheckTimer = null;
      this.checkUpdateForCurrentDay();
      this.scheduleDailyUpdateCheck();
    }, delay);
  }

  private stopDailyUpdateCheck() {
    if (this.updateCheckTimer === null) return;
    clearTimeout(this.updateCheckTimer);
    this.updateCheckTimer = null;
  }

  private checkUpdateForCurrentDay() {
    const day = this.updateDay();
    if (day === this.updateCheckDay) return;
    if (this.updateCheckInFlight || this.updateBusy) return;
    this.updateCheckDay = day;
    void this.checkForUpdateInBackground();
  }

  private finishUpdateCheck(generation = this.updateCheckGen) {
    if (generation !== this.updateCheckGen) return;
    this.updateCheckInFlight = false;
    if (this.updateCheckDay !== this.updateDay()) queueMicrotask(() => this.checkUpdateForCurrentDay());
  }

  private async checkForUpdateInBackground() {
    if (this.updateCheckInFlight || this.updateBusy) return;
    this.updateCheckInFlight = true;
    const generation = this.updateCheckGen;
    try {
      const value = await invoke<UpdateNotice | null>("check_for_update");
      this.updateCheckedAt = Date.now();
      this.pendingUpdate = value;
      if (!value) {
        this.updateNotice = null;
        if (this.updatePhase === "available") this.updatePhase = "idle";
        return;
      }
      if (this.updatePhase !== "available") this.updatePhase = "idle";
      this.showPendingUpdate(false);
    } catch {
      // Automatic checks stay quiet. The next day boundary or a manual check can retry.
    } finally {
      this.finishUpdateCheck(generation);
    }
  }

  updateStatusLine = $derived.by(() => {
    if (this.updatePhase === "checking") return this.tr("chrome.updateChecking");
    if (this.updatePhase === "current") return this.tr("chrome.updateCurrent", { version: this.appVersion });
    if (this.updatePhase === "available" && this.updateNotice) return this.tr("chrome.updateAvailable", { name: `AweGit ${this.updateNotice.appVersion}` });
    if (this.updatePhase === "downloading") return this.updatePercent == null ? this.tr("chrome.updateDownloading") : this.tr("chrome.updateProgress", { percent: String(this.updatePercent) });
    if (this.updatePhase === "verifying") return this.tr("chrome.updateVerifying");
    if (this.updatePhase === "ready") return this.tr("chrome.updateStarted");
    if (this.updatePhase === "cancelled") return this.tr("chrome.updateCancelled");
    if (this.updatePhase === "error") return this.updateMessage;
    return "";
  });

  openUpdatePanel(check = true) {
    this.dialog = "update";
    if (!check || this.updateBusy || this.updateCheckInFlight || this.updatePhase === "checking") return;
    if (this.updateNotice) return;
    void this.checkForUpdate();
  }

  async checkForUpdate() {
    if (this.updateCheckInFlight || this.updatePhase === "checking" || this.updateBusy) return;
    this.updateCheckInFlight = true;
    this.updateCheckDay = this.updateDay();
    const generation = ++this.updateCheckGen;
    this.updatePhase = "checking";
    this.updateMessage = this.tr("chrome.updateChecking");
    this.updatePercent = null;
    this.updateReceived = 0;
    this.updateTotal = 0;
    this.updateSpeed = null;
    try {
      const value = await invoke<UpdateNotice | null>("check_for_update");
      if (generation !== this.updateCheckGen) return;
      this.updateCheckedAt = Date.now();
      this.pendingUpdate = value;
      if (!value) {
        this.updateNotice = null;
        this.updatePhase = "current";
        this.updateMessage = this.tr("chrome.updateCurrent", { version: this.appVersion });
        return;
      }
      this.updateNotice = value;
      this.updatePhase = "available";
      this.updateMessage = "";
    } catch (error) {
      if (generation !== this.updateCheckGen) return;
      this.updatePhase = "error";
      this.updateMessage = this.message(error);
    } finally {
      this.finishUpdateCheck(generation);
    }
  }

  /**
   * A brand-new install asks once. Mark it seen before later saves, and show the
   * prompt only from the main window after startup finishes.
   */
  takeFeaturesIntro() {
    if (!this.inApp() || this.labPage || this.standalone) return false;
    if (this.settings.featuresIntro !== "pending") return false;
    this.settings = { ...this.settings, featuresIntro: "seen" };
    return true;
  }

  /**
   * A brand-new install prepares these once, in the background: accounts already
   * signed in on this machine, Fork settings if present, the AI endpoint, and
   * killer push. Nothing here blocks startup, and a failure is ignored. The older
   * one-time guide prompt is folded in so a new install sees no setup dialog.
   */
  takeFirstRunSetup() {
    if (!this.inApp() || this.labPage || this.standalone) return false;
    if (this.settings.onboarding !== "pending") return false;
    this.settings = { ...this.settings, onboarding: "seen", featuresIntro: "seen" };
    return true;
  }

  async runFirstRunSetup() {
    await this.syncAccounts().catch(() => {});
    await this.importFork(null, false).catch(() => {});
    this.forkImportNote = "";
    this.settings = {
      ...this.settings,
      killerPush: true,
      aiEnabled: true,
      aiBaseUrl: this.settings.aiBaseUrl || "https://api.x.ai/v1",
    };
    await this.savePrefs(false).catch(() => {});
  }

  openFeaturesPage() {
    if (this.inApp()) void openUrl(featuresPageUrl);
    else window.open(featuresPageUrl, "_blank", "noopener");
  }

  dismissUpdate() {
    this.updateCheckGen++;
    this.updateCheckInFlight = false;
    const version = this.updateNotice?.appVersion ?? "";
    this.updateNotice = null;
    this.updatePhase = "idle";
    this.updateMessage = "";
    this.updatePercent = null;
    this.updateReceived = 0;
    this.updateTotal = 0;
    this.updateSpeed = null;
    if (this.dialog === "update") this.dialog = null;
    if (!version) return;
    this.settings = { ...this.settings, dismissedUpdate: version };
    void this.savePrefs(false);
  }

  async installUpdate() {
    const notice = this.updateNotice;
    if (!notice || this.updateBusy) return;
    if (!notice.installable || !notice.downloadUrl) {
      const url = notice.downloadUrl || notice.releaseUrl;
      if (url) void openUrl(url);
      return;
    }
    this.updateBusy = true;
    this.updatePhase = "downloading";
    this.updatePercent = null;
    this.updateReceived = 0;
    this.updateTotal = 0;
    this.updateSpeed = null;
    this.updateSpeedAt = 0;
    this.updateSpeedBytes = 0;
    this.updateCancelling = false;
    this.updateCancelRequested = false;
    this.updateMessage = this.tr("chrome.updateDownloading");
    try {
      await invoke("download_update", { url: notice.downloadUrl, sha256: notice.sha256 ?? "", silent: this.settings.silentInstall !== false });
      this.updatePhase = "ready";
      this.updatePercent = 100;
      this.updateMessage = this.tr("chrome.updateStarted");
    } catch (error) {
      if (this.updateCancelRequested) {
        this.updatePhase = "cancelled";
        this.updatePercent = null;
        this.updateMessage = this.tr("chrome.updateCancelled");
      } else {
        this.updatePhase = "error";
        this.updateMessage = this.message(error);
      }
    } finally {
      this.updateBusy = false;
      this.updateCancelling = false;
      this.updateCancelRequested = false;
      this.checkUpdateForCurrentDay();
    }
  }

  cancelUpdate() {
    if (this.updatePhase !== "downloading" || this.updateCancelling) return;
    this.updateCancelling = true;
    invoke("cancel_update").catch(() => {});
  }

  noteUpdateProgress(progress: UpdateProgress) {
    if (progress.phase === "verifying" && this.updatePhase === "downloading") {
      this.updatePhase = "verifying";
      this.updatePercent = 100;
    }
    if (progress.phase === "downloading") this.updatePercent = progress.percent;
    if (progress.total > 0) this.updateTotal = progress.total;
    this.updateReceived = progress.received;
    const now = performance.now();
    if (!this.updateSpeedAt) {
      this.updateSpeedAt = now;
      this.updateSpeedBytes = progress.received;
      return;
    }
    const elapsed = now - this.updateSpeedAt;
    if (elapsed >= 500) {
      this.updateSpeed = Math.max(0, ((progress.received - this.updateSpeedBytes) * 1000) / elapsed);
      this.updateSpeedAt = now;
      this.updateSpeedBytes = progress.received;
    }
  }



  /** Discover accounts already signed in on this machine. The caller asks the user first. */
  async syncAccounts(): Promise<number> {
    const before = $state.snapshot(this.settings) as Settings;
    const saved = await invoke<Settings>("sync_accounts");
    const same = this.same.bind(this);
    const merged = mergeFields(this.settings, before, saved, same);
    const synced = {
      accounts: mergeResponse(this.settings.accounts, before.accounts, saved.accounts, same),
      githubToken: merged.githubToken,
      gitlabToken: merged.gitlabToken,
      bitbucketToken: merged.bitbucketToken,
      azureToken: merged.azureToken,
    };
    this.settings = { ...this.settings, ...synced };
    // The backend already saved these fields. Preserve unrelated settings and
    // write only edits made locally while the synchronization was in flight.
    const persisted = {
      accounts: saved.accounts,
      githubToken: saved.githubToken,
      gitlabToken: saved.gitlabToken,
      bitbucketToken: saved.bitbucketToken,
      azureToken: saved.azureToken,
    };
    this.prefsBaseline = { ...(this.prefsBaseline ?? before), ...persisted };
    if (!same(synced, persisted)) await this.savePrefs(false);
    return saved.accounts.length;
  }

  async importFork(path?: string | null, select = true) {
    if (!this.inApp()) return;
    const before = $state.snapshot(this.settings) as Settings;
    try {
      const result = await invoke<ForkImport>("import_fork_settings", { path: path || null });
      this.adoptSettings(mergeResponse(this.settings, before, result.settings, (a, b) => this.same(a, b)), true);
      this.prefsBaseline = result.settings;
      void this.savePrefs(false);
      this.forkImportNote = this.tr("dialog.forkImported", {
        preferences: String(result.preferences),
        repositories: String(result.repositories),
        workspaces: String(result.workspaces),
      });
      if (select && this.settings.currentWorkspace) await this.selectWorkspace();
      if (select && this.mode === "live") void this.loadContext();
    } catch (error) {
      const text = this.message(error);
      this.forkImportNote = text.includes("fork-settings-missing") ? this.tr("dialog.forkMissing") : text;
    }
  }



  async importForkFile() {
    if (!this.inApp()) return;
    try {
      const file = await invoke<string | null>("pick_file", { initial: this.settingsPath || null });
      if (file) await this.importFork(file);
    } catch (error) {
      this.forkImportNote = this.message(error);
    }
  }

  async exportSettingsBackup() {
    if (!this.backend() || this.exportingSettings) return;
    this.exportingSettings = true;
    this.settingsBackupNote = "";
    try {
      // Write pending edits first so the copy matches what the dialog shows.
      await this.savePrefs(false);
      const target = await invoke<string | null>("export_settings_backup");
      if (target) this.settingsBackupNote = this.tr("dialog.settingsExported", { path: target });
    } catch (error) {
      const text = this.message(error);
      this.settingsBackupNote = text.includes("settings-missing") ? this.tr("dialog.settingsMissing") : text;
    } finally {
      this.exportingSettings = false;
    }
  }



  /** `full` adds the ignored files and LFS list, which take seconds in a large work tree. */
  async loadFacts(force = false, full = false) {
    if (!this.backend() || this.mode !== "live") return null;
    const path = this.repoPath() ?? "";
    const openGen = this.openGen, statusGen = this.statusGen;
    const current = () => this.viewing(path) && this.openGen === openGen && this.statusGen === statusGen;
    if (!force && this.facts && this.factsPath === path) return this.facts;
    try {
      const value = await invoke<RepoFacts>("repo_facts", { path, full });
      if (!current()) return null;
      const kept = !full && this.facts && this.factsPath === path ? { ignored: this.facts.ignored, lfs: this.facts.lfs } : {};
      this.facts = { ...value, ...kept };
      this.factsPath = path;
      return this.facts;
    } catch (error) {
      if (current()) this.actionError = this.message(error);
      return null;
    }
  }



  preferredCommitType(): CommitType {
    if (isCommitType(this.settings.commitType)) return this.settings.commitType;
    return commitTypesOf(this.settings.commitTypes)[0]?.name ?? "feat";
  }


  /** Types offered by the composer, in display order. Empty settings mean the built-in list. */
  commitTypeList() {
    return commitTypesOf(this.settings.commitTypes);
  }


  commitTypeColor(type: string) {
    return this.commitTypeList().find((item) => item.name === type)?.color ?? commitTypesOf(undefined)[0].color;
  }


  /** Custom description, or the translated built-in one. Custom types without a label have none. */
  commitTypeLabel(type: string) {
    const label = this.commitTypeList().find((item) => item.name === type)?.label;
    if (label) return label;
    return isBuiltinCommitType(type) ? this.tr(typeMessageKey(type)) : "";
  }


  rememberCommitType(type: CommitType) {
    this.commitType = type;
    if (this.settings.commitType === type) return;
    this.settings = { ...this.settings, commitType: type };
    void this.savePrefs(false);
  }


  addCommitType(name: string, color: string, label = "") {
    return addCommitType(this, name, color, label);
  }


  renameCommitType(from: string, to: string) {
    return renameCommitType(this, from, to);
  }


  setCommitTypeField(name: string, field: "color" | "label", value: string) {
    return setCommitTypeField(this, name, field, value);
  }


  removeCommitType(name: string) {
    return removeCommitType(this, name);
  }


  resetCommitTypes() {
    return resetCommitTypes(this);
  }


  applySubject(text: string) {
    const split = splitSubject(text);
    if (split.type) this.rememberCommitType(split.type);
    this.summary = split.text;
    this.fitSummary();
  }


  normalizeSummary() {
    const split = splitSubject(this.summary);
    if (!split.peeled) return;
    if (split.type) this.rememberCommitType(split.type);
    this.summary = split.text;
  }


  fitSummary() {
    if (this.summary.length > this.summaryRoom) this.summary = this.summary.slice(0, this.summaryRoom);
  }


  async fillFromMessage(text: string) {
    return fillFromMessage(this, text);
  }



  async fillTemplate() {
    return fillTemplate(this);
  }



  splitConflicts(working: string): MergePiece[] {
    return splitConflicts(this, working);
  }



  joinedPieces(pieces: MergePiece[]) {
    return joinedPieces(this, pieces);
  }



  hunkIncludes(pick: MergePick, side: "ours" | "theirs") {
    return hunkIncludes(pick, side);
  }

  chosenHunkText(piece: Extract<MergePiece, { kind: "hunk" }>) {
    return chosenHunkText(piece);
  }



  bisectMark(id: string) {
    return bisectMark(this, id);
  }



  pullRequestUrl(branch: string) {
    return pullRequestUrl(this, branch);
  }



  commitWeb(id: string) {
    return commitWeb(this, id);
  }



  requestCheckout(name: string) {
    return requestCheckout(this, name);
  }



  /** Double-click checkout uses the backend's durable automatic stash. */
  async quickCheckout(name: string, remote?: { remote: string; branch: string }) {
    return quickCheckout(this, name, remote);
  }



  reopenClosed() {
    return reopenClosed(this);
  }



  async previewCherry(rev: string, record: boolean, summary = "") {
    return previewCherry(this, rev, record, summary);
  }



  async pastePatch() {
    return pastePatch(this);
  }

  openPatchImport(text = "") {
    this.patchFile = "";
    this.patchCommit = false;
    this.draft = text;
    this.dialog = "patch";
  }

  openPatchExport(first: string, last = first) {
    this.draft = first;
    this.draftExtra = last;
    this.dialog = "exportPatch";
  }

  async openRemoteRefspecs(name: string) {
    const path = this.repoPath();
    this.draft = name;
    this.draftExtra = "";
    this.draftUser = "";
    this.refspecsBefore = null;
    this.dialog = "remoteRefspecs";
    this.dialogLoading = "remoteRefspecs";
    const gen = ++this.dialogLoadGen;
    try {
      const values = await invoke<import("./types").RemoteRefspecs>("remote_refspecs", { path, name });
      if (this.dialogLoadGen !== gen || !this.viewing(path)) return;
      this.refspecsBefore = values;
      this.draftExtra = values.fetch.join("\n");
      this.draftUser = values.push.join("\n");
    } catch (error) {
      if (this.dialogLoadGen === gen && this.viewing(path)) this.actionError = this.message(error);
    } finally {
      if (this.dialogLoadGen === gen) this.dialogLoading = null;
    }
  }

  pushRefsDisabled(kind: import("./types").PushRefsKind) {
    return this.mode !== "live" || this.syncDisabled("push") || !this.refs?.remotes.length || !this.refs[kind].length;
  }

  openPushRefs(kind: import("./types").PushRefsKind, name?: string) {
    if (this.pushRefsDisabled(kind)) return;
    const remotes = this.refs?.remotes ?? [];
    const branch = this.refs?.branches.find((item) => kind === "branches" && name ? item.name === name : item.current);
    const upstream = remotes.filter((row) => branch?.upstream?.startsWith(`${row.name}/`))
      .sort((left, right) => right.name.length - left.name.length)[0];
    this.draft = upstream?.name ?? remotes.find((row) => row.name === "origin")?.name ?? remotes[0]?.name ?? "";
    this.pushRefsKind = kind;
    this.pushRefsSelected = new Set(name ? [name] : []);
    this.pushRefsQuery = "";
    this.pushRefsUpstream = false;
    this.syncForce = kind === "branches" && this.settings.forceWithLease;
    this.dialog = "pushRefs";
  }



  toggleFold(id: string) {
    const toggled = new Set(this.mergeCollapse.toggled);
    if (!toggled.delete(id)) toggled.add(id);
    this.applyMergeCollapse({ all: this.mergeCollapse.all, toggled });
  }


  setMergeCollapseAll(all: boolean) {
    this.applyMergeCollapse(all ? { all, toggled: new Set() } : expandedHistory);
    this.rememberHistoryFilter();
  }


  mergeCollapsed(id: string) {
    return mergeCollapsed(this.mergeCollapse, id);
  }


  hiddenMergePath(id: string) {
    const hidden = (this.mode === "sample" ? this.sampleFold : this.liveFold).hiddenBy;
    if (hidden.size === 0) return undefined;
    const path = hidden.get(id);
    if (path) return path;
    const parent = this.refs?.stashes.find((row) => (row.id || row.name) === id)?.parent;
    if (!parent) return undefined;
    const sha = parent.length < (this.commitsLive[0]?.id.length ?? 0)
      ? this.commitsLive.find((row) => row.id.startsWith(parent))?.id
      : parent;
    return sha ? hidden.get(sha) : undefined;
  }


  private applyMergeCollapse(collapse: MergeCollapse) {
    this.mergeCollapse = collapse;
    const owner = this.selectedCommit ? this.hiddenMergePath(this.selectedCommit)?.first : undefined;
    if (!owner) return;
    if (this.mode === "sample") this.selectSample(owner);
    else void this.selectCommit(owner);
  }



  tabText(path: string) {
    return tabText(this, path);
  }



  tabDisplay(path: string) {
    return tabDisplay(this, path);
  }



  tabColor(path: string) {
    return tabColor(this, path);
  }



  pairSetting(list: string[], path: string, value: string) {
    return pairSetting(this, list, path, value);
  }



  setLayout(next: "list" | "tree" | "combined") {
    return setLayout(this, next);
  }


  setConflictsOnly(on: boolean) {
    return setConflictsOnly(this, on);
  }


  showSideRefs() {
    return showSideRefs(this);
  }


  showSideSearch() {
    return showSideSearch(this);
  }


  queueCommitSearch() {
    return queueCommitSearch(this);
  }


  pickCommitSearch(field: "message" | "author" | "path" | "diff") {
    return pickCommitSearch(this, field);
  }


  pickCommitScope(scope: "repository" | "branch") {
    return pickCommitScope(this, scope);
  }



  async toggleFakeIgnore() {
    return toggleFakeIgnore(this);
  }



  fileViewMenu(): MenuItem[] {
    return fileViewMenu(this);
  }



  openFileView(event: MouseEvent) {
    return openFileView(this, event);
  }



  async searchContent(kind: string, needle: string) {
    return searchContent(this, kind, needle);
  }



  togglePin(name: string) {
    const key = `${this.snapshot?.path ?? ""}\t${name}`;
    const pinnedRefs = this.settings.pinnedRefs.includes(key) ? this.settings.pinnedRefs.filter((item) => item !== key) : [...this.settings.pinnedRefs, key];
    this.settings = { ...this.settings, pinnedRefs };
    void this.savePrefs(false);
  }



  moveHunk(delta: number) {
    return moveHunk(this, delta);
  }



  copyPatch(indexes?: number[]) {
    return copyPatch(this, indexes);
  }



  groupLabel(folder: string) {
    return groupLabel(this, folder);
  }



  confirmSync(kind: "fetch" | "pull" | "push") {
    if (this.syncDisabled(kind)) return;
    return confirmSync(this, kind);
  }



  toggleSyncDialog(kind: "fetch" | "pull" | "push") {
    if (kind === "fetch") this.settings = { ...this.settings, fetchDialogs: !this.settings.fetchDialogs };
    else if (kind === "pull") this.settings = { ...this.settings, pullDialogs: !this.settings.pullDialogs };
    else this.settings = { ...this.settings, pushDialogs: !this.settings.pushDialogs };
    void this.savePrefs(false);
  }



  /** The remote branch a pull should default to after the remote changes. */
  pullBranchFor(remoteName: string) {
    const remote = this.refs?.remotes.find((item) => item.name === remoteName);
    const branches = remote?.branches ?? [];
    const upstream = this.refs?.branches.find((branch) => branch.current)?.upstream ?? "";
    const fromUpstream = upstream.startsWith(`${remoteName}/`) ? upstream.slice(remoteName.length + 1) : "";
    const same = this.snapshot?.branch ?? "";
    return [fromUpstream, same].find((name) => name && branches.includes(name)) ?? branches[0] ?? same;
  }



  /** The name an added remote gets: derived from its URL and kept unique. */
  remoteName() {
    const base = remoteNameFromUrl(this.draftExtra);
    const taken = new Set((this.refs?.remotes ?? []).map((remote) => remote.name));
    let name = base;
    for (let index = 2; taken.has(name); index += 1) name = `${base}-${index}`;
    return name;
  }



  splitRemoteRef(ref: string) {
    const remote = this.refs?.remotes.find((item) => ref.startsWith(`${item.name}/`));
    return remote ? { remote: remote.name, branch: ref.slice(remote.name.length + 1) } : null;
  }



  /** Where a push goes: the picked remote branch, the upstream, or a new branch on the first remote. */
  pushTarget(local: string, to: string) {
    if (to) {
      const picked = this.splitRemoteRef(to);
      if (!picked) return null;
      // A remote-only target means "the local branch with the same name".
      return { ...picked, setUpstream: !picked.branch };
    }
    const upstream = this.refs?.branches.find((branch) => branch.name === local)?.upstream ?? "";
    const known = upstream ? this.splitRemoteRef(upstream) : null;
    if (known) return { ...known, setUpstream: false };
    const first = this.refs?.remotes[0]?.name;
    return first ? { remote: first, branch: local, setUpstream: true } : null;
  }



  /** The remote tab the target belongs to. */
  pushRemoteName() {
    return this.splitRemoteRef(this.pushTo)?.remote ?? this.refs?.remotes[0]?.name ?? "";
  }



  /** Target on one remote: its upstream branch, else the same local name, else a new branch. */
  pushTargetOn(remote: string) {
    const known = this.splitRemoteRef(this.refs?.branches.find((branch) => branch.name === this.pushBranch)?.upstream ?? "");
    if (known?.remote === remote) return `${remote}/${known.branch}`;
    const branches = this.refs?.remotes.find((item) => item.name === remote)?.branches ?? [];
    return branches.includes(this.pushBranch) ? `${remote}/${this.pushBranch}` : `${remote}/`;
  }



  /** Branches offered under the selected remote tab; a same-name new branch when the remote has none. */
  pushBranchOptions() {
    const remotes = this.refs?.remotes ?? [];
    const remote = remotes.find((item) => item.name === this.pushRemoteName());
    if (!remote) return [];
    const options = remote.branches.map((branch) => ({ value: `${remote.name}/${branch}`, label: branch }));
    if (!remote.branches.includes(this.pushBranch)) options.unshift({ value: `${remote.name}/`, label: this.tr("dialog.pushNewBranch", { name: this.pushBranch }) });
    return options;
  }



  selectPushRemote(remote: string) {
    this.pushCustom = null;
    this.pushTo = this.pushTargetOn(remote);
  }



  /** Reset the target to the upstream branch, or the same name on the first remote. */
  resetPushTarget() {
    this.pushCustom = null;
    const known = this.splitRemoteRef(this.refs?.branches.find((branch) => branch.name === this.pushBranch)?.upstream ?? "");
    const remote = known?.remote ?? this.refs?.remotes[0]?.name ?? "";
    this.pushTo = remote ? this.pushTargetOn(remote) : "";
  }



  matchesQuery(value: string, query: string) {
    const needle = query.trim().toLowerCase();
    return !needle || value.toLowerCase().includes(needle);
  }



  searchQuery(key: SearchKey) {
    return { recent: this.recentQuery, side: this.sideQuery, commit: this.commitQuery, file: this.fileQuery, detail: this.detailQuery }[key];
  }



  closeSearch(key: SearchKey) {
    this.searchOpen[key] = false;
    if (key === "recent") this.recentQuery = "";
    else if (key === "side") this.sideQuery = "";
    else if (key === "commit") this.commitQuery = "";
    else if (key === "detail") this.detailQuery = "";
    else this.fileQuery = "";
  }



  toggleSearch(key: SearchKey) {
    if (this.searchOpen[key]) this.closeSearch(key);
    else this.searchOpen[key] = true;
  }



  searchKeys(key: SearchKey, event: KeyboardEvent) {
    if (event.isComposing || shortcut(event) !== "exit") return;
    event.preventDefault();
    event.stopPropagation();
    this.closeSearch(key);
    document.querySelector<HTMLButtonElement>(`[data-panel-search-toggle="${key}"]`)?.focus();
  }

  shortcutTitle(label: string, action: Shortcut) {
    this.settings.shortcuts;
    const key = shortcutLabel(action);
    return key ? `${label} (${key})` : label;
  }



  searchBlur(key: SearchKey) {
    if (!this.searchQuery(key).trim()) this.searchOpen[key] = false;
  }



  focusOnMount(node: HTMLInputElement) {
    node.focus();
  }



  focusWhen(node: HTMLInputElement, on: boolean) {
    if (on) node.focus();
  }



  fitMenu(node: HTMLElement, spot: { x: number; y: number; anchorTop?: number; anchorLeft?: number }) {
    const place = (next: { x: number; y: number; anchorTop?: number; anchorLeft?: number }) => {
      const margin = 8;
      const { width, height } = node.getBoundingClientRect();
      let left = next.x;
      let top = next.y;
      if (left + width > window.innerWidth - margin) {
        const flipped = next.anchorLeft !== undefined ? next.anchorLeft - width + 4 : Number.NaN;
        left = Number.isFinite(flipped) && flipped >= margin ? flipped : window.innerWidth - width - margin;
      }
      if (top + height > window.innerHeight - margin) {
        top = next.anchorTop !== undefined && next.anchorTop - height - 2 >= margin ? next.anchorTop - height - 2 : window.innerHeight - height - margin;
      }
      node.style.left = `${Math.max(margin, left)}px`;
      node.style.top = `${Math.max(margin, top)}px`;
    };
    place(spot);
    return { update: place };
  }



  openMenu(event: MouseEvent, items: MenuItem[]) {
    event.preventDefault();
    event.stopPropagation();
    this.submenu = null;
    this.menuOpener = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    this.menu = { x: Math.min(event.clientX, window.innerWidth - 240), y: Math.min(event.clientY, window.innerHeight - 40), items };
  }



  dismissMenu(restore = true) {
    const opener = this.menuOpener;
    this.menu = null;
    this.submenu = null;
    this.menuOpener = null;
    if (!restore || !opener) return;
    requestAnimationFrame(() => {
      if (!opener.isConnected) return;
      const active = document.activeElement;
      if (!active || active === document.body) opener.focus();
    });
  }



  ask(title: string, body: string, run: (selectedFiles?: string[]) => void, files: string[] = [], extras: Pick<ConfirmAsk, "subject" | "detail" | "danger" | "focusConfirm" | "confirmLabel" | "revert" | "selectedFiles"> = {}) {
    return ask(this, title, body, run, files, extras);
  }



  liveOnly(run: () => void) {
    return liveOnly(this, run);
  }



  refKind(label: string) {
    return refKind(this, label);
  }



  branchRefLabels(labels: string[]) {
    return branchRefLabels(this, labels);
  }



  refLabels(labels: string[]) {
    return refLabels(this, labels);
  }



  plainRefLabels(labels: string[]) {
    return plainRefLabels(this, labels);
  }



  stashParts(summary: string, refs: string[] = []) {
    return stashParts(summary, refs);
  }



  exactRefs() {
    return exactRefs(this);
  }


  soloBranch(name: string) {
    return soloBranch(this, name);
  }


  toggleHistoryScope() {
    return toggleHistoryScope(this);
  }


  clearHistoryFilter() {
    return clearHistoryFilter(this);
  }



  isCommitUnpushed(commit: { unpushed?: boolean; refs?: string[]; badges?: string[]; id?: string }) {
    return isCommitUnpushed(this, commit);
  }



  async showReflog() {
    return showReflog(this);
  }



  async openTreeFile(file: string) {
    return openTreeFile(this, file);
  }



  async openForge(kind: "notes" | "pulls") {
    return openForge(this, kind);
  }

  forgeGen = 0;
  mergePreviewGen = 0;

  async markNotifications(ids: string[]) {
    const gen = this.forgeGen;
    const selected = new Set(ids);
    const removed = this.notices.filter((notice) => selected.has(notice.id));
    this.notices = this.notices.filter((notice) => !selected.has(notice.id));
    if (this.mode !== "live") return;
    await Promise.all(removed.map(async (notice) => {
      try { await invoke("mark_notification", { id: notice.id, __taskLabel: this.tr("dialog.markRead") }); }
      catch (error) {
        if (this.forgeGen !== gen) return;
        if (!this.notices.some((item) => item.id === notice.id)) this.notices = [...this.notices, notice];
        this.actionError = this.message(error);
      }
    }));
  }



  fitImage(event: Event) {
    return fitImage(this, event);
  }



  async paintPixel(left: string, right: string) {
    return paintPixel(this, left, right);
  }



  fileMenu(file: Row, side: Side): MenuItem[] {
    return fileMenu(this, file, side);
  }



  commitMenu(commit: { id: string; summary: string; parents?: readonly string[] }): MenuItem[] {
    return commitMenu(this, commit);
  }



  reflogMenu(row: { id: string; selector: string }): MenuItem[] {
    return reflogMenu(this, row);
  }



  setRebaseVerb(rev: string, verb: string) {
    return setRebaseVerb(this, rev, verb);
  }



  async rememberRepo(path: string) {
    const historySize = Math.max(12, this.settings.recentWorkspaceLimit, this.settings.recent.length);
    const recent = this.dedupeRepos([path, ...this.settings.recent]).slice(0, historySize);
    const currentId = this.settings.currentWorkspace;
    const key = this.jobKey(path);
    const workspaces = this.settings.workspaces.map((workspace) => {
      if (!currentId || currentId === recentWorkspaceId || workspace.id !== currentId) return workspace;
      const openTabs = this.dedupeRepos([...workspace.openTabs, path]);
      const repositories = this.dedupeRepos([...workspace.repositories, path]);
      return {
        ...workspace,
        repositories,
        openTabs,
        selectedTab: Math.max(0, openTabs.findIndex((tab) => this.jobKey(tab) === key)),
        tabWidth: workspaceTabWidth(repositories.length),
      };
    });
    this.settings = { ...this.settings, recent, workspaces };
    this.syncRecentWorkspace(currentId === recentWorkspaceId ? path : undefined);
    await this.savePrefs(false);
  }

  /** Path inside `could not open repository at {path}: missing`. Other open errors stay put. */
  missingRepoPath(text: string) {
    const marker = "could not open repository at ";
    const suffix = ": missing";
    if (!text.startsWith(marker) || !text.endsWith(suffix)) return null;
    const path = text.slice(marker.length, -suffix.length).trim();
    return path || null;
  }

  /** Drop a repository that is gone from the saved lists. Custom commands stay. */
  forgetRepo(path: string) {
    const match = (item: string) => this.pathsMatch(item, path);
    const dropKeyed = (items: string[]) => items.filter((item) => {
      const tab = item.indexOf("\t");
      const head = tab >= 0 ? item.slice(0, tab) : item;
      return !match(head);
    });
    const recent = this.settings.recent.filter((item) => !match(item));
    const workspaces = this.settings.workspaces.map((workspace) => {
      const current = workspace.openTabs[workspace.selectedTab];
      const repositories = workspace.repositories.filter((item) => !match(item));
      const openTabs = workspace.openTabs.filter((item) => !match(item));
      const kept = current && !match(current) ? openTabs.findIndex((item) => this.pathsMatch(item, current)) : -1;
      return {
        ...workspace,
        repositories,
        openTabs,
        selectedTab: kept >= 0 ? kept : 0,
        tabWidth: workspaceTabWidth(repositories.length),
      };
    });
    this.settings = {
      ...this.settings,
      recent,
      recentRepoPins: this.settings.recentRepoPins.filter((pin) => !match(pin.path)),
      workspaces,
      tabLabels: dropKeyed(this.settings.tabLabels),
      tabColors: dropKeyed(this.settings.tabColors),
      pinnedRefs: dropKeyed(this.settings.pinnedRefs),
    };
    this.repos = this.repos.filter((item) => !match(item));
    this.closedTabs = this.closedTabs.filter((item) => !match(item));
    for (const key of [...this.drafts.keys()]) {
      if (match(key)) this.drafts.delete(key);
    }
    if (Object.keys(this.recentStats).some((key) => match(key))) {
      const stats = { ...this.recentStats };
      for (const key of Object.keys(stats)) {
        if (!match(key)) continue;
        delete stats[key];
        this.recentAsked.delete(key);
      }
      this.recentStats = stats;
    }
    this.syncRecentWorkspace();
    void this.savePrefs(false);
  }

  relocateRepo(path: string, destination: string) {
    const match = (value: string) => this.jobKey(value) === this.jobKey(path);
    const replace = (value: string) => match(value) ? destination : value;
    const rewrite = (paths: string[]) => this.dedupeRepos(paths.map(replace));
    const keyed = (items: string[]) => items.map((item) => {
      const tab = item.indexOf("\t");
      return tab < 0 ? replace(item) : replace(item.slice(0, tab)) + item.slice(tab);
    });
    this.settings = {
      ...this.settings,
      recent: rewrite(this.settings.recent),
      recentRepoPins: this.settings.recentRepoPins.map((pin) => ({ ...pin, path: replace(pin.path) })),
      workspaces: this.settings.workspaces.map((workspace) => {
        const openTabs = rewrite(workspace.openTabs);
        return {
          ...workspace,
          repositories: rewrite(workspace.repositories),
          openTabs,
          selectedTab: Math.max(0, openTabs.findIndex((tab) =>
            this.jobKey(tab) === this.jobKey(replace(workspace.openTabs[workspace.selectedTab] ?? "")))),
        };
      }),
      tabLabels: keyed(this.settings.tabLabels),
      tabColors: keyed(this.settings.tabColors),
      pinnedRefs: keyed(this.settings.pinnedRefs),
    };
    this.repos = rewrite(this.repos);
    this.closedTabs = rewrite(this.closedTabs);
    for (const [key, draft] of this.drafts) {
      if (!match(key)) continue;
      this.drafts.delete(key);
      this.drafts.set(destination, draft);
      break;
    }
    if (this.worktreeHistory && match(this.worktreeHistory.path)) {
      this.worktreeHistory = { ...this.worktreeHistory, path: destination };
    }
    this.repositoryViews.delete(this.jobKey(path));
    this.syncRecentWorkspace();
    void this.savePrefs(false);
  }

  /** Show the missing-repository error, then drop that path. Open another tab when this one was on screen. */
  async dropMissingRepo(path: string, text: string, named: string | null = null) {
    this.forgetRepo(path);
    if (named && !this.pathsMatch(named, path)) this.forgetRepo(named);
    const gone = (item: string) => this.pathsMatch(item, path) || (!!named && this.pathsMatch(item, named));
    const viewingFailed = !this.snapshot || gone(this.snapshot.path);
    if (!viewingFailed) return;
    this.snapshot = null;
    this.refs = null;
    this.mode = "error";
    this.loadError = text;
    const next = this.repos.find((item) => !gone(item));
    if (next) await this.openRepo(next);
  }



  quick(event: MouseEvent, dialogName: Dialog, run: () => void) {
    return quick(this, event, dialogName, run);
  }



  async submitCommit(pushAfter = false) {
    return submitCommit(this, pushAfter);
  }



  async suggestMessage() {
    return suggestMessage(this);
  }

  async testAiEndpoint() {
    return testAiEndpoint(this);
  }

  async loadAiModels() {
    return loadAiModels(this);
  }

  togglePromptStyle(event: MouseEvent) {
    return togglePromptStyle(this, event);
  }



  async compareDrops() {
    return compareDrops(this);
  }


  openBaseline(commit: BaselineCommit) {
    if (this.standalone) return openBaselineView(this, commit);
    return this.openBaselineWindow(commit);
  }

  /** The cumulative diff lives in its own window, so the detail pane keeps its tabs. */
  async openBaselineWindow(commit: BaselineCommit) {
    const repo = this.repoPath();
    if (this.mode !== "live" || !repo) return;
    const ok = await invoke<boolean>("commit_on_branch", { path: repo, id: commit.id }).catch(() => false);
    if (!ok) {
      this.actionError = this.tr("chrome.baselineOffBranch");
      return;
    }
    try {
      await invoke("open_window", { view: "baseline", repo, rev: commit.id, base: commit.id });
    } catch (error) {
      this.actionError = this.message(error);
    }
  }

  /** Load the cumulative diff into this window; the lab scenes open it in place. */
  loadBaseline(commit: BaselineCommit) {
    return openBaselineView(this, commit);
  }

  closeBaseline() {
    closeBaselineView(this);
  }

  exitBaseline() {
    return exitBaselineView(this);
  }

  selectBaselineFile(file: string) {
    return loadBaselineFileView(this, file);
  }

  openBaselineFileHistory(file: string) {
    return openBaselineFileHistoryView(this, file);
  }

  closeBaselineFileHistory() {
    return closeBaselineFileHistoryView(this);
  }

  selectBaselineEntry(entry: BaselineEntry | null) {
    return selectBaselineEntryView(this, entry);
  }

  baselineLocalChange(file: string) {
    return baselineLocalChangeView(this, file);
  }

  patchSides(file: string) {
    const baseline = this.baseline;
    if (!baseline) return null;
    const entry = this.baselineEntry;
    const entryKey = entry ? (entry.kind === "commit" ? `commit:${entry.id}` : "worktree") : "cumulative";
    const change = this.commitFiles.find((item) => item.path === file);
    const key = `${baseline.id}:${this.baselineHistory ? entryKey : "files"}:${file}:${change?.previousPath ?? ""}`;
    if (this.patchSidesCache.has(key)) return this.patchSidesCache.get(key) ?? null;
    const value = patchSidesView(this, file);
    this.patchSidesCache.set(key, value);
    return value;
  }

  scheduleBaselineRefresh() {
    return scheduleBaselineRefreshView(this);
  }

  /** Change the cumulative-diff file filters; hiding `.fakeignore` matches needs a fresh list. */
  setBaselineFilter(next: BaselineFilter) {
    const path = this.repoPath();
    const hideChanged = next.hideFakeignore !== this.baselineFilter.hideFakeignore;
    this.baselineFilter = next;
    if (path) saveBaselineFilter(path, next);
    if (hideChanged) {
      void refreshBaselineView(this);
      return;
    }
    if (!this.baseline) return;
    const current = this.historyFile;
    if (current && this.baselineShown.some((file) => file.path === current)) return;
    const first = this.baselineShown[0]?.path ?? null;
    this.historyFile = first;
    if (first) void loadBaselineFileView(this, first);
    else {
      this.historyDiff = null;
      this.patchCache = {};
      this.patchVersion += 1;
    }
  }

  toggleBaselineExtension(extension: string) {
    const picked = this.baselineFilter.extensions;
    this.setBaselineFilter({
      ...this.baselineFilter,
      extensions: picked.includes(extension) ? picked.filter((item) => item !== extension) : [...picked, extension],
    });
  }

  clearBaselineFilter() {
    this.setBaselineFilter({ hideFakeignore: false, extensions: [] });
  }



  async selectCommit(id: string, event?: CommitSelectionEvent) {
    window.clearTimeout(this.commitNavTimer);
    this.commitNavTimer = 0;
    return selectCommit(this, id, event);
  }

  /** Move the highlight now, load the expensive detail once the key repeat settles. */
  selectCommitSoon(id: string) {
    const path = this.repoPath();
    this.commitSelection.clear();
    this.comparePair = null;
    this.closeBaseline();
    this.selectedCommit = id;
    const rowAt = this.historyItems.findIndex((row) => row.id === id);
    if (rowAt >= 0) this.selectedIndex = rowAt;
    this.blameLines = null;
    window.clearTimeout(this.commitNavTimer);
    this.commitNavTimer = window.setTimeout(() => {
      this.commitNavTimer = 0;
      if (this.viewing(path)) void this.selectCommit(id);
    }, 90);
  }



  async pickCommitFile(file: string) {
    return pickCommitFile(this, file);
  }



  async ensurePatch(file: string) {
    return ensurePatch(this, file);
  }



  togglePatch(path: string) {
    return togglePatch(this, path);
  }



  async toggleAllPatches() {
    return toggleAllPatches(this);
  }



  revealSelectedRow() {
    void tick().then(() => document.querySelector<HTMLElement>(".detail-tree .tree-row.selected")?.scrollIntoView({ block: "nearest" }));
  }



  selectChangeFile(path: string) {
    return selectChangeFile(this, path);
  }



  selectTreeFile(path: string) {
    return selectTreeFile(this, path);
  }



  toggleRepoDir(path: string) {
    this.treeCollapsed = this.treeCollapsed.includes(path) ? this.treeCollapsed.filter((item) => item !== path) : [...this.treeCollapsed, path];
  }



  async showFileHistory(file: string) {
    return showFileHistory(this, file);
  }



  async showBlame(file: string) {
    return showBlame(this, file);
  }



  repositoryViews = new Map<string, Pick<ShellState, "snapshot" | "refs" | "commitsLive" | "progress" | "mergeState" | "mergeProgressAutoSummary" | "signOff" | "selectedPath" | "selectedSide" | "selectedCommit" | "commitDetail" | "commitFiles" | "historyFile" | "historyFilter" | "mergeCollapse" | "historyFillPending" | "historyRefreshPending" | "worktreeHistory" | "sideTop" | "historyTop" | "fileTop" | "stagedTop" | "combinedTop" | "commitScrollTop" | "commitListTop" | "diffTop" | "historyDiffTop" | "selectedIndex" | "statusRevision" | "statusObservedRevision" | "stageStatusUnverified" | "contextRevision">>();

  /** Watcher events for a repository that is not on screen. Capped with the view cache. */
  repoWatchNotes = new Map<string, WatchNote>();

  rememberRepositoryView() {
    if (!this.snapshot || this.mode !== "live") return;
    const key = this.jobKey(this.snapshot.path);
    this.repositoryViews.delete(key);
    this.repositoryViews.set(key, {
      snapshot: this.snapshot, refs: this.refs, commitsLive: this.commitsLive, progress: this.progress,
      mergeState: this.mergeState, mergeProgressAutoSummary: this.mergeProgressAutoSummary, signOff: this.signOff,
      selectedPath: this.selectedPath, selectedSide: this.selectedSide, selectedCommit: this.selectedCommit,
      commitDetail: this.commitDetail, commitFiles: this.commitFiles, historyFile: this.historyFile, historyFilter: this.historyFilter,
      mergeCollapse: this.mergeCollapse,
      historyFillPending: this.historyFillPending, historyRefreshPending: this.historyRefreshPending,
      worktreeHistory: this.worktreeHistory,
      sideTop: this.sideTop, historyTop: this.historyTop, fileTop: this.fileTop, stagedTop: this.stagedTop, combinedTop: this.combinedTop,
      commitScrollTop: this.commitScrollTop, commitListTop: this.commitListTop, diffTop: this.diffTop, historyDiffTop: this.historyDiffTop,
      selectedIndex: this.selectedIndex, statusRevision: this.statusRevision, statusObservedRevision: this.statusObservedRevision, stageStatusUnverified: this.stageStatusUnverified, contextRevision: this.contextRevision,
    });
    let rows = [...this.repositoryViews.values()].reduce((sum, view) => sum + view.commitsLive.length + (view.snapshot?.staged.length ?? 0) + (view.snapshot?.unstaged.length ?? 0), 0);
    while (this.repositoryViews.size > 8 || (rows > 100_000 && this.repositoryViews.size > 1)) {
      const oldest = this.repositoryViews.keys().next().value!;
      const view = this.repositoryViews.get(oldest)!;
      rows -= view.commitsLive.length + (view.snapshot?.staged.length ?? 0) + (view.snapshot?.unstaged.length ?? 0);
      this.repositoryViews.delete(oldest);
    }
  }

  noteRepoWatch(path: string, scope: "status" | "full", revision: number, paths: string[] | null | undefined) {
    const key = this.jobKey(path);
    if (!key) return;
    const note = mergeWatchNote(this.repoWatchNotes.get(key) ?? null, scope, revision, paths);
    this.repoWatchNotes.delete(key);
    this.repoWatchNotes.set(key, note);
    while (this.repoWatchNotes.size > 8) {
      const oldest = this.repoWatchNotes.keys().next().value;
      if (!oldest || oldest === key) break;
      this.repoWatchNotes.delete(oldest);
    }
  }

  /** Paint a cold-start snapshot. Revision stays 0 so it cannot pass for a live watcher. */
  showStoredStatus(stored: { path: string; branch: string | null; commitIntent?: { head: string | null; index: string }; staged: StatusSnapshot["staged"]; unstaged: StatusSnapshot["unstaged"]; fingerprint: StatusFingerprint; overflow?: boolean }) {
    if (stored.overflow) return false;
    this.applySnapshot({
      path: stored.path, branch: stored.branch, commitIntent: stored.commitIntent,
      staged: stored.staged, unstaged: stored.unstaged, fingerprint: stored.fingerprint, revision: 0,
    });
    this.stageStatusUnverified = true;
    return this.mode === "live";
  }

  async openRepo(path: string, { file = null, waitForHistory = false }: { file?: string | null; waitForHistory?: boolean } = {}) {
    if (!this.backend() || !path.trim()) return;
    const previousPath = this.repoPath();
    if (!this.viewing(path)) this.commitSelection.clear();
    const stayingOnRepo = !!this.snapshot && this.viewing(path);
    if (!stayingOnRepo) this.cancelAutomaticFetch();
    if (!stayingOnRepo) this.rememberRepositoryView();
    this.dialog = null;
    this.textMerge = false;
    this.confirmAsk = null;
    this.dismissMenu(false);
    this.launchOpen = false;
    this.commandLogOpen = false;
    this.repoPickerOpen = false;
    this.forgeOpen = null;
    const gen = ++this.openGen;
    this.diffToken += 1;
    this.contextGen += 1;
    this.commitSearchGen += 1;
    this.commitQuerySearchGen += 1;
    window.clearTimeout(this.commitQuerySearchTimer);
    this.commitQueryMessageHits = [];
    if (previousPath && !this.viewing(path)) cancelReads(previousPath);
    this.focusPath = path;
    if (this.snapshot?.path && !this.viewing(path)) this.drafts.set(this.snapshot.path, { summary: this.summary, description: this.description, commitType: this.commitType });
    if (!stayingOnRepo) this.openedFrom = path;
    if (!stayingOnRepo) {
      this.closeBaseline();
      this.watchQueued = null; this.watchRevision = 0; this.watchPaths = null;
      const cached = this.repositoryViews.get(this.jobKey(path));
      let restored: { file: string | null } | null = null;
      if (cached) {
        Object.assign(this, cached);
        this.mode = "live";
        // Patch cache and file trees belong to the repository that is open. A saved
        // view only keeps the selection, so drop the previous repository's copies
        // and read the selected commit's file again.
        restored = { file: this.historyFile };
        this.resetCommitView();
        this.historyFile = restored.file;
      }
      else {
        this.worktreeHistory = null;
        this.snapshot = null; this.refs = null; this.commitsLive = []; this.mode = "loading";
        this.historyFillPending = false;
        this.historyRefreshPending = false;
        this.resetCommitView();
        this.selectedPath = null; this.selectedCommit = null; this.commitDetail = null; this.commitFiles = [];
        this.contentHits = null; this.mergeCollapse = expandedHistory;
        this.drops = []; this.comparePair = null;
        this.detailQuery = ""; this.searchOpen.detail = false;
        this.sideTop = 0; this.historyTop = 0;
        this.fileTop = 0; this.stagedTop = 0; this.combinedTop = 0;
        this.commitScrollTop = 0; this.commitListTop = 0;
        this.selectedIndex = 0; this.diffTop = 0; this.blameTop = 0; this.historyDiffTop = 0;
        this.progress = null; this.statusRevision = 0; this.statusObservedRevision = 0; this.stageStatusUnverified = false; this.contextRevision = 0;
        this.mergeState = null;
        this.mergeProgressAutoSummary = "";
        this.signOff = this.settings.signOff;
        if (this.standalone !== "history") this.historyFilter = "";
      }
      this.historyLoading = false;
      this.diff = null; this.diffError = null; this.conflictView = null; this.historyDiff = null;
      this.preview = null; this.imageOld = null; this.imageNew = null; this.blameLines = null;
      const draft = this.drafts.get(path);
      this.summary = draft?.summary ?? ""; this.description = draft?.description ?? "";
      const draftType = draft?.commitType ?? "";
      this.commitType = isCommitType(draftType) ? draftType : this.preferredCommitType();
      this.restoreHistoryFilter(path);
      this.normalizeSummary();
      if (restored && this.selectedCommit) {
        if (this.historyTab === "tree") void this.openHistoryTab("tree");
        else if (restored.file) void this.ensurePatch(restored.file);
      }
    }
    if (file) this.historyFilter = file;
    let historyRead: Promise<void> | undefined;
    const startHistory = (force: boolean) => {
      if (historyRead || (!force && this.commitsLive.length > 0 && this.refs)) return;
      historyRead = this.loadContext().catch((error) => {
        if (gen === this.openGen && this.viewing(path)) this.actionError = this.message(error);
      });
    };
    const running = (this.jobs[this.jobKey(path)]?.depth ?? 0) > 0;
    let stopAt = path;
    this.actionError = null;
    this.stashRetry = null;
    let held = false;
    try {
      const painted = () => this.mode === "live" && !!this.snapshot && (this.viewing(path) || this.viewing(this.snapshot.path));
      if (!stayingOnRepo && !this.refs) startHistory(true);
      if (!stayingOnRepo && !painted() && !this.labPage) {
        try {
          const stored = await invoke<Parameters<ShellState["showStoredStatus"]>[0] | null>("load_status_cache", { path });
          if (gen !== this.openGen) return;
          if (stored) this.showStoredStatus(stored);
        } catch {
          /* a missing cache still opens from a live read */
        }
      }
      if (!stayingOnRepo && painted()) {
        // The list on screen is usable. A fingerprint stat must not keep the window in the open latch.
        this.focusPath = null;
        let keepHistory = false;
        let plan: ReturnType<typeof planStatusRefresh> = { kind: "full" };
        if (!this.stageStatusUnverified) try {
          const probe = await invoke<StatusProbe>("status_probe", { path });
          if (gen !== this.openGen) return;
          const previous = this.snapshot?.fingerprint;
          const note = this.repoWatchNotes.get(this.jobKey(this.snapshot?.path ?? path)) ?? null;
          const headSame = !!previous && previous.head === probe.fingerprint.head && previous.refId === probe.fingerprint.refId
            && (previous.submoduleSum ?? "") === (probe.fingerprint.submoduleSum ?? "")
            && (previous.worktreeSum ?? "") === (probe.fingerprint.worktreeSum ?? "");
          keepHistory = headSame && probe.watcherAlive && this.contextRevision >= (note?.scope === "full" ? note.revision : 0)
            && (probe.revision <= this.statusRevision || (note?.scope === "status" && note.revision >= probe.revision));
          plan = planStatusRefresh({
            fingerprint: previous,
            seen: this.statusRevision,
            unverified: this.stageStatusUnverified,
            probe,
            note,
          });
        } catch {
          plan = { kind: "full" };
        }
        if (gen !== this.openGen) return;
        this.armOpenExtras(path, gen);
        // Commits do not wait on the work tree. A quiet index can still have history,
        // and a painted status cache does not include the commit list.
        startHistory(!keepHistory || this.commitsLive.length === 0 || !this.refs);
        this.stageStatusUnverified = true;
        void this.refresh("status", true, plan.kind === "paths" ? plan.paths : null);
        return;
      }
      if (!running) {
        held = true;
        this.startWork(this.tr("chrome.open"), path);
      }
      if (!stayingOnRepo) startHistory(true);
      const value = await invoke<StatusSnapshot>("workspace_status", { path });
      if (gen !== this.openGen) return;
      this.aliasJob(path, value.path);
      stopAt = value.path;
      if (!stayingOnRepo && path !== value.path && !this.drafts.has(path)) {
        const draft = this.drafts.get(value.path);
        if (draft) {
          this.summary = draft.summary;
          this.description = draft.description;
          const type = draft.commitType ?? "";
          this.commitType = isCommitType(type) ? type : this.preferredCommitType();
          this.normalizeSummary();
        }
      }
      this.applySnapshot(value);
      if (!historyRead && !file && this.standalone !== "history") this.historyFilter = "";
      startHistory(true);
      if (this.standalone !== "merge") void this.loadDiff();
      this.armOpenExtras(path, gen);
    } catch (error) {
      if (gen !== this.openGen) return;
      const named = this.missingRepoPath(this.rawError(error));
      const text = this.message(error);
      this.actionError = text;
      if (!this.snapshot) {
        this.mode = "error";
        this.loadError = text;
      }
      if (named) await this.dropMissingRepo(path, text, named);
    } finally {
      if (held) this.stopWork(stopAt);
      if (gen === this.openGen) {
        this.focusPath = null;
        queueHistoryFill(this);
      }
      if (waitForHistory) await historyRead;
    }
  }

  /** Watcher, locks, and the commit template. None of these may sit in front of the first paint. */
  armOpenExtras(path: string, gen: number) {
    // Arming the watcher walks tracked directories. On a huge repository that
    // must not hold up the first paint. Changes before it arms are rare and recover
    // on the next refresh.
    void invoke("watch_repository", { path: this.repoPath() }).catch(() => {});
    void invoke<{ available: boolean }>("lfs_locks", { path: this.repoPath(), list: false })
      .then((locks) => {
        if (gen === this.openGen) this.lfsAvailable = locks.available;
      })
      .catch(() => {
        if (gen === this.openGen) this.lfsAvailable = false;
      });
    void this.rememberRepo(this.snapshot?.path ?? path);
    this.facts = null;
    this.factsPath = "";
    void this.fillTemplate();
  }

  composeTool(path: string, args: string) {
    return composeTool(this, path, args);
  }



  applyToolSettings() {
    return applyToolSettings(this);
  }



  detectingTerminalClis = $state(false);

  async detectTerminalClis(silent = false) {
    if (this.detectingTerminalClis) return;
    this.detectingTerminalClis = true;
    if (!silent) this.actionError = null;
    try {
      const clis = this.settings.terminalClis.map(({ id, name, path }) => ({ id, name, path }));
      const found = await invoke<Record<string, string>>("detect_terminal_clis", { clis });
      this.settings.terminalCliFound = currentDetection(found, clis, this.settings.terminalClis, cliTarget);
      await this.savePrefs(false);
    } catch (error) {
      if (!silent) this.actionError = this.message(error);
    } finally {
      this.detectingTerminalClis = false;
    }
  }

  addTerminalCli() {
    const cli: TerminalCli = { id: `cli-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`, name: "", path: "" };
    this.settings.terminalClis = [...this.settings.terminalClis, cli];
    void this.savePrefs(false);
  }

  removeTerminalCli(id: string) {
    this.settings.terminalClis = this.settings.terminalClis.filter((cli) => cli.id !== id);
    this.settings.terminalCliFound = withoutFound(this.settings.terminalCliFound, id);
    void this.savePrefs(false);
  }

  setTerminalCliField<K extends Exclude<keyof TerminalCli, "id">>(id: string, field: K, value: TerminalCli[K]) {
    const cli = this.settings.terminalClis.find((item) => item.id === id);
    if (!cli || (cli[field] ?? "") === value) return;
    const updated = { ...cli, [field]: value };
    this.settings.terminalClis = this.settings.terminalClis.map((item) => (item.id === id ? updated : item));
    if (cliTarget(cli) !== cliTarget(updated)) this.settings.terminalCliFound = withoutFound(this.settings.terminalCliFound, id);
    void this.savePrefs(false);
  }

  /** Adds the preset CLIs that are missing, keeping custom entries and their order. */
  async restoreTerminalCliPresets() {
    try {
      const presets = await invoke<TerminalCli[]>("terminal_cli_presets");
      const existing = new Set(this.settings.terminalClis.map((cli) => cli.id));
      const missing = presets.filter((cli) => !existing.has(cli.id));
      if (missing.length === 0) return;
      this.settings.terminalClis = [...this.settings.terminalClis, ...missing];
      void this.savePrefs(false);
    } catch (error) {
      this.actionError = this.message(error);
    }
  }

  detectingAgentDesktops = $state(false);

  async detectAgentDesktops(silent = false) {
    if (this.detectingAgentDesktops) return;
    this.detectingAgentDesktops = true;
    if (!silent) this.actionError = null;
    try {
      const apps: AgentDesktop[] = this.settings.agentDesktops.map(({ id, name, url, path }) => ({ id, name, url, path }));
      const found = await invoke<Record<string, string>>("detect_agent_desktops", { apps });
      this.settings.agentDesktopFound = currentDetection(found, apps, this.settings.agentDesktops, desktopTarget);
      await this.savePrefs(false);
    } catch (error) {
      if (!silent) this.actionError = this.message(error);
    } finally {
      this.detectingAgentDesktops = false;
    }
  }

  addAgentDesktop() {
    const app: AgentDesktop = { id: `agent-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`, name: "", url: "" };
    this.settings.agentDesktops = [...this.settings.agentDesktops, app];
    void this.savePrefs(false);
  }

  removeAgentDesktop(id: string) {
    this.settings.agentDesktops = this.settings.agentDesktops.filter((app) => app.id !== id);
    this.settings.agentDesktopFound = withoutFound(this.settings.agentDesktopFound, id);
    void this.savePrefs(false);
  }

  setAgentDesktopField<K extends Exclude<keyof AgentDesktop, "id">>(id: string, field: K, value: AgentDesktop[K]) {
    const app = this.settings.agentDesktops.find((item) => item.id === id);
    if (!app || (app[field] ?? "") === value) return;
    const updated = { ...app, [field]: value };
    this.settings.agentDesktops = this.settings.agentDesktops.map((item) => (item.id === id ? updated : item));
    if (desktopTarget(app) !== desktopTarget(updated)) this.settings.agentDesktopFound = withoutFound(this.settings.agentDesktopFound, id);
    void this.savePrefs(false);
  }

  /** Adds the preset desktops that are missing, keeping custom entries and their order. */
  async restoreAgentDesktopPresets() {
    try {
      const presets = await invoke<AgentDesktop[]>("agent_desktop_presets");
      const existing = new Set(this.settings.agentDesktops.map((app) => app.id));
      const missing = presets.filter((app) => !existing.has(app.id));
      if (missing.length === 0) return;
      this.settings.agentDesktops = [...this.settings.agentDesktops, ...missing];
      void this.savePrefs(false);
    } catch (error) {
      this.actionError = this.message(error);
    }
  }

  async savePrefs(close = true) {
    return savePrefs(this, close);
  }

  changeAppearance(theme: string) {
    if (!isAppearance(theme) && theme !== "system") return;
    this.settings.theme = theme;
    if (this.backend()) rememberAppearance(theme);
    void savePrefs(this, false, true);
  }

  restoreAppearance(saved: string) {
    const pending = pendingAppearance();
    if (!pending) return;
    if (pending === saved) confirmAppearance(saved);
    else {
      this.settings.theme = pending;
      // Lab URL overrides are presentation-only and are not the saved baseline.
      if (this.prefsBaseline) this.prefsBaseline = { ...this.prefsBaseline, theme: saved };
      void savePrefs(this, false, true);
    }
  }

  switchLanguage() {
    this.settings.locale = this.activeLocale === "zh" ? "en" : "zh";
    broadcastLocale(this.settings.locale);
    void this.savePrefs(false);
  }



  async browseFolder(initial = "") {
    return browseFolder(this, initial);
  }



  withSourceRoots(value: Settings): Settings {
    return withSourceRoots(this, value);
  }



  sourceRootList() {
    return sourceRootList(this);
  }



  addSourceRoot(path: string) {
    return addSourceRoot(this, path);
  }



  removeSourceRoot(path: string) {
    return removeSourceRoot(this, path);
  }



  setSourceAlias(path: string, alias: string) {
    return setSourceAlias(this, path, alias);
  }



  beginOpen() {
    return beginOpen(this);
  }



  async readClipboardText() {
    return readClipboardText(this);
  }



  async beginClone(intent: "clone" | "init" = "clone", suggestedUrl?: string) {
    return beginClone(this, intent, suggestedUrl);
  }

  private watchClipboardClone() {
    let stopped = false;
    let reading = false;
    const ready = () => !stopped && !document.hidden && document.hasFocus()
      && (this.mode === "live" || this.mode === "error") && !this.busy && !this.cloneJob
      && !this.dialog && !this.confirmAsk && !this.textMerge && !this.launchOpen && !this.menu
      && !this.commandLogOpen && !this.repoPickerOpen && !this.forgeOpen
      && !editing(document.activeElement);
    const check = async () => {
      if (reading || !ready()) return;
      reading = true;
      try {
        const text = await invoke<string>("clipboard_text");
        if (!ready()) return;
        const url = clipboardCloneUrl(text);
        if (!url || this.clipboardCloneUrls.has(url)) return;
        this.clipboardCloneUrls.add(url);
        await this.beginClone("clone", url);
      } catch {
        // The clipboard can be unavailable while another application owns it.
      } finally {
        reading = false;
      }
    };
    const stop = subscribeUpdate(check, 1500, true);
    window.addEventListener("focus", check);
    return () => {
      stopped = true;
      stop();
      window.removeEventListener("focus", check);
    };
  }



  onCloneUrl(value: string) {
    return onCloneUrl(this, value);
  }



  onCloneFolder(value: string) {
    return onCloneFolder(this, value);
  }



  rememberCloneRoot() {
    return rememberCloneRoot(this);
  }



  pathsMatch(left: string, right: string) {
    return pathsMatch(this, left, right);
  }



  async finishCloneOpen(destination: string) {
    return finishCloneOpen(this, destination);
  }



  cancelClone() {
    return cancelClone(this);
  }



  async browseCloneRoot() {
    return browseCloneRoot(this);
  }



  async startClone() {
    return startClone(this);
  }



  async startInit() {
    return startInit(this);
  }



  async openSourceRoot(path: string) {
    return openSourceRoot(this, path);
  }



  async browseSourceRoot() {
    return browseSourceRoot(this);
  }



  async openLocal(path: string, openDirectory = false) {
    return openLocal(this, path, openDirectory);
  }



  branchName(name: string) {
    const space = this.settings.branchSpace ?? "-";
    const trimmed = name.trim();
    return space ? trimmed.replaceAll(" ", space) : trimmed;
  }



  groupOpen(name: string) {
    const group = branchGroup(name);
    if (!group) return true;
    if (this.sideQuery.trim() !== "") return true;
    return (this.refs?.expandedGroups ?? []).includes(group);
  }



  toggleGroup(group: string) {
    const saved = this.refs?.expandedGroups ?? [];
    const next = saved.includes(group) ? saved.filter((item) => item !== group) : [...saved, group];
    if (this.refs) this.refs = { ...this.refs, expandedGroups: next };
    // This only writes `.git/awegit`; a status scan and history reload would both be wasted.
    void invoke("save_expanded_groups", { path: this.repoPath(), names: next }).catch((error) => {
      this.actionError = this.message(error);
    });
  }



  folderOpen(key: string) {
    if (!key || this.sideQuery.trim() !== "") return true;
    return (this.refs?.expandedGroups ?? []).includes(key);
  }



  toggleFolder(key: string) {
    this.toggleGroup(key);
  }



  sideOpen(key: string) {
    return this.sideQuery.trim() !== "" || !this.collapsedSide.includes(key);
  }



  toggleSide(key: string) {
    this.collapsedSide = this.collapsedSide.includes(key) ? this.collapsedSide.filter((item) => item !== key) : [...this.collapsedSide, key];
  }



  pickSide(key: string) {
    this.sideSelected = key;
    this.toggleSide(key);
  }



  private hiddenRefSource: RefSnapshot | null = null;
  private hiddenRefExact = new Set<string>();
  private hiddenRefPrefix: string[] = [];

  refHidden(name: string) {
    if (this.hiddenRefSource !== this.refs) {
      const tokens = this.refs?.hiddenRefs ?? [];
      this.hiddenRefSource = this.refs;
      this.hiddenRefExact = new Set(tokens.filter((token) => !token.endsWith("/")));
      this.hiddenRefPrefix = tokens.filter((token) => token.endsWith("/"));
    }
    if (this.hiddenRefExact.has(name)) return true;
    return this.hiddenRefPrefix.some((token) => name.startsWith(token));
  }



  hideRef(name: string) {
    const names = [...(this.refs?.hiddenRefs ?? [])];
    if (!names.includes(name)) names.push(name);
    if (this.refs) this.refs = { ...this.refs, hiddenRefs: names };
    void invoke("save_hidden_refs", { path: this.repoPath(), names }).catch((error) => {
      this.actionError = this.message(error);
    });
  }



  showOnly(name: string) {
    this.graphBranches = [name];
    this.graphSolo = null;
    this.allBranches = false;
    if (this.mode === "live") void this.loadContext();
  }



  showAllRefs() {
    if (this.refs) this.refs = { ...this.refs, hiddenRefs: [] };
    void invoke("save_hidden_refs", { path: this.repoPath(), names: [] }).catch((error) => {
      this.actionError = this.message(error);
    });
  }



  flatEntries(files: Row[]): TreeEntry[] {
    return flatEntries(this, files);
  }



  asTree(files: Row[], collapsed = this.collapsedDirs): TreeEntry[] {
    return asTree(this, files, collapsed);
  }



  toggleDir(path: string) {
    return toggleDir(this, path);
  }



  setFolderFold(mode: "open-all" | "close-all" | "open-first" | "close-first") {
    return setFolderFold(this, mode);
  }



  toggleCommitDir(path: string) {
    return toggleCommitDir(this, path);
  }



  paint(text: string, path: string) {
    return paint(this, text, path);
  }



  forkWhen(at: number) {
    return forkWhen(this, at);
  }



  forkWhenFull(at: number) {
    return forkWhenFull(this, at);
  }



  sampleBlob(path: string) {
    return sampleBlob(this, path);
  }



  commitSubject() {
    return commitSubject(this);
  }



  commitAuthorName() {
    return commitAuthorName(this);
  }



  commitWhenShort() {
    return commitWhenShort(this);
  }



  commitRefs() {
    return commitRefs(this);
  }



  mergeRoute() {
    return mergeRoute(this);
  }



  differentCommitter(detail: CommitDetail | null) {
    return differentCommitter(this, detail);
  }



  fileKind(path: string): "image" | "json" | "markup" | "text" | "code" | "file" {
    return fileKind(this, path);
  }



  expandParents(path: string, collapsed: string[]) {
    return expandParents(this, path, collapsed);
  }



  collapseTreeExcept(paths: string[], focus: string | null) {
    return collapseTreeExcept(this, paths, focus);
  }



  markedLine(text: string, other: string, path: string) {
    return markedLine(this, text, other, path);
  }



  patchOf(file: string) {
    return patchOf(this, file);
  }



  resetCommitView() {
    return resetCommitView(this);
  }



  avatarColor(name: string) {
    return avatarColor(this, name);
  }



  issueHref(token: string) {
    return issueHref(this, token);
  }



  linkParts(text: string) {
    return linkParts(this, text);
  }



  openBar(event: MouseEvent, items: MenuItems) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    this.submenu = null;
    this.menuOpener = event.currentTarget as HTMLElement;
    this.menu = { x: rect.left, y: rect.bottom + 2, items, anchorTop: rect.top };
  }



  viewItems(): MenuItem[] {
    return viewItems(this);
  }



  stashItems(): MenuItem[] {
    return stashItems(this);
  }



  appearanceItems(): MenuItem[] {
    return appearanceItems(this);
  }



  fileItems(): MenuItem[] {
    return fileItems(this);
  }



  repositoryItems(): MenuItem[] {
    return repositoryItems(this);
  }



  windowItems(): MenuItem[] {
    return windowItems(this);
  }



  helpItems(): MenuItem[] {
    return helpItems(this);
  }



  commitExtras(): MenuItem[] {
    return commitExtras(this);
  }



  mergeTools = $state<ExternalTool[]>([]);



  diffTools = $state<ExternalTool[]>([]);

  toolKind = $state<ToolKind>("diff");

  toolPick = $state("");

  editorCandidates = $state<EditorTool[]>([]);

  toolImportKind = $state<ToolKind>("editor");

  toolDetectRequest = 0;

  editorPicked = $state<string[]>([]);

  editorDetecting = $state(false);



  async loadExternalTools() {
    return loadExternalTools(this);
  }

  toolsOf(kind: ToolKind) {
    return toolsOf(this, kind);
  }

  applicableTools(kind: ToolKind, file: string) {
    return applicableTools(this, kind, file);
  }

  resolvedTool(kind: ToolKind, file: string) {
    return resolvedTool(this, kind, file);
  }

  defaultTool(kind: ToolKind) {
    return defaultTool(this, kind);
  }

  selectedTool(kind: ToolKind) {
    return selectedTool(this, kind);
  }

  selectTool(toolId: string) {
    selectTool(this, toolId);
  }

  addTool(kind: ToolKind) {
    return addTool(this, kind);
  }

  removeTool(kind: ToolKind, toolId: string) {
    removeTool(this, kind, toolId);
  }

  moveTool(kind: ToolKind, toolId: string, delta: number) {
    moveTool(this, kind, toolId, delta);
  }

  setToolExtensions(kind: ToolKind, toolId: string, text: string) {
    setToolExtensions(this, kind, toolId, text);
  }

  setToolField(kind: ToolKind, toolId: string, field: "name" | "path" | "args", value: string) {
    setToolField(this, kind, toolId, field, value);
  }

  toolTypeRows(kind: ToolKind) {
    return toolTypeRows(this, kind);
  }

  assignToolType(kind: ToolKind, suffix: string, toolId: string) {
    assignToolType(this, kind, suffix, toolId);
  }

  removeToolType(kind: ToolKind, suffix: string) {
    removeToolType(this, kind, suffix);
  }

  renameToolType(kind: ToolKind, oldSuffix: string, newSuffix: string) {
    renameToolType(this, kind, oldSuffix, newSuffix);
  }

  setFallbackTool(kind: ToolKind, toolId: string) {
    setFallbackTool(this, kind, toolId);
  }

  browseToolPath(kind: ToolKind, toolId: string) {
    return browseToolPath(this, kind, toolId);
  }

  importTools(kind: ToolKind, source: ToolSource) {
    return importTools(this, kind, source);
  }

  toolTemplate(kind: ToolKind, file: string) {
    return toolTemplate(this, kind, file);
  }

  toolLabel(tool: { name: string; path: string }) {
    return toolLabel(tool);
  }

  toolExtensionLabel(tool: ToolRecord) {
    return toolExtensionLabel(tool);
  }

  openToolSettings(kind: ToolKind, toolId = "") {
    openToolSettings(this, kind, toolId);
  }

  openEditorImport(kind: ToolKind = "editor") {
    openEditorImport(this, kind);
  }

  detectEditors() {
    return detectEditors(this);
  }

  toggleEditorCandidate(path: string) {
    toggleEditorCandidate(this, path);
  }

  importEditorCandidates() {
    importEditorCandidates(this);
  }

  closeEditorImport() {
    closeEditorImport(this);
  }

  openExternalToolMenu(event: MouseEvent, kind: "diff" | "merge", file: string) {
    this.openMenu(event, externalItems(this, kind, file));
  }



  async openHistoryTab(tab: "commit" | "changes" | "tree") {
    return openHistoryTab(this, tab);
  }



  selectSample(id: string, event?: CommitSelectionEvent) {
    return selectSample(this, id, event);
  }



  pickedIn(rows: Row[]) {
    return pickedIn(this, rows);
  }



  async discardPicked(files = [...this.picked]) {
    return discardPicked(this, files);
  }


  branchRemoteState(name: string): "missing" | "mirrored" | null {
    if (!this.localBranchNames.has(name)) return null;
    return this.remoteBranchNames.has(name) ? "mirrored" : "missing";
  }


  async loadMergePreview() {
    return loadMergePreview(this);
  }


  refreshMergeSummary() {
    refreshMergeSummary(this);
  }



  async unstagePicked(files = [...this.picked]) {
    return unstagePicked(this, files);
  }



  async stagePicked(files = [...this.picked]) {
    return stagePicked(this, files);
  }



  pickedConflicts(files = [...this.picked]) {
    return pickedConflicts(this, files);
  }



  async resolvePicked(side: "ours" | "theirs", files = [...this.picked]) {
    return resolvePicked(this, side, files);
  }



  stageChosen(side: Side, files: string[]) {
    return stageChosen(this, side, files);
  }



  flipStage(path: string, side: Side) {
    return flipStage(this, path, side);
  }



  async deletePicked(files = [...this.picked]) {
    return deletePicked(this, files);
  }



  confirmPicked(files: string[], title: string, run: (files: string[]) => Promise<void>) {
    return confirmPicked(this, files, title, run);
  }



  discardChosen(files: string[], focusConfirm = false, candidates = files, side: Side = "unstaged") {
    return discardChosen(this, files, focusConfirm, candidates, side);
  }



  deleteChosen(files: string[], candidates = files) {
    return deleteChosen(this, files, candidates);
  }



  openStash(files: string[], candidates = files) {
    return openStash(this, files, candidates);
  }



  ignoreTargets(path: string, side: Side) {
    return ignoreTargets(this, path, side);
  }



  async addIgnore(paths: string[], fake: boolean, directory: boolean) {
    return addIgnore(this, paths, fake, directory);
  }



  dirMenu(dir: string, side: Side): MenuItem[] {
    return dirMenu(this, dir, side);
  }



  filesInDir(dir: string, side: Side) {
    return filesInDir(this, dir, side);
  }



  stageFolder(dir: string, unstage: boolean) {
    return stageFolder(this, dir, unstage);
  }



  noteActivity(text: string) {
    const at = new Date().toLocaleTimeString();
    this.sessionLog = [`${at} ${text}`, ...this.sessionLog].slice(0, 100);
  }



  fillCommand(template: string, answers: Record<string, string>) {
    return fillCommand(this, template, answers);
  }



  sendCommand(command: string) {
    return sendCommand(this, command);
  }



  runCommand(command: Pick<CommandRecord, "command" | "prompt">) {
    return runCommand(this, command);
  }



  saveCommand() {
    return saveCommand(this);
  }



  removeCommand(id: string) {
    return removeCommand(this, id);
  }



  commandItems(target: string): MenuItem[] {
    return commandItems(this, target);
  }



  saveAccount() {
    return saveAccount(this);
  }



  copyText(text: string) {
    return copyText(this, text);
  }



  clearTextSelection() {
    return clearTextSelection(this);
  }



  rememberPointer(event: MouseEvent) {
    return rememberPointer(this, event);
  }



  diffSide(root: HTMLElement): "left" | "right" | "all" {
    return diffSide(this, root);
  }



  blockText(root: HTMLElement, side: "left" | "right" | "all") {
    return blockText(this, root, side);
  }



  activeTextRoot() {
    return activeTextRoot(this);
  }



  fileTargetRows() {
    return fileTargetRows(this);
  }



  selectAllFiles() {
    return selectAllFiles(this);
  }



  collapseFileSelection(rows: Row[]) {
    return collapseFileSelection(this, rows);
  }



  toggleAllDiffLines() {
    return toggleAllDiffLines(this);
  }



  selectAllHere() {
    return selectAllHere(this);
  }



  pathsForCopy() {
    return pathsForCopy(this);
  }



  fullPath(file: string) {
    return fullPath(this, file);
  }



  async openResolve(file: string) {
    return openResolve(this, file);
  }


  beginMergeSession() {
    this.mergeResolvedFiles = [];
    this.mergeFileMeta = {};
    this.mergeExcelNeedsConfirm = false;
    this.mergeExcelLoadApproved = false;
  }


  markMergeResolved(file: string) {
    if (!file || this.mergeResolvedFiles.includes(file)) return;
    this.mergeResolvedFiles = [...this.mergeResolvedFiles, file];
  }


  nextMergeFile(current: string) {
    const entries = this.conflictFiles;
    const at = entries.findIndex((entry) => entry.path === current);
    const start = at >= 0 ? at : -1;
    for (let offset = 1; offset <= entries.length; offset += 1) {
      const entry = entries[(start + offset + entries.length) % entries.length];
      if (entry?.kind === "conflict") return entry.path;
    }
    return "";
  }


  async openTextMerge(file: string) {
    return openTextMerge(this, file);
  }

  async loadTextMerge() {
    return loadTextMerge(this);
  }

  saveMergeDraft() {
    return saveMergeDraft(this);
  }


  guardMerge(run: () => void) {
    if (this.mergeApplying) return;
    this.commitMergeEdit?.();
    if (!this.mergeDirty) { run(); return; }
    if (this.confirmAsk) return;
    this.ask(this.tr("dialog.mergeDiscardTitle"), this.tr("dialog.mergeDiscardBody"), () => {
      this.mergeDirty = false;
      run();
    }, [], { danger: true });
  }

  closeTextMerge() {
    return closeTextMerge(this);
  }


  async applyTextMerge(text?: string) {
    return applyTextMerge(this, text);
  }

  async applyFileMerge(side: "ours" | "theirs") {
    return applyFileMerge(this, side);
  }

  async applyExcelMerge(sessionId: string, edits: { sheet: string; row: number; col: number; value: string; source?: string; operation?: string }[]) {
    return applyExcelMerge(this, sessionId, edits);
  }


  openRebase() {
    return openRebase(this);
  }



  moveStep(index: number, delta: number) {
    return moveStep(this, index, delta);
  }



  selectFile(path: string, side: Side, event?: MouseEvent) {
    return selectFile(this, path, side, event);
  }



  selectFolder(dir: string, side: Side, event?: MouseEvent) {
    return selectFolder(this, dir, side, event);
  }



  removeBranch(name: string) {
    return removeBranch(this, name);
  }


  cancelOperation(path: string) {
    return cancelOperation(this, path);
  }



  hardReset() {
    return hardReset(this);
  }



  toRow(file: StatusFile): Row {
    return toRow(this, file);
  }



  fileName(path: string) {
    return fileName(this, path);
  }



  parentDir(path: string) {
    return parentDir(this, path);
  }



  folderName(path: string) {
    return folderName(this, path);
  }



  sampleRecent = !import.meta.env.DEV ? [] : [
    "D:\\work\\MyTest",
    "D:\\work\\VPNCloudRelay",
    "D:\\personal\\TinyCar",
    "D:\\personal\\LearnAgent",
    "D:\\personal\\AabInstallHelp",
  ];


  sampleCatalog = !import.meta.env.DEV ? [] : [
    ...this.sampleRecent,
    "D:\\work\\ExcelMergeDiffTools_B\\left",
    "D:\\work\\ExcelMergeDiffTools_B\\right",
    "D:\\work\\H_FrameWork\\core",
    "D:\\work\\H_FrameWork\\ui",
    "D:\\work\\TinyCar\\app",
    "D:\\work\\TinyCar\\firmware",
    "D:\\work\\.cursor",
    "D:\\work\\AgentRelay",
    "D:\\work\\AITools",
    "D:\\work\\Ant_Miner",
    "D:\\work\\Async",
    "D:\\work\\AutoBuildUnity",
    "D:\\work\\AutoBuildUnity_Build",
    "D:\\work\\Log",
    "D:\\work\\CAO",
    "D:\\work\\CodeAnalyzer",
    "D:\\personal\\CursorHelper",
  ];



  normalPath(path: string) {
    return normalPath(this, path);
  }



  dedupeRepos(paths: string[]) {
    const seen = new Set<string>();
    const unique: string[] = [];
    for (const path of paths) {
      const key = this.jobKey(path);
      if (!key || seen.has(key)) continue;
      seen.add(key);
      unique.push(path);
    }
    return unique;
  }



  previewRepos() {
    return !this.backend() && this.settings.recent.length === 0 && this.repos.length === 0;
  }



  recentPaths() {
    if (this.settings.recent.length > 0) return this.settings.recent;
    return this.previewRepos() ? this.sampleRecent : [];
  }



  catalogPaths() {
    return this.dedupeRepos([
      ...this.settings.recent,
      ...this.repos,
      ...this.settings.workspaces.flatMap((workspace) => [...workspace.repositories, ...workspace.openTabs]),
      ...this.scannedRepos,
      ...(this.previewRepos() ? this.sampleCatalog : []),
    ]);
  }



  sourceOf(path: string) {
    const target = this.normalPath(path);
    let best = "";
    for (const root of this.sourceRootList()) {
      const base = this.normalPath(root.path);
      if (!base) continue;
      if (target === base || target.startsWith(`${base}/`)) {
        if (base.length > this.normalPath(best).length) best = root.path;
      }
    }
    return best;
  }



  relativeParts(root: string, path: string) {
    const base = root.replace(/[\\/]+$/, "").replaceAll("\\", "/");
    const target = path.replace(/[\\/]+$/, "").replaceAll("\\", "/");
    if (target.toLowerCase() === base.toLowerCase()) return [];
    if (!target.toLowerCase().startsWith(`${base.toLowerCase()}/`)) return [];
    return target.slice(base.length + 1).split("/").filter(Boolean);
  }



  repositoryEntries(): RepoEntry[] {
    const folders = new Map<string, { name: string; repos: string[] }>();
    const loose: string[] = [];
    const outside = new Map<string, string[]>();
    for (const path of this.catalogPaths()) {
      const root = this.sourceOf(path);
      const parts = root ? this.relativeParts(root, path) : [];
      if (root && parts.length > 1) {
        const sep = root.includes("\\") ? "\\" : "/";
        const folderPath = `${root.replace(/[\\/]+$/, "")}${sep}${parts[0]}`;
        const key = this.normalPath(folderPath);
        const group = folders.get(key) ?? { name: parts[0], repos: [] };
        group.repos.push(path);
        folders.set(key, group);
        continue;
      }
      if (root) {
        loose.push(path);
        continue;
      }
      const parent = this.parentDir(path);
      const key = this.normalPath(parent);
      const list = outside.get(key) ?? [];
      list.push(path);
      outside.set(key, list);
    }
    for (const [key, items] of outside) {
      if (key && items.length > 1) folders.set(key, { name: this.folderName(this.parentDir(items[0] ?? "")), repos: items });
      else loose.push(...items);
    }
    const byName = (left: string, right: string) => this.folderName(left).localeCompare(this.folderName(right), undefined, { sensitivity: "base" });
    const entries: RepoEntry[] = [...folders.entries()]
      .map(([path, group]) => ({ kind: "folder" as const, path, name: group.name, repos: [...group.repos].sort(byName) }))
      .sort((left, right) => left.name.localeCompare(right.name, undefined, { sensitivity: "base" }));
    for (const path of [...loose].sort(byName)) entries.push({ kind: "repo", path });
    return entries;
  }



  placeRepoPicker() {
    const rect = this.repoPickerButton?.getBoundingClientRect();
    const width = 292;
    const margin = 8;
    if (!rect) {
      this.repoPickerPos = { x: 12, y: 72, maxHeight: 560 };
      return;
    }
    const below = window.innerHeight - rect.bottom - margin;
    const above = rect.top - margin;
    const openUp = below < 280 && above > below;
    const maxHeight = Math.max(180, Math.min(640, (openUp ? above : below) - 6));
    this.repoPickerPos = {
      x: Math.max(margin, Math.min(rect.left, window.innerWidth - width - margin)),
      y: openUp ? Math.max(margin, rect.top - 6 - maxHeight) : rect.bottom + 6,
      maxHeight,
    };
  }



  async toggleRepoPicker() {
    if (this.repoPickerOpen) {
      this.repoPickerOpen = false;
      return;
    }
    this.closeLaunch();
    this.commandLogOpen = false;
    this.dismissMenu(false);
    this.placeRepoPicker();
    this.repoPickerOpen = true;
    if (!this.backend()) return;
    const token = ++this.repoScanToken;
    this.repoScanning = true;
    this.repoScanTruncated = false;
    const found: string[] = [];
    let truncated = false;
    for (const root of this.sourceRootList()) {
      try {
        const depth = this.settings.scanDepth || 5;
        await runTask("scan_repositories", { root: root.path, __taskLabel: this.tr("chrome.reading") }, traceOperation(), async () => {
          let cursor: string | null = null;
          do {
            const hit: RepoScan = await invoke<RepoScan>("scan_repositories_page", { root: root.path, depth, cursor });
            if (token !== this.repoScanToken) return;
            found.push(...(hit.paths ?? []));
            truncated ||= hit.truncated;
            this.scannedRepos = this.dedupeRepos(found);
            this.repoScanTruncated = truncated;
            cursor = hit.cursor ?? null;
            await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
          } while (cursor && this.repoPickerOpen);
        });
      } catch {
        /* a missing source folder should not hide the ones that can be read */
      }
    }
    if (token !== this.repoScanToken) return;
    this.scannedRepos = this.dedupeRepos(found);
    this.repoScanTruncated = truncated;
    this.repoScanning = false;
  }



  toggleRepoFolder(path: string) {
    this.repoPickerExpanded = this.repoPickerExpanded.includes(path)
      ? this.repoPickerExpanded.filter((item) => item !== path)
      : [...this.repoPickerExpanded, path];
  }



  pickRepo(path: string) {
    this.repoPickerOpen = false;
    void this.openRepo(path);
  }



  currentRepo(path: string) {
    return !!this.snapshot?.path && this.pathsMatch(this.snapshot.path, path);
  }



  whenLabel(commit: CommitRow) {
    return whenLabel(this, commit);
  }



  lineText(line: DiffLine) {
    return lineText(this, line);
  }



  splitLineAt(row: SplitRow, side: "left" | "right") {
    return splitLineAt(this, row, side);
  }



  selectDiffRange(from: number, to: number) {
    return selectDiffRange(this, from, to);
  }



  toggleDiffLine(index: number) {
    return toggleDiffLine(this, index);
  }



  clickDiffLine(index: number, event: MouseEvent) {
    return clickDiffLine(this, index, event);
  }



  dragDiffLine(index: number, event: MouseEvent) {
    return dragDiffLine(this, index, event);
  }



  chosenDiffLines(clicked: number) {
    return chosenDiffLines(this, clicked);
  }



  hunkOf(index: number) {
    return hunkOf(this, index);
  }

  hunkRanges() {
    return hunkRanges(this);
  }



  editorLineNo(index: number) {
    return editorLineNo(this, index);
  }



  removesOnApply(line: DiffLine, action: "stageLine" | "discardLine", unstage: boolean) {
    return removesOnApply(this, line, action, unstage);
  }



  async applyLineOps(action: "stageLine" | "discardLine", entries: { line: DiffLine; index: number }[]) {
    return applyLineOps(this, action, entries);
  }

  bindLineOps(action: "stageLine" | "discardLine", entries: { line: DiffLine; index: number }[]) {
    const binding = { path: this.repoPath(), file: this.selectedPath, unstage: this.selectedSide === "staged", expected: this.patchExpectation(), openGen: this.openGen };
    return () => applyLineOps(this, action, entries, binding);
  }



  async showLineHistory(line: DiffLine | undefined) {
    return showLineHistory(this, line);
  }



  diffLineMenu(clicked: number): MenuItem[] {
    return diffLineMenu(this, clicked);
  }



  moveSelection(delta: number) {
    if (this.section === "history") {
      const rows = this.historyItems;
      if (rows.length === 0) return;
      this.selectedIndex = Math.min(rows.length - 1, Math.max(0, this.selectedIndex + delta));
      const row = rows[this.selectedIndex];
      if (row) this.selectCommitSoon(row.id);
      return;
    }
    const { target, rows } = this.fileTargetRows();
    if (rows.length === 0) return;
    const current = rows.findIndex((row) => row.path === this.selectedPath);
    const base = current >= 0 ? current : this.selectedIndex;
    this.selectedIndex = Math.min(rows.length - 1, Math.max(0, base + delta));
    const row = rows[this.selectedIndex];
    if (!row) return;
    const side: Side = target === "staged" ? "staged" : target === "unstaged" ? "unstaged" : this.shownStaged.some((file) => file.path === row.path) ? "staged" : "unstaged";
    this.selectFile(row.path, side);
  }



  cycleTab(delta: number) {
    if (this.repos.length < 2 || !this.snapshot) return;
    const index = this.repos.findIndex((path) => this.viewing(path));
    const next = this.repos[(index + delta + this.repos.length) % this.repos.length];
    void this.openRepo(next);
  }



  /** Reorder a project tab before or after another and save the workspace's order. */
  moveTab(path: string, target: string, after: boolean) {
    const next = moveWorkspacePath(this.repos, path, target, after);
    if (!next) return;
    this.repos = next;
    const currentId = this.settings.currentWorkspace;
    if (!currentId) return;
    const active = this.snapshot?.path ?? path;
    this.settings = {
      ...this.settings,
      workspaces: this.settings.workspaces.map((workspace) => {
        if (workspace.id !== currentId) return workspace;
        const openTabs = moveWorkspacePath(workspace.openTabs, path, target, after) ?? workspace.openTabs;
        const repositories = moveWorkspacePath(workspace.repositories, path, target, after) ?? workspace.repositories;
        const order = openTabs.length > 0 ? openTabs : repositories;
        const selected = order.findIndex((item) => this.pathsMatch(item, active));
        return { ...workspace, openTabs, repositories, selectedTab: selected >= 0 ? selected : workspace.selectedTab };
      }),
    };
    void this.savePrefs(false);
  }



  closeTab(path: string) {
    const key = this.jobKey(path);
    const isTab = (item: string) => this.jobKey(item) === key;
    this.closedTabs = [path, ...this.closedTabs.filter((item) => !isTab(item))].slice(0, 12);
    const next = this.repos.filter((repo) => !isTab(repo));
    this.repos = next;
    const currentId = this.settings.currentWorkspace;
    if (currentId) {
      this.settings = {
        ...this.settings,
        workspaces: this.settings.workspaces.map((workspace) => {
          if (workspace.id !== currentId) return workspace;
          const openTabs = workspace.openTabs.filter((item) => !isTab(item));
          return { ...workspace, openTabs, selectedTab: Math.min(workspace.selectedTab, Math.max(0, openTabs.length - 1)) };
        }),
      };
    }
    if (!this.viewing(path)) {
      if (currentId) void this.savePrefs(false);
      return;
    }
    if (next[0]) void this.openRepo(next[0]);
    else {
      this.snapshot = null;
      this.refs = null;
      this.mode = "error";
      this.loadError = "";
      if (currentId) void this.savePrefs(false);
    }
  }



  async selectWorkspace() {
    return selectWorkspace(this);
  }



  currentWorkspace = $derived(this.settings.workspaces.find((item) => item.id === this.settings.currentWorkspace) ?? null);



  workspaceName(workspace: Pick<WorkspaceRecord, "id" | "name">) {
    return workspace.id === recentWorkspaceId ? this.tr("chrome.recentWorkspace") : workspace.name;
  }



  private recentRepoPinKeys = $derived(new Set(this.settings.recentRepoPins.map((pin) => pin.id)));

  minimumRecentWorkspaceLimit() {
    return Math.max(1, this.recentRepoPinKeys.size);
  }

  setRecentWorkspaceLimit(value: number) {
    if (!Number.isFinite(value)) return;
    this.settings.recentWorkspaceLimit = Math.min(0xffffffff, Math.max(this.minimumRecentWorkspaceLimit(), Math.trunc(value)));
    this.syncRecentWorkspace();
  }

  isRecentRepoPinned(path: string) {
    return this.recentRepoPinKeys.has(this.normalPath(path));
  }

  recentRepoPinItem(path: string): MenuItem {
    const pinned = this.isRecentRepoPinned(path);
    const full = !pinned && this.recentRepoPinKeys.size >= this.settings.recentWorkspaceLimit;
    return {
      label: this.tr(pinned ? "menu.unpin" : full ? "menu.recentWorkspaceFull" : "menu.pin"),
      disabled: full,
      run: () => this.toggleRecentRepoPin(path),
    };
  }

  private toggleRecentRepoPin(path: string) {
    const id = this.normalPath(path);
    const pins = this.settings.recentRepoPins;
    if (this.recentRepoPinKeys.has(id)) {
      this.settings.recentRepoPins = pins.filter((pin) => pin.id !== id);
    } else {
      if (!id || this.recentRepoPinKeys.size >= this.settings.recentWorkspaceLimit) return;
      this.settings.recentRepoPins = [...pins, { id, path }];
    }
    this.syncRecentWorkspace();
    void this.savePrefs(false);
  }

  syncRecentWorkspace(opened?: string) {
    const limit = Math.max(this.minimumRecentWorkspaceLimit(), this.settings.recentWorkspaceLimit || defaultRecentWorkspaceLimit);
    const workspaces = this.settings.workspaces;
    const fixed = workspaces.find((item) => item.id === recentWorkspaceId);
    const recent = this.dedupeRepos([
      ...this.settings.recentRepoPins.map((pin) => pin.path),
      ...this.settings.recent,
    ]).slice(0, limit);
    const keys = new Set(recent.map((path) => this.normalPath(path)));
    const sameMembers = fixed
      && fixed.repositories.length === recent.length
      && fixed.repositories.every((path) => keys.has(this.normalPath(path)));
    const repositories = sameMembers ? [...fixed.repositories] : recent;
    const openKeys = new Set(fixed?.openTabs.map((path) => this.normalPath(path)));
    if (opened) openKeys.add(this.normalPath(opened));
    const openTabs = sameMembers ? repositories.filter((path) => openKeys.has(this.normalPath(path))) : repositories;
    const previous = fixed?.openTabs[fixed.selectedTab] ?? "";
    const selected = opened && keys.has(this.normalPath(opened)) ? opened : previous;
    const next: WorkspaceRecord = {
      id: recentWorkspaceId,
      name: fixed?.name || this.tr("chrome.recentWorkspace"),
      repositories,
      openTabs,
      selectedTab: Math.max(0, openTabs.findIndex((path) => this.pathsMatch(path, selected))),
      tabsSeeded: true,
      tabWidth: workspaceTabWidth(repositories.length),
    };
    if (this.settings.recentWorkspaceLimit !== limit) this.settings.recentWorkspaceLimit = limit;
    if (workspaces[0]?.id !== recentWorkspaceId || !this.same(fixed, next)) {
      this.settings.workspaces = [next, ...workspaces.filter((item) => item.id !== recentWorkspaceId)];
    }
    if (this.settings.currentWorkspace === recentWorkspaceId) {
      const active = opened || this.snapshot?.path;
      // When pins take every slot, the current repository can still be used until it is left.
      const tabs = active && !keys.has(this.normalPath(active)) ? [...openTabs, active] : openTabs;
      if (!this.same(this.repos, tabs)) this.repos = tabs;
    }
  }



  async switchWorkspace(id: string) {
    return switchWorkspace(this, id);
  }



  async createWorkspace(name: string) {
    return createWorkspace(this, name);
  }



  renameWorkspace(id: string, name: string) {
    return renameWorkspace(this, id, name);
  }

  moveWorkspace(id: string, target: string, after: boolean) {
    if (id === target || id === recentWorkspaceId || target === recentWorkspaceId) return;
    const workspaces = this.settings.workspaces;
    const from = workspaces.findIndex((item) => item.id === id);
    const anchor = workspaces.findIndex((item) => item.id === target);
    if (from < 0 || anchor < 0) return;
    const to = anchor + Number(after) - Number(from < anchor);
    if (to === from) return;
    const next = [...workspaces];
    next.splice(from, 1);
    next.splice(to, 0, workspaces[from]);
    this.settings.workspaces = next;
    void this.savePrefs(false);
  }



  async deleteWorkspace(id: string) {
    return deleteWorkspace(this, id);
  }



  workspaceItems(): MenuItem[] {
    return workspaceItems(this);
  }



  scrollToCommit(id: string) {
    return scrollToCommit(this, id);
  }



  openHistory() {
    return openHistory(this);
  }



  /** Select the commit a branch or tag points at in the history list. */
  locateSeq = 0;
  reflogGen = 0;



  async locateRef(name: string) {
    return locateRef(this, name);
  }



  /** Show what a stash changed, using the stash commit against the commit it was taken from. */
  async locateStash(stash: { name: string; id?: string }) {
    return locateStash(this, stash);
  }



  openRepoSettings() {
    return openRepoSettings(this);
  }



  revealHead() {
    return revealHead(this);
  }



  dropCommits() {
    return dropCommits(this);
  }



  toggleDrop(id: string) {
    return toggleDrop(this, id);
  }



  async keepPassphrase() {
    return keepPassphrase(this);
  }



  async saveWindow() {
    return saveWindow(this);
  }



  private activateLayer(event: KeyboardEvent, action: Shortcut | null) {
    const root = document.querySelector<HTMLElement>(this.confirmAsk ? "[data-confirm]" : this.dialog ? "[data-dialog]" : ".merge-panel.standalone");
    if (!root) return;
    if (action === "exit") {
      event.preventDefault();
      if (event.repeat || (this.dialog === "stats" && !this.confirmAsk)) return;
      const search = event.target;
      if (search instanceof HTMLInputElement && search.hasAttribute("data-dialog-search") && search.value) {
        search.value = "";
        search.dispatchEvent(new Event("input", { bubbles: true }));
        return;
      }
      root.querySelector<HTMLButtonElement>("[data-dialog-cancel], .dialog-close, .merge-close")?.click();
      return;
    }
    if (action === "search") {
      event.preventDefault();
      root.querySelector<HTMLElement>("[data-dialog-search]")?.focus();
      return;
    }
    if (action === "tabLeft" || action === "tabRight") {
      const group = root.querySelector(".pref-nav, [role=tablist]");
      const tabs = [...(group?.querySelectorAll<HTMLButtonElement>("button.pref-nav-item, button[role=tab]:enabled") ?? [])];
      if (tabs.length === 0) return;
      event.preventDefault();
      const active = tabs.findIndex((tab) => tab.matches('[aria-current="page"], [aria-selected="true"]'));
      const next = tabs[(Math.max(0, active) + (action === "tabLeft" ? -1 : 1) + tabs.length) % tabs.length];
      next.focus();
      next.click();
      return;
    }
    if (action === "dialogBrowse") {
      event.preventDefault();
      if (!event.repeat) root.querySelector<HTMLButtonElement>("[data-dialog-browse]")?.click();
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    const bareEnter = event.key === "Enter" && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
    const submitFromPanel = bareEnter && !this.confirmAsk && !typing(event) && !target?.closest("button, a");
    if (action !== "dialogConfirm" && !submitFromPanel) return;
    const primary = action === "dialogConfirm" ? root.querySelector<HTMLButtonElement>("[data-dialog-primary]") : null;
    const button = primary ?? root.querySelector<HTMLButtonElement>("button.commit[type=submit], .merge-panel .commit");
    if (action === "dialogConfirm" || button) event.preventDefault();
    if (!button) return;
    if (!event.repeat) button.click();
  }

  private async focusPanelSearch(target: Element | null, commitsOnly = false) {
    let key: SearchKey = "commit";
    if (!commitsOnly) {
      const activePane = target === document.body ? this.activePane : null;
      if (target?.closest(".sidebar") || this.maximizedPane === "sidebar" || activePane === "sidebar") {
        (this.sideView === "search" ? this.commitSearchEl : this.sideFilter)?.focus();
        return;
      }
      if (document.querySelector(".welcome-view")) key = "recent";
      else if (target?.closest(".detail") || this.maximizedPane === "detail" || (activePane === "detail" && this.section === "history") || this.standalone === "commit" || this.standalone === "baseline") key = "detail";
      else if (this.section === "changes") key = "file";
    }
    if (key === "commit") this.section = "history";
    this.searchOpen[key] = true;
    await tick();
    if (!this.dialog && !this.confirmAsk) document.querySelector<HTMLInputElement>(`[data-panel-search="${key}"]`)?.focus();
  }



  onShortcut(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || event.key === "Process") return;
    const modal = !!(this.dialog || this.textMerge || this.confirmAsk || this.standalone === "merge");
    const action = shortcut(event, modal);
    // Print stays disabled even when the configured action is blocked by another layer.
    if (action === "launch" || ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "p")) event.preventDefault();
    if (action === "switchLanguage") {
      event.preventDefault();
      if (!event.repeat && !event.isComposing) this.switchLanguage();
      return;
    }
    if (action === "performance") {
      event.preventDefault();
      window.dispatchEvent(new CustomEvent("awegit-perf"));
      return;
    }
    if (this.menu) {
      if (action === "exit") {
        event.preventDefault();
        if (!event.repeat) this.dismissMenu();
      }
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    const editor = typing(event);
    if (editor && event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) return;
    if (modal) {
      this.activateLayer(event, action);
      return;
    }
    if (action === "search" || action === "searchCommits") {
      event.preventDefault();
      const filter = this.launchOpen ? this.launchEl : document.querySelector<HTMLElement>("[data-overlay-search]");
      if (filter) filter.focus();
      else if (!this.commandLogOpen && !this.repoPickerOpen && !this.forgeOpen
        && this.mode !== "loading" && (this.standalone === "" || this.standalone === "commits" || this.standalone === "commit" || this.standalone === "baseline")) {
        void this.focusPanelSearch(target, action === "searchCommits");
      }
      return;
    }
    if (!this.standalone && (action === "repositoryManager" || action === "commandLog")
      && !this.launchOpen && !this.forgeOpen) {
      event.preventDefault();
      if (event.repeat) return;
      if (action === "repositoryManager") void this.toggleRepoPicker();
      else if (this.commandLogOpen) this.commandLogOpen = false;
      else this.openCommandLog();
      return;
    }
    const overlay = this.launchOpen || this.commandLogOpen || this.repoPickerOpen || this.forgeOpen;
    if (overlay && action !== "exit") {
      if (action === "launch" && this.launchOpen) this.closeLaunch();
      return;
    }
    if ((action === "nextMatch" || action === "previousMatch") && this.searchOpen.commit && this.section === "history") {
      event.preventDefault();
      this.stepCommitMatch(action === "nextMatch" ? 1 : -1);
      return;
    }
    if (action === "copy") {
      if (editor) return;
      if (this.heldText) {
        event.preventDefault();
        this.copyText(this.heldText);
        return;
      }
      if ((window.getSelection?.()?.toString() ?? "").length > 0) return;
      const paths = this.pathsForCopy();
      if (paths) {
        event.preventDefault();
        this.copyText(paths);
      }
      return;
    }
    if (!overlay && event.key === " " && !event.ctrlKey && !event.metaKey && !event.altKey && !editor && this.section === "history" && this.selectedCommit) {
      if (!target?.closest("button, a, input, textarea")) {
        event.preventDefault();
        void this.selectCommit(this.selectedCommit);
        return;
      }
    }
    if (!action) return;
    if (action === "maximize") {
      event.preventDefault();
      if (!event.repeat && !event.isComposing) this.toggleMaximizedPane();
      return;
    }
    if (action === "detach") {
      event.preventDefault();
      if (!event.repeat && !event.isComposing) void this.toggleDetachedPane();
      return;
    }
    if (!editor && (action === "up" || action === "down") && target?.closest(".sidebar")) {
      event.preventDefault();
      this.moveSide(action === "down" ? 1 : -1);
      return;
    }
    if (editor && action !== "commit" && action !== "commitPush" && action !== "exit" && action !== "launch") return;
    if (action === "exit") {
      event.preventDefault();
      if (this.forgeOpen) {
        this.forgeOpen = null;
        return;
      }
      if (this.launchOpen) {
        this.closeLaunch();
        return;
      }
      if (this.repoPickerOpen) {
        this.repoPickerOpen = false;
        return;
      }
      if (this.commandLogOpen) {
        this.commandLogOpen = false;
        return;
      }
      this.blameLines = null;
      return;
    }
    event.preventDefault();
    if (action === "selectAll") {
      if (this.dialog || this.launchOpen || this.menu) return;
      this.selectAllHere();
      return;
    }
    if (this.mode !== "live" && action !== "settings" && action !== "zoomIn" && action !== "zoomOut" && action !== "launch" && action !== "back" && action !== "forward" && action !== "open" && action !== "clone" && action !== "init") return;
    if (action === "refresh") void this.refresh();
    else if (action === "commit") void this.submitCommit(false);
    else if (action === "commitPush") void this.submitCommit(true);
    else if (action === "up") this.moveSelection(-1);
    else if (action === "down") this.moveSelection(1);
    else if (action === "pull" || action === "quickPull") void this.doPull();
    else if (action === "push" || action === "quickPush") void this.doPush();
    else if (action === "fetch" || action === "quickFetch") void this.doFetch();
    else if (action === "branch") {
      this.draft = "";
      this.draftExtra = "";
      this.dialog = "branch";
    } else if (action === "stash") void this.mutate({ action: "stash", message: "" });
    else if (action === "open" || action === "newTab") this.beginOpen();
    else if (action === "closeTab" && this.snapshot) this.closeTab(this.snapshot.path);
    else if (action === "tabLeft") this.cycleTab(-1);
    else if (action === "tabRight") this.cycleTab(1);
    else if (action === "settings") this.dialog = "prefs";
    else if (action === "launch") void this.openLaunch();
    else if (action === "back") this.goBack();
    else if (action === "forward") this.goForward();
    else if (action === "tag") {
      this.draft = "";
      this.draftExtra = this.snapshot?.branch ?? "HEAD";
      this.dialog = "tag";
    } else if (action === "clone" || action === "init") void this.beginClone(action === "init" ? "init" : "clone");
    else if (action === "changes") this.section = "changes";
    else if (action === "commits") this.section = "history";
    else if (action === "reveal") this.revealHead();
    else if (action === "zoomIn") {
      this.settings.uiScale = Math.min(30, this.settings.uiScale + 1);
      void this.savePrefs(false);
    } else if (action === "zoomOut") {
      this.settings.uiScale = Math.max(11, this.settings.uiScale - 1);
      void this.savePrefs(false);
    } else if (action === "stageToggle" && this.selectedPath) {
      const rows = this.selectedSide === "staged" ? this.shownStaged : this.shownUnstaged;
      const chosen = this.pickedIn(rows);
      this.stageChosen(this.selectedSide, chosen.length > 1 && chosen.includes(this.selectedPath) ? chosen : [this.selectedPath]);
    } else if (action === "stageAll") void this.runChange(this.selectedSide === "staged" ? "unstage_all" : "stage_all");
    else if (action === "discard") {
      const bareDelete = event.key === "Delete";
      const inUnstaged = (event.target as HTMLElement | null)?.closest(".unstaged-pane");
      if ((bareDelete && !inUnstaged) || this.dialog || this.menu || this.launchOpen || !this.selectedPath || this.selectedSide !== "unstaged") return;
      const chosen = this.pickedIn(this.shownUnstaged);
      this.discardChosen(chosen.length > 1 && chosen.includes(this.selectedPath) ? chosen : [this.selectedPath], true, this.shownUnstaged.map((file) => file.path));
    } else if (action === "explorer" && this.snapshot) void this.openLocal(this.snapshot.path);
    else if (action === "terminal") void invoke("open_terminal", { path: this.repoPath() });
    else if (action === "filterBranch") this.toggleHistoryScope(); else if (action === "reopen") this.reopenClosed();
    else if (action === "pastePatch") void this.pastePatch();
  }



  moveSide(delta: number) {
    const names = this.visibleBranches.map((branch) => branch.name);
    if (names.length === 0) return;
    const current = (this.sideSelected ?? "").startsWith("local:") ? (this.sideSelected ?? "").slice("local:".length) : "";
    const index = Math.max(0, names.indexOf(current));
    const next = names[Math.min(names.length - 1, Math.max(0, index + delta))] ?? names[0];
    this.sideSelected = `local:${next}`;
  }



  progressLabel(value: InProgress) {
    if (value === "am") return this.tr("dialog.patchImportOperation");
    if (value === "cherryPick") return "Cherry-pick";
    if (value === "rebase") return "Rebase";
    if (value === "revert") return "Revert";
    return "Merge";
  }



  mergeRouteLabel() {
    if (this.progress !== "merge" || !this.mergeState) return "";
    return `${this.mergeState.source} → ${this.mergeState.into}`;
  }

  constructor() {
    let requestedDiffKey = "";
    $effect(() => {
      const path = this.repoPath();
      if (this.mode !== "live" || !path || (this.focusPath && !this.viewing(this.focusPath))) return;
      this.allBranches;
      this.graphBranches;
      this.graphSolo;
      untrack(() => this.rememberHistoryFilter());
    });
    $effect(() => {
      // The commit list may live in its own window; mirror every sidebar filter change there.
      this.detachedPane;
      this.allBranches;
      this.graphBranches;
      this.graphSolo;
      this.historyFilter;
      this.worktreeHistory;
      this.snapshot?.path;
      this.mode;
      untrack(() => this.pushHistoryScope());
    });
    $effect(() => {
      if (!this.busy) this.releaseWriteWaiters();
    });
    $effect(() => {
      // Measured heights belong to one diff style; drop them when the layout can have changed.
      this.settings.diffStyle;
      this.settings.diffWordWrap;
      this.settings.diffFontSize;
      this.settings.linesHeight;
      this.patchHeights = {};
    });
    $effect(() => {
      // Commit size follows the index, not every status refresh. The header may lag a moment.
      const gen = ++this.stagedSizeGen;
      const repo = this.repoPath();
      const mode = this.mode;
      const key = this.stagedSizeKey;
      this.snapshot?.commitIntent?.index;
      if (mode !== "live" || this.section !== "changes" || this.standalone !== "" || !repo || !key || !this.backend()) {
        this.stagedSizes = null;
        this.stagedSizeFailed = false;
        return;
      }
      this.stagedSizeFailed = false;
      const files = this.staged.filter((row) => row.letter !== "D").map((row) => row.path);
      const timer = setTimeout(() => void this.loadStagedSizes(gen, repo, files, key), 400);
      return () => clearTimeout(timer);
    });
    $effect(() => {
      // Leaving History cleared the diff; opening Changes again must start the read,
      // otherwise the pane sits on "Reading…" until the file is clicked again.
      const section = this.section;
      const mode = this.mode;
      const selectedPath = this.selectedPath;
      const selectedSide = this.selectedSide;
      const repository = this.repoPath();
      const standalone = this.standalone;
      const showEntireFile = this.settings.showEntireFile;
      const diffContext = this.settings.diffContext;
      const ignoreSpace = this.settings.ignoreSpace;
      if (section !== "changes" || mode !== "live" || standalone === "merge" || !selectedPath || this.switching || !repository) {
        requestedDiffKey = "";
        return;
      }
      const key = `${repository}\0${selectedSide}\0${selectedPath}\0${this.statusGen}\0${showEntireFile ? "all" : diffContext}\0${ignoreSpace ? "ignore" : "keep"}`;
      if (key === requestedDiffKey && (this.diff || this.diffError || this.conflictView)) return;
      requestedDiffKey = key;
      void this.loadDiff();
    });
    let requestedHistoryDiffKey = "";
    $effect(() => {
      // Commit and file-history patches share the toolbar options; reload them when one changes.
      const showEntireFile = this.settings.showEntireFile;
      const diffContext = this.settings.diffContext;
      const ignoreSpace = this.settings.ignoreSpace;
      const key = `${showEntireFile ? "all" : diffContext}\0${ignoreSpace ? "ignore" : "keep"}`;
      if (key === requestedHistoryDiffKey) return;
      requestedHistoryDiffKey = key;
      untrack(() => {
        if (this.baseline) reloadBaselineDiff(this);
        else reloadHistoryPatches(this);
      });
    });
    $effect(() => {
      if (this.busy) return;
      this.replayWatch();
    });
    $effect(() => {
      const enabled = this.settings.fetchAutomatically;
      const path = this.repoPath();
      const refs = this.refs;
      if (enabled && this.mode === "live" && path && refs) this.requestAutomaticFetch("ready");
    });
    $effect(() => {
      const idle = !this.busy && !this.refreshing && this.userWrites === 0 && this.dialog !== "pull";
      if (idle) this.requestAutomaticFetch("idle");
    });
    $effect(() => {
      this.section;
      this.standalone;
      this.historyRefreshPending;
      this.busy;
      this.refreshing;
      this.refreshPendingHistory();
    });
    $effect(() => {
      const visible = this.section === "history" || this.standalone === "history";
      if (!visible || this.mode !== "live" || this.reflogOn) return;
      const { items, graph, parents } = this.liveGraph;
      if (graph.rows.length >= items.length) return;
      const pump = () => {
        const deadline = performance.now() + 5;
        const end = Math.min(items.length, graph.rows.length + 5_000);
        do {
          graph.extend(items, Math.min(end, graph.rows.length + 128), parents);
        } while (graph.rows.length < end && performance.now() < deadline);
        this.graphVersion++;
        if (graph.rows.length < items.length) frame = requestAnimationFrame(pump);
      };
      let frame = requestAnimationFrame(pump);
      return () => cancelAnimationFrame(frame);
    });
    $effect(() => {
    if (!this.settings.fetchAutomatically) return;
    const stop = subscribeUpdate(() => this.requestAutomaticFetch("periodic"), AUTOMATIC_FETCH_INTERVAL_MS);
    return () => { stop(); this.cancelAutomaticFetch(); };
    });
    $effect(() => {
    const seconds = this.settings.statusInterval;
    if (!seconds || seconds < 1) return;
    const stop = subscribeUpdate(() => {
    if (!this.busy && this.snapshot && this.mode === "live") void this.refresh("status", true);
    }, seconds * 1000);
    return stop;
    });
    $effect(() => {
    const parts: string[] = [];
    if (this.standalone === "merge") {
      parts.push(this.tr("dialog.mergeTitle"));
      if (this.mergeFile) parts.push(`${this.mergeDirty ? "* " : ""}${this.mergeFile}`);
    }
    if (this.standalone === "commits") parts.push(this.tr("chrome.allCommits"));
    if (this.standalone === "commit") {
      parts.push(this.tr(this.baseline ? "chrome.baselineTitle" : "chrome.commit"));
      if (this.selectedCommit) parts.push(this.selectedCommit.slice(0, 7));
    }
    if (this.standalone === "baseline") {
      parts.push(this.tr("chrome.baselineTitle"));
      if (this.baseline) parts.push(this.baseline.shortId);
    }
    if (this.settings.workspaceShowTitle && this.currentWorkspace) parts.push(this.workspaceName(this.currentWorkspace));
    if (this.snapshot?.path) parts.push(this.folderName(this.snapshot.path));
    parts.push("AweGit");
    const title = parts.join(" — ");
    if (typeof document !== "undefined") document.title = title;
    if (this.inApp()) void getCurrentWindow().setTitle(title).catch(() => {});
    });
    $effect(() => {
    if (typeof document === "undefined") return;
    const root = document.documentElement;
    const media = typeof window === "undefined" ? null : window.matchMedia("(prefers-color-scheme: dark)");
    const resolved = () => resolveAppearance(this.settings.theme, media?.matches ?? false);
    const paint = () => {
    const theme = resolved();
    this.appliedTheme = theme;
    root.setAttribute("data-theme", theme);
    root.dataset.seniorMode = this.settings.seniorMode ? "true" : "false";
    root.lang = this.activeLocale === "zh" ? "zh-CN" : "en";
    if (this.inApp()) void getCurrentWindow().setTheme(theme === "dark" ? "dark" : "light").catch(() => {});
    };
    paint();
    media?.addEventListener("change", paint);
    root.style.setProperty("--ui-scale", `${this.effectiveUiScale}px`);
    root.style.setProperty("--ui-weight", String(this.effectiveUiFontWeight));
    root.style.setProperty("--code-weight", String(this.effectiveCodeFontWeight));
    root.style.setProperty("--row-file", `${this.rowFile}px`);
    root.style.setProperty("--row-commit", `${this.rowCommit}px`);
    root.style.setProperty("--row-side", `${this.rowSide}px`);
    root.style.setProperty("--row-tree", `${this.rowTree}px`);
    root.style.setProperty("--commit-subject-font-size", `${boundedSetting(this.settings.commitSubjectFontSize, 17, 8, 32)}px`);
    root.style.setProperty("--commit-author-font-size", `${boundedSetting(this.settings.commitAuthorFontSize, 14, 8, 24)}px`);
    root.style.setProperty("--commit-sha-font-size", `${boundedSetting(this.settings.commitShaFontSize, 14, 8, 24)}px`);
    root.style.setProperty("--commit-time-font-size", `${boundedSetting(this.settings.commitTimeFontSize, 15, 8, 24)}px`);
    root.style.setProperty("--changes-font-size", `${boundedSetting(this.settings.changesFontSize, 14, 8, 32)}px`);
    root.style.setProperty("--changes-meta-font-size", `${boundedSetting(this.settings.changesMetaFontSize, 11, 8, 24)}px`);
    root.style.setProperty("--changes-indent-ch", String(boundedDecimalSetting(this.settings.changesIndentCh, 0.8, 0.2, 4)));
    root.style.setProperty("--detail-body-font-size", `${boundedSetting(this.settings.detailBodyFontSize, 14, 8, 32)}px`);
    root.style.setProperty("--detail-tab-font-size", `${boundedSetting(this.settings.detailTabFontSize, 13, 8, 32)}px`);
    root.style.setProperty("--detail-meta-font-size", `${boundedSetting(this.settings.detailMetaFontSize, 12, 8, 24)}px`);
    root.style.setProperty("--sidebar-font-size", `${boundedSetting(this.settings.sidebarFontSize, 20, 8, 32)}px`);
    root.style.setProperty("--sidebar-section-font-size", `${boundedSetting(this.settings.sidebarSectionFontSize, 16, 8, 24)}px`);
    root.style.setProperty("--diff-row", `${this.diffRowHeight}px`);
    return () => media?.removeEventListener("change", paint);
    });
    $effect(() => {
      if (typeof document === "undefined") return;
      return applyFont(this.settings.uiFont, "ui", this.backend(), (status, error) => {
        this.uiFontStatus = status;
        if (error) this.fontError = this.message(error);
      });
    });
    $effect(() => {
      if (typeof document === "undefined") return;
      return applyFont(this.settings.codeFont, "code", this.backend(), (status, error) => {
        this.codeFontStatus = status;
        if (error) this.fontError = this.message(error);
      });
    });
    $effect(() => {
    const next = this.snapshotPlace();
    if (this.navLock > 0) {
    this.lastPlace = next;
    return;
    }
    if (!this.lastPlace) {
    this.lastPlace = next;
    return;
    }
    if (this.samePlace(this.lastPlace, next)) return;
    this.navBack = [...this.navBack, this.lastPlace].slice(-50);
    this.navForward = [];
    this.lastPlace = next;
    });
    $effect(() => {
    if (!this.launchOpen) return;
    const max = Math.max(0, this.matches.length - 1);
    if (this.launchIndex > max) this.launchIndex = max;
    });
    $effect(() => {
    if (!this.launchOpen) return;
    this.launchIndex;
    queueMicrotask(() => this.launchList?.querySelector(".on")?.scrollIntoView({ block: "nearest" }));
    });
    $effect(() => {
    if (this.mode !== "error" || !this.backend()) return;
    for (const path of this.settings.recent.slice(0, 12)) {
    if (this.recentStats[path] || this.recentAsked.has(path)) continue;
    this.recentAsked.add(path);
    void invoke<{ branch: string; ahead: number; behind: number; lastSummary: string }>("repository_summary", { path, __prefetch: true })
    .then((value) => {
    this.recentStats = { ...this.recentStats, [path]: value };
    })
    .catch(() => {
    this.recentAsked.delete(path);
    });
    }
    });
    onMount(() => {
    const stopTasks = subscribeTasks((tasks) => { this.operationTasks = tasks; });
    const stopTaskMonitor = watchOperationTasks(this);
    const stopPatchDrops = watchPatchDrops(this);
    const onMouseNav = (event: MouseEvent) => {
    if (event.button !== 3 && event.button !== 4) return;
    event.preventDefault();
    if (event.button === 3) this.goBack();
    else this.goForward();
    };
    const addHistoryEntry = () => pushState("", { awegit: 1 });
    const onPop = () => {
    addHistoryEntry();
    this.goBack();
    };
    const onShortcut = this.onShortcut.bind(this);
    let focusStatusTimer = 0;
    const onWindowFocus = () => {
      if (this.inApp() && !document.hidden) {
        this.checkUpdateForCurrentDay();
        this.requestAutomaticFetch("focus");
        if (this.standalone === "commits") this.requestHistoryScope();
        if (!this.standalone && this.mode === "live" && this.snapshot && !this.refreshing) {
          const gen = this.openGen, statusGen = this.statusGen;
          window.clearTimeout(focusStatusTimer);
          // Give the watcher time to deliver file paths before scanning the whole worktree.
          focusStatusTimer = window.setTimeout(() => {
            if (gen === this.openGen && statusGen === this.statusGen && !document.hidden && !this.refreshing
              && this.stageRefreshTimer === null) {
              void this.refresh("status", true);
            }
          }, 650);
        }
      }
    };
    const onVisibilityChange = () => {
      if (this.inApp() && !document.hidden) {
        this.checkUpdateForCurrentDay();
        this.requestAutomaticFetch("focus");
      }
    };
    const stopLocale = onLocaleChange((locale) => { this.settings.locale = locale; });
    const stopAppearance = onAppearanceChange((theme) => {
      if (this.prefsBaseline) this.prefsBaseline = { ...this.prefsBaseline, theme };
      if (!pendingAppearance()) this.settings.theme = theme;
    });
    const stopHistoryScope = onHistoryScopeChange((scope) => {
      if (this.standalone === "commits") {
        if (scope.from === "main") void this.applyHistoryScope(scope);
        return;
      }
      if (!this.standalone && scope.from === "list") void this.applyHistoryScope(scope);
    });
    const stopHistoryScopeRequest = onHistoryScopeRequest((repo) => {
      if (this.standalone || this.mode !== "live") return;
      const current = this.repoPath() ?? "";
      if (repo && current && !this.pathsMatch(repo, current)) return;
      broadcastHistoryScope(this.historyScope(), "main", true);
    });
    const onRememberPointer = this.rememberPointer.bind(this);
    const clipboardCloneWindow = this.inApp() ? getCurrentWindow().label === "main"
      : this.labPage && new URLSearchParams(window.location.search).get("scene") === "clipboard-clone";
    const stopClipboardClone = clipboardCloneWindow ? this.watchClipboardClone() : () => {};
    window.addEventListener("keydown", onShortcut);
    window.addEventListener("focus", onWindowFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("mousedown", onMouseNav);
    window.addEventListener("mousedown", onRememberPointer, true);
    window.addEventListener("mouseup", onMouseNav);
    // SvelteKit's router is initialized after hydration; wait a task before touching history.
    const historyTimer = window.setTimeout(addHistoryEntry, 0);
    window.addEventListener("popstate", onPop);
    const detachNav = () => {
    stopClipboardClone();
    stopTasks();
    stopTaskMonitor();
    stopPatchDrops();
    stopLocale();
    stopAppearance();
    stopHistoryScope();
    stopHistoryScopeRequest();
    this.stopDailyUpdateCheck();
    window.clearTimeout(historyTimer);
    window.removeEventListener("keydown", onShortcut);
    window.removeEventListener("focus", onWindowFocus);
    window.clearTimeout(focusStatusTimer);
    document.removeEventListener("visibilitychange", onVisibilityChange);
    window.removeEventListener("mousedown", onMouseNav);
    window.removeEventListener("mousedown", onRememberPointer, true);
    window.removeEventListener("mouseup", onMouseNav);
    window.removeEventListener("popstate", onPop);
    };
    if (this.labPage) {
    void this.bootLab();
    return detachNav;
    }
    if (!this.inApp()) {
    this.notices = sampleNotices;
    this.pulls = samplePulls;
    this.repoStats = { branch: "main", ahead: 5, behind: 0, commits: commits.length, branches: 2, lastSummary: commits[0]?.summary ?? "" };
    return detachNav;
    }
    let unlisten = () => {};
    let unprogress = () => {};
    let unmoved = () => {};
    let unresized = () => {};
    let unnav = () => {};
    let unfocus = () => {};
    let undocked = () => {};
    let udock = () => {};
    let unreveal = () => {};
    let ukept = () => {};
    let unhistoryAction = () => {};
    let unupdate = () => {};
    let placeTimer = 0;
    let firstRunTimer = 0;
    let stopped = false;
    this.mode = "loading";
    this.selectedPath = null;
    void invoke<AppInfo>("app_info").then((value) => {
      this.appInfo = value;
      if (value?.version) this.appVersion = value.version;
    }).catch(() => {});
    void invoke<string>("update_release_page").then((value) => { if (value) this.updateReleaseUrl = value; }).catch(() => {});
    void invoke<GitRuntime>("git_runtime").then((value) => {
      this.gitRuntime = value;
      if (this.actionError) return;
      if (!value.version) this.actionError = this.tr("chrome.gitMissing");
      else if (!value.minimum) this.actionError = this.tr("chrome.gitOld", { version: value.version });
    }).catch(() => {});
    this.scheduleDailyUpdateCheck();
    this.checkUpdateForCurrentDay();
    let targeted = false;
    let introduce = false;
    let onboard = false;
    void (async () => {
    try {
    const value = await invoke<Settings>("load_settings");
    if (stopped) return;
    this.adoptSettings(value);
    this.restoreAppearance(value.theme);
    onboard = this.takeFirstRunSetup();
    introduce = this.takeFeaturesIntro();
    if (introduce || onboard) void this.savePrefs(false);
    void invoke<string>("settings_path").then((path) => (this.settingsPath = path)).catch(() => {});
    if (value.windowWidth > 200 && value.windowHeight > 200 && !this.standalone) {
    try {
    const win = getCurrentWindow();
    await win.setPosition(new LogicalPosition(value.windowX, value.windowY));
    await win.setSize(new LogicalSize(value.windowWidth, value.windowHeight));
    } catch {
    /* a saved position can sit off the current desktop */
    }
    }
    try {
    unlisten = await listen<Parameters<ShellState["onRepositoryChange"]>[0]>("repo-changed", (event) => this.onRepositoryChange(event.payload));
    unprogress = await listen<{ path: string; percent: number }>("git-progress", (event) => {
    const percent = event.payload?.percent;
    const path = event.payload?.path;
    if (typeof percent === "number" && percent >= 0 && percent <= 100 && path) this.noteProgress(path, percent);
    });
    unupdate = await listen<UpdateProgress>("update-progress", (event) => {
    if (event.payload) this.noteUpdateProgress(event.payload);
    });
    } catch {
    /* the watcher is optional until a repository is open */
    }
    try {
    if (!this.standalone) {
    const win = getCurrentWindow();
    const remember = () => {
    window.clearTimeout(placeTimer);
    placeTimer = window.setTimeout(() => void this.saveWindow(), 400);
    };
    unmoved = await win.onMoved(remember);
    unresized = await win.onResized(remember);
    }
    } catch {
    /* placement events are optional */
    }
    try {
    unnav = await listen<{ view: string; repo: string; file: string; rev: string; base?: string }>("awegit-navigate", (event) => {
      void this.applyWindowNav(event.payload);
    });
    unfocus = await listen<{ repo?: string; id?: string }>("awegit-commit-focus", (event) => {
      const id = event.payload?.id ?? "";
      if (id) void this.applyCommitFocus(event.payload?.repo ?? "", id);
    });
    undocked = await listen<{ pane?: string }>("awegit-pane-docked", (event) => {
      if (this.standalone) return;
      const pane = event.payload?.pane;
      if ((pane === "history" || pane === "detail") && this.detachedPane === pane) this.detachedPane = null;
    });
    udock = await listen<{ pane?: string; repo?: string }>("awegit-pane-dock", (event) => {
      if (this.standalone !== "commits" && this.standalone !== "commit") return;
      const pane = this.standalone === "commits" ? "history" : "detail";
      if (event.payload?.pane && event.payload.pane !== pane) return;
      const repo = event.payload?.repo ?? "";
      if (repo && !this.pathsMatch(repo, this.repoPath() ?? "")) return;
      void this.closeStandaloneWindow();
    });
    unreveal = await listen<{ repo: string; id: string }>("awegit-reveal", (event) => {
      if (this.standalone) return;
      const repo = event.payload?.repo ?? "";
      const id = event.payload?.id ?? "";
      if (!id) return;
      void this.revealCommitIn(repo, id);
    });
    ukept = await listen<{ files?: string[] }>("awegit-preview-kept", (event) => {
      if (this.standalone) return;
      const files = (event.payload?.files ?? []).filter((file) => typeof file === "string" && file);
      if (files.length) this.actionError = this.tr("chrome.previewKept", { files: files.join(", ") });
    });
    unhistoryAction = await listen<HistoryActionRequest>("awegit-history-action", (event) => {
      void this.applyHistoryAction(event.payload);
    });
    } catch {
    /* navigation events are optional outside the desktop shell */
    }
    const params = new URLSearchParams(window.location.search);
    const queryRepo = params.get("repo");
    const queryFile = params.get("file");
    const queryView = params.get("view");
    const queryRev = params.get("rev") ?? "";
    const queryBase = params.get("base") ?? "";
    if (queryRepo) {
    targeted = true;
    await this.openRepo(queryRepo, { file: queryView === "history" ? queryFile : null });
    if (queryView === "blame" && queryFile) await this.showBlame(queryFile);
    if (queryView === "history" && queryFile) await this.showFileHistory(queryFile);
    if (queryView === "blob" && queryFile) {
      this.blobFile = queryFile;
      this.blobRev = params.get("rev") ?? "";
      await this.loadBlobPane();
    }
    if (queryView === "merge" && queryFile) await this.openTextMerge(queryFile);
    if (queryView === "baseline" && queryBase) {
      this.section = "history";
      await this.openBaseline({ id: queryBase });
    }
    if (queryView === "commits" || queryView === "commit") {
      this.section = "history";
      if (queryView === "commit" && queryBase) await this.openBaseline({ id: queryBase });
      else if (queryRev) {
        if (queryView === "commit") await this.selectCommit(queryRev);
        else this.highlightCommit(queryRev);
      }
      if (queryView === "commits") {
        if ((queryFile ?? "") !== this.historyFilter) {
          this.historyFilter = queryFile ?? "";
          if (this.mode === "live") await this.loadContext(undefined, { history: true, flow: false }, { cancel: false });
        }
        this.requestHistoryScope();
      }
    }
    return;
    }
    const workspace = this.settings.workspaces.find((item) => item.id === this.settings.currentWorkspace);
    if (workspace) {
    const tabs = workspace.openTabs.length > 0 ? [...workspace.openTabs] : [...workspace.repositories];
    this.repos = tabs;
    const target = tabs[Math.min(workspace.selectedTab, Math.max(0, tabs.length - 1))] ?? tabs[0];
    if (!target) {
    this.mode = "error";
    this.loadError = "";
    return;
    }
    await this.openRepo(target);
    if (this.snapshot) return;
    }
    const recent = this.settings.recent[0];
    if (!recent) {
    this.mode = "error";
    if (!this.loadError) this.loadError = this.actionError || "";
    return;
    }
    await this.openRepo(recent);
    if (!this.snapshot) {
    this.loadError = this.actionError || "Could not open the last repository.";
    this.mode = "error";
    }
    } catch (error) {
    if (!stopped) {
    this.loadError = this.message(error);
    this.mode = "error";
    }
    } finally {
    if (!stopped) {
      void this.loadExternalTools();
      if (this.settings.terminalCliFound == null && this.settings.terminalClis.length > 0) void this.detectTerminalClis(true);
      if (this.settings.agentDesktopFound == null && this.settings.agentDesktops.length > 0) void this.detectAgentDesktops(true);
    }
    if (!stopped && !targeted && introduce) this.dialog = "features";
    if (!stopped && onboard) firstRunTimer = window.setTimeout(() => { if (!stopped) void this.runFirstRunSetup(); }, 2500);
    }
    })();
    return () => {
    stopped = true;
    detachNav();
    window.clearTimeout(placeTimer);
    window.clearTimeout(firstRunTimer);
    unlisten();
    unprogress();
    unmoved();
    unresized();
    unnav();
    unfocus();
    undocked();
    udock();
    unreveal();
    ukept();
    unupdate();
    unhistoryAction();
    };
    });
  }
}
