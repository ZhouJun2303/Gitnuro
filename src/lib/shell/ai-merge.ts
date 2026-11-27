import { invoke } from "../perf";
import type { AgentDesktop, TerminalCli } from "../status";
import type { ShellState } from "./state.svelte";
import type { AiMergeKind, AiMergeState } from "./types";

function detectedClis(shell: ShellState): TerminalCli[] {
  const found = shell.settings.terminalCliFound;
  if (!found) return [];
  return shell.settings.terminalClis.filter((cli) => found[cli.id]);
}

function detectedDesktops(shell: ShellState): AgentDesktop[] {
  const found = shell.settings.agentDesktopFound;
  if (!found) return [];
  return shell.settings.agentDesktops.filter((app) => found[app.id]);
}

function defaultAgent(shell: ShellState): Pick<AiMergeState, "agentKind" | "agentId"> {
  const cli = detectedClis(shell)[0];
  if (cli) return { agentKind: "cli", agentId: cli.id };
  const app = detectedDesktops(shell)[0];
  if (app) return { agentKind: "desktop", agentId: app.id };
  return { agentKind: "", agentId: "" };
}

function directoryFor(shell: ShellState, target: string): { directory: string; checkedOut: boolean } {
  const worktrees = shell.refs?.worktrees ?? [];
  const checkout = worktrees.find((row) => !row.missing && !row.bare && row.branch === target);
  if (checkout) return { directory: checkout.path, checkedOut: true };
  const repo = shell.repoPath() ?? "";
  if (shell.snapshot?.branch === target && repo) return { directory: repo, checkedOut: true };
  const main = worktrees.find((row) => row.main);
  return { directory: main?.path || repo, checkedOut: false };
}

function isRemoteSource(shell: ShellState, source: string): boolean {
  if (shell.refs?.branches.some((branch) => branch.name === source)) return false;
  const head = source.split("/")[0] ?? "";
  return !!head && (shell.refs?.remotes.some((remote) => remote.name === head) ?? false);
}

function promptText(shell: ShellState, state: AiMergeState): string {
  const situation = state.kind === "worktree" && state.worktreePath
    ? shell.tr("dialog.aiMergeSituationWorktree", { path: state.worktreePath })
    : state.checkedOut
      ? shell.tr("dialog.aiMergeSituationCheckedOut")
      : shell.tr("dialog.aiMergeSituationCheckout");
  const remoteNote = state.remoteSource ? shell.tr("dialog.aiMergeRemoteSource") : "";
  const template = shell.settings.aiMergePrompt.trim() || shell.tr("dialog.aiMergePromptBody");
  const values: Record<string, string> = {
    source: state.source,
    target: state.target,
    directory: state.directory,
    situation,
    remoteNote,
    fakeignore: fakeSectionFor(shell, state.directory),
  };
  let text = template;
  for (const [key, value] of Object.entries(values)) text = text.split(`{${key}}`).join(value);
  const fake = values.fakeignore.trim();
  if (fake && !template.includes("{fakeignore}")) text = `${text.trimEnd()}\n\n${fake}`;
  return text;
}

/** `.fakeignore` rules are read once per directory and locale. */
let fakeFor = "";
let fakeText = "";

function fakeKey(shell: ShellState, directory: string): string {
  return `${directory}\u0000${shell.activeLocale}`;
}

function fakeSectionFor(shell: ShellState, directory: string): string {
  return directory && fakeFor === fakeKey(shell, directory) ? fakeText : "";
}

function ensureFakeRules(shell: ShellState, directory: string): void {
  if (!directory) return;
  const key = fakeKey(shell, directory);
  if (key === fakeFor) return;
  fakeFor = key;
  fakeText = "";
  if (shell.settings.fakeIgnore === false) return;
  void invoke<string>("fakeignore_prompt", { path: directory, locale: shell.activeLocale, purpose: "merge" })
    .then((text) => {
      if (fakeFor !== key) return;
      fakeText = (text ?? "").trimEnd();
      if (!fakeText || !shell.aiMerge || shell.aiMerge.promptTouched || shell.aiMerge.directory !== directory) return;
      shell.aiMerge = withPlace(shell, { ...shell.aiMerge, promptTouched: false });
    })
    .catch(() => {});
}

function withPlace(shell: ShellState, state: AiMergeState): AiMergeState {
  const place = directoryFor(shell, state.target);
  const next: AiMergeState = { ...state, directory: place.directory, checkedOut: place.checkedOut, remoteSource: isRemoteSource(shell, state.source) };
  ensureFakeRules(shell, next.directory);
  return next.promptTouched ? next : { ...next, prompt: promptText(shell, next) };
}

export function beginAiMerge(shell: ShellState, input: { source: string; target: string; kind: AiMergeKind; worktreePath?: string }): void {
  shell.actionError = null;
  const agent = defaultAgent(shell);
  shell.aiMerge = {
    source: "",
    target: "",
    kind: input.kind,
    worktreePath: input.worktreePath ?? "",
    directory: "",
    checkedOut: false,
    remoteSource: false,
    prompt: "",
    promptTouched: false,
    agentKind: agent.agentKind,
    agentId: agent.agentId,
  };
  shell.dialog = "aiMerge";
  setAiMergeSource(shell, input.source);
  setAiMergeTarget(shell, input.target);
}

