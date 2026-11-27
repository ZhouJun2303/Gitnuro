import type { ShellState } from "./state.svelte";
import type { MenuItem } from "./types";
import { openUrl } from "@tauri-apps/plugin-opener";
import { beginWorktree, occupiedWorktree } from "./worktrees";
import { beginAiMerge } from "./ai-merge";

function currentBranch(shell: ShellState): string {
  return shell.snapshot?.branch || shell.branchLabel;
}

function rebaseInteractiveOnto(shell: ShellState, onto: string) {
  const hit = shell.historyItems.find((commit) => commit.refs?.some((ref) => ref === onto || ref.endsWith("/" + onto)));
  if (hit) {
    shell.selectedCommit = hit.id;
    shell.openRebase();
    return;
  }
  void shell.mutate({ action: "rebaseInteractive", onto, drop: [], steps: [], autostash: true, updateRefs: shell.settings.rebaseUpdateRefs });
}

export function localBranchMenu(shell: ShellState, row: { name: string; current: boolean }): MenuItem[] {
  const branch = shell.refs?.branches.find((item) => item.name === row.name);
  const occupied = occupiedWorktree(shell, row.name);
  const current = currentBranch(shell);
  const live = shell.mode === "live";
  const remote = branch?.upstream?.split("/")[0] || shell.refs?.remotes[0]?.name || "origin";
  const ontoDisabled = !live || !!shell.progress || row.current;
  return [
    {
      label: shell.tr(occupied ? "worktree.open" : "menu.checkout"),
      disabled: !live || row.current || (occupied ? occupied.missing : !!shell.progress),
      run: () => void shell.quickCheckout(row.name),
    },
    {
      label: shell.tr("menu.checkoutWorktree"),
      disabled: !live,
      run: () => beginWorktree(shell, { kind: "add", source: "refs/heads/" + row.name, branch: row.name }),
    },
    {
      label: shell.tr("menu.pushTo", { remote }),
      disabled: !live,
      run: () => { shell.draft = row.name; shell.draftExtra = remote; shell.draftUser = row.name; shell.dialog = "pushAs"; },
    },
    {
      label: shell.tr("menu.compareBranches"),
      disabled: !live || !shell.compareWith || shell.compareWith === row.name,
      run: () => { shell.drops = [shell.compareWith, row.name]; void shell.compareDrops(); },
    },
    {
      label: shell.tr("menu.mergeIntoBranch", { branch: current }),
      disabled: !live || !!shell.progress || row.current,
      run: () => { shell.draft = row.name; shell.draftExtra = shell.settings.mergeNoFf ? "no-ff" : "ff"; shell.dialog = "merge"; },
    },
    {
      label: shell.tr("menu.aiMerge"),
      disabled: !live || !!shell.progress,
      run: () => beginAiMerge(shell, { source: row.current ? (branch?.upstream || row.name) : row.name, target: current, kind: "branch" }),
    },
    {
      label: shell.tr("menu.rebaseCurrentOn", { current, branch: row.name }),
      disabled: ontoDisabled,
      run: () => void shell.mutate({ action: "rebase", onto: row.name, autostash: true }),
    },
    {
      label: shell.tr("menu.rebaseInteractiveOn", { current, branch: row.name }),
      disabled: ontoDisabled,
      run: () => rebaseInteractiveOnto(shell, row.name),
    },
    {
      label: shell.tr("menu.createBranch"),
      disabled: shell.mode === "loading",
      run: () => { shell.draft = ""; shell.draftExtra = "refs/heads/" + row.name; shell.dialog = "branch"; },
    },
    {
      label: shell.tr("menu.createTag"),
      disabled: shell.mode === "loading",
      run: () => { shell.draft = ""; shell.draftExtra = "refs/heads/" + row.name; shell.draftUser = ""; shell.dialog = "tag"; },
    },
    {
      label: shell.tr("menu.tracking"),
      disabled: !live,
      children: [
        {
          label: shell.tr("menu.setUpstream"),
          run: () => { shell.draft = row.name; shell.draftExtra = branch?.upstream ?? ""; shell.dialog = "upstream"; },
        },
        {
          label: shell.tr("menu.unsetUpstream"),
          disabled: !branch?.upstream,
          run: () => void shell.mutate({ action: "setUpstream", branch: row.name, upstream: "" }),
        },
      ],
    },
    {
      label: shell.tr("menu.rename"),
      disabled: !live,
      run: () => { shell.draft = row.name; shell.draftExtra = row.name; shell.dialog = "rename"; },
    },
    {
      label: shell.tr("menu.delete"),
      disabled: !live || row.current,
      run: () => shell.removeBranch(row.name),
    },
    {
      label: shell.tr("menu.forceDelete"),
      disabled: !live || row.current,
      run: () => shell.ask(shell.tr("dialog.forceDeleteBranch"), shell.tr("dialog.forceDeleteBranchBody"), shell.bindMutation({ action: "deleteBranch", name: row.name, force: true }), [], { subject: row.name, danger: true, confirmLabel: shell.tr("menu.forceDelete") }),
    },
    { label: shell.tr("menu.copyName"), run: () => shell.copyText(row.name) },
    { sep: true, label: "" },
    { label: shell.tr("menu.pushSelectedBranches"), disabled: shell.pushRefsDisabled("branches"), run: () => shell.openPushRefs("branches", row.name) },
    { label: shell.pinnedHere.has(row.name) ? shell.tr("menu.unpin") : shell.tr("menu.pin"), run: () => shell.togglePin(row.name) },
    { label: shell.tr("menu.createPr"), disabled: !shell.pullRequestUrl(row.name), run: () => void openUrl(shell.pullRequestUrl(row.name)) },
    { label: shell.tr("menu.hide"), run: () => shell.hideRef(row.name) },
    { label: shell.tr("menu.showOnly"), run: () => shell.showOnly(row.name) },
    ...shell.commandItems("branch"),
  ];
}

