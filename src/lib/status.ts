/** A changed path returned by the Rust `workspace_status` command. */
export type ChangeKind = "added" | "modified" | "deleted" | "renamed" | "conflict" | "untracked";

export type StatusFile = {
  path: string;
  kind: ChangeKind;
  previousPath: string | null;
  submoduleDirty?: number;
};

/** HEAD text, branch id, and the index trailer. A match means those files did not change. */
export type StatusFingerprint = {
  head: string;
  refId: string;
  indexLen: number;
  indexSum: string;
  /** Stable signature of the checked-out submodule HEADs and indexes. */
  submoduleSum?: string;
  worktreeSum?: string;
};

export type StatusSnapshot = {
  /** A stage response updates only these paths; a later full read reconciles the repository. */
  statusPaths?: string[];
  revision?: number;
  path: string;
  branch: string | null;
  commitIntent?: { head: string | null; index: string };
  staged: StatusFile[];
  unstaged: StatusFile[];
  /** Present after a full status read. Absent on a path-limited read. */
  fingerprint?: StatusFingerprint | null;
};

/** Index blob size of one staged path, as returned by the `staged_sizes` command. */
export type StagedFileSize = {
  path: string;
  bytes: number;
};

/** Match Rust's UTF-8 path order, including supplementary Unicode characters. */
export function statusPathBefore(left: string, right: string) {
  const length = Math.min(left.length, right.length);
  for (let index = 0; index < length; index++) {
    if (left.charCodeAt(index) !== right.charCodeAt(index)) return left.codePointAt(index)! < right.codePointAt(index)!;
  }
  return left.length < right.length;
}

export type DiffLineKind = "add" | "delete" | "hunk" | "context" | "meta";

export type DiffLine = {
  kind: DiffLineKind;
  text: string;
  stageAt?: number;
  workAt?: number;
};

export type FileDiff = {
  /** Backend fingerprint used by queued line and hunk edits. */
  version?: string;
  path: string;
  staged: boolean;
  binary: boolean;
  truncated: boolean;
  loadable: boolean;
  lines: DiffLine[];
  hunks: number;
  /** Bytes on the old side; null when the file is new. */
  oldBytes: number | null;
  /** Bytes on the new side; null when the file was deleted. */
  newBytes: number | null;
};

export type BadgeTone = "added" | "modified" | "deleted";

/** Single-letter badge used in the file list. */
export function badge(kind: ChangeKind): { letter: string; tone: BadgeTone } {
  switch (kind) {
    case "added":
      return { letter: "A", tone: "added" };
    case "modified":
      return { letter: "M", tone: "modified" };
    case "deleted":
      return { letter: "D", tone: "deleted" };
    case "renamed":
      return { letter: "R", tone: "modified" };
    case "conflict":
      return { letter: "C", tone: "deleted" };
    case "untracked":
      return { letter: "?", tone: "added" };
  }
}

export type CommitDetail = {
  id: string;
  summary: string;
  body: string;
  author: string;
  authorEmail: string;
  authorAt: number;
  committer: string;
  committerEmail: string;
  committerAt: number;
  parents: string[];
};

export type CommitRow = {
  id: string;
  shortId: string;
  summary: string;
  author: string;
  when: string;
  parents: string[];
  refs: string[];
  lane: number;
  at: number;
  email?: string;
  unpushed?: boolean;
  remoteOnly?: boolean;
  remoteMarksPending?: boolean;
};

export type BranchRow = {
  name: string;
  upstream: string | null;
  /** Remote-tracking ref without the refs/remotes/ prefix. */
  remoteUpstream?: string;
  ahead: number;
  behind: number;
  current: boolean;
};

export type RemoteRow = {
  name: string;
  url: string | null;
  head: string | null;
  branches: string[];
};

export type TagRow = { name: string; id: string };
export type StashRow = { name: string; summary: string; id?: string; parent?: string };
export type SubmoduleRow = {
  path: string;
  /** Checked-out commit. Empty if HEAD is unavailable. */
  id: string;
  /** Gitlink commit recorded in the superproject index. */
  recorded: string;
  conflict?: [string | null, string | null, string | null];
  /** Checked-out branch. Empty for a detached HEAD or a missing checkout. */
  branch: string;
  /** Target branch named in `.gitmodules`, with "." resolved against the superproject. */
  configuredBranch: string;
  inheritsBranch: boolean;
  ready: boolean;
  brokenCheckout: boolean;
  configError?: string;
  configKey: string;
};
export type SubmoduleRemoteCommit = {
  id: string;
  state: "inTarget" | "outsideTarget" | "targetMissing" | "reachable" | "unreachable";
  ref?: string;
};
export type SubmoduleRemoteRow = {
  path: string;
  configKey: string;
  target: string;
  url: string;
  recorded?: SubmoduleRemoteCommit;
  checkout?: SubmoduleRemoteCommit;
  error?: string;
};
export type WorktreeRow = {
  path: string;
  branch: string | null;
  head: string | null;
  detached: boolean;
  main: boolean;
  bare: boolean;
  missing: boolean;
  locked: string | null;
  prunable: string | null;
};

