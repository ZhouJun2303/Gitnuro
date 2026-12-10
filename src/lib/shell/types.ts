import type { Locale } from "../i18n";
import type { AgentPickerState } from "./agent-picker.svelte";

export type Mode = "sample" | "loading" | "live" | "error";

export type Side = "staged" | "unstaged";

/** A main-window region that can take over the body: the sidebar, the history list, or the commit detail. */
export type PaneId = "sidebar" | "history" | "detail";

/** A commit pane that can open in its own window. */
export type DetachedPaneId = "history" | "detail";

export type Row = { path: string; letter: string; tone: "added" | "modified" | "deleted" };

export type PatchSide = { kind: "rev"; rev: string; file: string } | { kind: "worktree"; file: string };

export type PatchSides = { before: PatchSide | null; after: PatchSide };

export type Dialog =
    | "branch"
    | "flow"
    | "clone"
    | "open"
    | "prefs"
    | "reset"
    | "command"
    | "tag"
    | "remote"
    | "remoteRefspecs"
    | "repoInfo"
    | "squash"
    | "credential"
    | "fetch"
    | "pull"
    | "push"
    | "pushRefs"
    | "stash"
    | "rename"
    | "upstream"
    | "rebase"
    | "patch"
    | "exportPatch"
    | "about"
    | "features"
    | "feedback"
    | "submodule"
    | "worktree"
    | "output"
    | "mergeConflict"
    | "conflictAgent"
    | "workspace"
    | "reword"
    | "merge"
    | "aiMerge"
    | "repo"
    | "continue"
    | "gitignore"
    | "stats"
    | "lfs"
    | "github"
    | "stashRename"
    | "stashBranch"
    | "checkoutNotice"
    | "activity"
    | "mailmap"
    | "ssh"
    | "stale"
    | "pushAs"
    | "askInput"
    | "renameTab"
    | "colorTab"
    | "groupRename"
    | "editorImport"
    | "update"
    | null;

export type AiMergeKind = "branch" | "remote" | "worktree";

export type AiMergePromptLanguage = Locale | "custom";

export type AiMergeState = {
  source: string;
  target: string;
  kind: AiMergeKind;
  worktreePath: string;
  directory: string;
  checkedOut: boolean;
  remoteSource: boolean;
  promptLanguage: AiMergePromptLanguage;
  promptDrafts: Partial<Record<AiMergePromptLanguage, string[]>>;
  promptPages: string[];
  promptRevision: number;
  promptFile: string;
  fakeRules: string;
  rulesRead: number;
  rulesPending: boolean;
  rulesError: string;
  agentPicker: AgentPickerState;
};

export type RemoteRefspecs = { fetch: string[]; push: string[] };
export type PushRefsKind = "branches" | "tags";

export type MergePick = "ours" | "theirs" | "both" | "none";

export type MergePiece =
    | { kind: "text"; text: string }
    | {
        kind: "hunk";
        id?: string;
        base?: string;
        ours: string;
        theirs: string;
        pick: MergePick;
        baseLines?: number;
        oursLines?: number;
        theirsLines?: number;
        markers?: [start: number, end: number];
      };

export type MergeFileEntry = {
  path: string;
  previousPath?: string | null;
  kind: "conflict" | "draft" | "resolved";
  binary?: boolean;
  conflictKind?: "content" | "binary" | "deleteModify" | "rename" | "path";
};

export type RepoFacts = {
    ignored: string[];
    bisectActive: boolean;
    bisectLog: string;
    template: string;
    headMessage: string;
    weekday: number[];
    hour: number[];
    lfs: string;
    hot: { path: string; count: number }[];
  };

export type MenuItem = { label: string; run?: () => void; disabled?: boolean; shortcut?: string; children?: MenuItem[]; sep?: boolean; checked?: boolean; icon?: { id?: string; kind: "desktop" | "cli" } };

export type MenuItems = MenuItem[] | (() => MenuItem[]);

export type ConfirmAsk = {
    title: string;
    body: string;
    /** The name, path, or summary the action targets. Shown on one line. */
    subject?: string;
    detail?: string;
    danger?: boolean;
    /** Focus the confirm button on open instead of Cancel. For dialogs opened by keyboard. */
    focusConfirm?: boolean;
    confirmLabel?: string;
    revert?: { commit: boolean; message: string };
    /** All paths shown in the confirmation list. */
    files?: string[];
    /** Paths checked when the confirmation opened or changed inside it. */
    selectedFiles?: string[];
    run: (selectedFiles?: string[]) => void;
};

export type TreeEntry = { key: string; kind: "dir" | "file"; path: string; file?: Row; depth: number };

export type RepoEntry =
    | { kind: "folder"; path: string; name: string; repos: string[] }
    | { kind: "repo"; path: string };

export type CommandFilter = "all" | "user" | "background" | "errors" | "notices";

export type StoredError = {
    id: number;
    at: number;
    title: string;
    text: string;
    command: string;
  };

export type CommandEntry = {
    id: number;
    title: string;
    summary: string;
    command: string;
    output: string;
    ok: boolean;
    at: number;
    source: "user" | "background";
    /** When set, this row is a live status notice, not a git command. */
    noticeId?: StatusNoticeId;
  };

export type StatusNoticeId = "conflicts" | "progress" | "bisect" | "error" | "update" | "clone-done";

export type StatusTone = "conflict" | "progress" | "busy" | "error" | "info";

export type StatusNoticeAction = {
    id: string;
    label: string;
    disabled?: boolean;
  };

export type StatusNotice = {
    id: StatusNoticeId;
    /** Lower wins the identity floor. */
    priority: number;
    tone: StatusTone;
    title: string;
    detail: string;
    dataLayer: string;
    /** True when this notice may occupy the identity floor. */
    floor: boolean;
    actions: StatusNoticeAction[];
  };

/** Stable negative ids so notice rows do not collide with command log ids. */
export const STATUS_NOTICE_ENTRY: Record<StatusNoticeId, number> = {
    conflicts: -101,
    progress: -102,
    bisect: -103,
    error: -104,
    update: -105,
    "clone-done": -106,
  };

export type RepoJob = { label: string; percent: number | null; depth: number };

export type PrefTab = "general" | "fonts" | "workspace" | "diff" | "previewFormats" | "commit" | "ai" | "git" | "integration" | "network" | "accounts" | "advanced" | "commands" | "shortcuts";

/** `keywords` holds the label in other UI languages, so a query typed in any language still matches. */
export type LaunchItem = { label: string; keywords?: string; group: string; run: () => void; stay?: boolean };

export type Place = {
    section: "changes" | "history";
    path: string | null;
    side: Side;
    commit: string | null;
    blame: boolean;
    tree: boolean;
    historyFilter: string;
  };

export type SearchKey = "recent" | "side" | "commit" | "file" | "detail"