export function remoteBranchMenu(shell: ShellState, row: { remote: string; name: string }): MenuItem[] {
  const ref = `${row.remote}/${row.name}`;
  const full = `refs/remotes/${row.remote}/${row.name}`;
  const occupied = occupiedWorktree(shell, row.name);
  const current = currentBranch(shell);
  const live = shell.mode === "live";
  return [
    {
      label: shell.tr(occupied ? "worktree.open" : "menu.checkout"),
      disabled: occupied?.missing,
      run: () => void shell.quickCheckout(ref, { remote: row.remote, branch: row.name }),
    },
    {
      label: shell.tr("worktree.add"),
      run: () => beginWorktree(shell, { kind: "add", source: full }),
    },
    {
      label: shell.tr("menu.pullIntoBranch", { branch: current }),
      run: () => void shell.mutate({ action: "pullRef", remote: row.remote, branch: row.name, rebase: shell.settings.pullRebase, autostash: true }),
    },
    {
      label: shell.tr("menu.mergeIntoBranch", { branch: current }),
      disabled: !!shell.progress,
      run: () => { shell.draft = ref; shell.draftExtra = shell.settings.mergeNoFf ? "no-ff" : "ff"; shell.dialog = "merge"; },
    },
    {
      label: shell.tr("menu.aiMerge"),
      disabled: !live || !!shell.progress,
      run: () => beginAiMerge(shell, { source: ref, target: current, kind: "remote" }),
    },
    {
      label: shell.tr("menu.rebaseCurrentOn", { current, branch: ref }),
      disabled: !!shell.progress,
      run: () => void shell.mutate({ action: "rebase", onto: ref, autostash: true }),
    },
    {
      label: shell.tr("menu.rebaseInteractiveOn", { current, branch: ref }),
      disabled: !!shell.progress,
      run: () => rebaseInteractiveOnto(shell, ref),
    },
    {
      label: shell.tr("menu.createBranch"),
      disabled: shell.mode === "loading",
      run: () => { shell.draft = ""; shell.draftExtra = full; shell.dialog = "branch"; },
    },
    {
      label: shell.tr("menu.createTag"),
      disabled: shell.mode === "loading",
      run: () => { shell.draft = ""; shell.draftExtra = full; shell.draftUser = ""; shell.dialog = "tag"; },
    },
    {
      label: shell.tr("menu.deleteRemote"),
      run: () => shell.ask(shell.tr("menu.deleteRemote"), shell.tr("dialog.deleteRemoteBody"), shell.bindMutation({ action: "deleteRemoteBranch", remote: row.remote, branch: row.name }), [], { subject: ref, danger: true, confirmLabel: shell.tr("menu.deleteRemote") }),
    },
    { label: shell.tr("menu.copyName"), run: () => shell.copyText(ref) },
    {
      label: shell.tr("menu.pushHere"),
      run: () => void shell.mutate({ action: "pushRef", remote: row.remote, branch: row.name, forceWithLease: shell.settings.forceWithLease, killerPush: shell.settings.killerPush, rebase: shell.settings.pullRebase }),
    },
  ];
}