export type RefSnapshot = {
  labels?: Record<string, string[]>;
  revision?: number;
  head?: string | null;
  currentHistoryTips?: string[];
  branches: BranchRow[];
  remotes: RemoteRow[];
  tags: TagRow[];
  stashes: StashRow[];
  submodules: SubmoduleRow[];
  worktrees: WorktreeRow[];
  hiddenRefs?: string[];
  expandedGroups?: string[];
  signOffSet?: boolean;
  signOff?: boolean;
  signOffFormat?: string;
};

export type InProgress = "merge" | "rebase" | "cherryPick" | "revert" | "am";

export type MergeState = {
  source: string;
  into: string;
  files: { status: string; path: string; previousPath?: string | null }[];
};

export type BlameLine = {
  id: string;
  shortId: string;
  summary: string;
  author: string;
  line: number;
  text: string;
  truncated?: boolean;
};

/** One entry in the commit composer's type picker. */
export type CommitTypeRecord = {
  /** Lowercase name before the colon, such as `feat`. */
  name: string;
  /** `#rrggbb` swatch. */
  color: string;
  /** Custom description. Empty keeps the translated description of a built-in type. */
  label: string;
};

export type ToolRecord = {
  id: string;
  name: string;
  path: string;
  /** Diff: `{left}` `{right}` `{file}`. Merge: `{ours}` `{theirs}` `{base}` `{working}` `{file}`. Editor: `{file}` `{line}`. */
  args: string;
  /** Lowercase suffixes without the dot. Empty means every file. */
  extensions: string[];
  /** Used for files that match no explicit extension rule. */
  fallback: boolean;
};

/** One configured terminal CLI: a label and the command or path to launch. */
export type AgentLaunchOptions = {
  args?: string;
  env?: string;
};

export type TerminalCli = AgentLaunchOptions & {
  id: string;
  name: string;
  disabled?: boolean;
  /** A command on PATH or an absolute executable path. Empty launches `name`. */
  path: string;
};

/** One agent desktop. `{path}` in `url` is the repository directory. */
export type AgentDesktop = AgentLaunchOptions & {
  id: string;
  name: string;
  disabled?: boolean;
  url: string;
  /** Absolute launcher path, used in place of the URL when set. */
  path?: string;
};

