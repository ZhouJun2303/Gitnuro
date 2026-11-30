import type { StatusFingerprint } from "../status";

/** Paths named by the watcher while this repository was in the background. */
export type WatchNote = {
  revision: number;
  scope: "status" | "full";
  paths: string[] | null;
};

export type StatusProbe = {
  fingerprint: StatusFingerprint;
  revision: number;
  watcherAlive: boolean;
};

export type OpenPlan =
  | { kind: "paths"; paths: string[] }
  | { kind: "full" };

export const STATUS_PATH_LIMIT = 512;

export function sameFingerprint(left: StatusFingerprint | null | undefined, right: StatusFingerprint | null | undefined) {
  if (left === right) return true;
  return !!left && !!right && left.head === right.head && left.refId === right.refId && left.indexLen === right.indexLen
    && left.indexSum === right.indexSum && (left.submoduleSum ?? "") === (right.submoduleSum ?? "")
    && (left.worktreeSum ?? "") === (right.worktreeSum ?? "");
}

/**
 * An unchanged index and a complete batch of named events let us paint a
 * provisional update. The watcher covers selected directories, so even an
 * unchanged revision needs a full worktree read when returning to a tab.
 */
export function planStatusRefresh(input: {
  fingerprint: StatusFingerprint | null | undefined;
  seen: number;
  unverified: boolean;
  probe: StatusProbe | null;
  note: WatchNote | null;
}): OpenPlan {
  if (input.unverified || !input.fingerprint || !input.probe?.watcherAlive || !sameFingerprint(input.fingerprint, input.probe.fingerprint)) {
    return { kind: "full" };
  }
  const note = input.note;
  if (note?.scope === "status" && note.revision > input.seen && note.revision === input.probe.revision
    && note.paths?.length && note.paths.length <= STATUS_PATH_LIMIT) {
    return { kind: "paths", paths: note.paths };
  }
  return { kind: "full" };
}

export function mergeWatchNote(previous: WatchNote | null, scope: "status" | "full", revision: number, paths: string[] | null | undefined): WatchNote {
  const incoming = scope === "status" && revision > 0 && paths?.length && paths.length <= STATUS_PATH_LIMIT ? paths : null;
  const nextRevision = Math.max(previous?.revision ?? 0, revision);
  if (!incoming || (previous && (previous.scope === "full" || previous.paths == null))) {
    return { revision: nextRevision, scope: "full", paths: null };
  }
  const merged = [...new Set([...(previous?.paths ?? []), ...incoming])];
  if (merged.length > STATUS_PATH_LIMIT) return { revision: nextRevision, scope: "full", paths: null };
  return { revision: nextRevision, scope: "status", paths: merged };
}