export function setAiMergeSource(shell: ShellState, source: string): void {
  if (!shell.aiMerge) return;
  shell.aiMerge = withPlace(shell, { ...shell.aiMerge, source });
}

export function setAiMergeTarget(shell: ShellState, target: string): void {
  if (!shell.aiMerge) return;
  shell.aiMerge = withPlace(shell, { ...shell.aiMerge, target });
}

export function touchAiMergePrompt(shell: ShellState, prompt: string): void {
  if (!shell.aiMerge) return;
  shell.aiMerge = { ...shell.aiMerge, promptTouched: true, prompt };
}

export function regenerateAiMergePrompt(shell: ShellState): void {
  if (!shell.aiMerge) return;
  shell.aiMerge = withPlace(shell, { ...shell.aiMerge, promptTouched: false });
}

export function setAiMergeAgent(shell: ShellState, agentKind: "desktop" | "cli", agentId: string): void {
  if (!shell.aiMerge) return;
  shell.aiMerge = { ...shell.aiMerge, agentKind, agentId };
}

export function aiMergeBranchOptions(shell: ShellState): { value: string; label: string }[] {
  const options: { value: string; label: string }[] = [];
  const seen = new Set<string>();
  const add = (value: string) => {
    if (!value || seen.has(value)) return;
    seen.add(value);
    options.push({ value, label: value });
  };
  for (const branch of shell.refs?.branches ?? []) add(branch.name);
  for (const remote of shell.refs?.remotes ?? []) {
    for (const branch of remote.branches) add(`${remote.name}/${branch}`);
  }
  const extras: { value: string; label: string }[] = [];
  for (const name of [shell.aiMerge?.source ?? "", shell.aiMerge?.target ?? ""]) {
    if (!name || seen.has(name)) continue;
    seen.add(name);
    extras.push({ value: name, label: name });
  }
  return [...extras, ...options];
}

function targetIsLocal(shell: ShellState, target: string): boolean {
  const name = target.trim();
  if (!name) return false;
  return !!shell.refs?.branches.some((branch) => branch.name === name) || shell.snapshot?.branch === name;
}

export function aiMergeCanLaunch(shell: ShellState): boolean {
  const state = shell.aiMerge;
  if (!state) return false;
  const source = state.source.trim();
  const target = state.target.trim();
  if (!source || !target || source === target) return false;
  if (!targetIsLocal(shell, target)) return false;
  if (state.agentKind === "cli") {
    if (!detectedClis(shell).some((cli) => cli.id === state.agentId)) return false;
  } else if (state.agentKind === "desktop") {
    if (!detectedDesktops(shell).some((app) => app.id === state.agentId)) return false;
  } else {
    return false;
  }
  return state.prompt.trim().length > 0;
}

export async function launchAiMerge(shell: ShellState): Promise<void> {
  const state = shell.aiMerge;
  if (!state || !aiMergeCanLaunch(shell)) return;
  shell.dialogLoading = "aiMerge";
  shell.actionError = null;
  try {
    if (state.agentKind === "cli") {
      const cli = shell.settings.terminalClis.find((item) => item.id === state.agentId);
      if (!cli) throw new Error("terminal-cli-missing");
      await invoke("open_terminal", { path: state.directory, cli, prompt: state.prompt });
    } else if (state.agentKind === "desktop") {
      const app = shell.settings.agentDesktops.find((item) => item.id === state.agentId);
      const found = shell.settings.agentDesktopFound?.[state.agentId] ?? "";
      if (!app) throw new Error("agent-desktop-missing");
      await shell.copyText(state.prompt);
      await invoke("open_agent_desktop", { path: state.directory, app, found });
    } else {
      return;
    }
    shell.dialog = null;
  } catch (error) {
    const message = shell.message(error);
    if (state.agentKind === "cli" && message === "terminal-cli-missing") {
      const found = shell.settings.terminalCliFound;
      if (found?.[state.agentId]) {
        const next = { ...found };
        delete next[state.agentId];
        shell.settings.terminalCliFound = next;
      }
      const cli = shell.settings.terminalClis.find((item) => item.id === state.agentId);
      const name = cli ? cli.name.trim() || cli.path.trim() || cli.id : state.agentId;
      shell.actionError = shell.tr("dialog.terminalCliLaunchMissing", { cli: name });
      void shell.savePrefs(false);
    } else if (state.agentKind === "desktop" && message === "agent-desktop-missing") {
      const found = shell.settings.agentDesktopFound;
      if (found?.[state.agentId]) {
        const next = { ...found };
        delete next[state.agentId];
        shell.settings.agentDesktopFound = next;
      }
      const app = shell.settings.agentDesktops.find((item) => item.id === state.agentId);
      const name = app ? app.name.trim() || app.url.trim() || app.id : state.agentId;
      shell.actionError = shell.tr("dialog.agentDesktopLaunchMissing", { app: name });
      void shell.savePrefs(false);
    } else {
      shell.actionError = message;
    }
  } finally {
    if (shell.dialogLoading === "aiMerge") shell.dialogLoading = null;
  }
}
