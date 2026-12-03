import { emit, listen } from "@tauri-apps/api/event";
import { logClient } from "../perf";

/** The commit-list filter state one window sends to the window that shows the list. */
export type HistoryScope = {
  repo: string;
  allBranches: boolean;
  branches: string[];
  solo: string;
  file: string;
  worktree: { path: string; base: string; baseName: string } | null;
};

export type HistoryScopeOrigin = "main" | "list";

const eventName = "awegit-history-scope";
const requestName = "awegit-history-scope-request";
const desktop = () => "__TAURI_INTERNALS__" in window;
let lastSent = "";

export function isHistoryScope(value: unknown): value is HistoryScope {
  if (!value || typeof value !== "object") return false;
  const scope = value as Partial<HistoryScope>;
  return typeof scope.repo === "string"
    && typeof scope.allBranches === "boolean"
    && Array.isArray(scope.branches) && scope.branches.every((name) => typeof name === "string")
    && typeof scope.solo === "string"
    && typeof scope.file === "string"
    && (scope.worktree === null || (!!scope.worktree && typeof scope.worktree === "object"
      && typeof scope.worktree.path === "string"
      && typeof scope.worktree.base === "string"
      && typeof scope.worktree.baseName === "string"));
}

/** Carry the filters a sidebar action just changed to the window that owns the list. */
export function broadcastHistoryScope(scope: HistoryScope, from: HistoryScopeOrigin, force = false) {
  const message = { ...scope, from };
  const key = JSON.stringify(message);
  if (!force && key === lastSent) return;
  lastSent = key;
  if (desktop()) {
    void emit(eventName, message).catch((error) => logClient("warn", "history", "broadcast", String(error)));
  } else {
    const channel = new BroadcastChannel(eventName);
    channel.postMessage(message);
    channel.close();
  }
}

export function onHistoryScopeChange(update: (scope: HistoryScope & { from?: HistoryScopeOrigin }) => void) {
  let active = true;
  let stop = () => {};
  const receive = (value: unknown) => {
    if (active && isHistoryScope(value)) update(value as HistoryScope & { from?: HistoryScopeOrigin });
  };
  if (desktop()) {
    void listen<HistoryScope>(eventName, ({ payload }) => receive(payload)).then((unlisten) => {
      if (active) stop = unlisten;
      else unlisten();
    }).catch((error) => logClient("warn", "history", "listen", String(error)));
  } else {
    const channel = new BroadcastChannel(eventName);
    channel.onmessage = ({ data }) => receive(data);
    stop = () => channel.close();
  }
  return () => { active = false; stop(); };
}

/** A window that just opened or regained focus asks the sidebar window for its filters. */
export function requestHistoryScope(repo: string) {
  if (desktop()) {
    void emit(requestName, { repo }).catch((error) => logClient("warn", "history", "request", String(error)));
  } else {
    const channel = new BroadcastChannel(requestName);
    channel.postMessage({ repo });
    channel.close();
  }
}

export function onHistoryScopeRequest(update: (repo: string) => void) {
  let active = true;
  let stop = () => {};
  const receive = (value: unknown) => {
    if (!active || !value || typeof value !== "object") return;
    const repo = (value as { repo?: unknown }).repo;
    update(typeof repo === "string" ? repo : "");
  };
  if (desktop()) {
    void listen<{ repo?: string }>(requestName, ({ payload }) => receive(payload)).then((unlisten) => {
      if (active) stop = unlisten;
      else unlisten();
    }).catch((error) => logClient("warn", "history", "request-listen", String(error)));
  } else {
    const channel = new BroadcastChannel(requestName);
    channel.onmessage = ({ data }) => receive(data);
    stop = () => channel.close();
  }
  return () => { active = false; stop(); };
}