export type Settings = {
  theme: string;
  pullRebase: boolean;
  /** Save and close Excel workbooks inside the repository during a pull. */
  excelAutoSaveOnPull: boolean;
  autostashIncludeUntracked: boolean;
  fetchPrune: boolean;
  diffStyle: string;
  proxy: string;
  aiBaseUrl: string;
  aiModel: string;
  aiApiKey: string;
  terminal: string;
  swapPanes: boolean;
  showEntireFile: boolean;
  linesHeight: string;
  uiScale: number;
  seniorMode: boolean;
  uiFont: string;
  codeFont: string;
  uiFontWeight: number;
  codeFontWeight: number;
  commitRowHeight: number;
  commitSubjectFontSize: number;
  commitAuthorFontSize: number;
  commitShaFontSize: number;
  commitTimeFontSize: number;
  changesRowHeight: number;
  changesFontSize: number;
  changesMetaFontSize: number;
  changesIndentCh: number;
  detailBodyFontSize: number;
  detailTabFontSize: number;
  detailMetaFontSize: number;
  sidebarFontSize: number;
  sidebarSectionFontSize: number;
  dateRelative: boolean;
  dateFormat: string;
  date24h: boolean;
  hiddenRefs: string;
  authorName: string;
  authorEmail: string;
  sslVerify: boolean;
  sslCaFile: string;
  proxyUser: string;
  proxyPassword: string;
  proxyEnabled: boolean;
  proxyType: string;
  proxyHost: string;
  proxyPort: number;
  signCommits: boolean;
  mergeNoFf: boolean;
  cloneDirectory: string;
  windowX: number;
  windowY: number;
  windowWidth: number;
  windowHeight: number;
  treeFiles: boolean;
  gravatar: boolean;
  signOff: boolean;
  signOffFormat: string;
  forceWithLease: boolean;
  /** A rejected push pulls the remote branch and retries once, aborting on conflict. */
  killerPush: boolean;
  aiEnabled: boolean;
  aiLanguage: string;
  aiMaxChars: number;
  aiPrompt: string;
  aiMergePrompt: string;
  conflictPrompt: string;
  aiPromptStyle: string;
  aiReasoningEffort: "low" | "medium" | "high";
  aiTemperature: number;
  logDirectory: string;
  recent: string[];
  recentWorkspaceLimit: number;
  recentRepoPins: { id: string; path: string }[];
  workspaces: WorkspaceRecord[];
  currentWorkspace: string;
  commands: CommandRecord[];
  shortcuts: Record<string, string[]>;
  flowMaster: string;
  flowDevelop: string;
  flowFeature: string;
  flowRelease: string;
  flowHotfix: string;
  flowSupport: string;
  expandedGroups: string[];
  locale: string;
  diffTool: string;
  mergeTool: string;
  githubToken: string;
  gitlabToken: string;
  gitlabHost: string;
  showDiffMarks: boolean;
  diffFontSize: number;
  disableSyntaxHighlight: boolean;
  commitSort: string;
  fetchAutomatically: boolean;
  fetchTags: boolean;
  tabIndicator: boolean;
  updateSubmodulesOnCheckout: boolean;
  branchSpace: string;
  pushOnCommit: boolean;
  compactBranchLabels: boolean;
  errorLogDays: number;
  flowHistoryDays: number;
  flowAutoOpen: boolean;
  flowAutoClose: boolean;
  messageLow: number;
  messageHigh: number;
  spellChecking: string;
  pageGuide: number;
  highlightIssues: boolean;
  shellKind: string;
  shellPath: string;
  shellArgs: string;
  /** Configured terminal CLIs, in launch-menu order. */
  terminalClis: TerminalCli[];
  /** CLI id to the executable found by the last scan. null means not scanned yet. */
  terminalCliFound: Record<string, string> | null;
  /** Agent desktops, in menu order. */
  agentDesktops: AgentDesktop[];
  /** App id to the last scan. `url:` opens the template. A bare path is started with the directory. null means not scanned yet. */
  agentDesktopFound: Record<string, string> | null;
  diffToolName: string;
  diffToolPath: string;
  diffToolArgs: string;
  mergeToolName: string;
  mergeToolPath: string;
  mergeToolArgs: string;
  diffTools: ToolRecord[];
  mergeTools: ToolRecord[];
  editorTools: ToolRecord[];
  ignoreSpace: boolean;
  verticalTabs: boolean;
  pinnedRefs: string[];
  sourceDirectories: string[];
  groupNames: string[];
  showWhitespace: boolean;
  fileLayout: string;
  fakeIgnore: boolean;
  tabLabels: string[];
  tabColors: string[];
  accounts: Account[];
  bitbucketToken: string;
  azureToken: string;
  azureOrg: string;
  oauthClientId: string;
  /** Toolbar Fetch opens its options dialog before running. Off runs the same defaults immediately. */
  fetchDialogs: boolean;
  /** Toolbar Pull opens its options dialog before running. Off runs the same defaults immediately. */
  pullDialogs: boolean;
  /** Toolbar Push opens its options dialog before running. Off runs the same defaults immediately. */
  pushDialogs: boolean;
  fetchAllRemotes: boolean;
  pushAllTags: boolean;
  checkoutAfterCreate: boolean;
  stashIncludeUntracked: boolean;
  diffWordWrap: boolean;
  diffContext: number;
  statusInterval: number;
  showWorktrees: boolean;
  showBranchStatusLabels: boolean;
  maxCommits: number;
  rebaseUpdateRefs: boolean;
  applyStashDelete: boolean;
  pushTagOnCreate: boolean;
  workspaceShowTitle: boolean;
  scanDepth: number;
  /** Last commit-message type chosen in the composer. */
  commitType: string;
  /** Types offered by the composer. Empty keeps the built-in list. */
  commitTypes: CommitTypeRecord[];
  /** Update banner stays hidden for this version until a newer one is published. */
  dismissedUpdate: string;
  /** Install updates without showing the installer window. */
  silentInstall: boolean;
  /** `pending` on a brand-new install, otherwise `seen`. */
  featuresIntro: string;
  /** `pending` asks a new install to show the first-run setup once. */
  onboarding: string;
  /** `recovered-backup` when the last load restored a damaged settings file; `reset-corrupt` when the damaged file was kept and defaults were loaded. */
  recoveryNotice?: string;
  /** Draw the full conflicted file and every block in the changes pane. Off, because large files stall the window. */
  showConflictPreview: boolean;
  /** For large Excel merge sheets, draw conflict columns and a small context region only. */
  excelMergeFocusMode: boolean;
  /** Warn when the staged content of the next commit exceeds this many MiB. Zero turns the warning off. */
  sizeWarningTotalMb: number;
  /** Warn when one staged file exceeds this many MiB. Zero turns the warning off. */
  sizeWarningFileMb: number;
};

export type ForkImport = {
  settings: Settings;
  preferences: number;
  repositories: number;
  workspaces: number;
};

export type Account = {
  id: string;
  forge: string;
  label: string;
  token: string;
  host: string;
  clientId: string;
  login: string;
  name: string;
  email: string;
  avatarUrl: string;
  defaultForHost: boolean;
};

export type WorkspaceRecord = {
  id: string;
  name: string;
  repositories: string[];
  openTabs: string[];
  selectedTab: number;
  tabsSeeded?: boolean;
  /** Count-based width kept with the workspace. The strip paints from `fillWorkspaceTabs` when dirty. */
  tabWidth?: number;
};

/** Built-in workspace for pinned and recently opened repositories. */
export const recentWorkspaceId = "awegit-recent";
export const defaultRecentWorkspaceLimit = 5;

/** Narrowest project tab. Past this, the strip scrolls instead of shrinking further. */
export const workspaceTabFloor = 96;

/** Fallback tab label size; the strip otherwise uses its computed UI font size. */
export const workspaceTabFontDefault = 14;
export const workspaceTabFontMin = 10;

/** Move `path` next to `target`; null when either is not in the list. */
export function moveWorkspacePath(list: string[], path: string, target: string, after: boolean) {
  if (path === target || !list.includes(path) || !list.includes(target)) return null;
  const next = list.filter((item) => item !== path);
  const at = next.indexOf(target);
  if (at < 0) return null;
  next.splice(after ? at + 1 : at, 0, path);
  return next;
}

/** Width to store for a workspace. More repositories get a narrower tab. */
export function workspaceTabWidth(count: number) {
  if (count <= 1) return 220;
  if (count === 2) return 200;
  if (count <= 4) return 168;
  if (count <= 8) return 140;
  if (count <= 12) return 112;
  return workspaceTabFloor;
}

/**
 * Split `available` pixels across `count` tabs so the row is full.
 * The last tab receives the leftover pixels. Below the floor, every tab stays
 * at the floor and the strip scrolls.
 */
export function fillWorkspaceTabs(available: number, count: number) {
  const n = Math.max(1, Math.trunc(count));
  const space = Math.max(0, Math.trunc(available));
  const share = Math.floor(space / n);
  if (share < workspaceTabFloor) {
    if (n === 1) return { width: space, extra: 0 };
    return { width: workspaceTabFloor, extra: 0 };
  }
  return { width: share, extra: space - share * n };
}

export type CommandRecord = {
  id: string;
  name: string;
  target: string;
  command: string;
  prompt: string;
  shared: boolean;
  repo: string;
};

export type ConflictSides = {
  /** Common ancestor from index stage 1. Empty when the conflict has no base blob. */
  base?: string;
  /** Backend fingerprint used to reject writes after an external change. */
  version?: string;
  combined?: string;
  ours: string;
  theirs: string;
  working: string;
};

export type ConflictCommit = {
  id: string;
  short: string;
  subject: string;
  author: string;
  email: string;
  /** Unix seconds from `%at`. */
  at: number;
};

export type ConflictParty = {
  label: string;
  state: "added" | "modified" | "deleted" | "unchanged";
  bytes: number;
  commit?: ConflictCommit | null;
  /** Commits since the two sides diverged that changed this side's file. */
  revisions: ConflictCommit[];
};

export type ConflictView = {
  ours: ConflictParty;
  theirs: ConflictParty;
  binary: boolean;
  /** Broad conflict class used by the workbench for a focused action card. */
  kind?: "content" | "binary" | "deleteModify" | "rename" | "path";
  basePath?: string | null;
  oursPath?: string | null;
  theirsPath?: string | null;
};

export type FilePreview = {
  mime: string;
  dataUrl: string;
  animated: boolean;
};

export type AppInfo = {
  gitBash?: string | null;
  version: string;
  appCode: number;
  build: string;
  platform: string;
  arch: string;
  tauri: string;
  debug: boolean;
};

export type UpdateNotice = {
  appVersion: string;
  appCode: number;
  downloadUrl: string;
  notes: string;
  installable: boolean;
  sha256?: string;
  releaseUrl?: string;
  fileName?: string;
};

export type UpdateProgress = {
  phase: "connecting" | "downloading" | "verifying" | "done";
  percent: number | null;
  received: number;
  total: number;
};

export type GitRuntime = {
  program: string;
  version: string;
  mergeTree: boolean;
  lfs: boolean;
  minimum: boolean;
};

export type RepoScan = {
  cursor?: string | null;
  paths: string[];
  truncated: boolean;
};

export type Suggestion = {
  summary: string;
  description: string;
};
