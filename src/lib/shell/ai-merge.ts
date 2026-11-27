import { invoke } from "../perf";
import type { AgentDesktop, RefSnapshot, TerminalCli } from "../status";
import type { ShellState } from "./state.svelte";
import type { AiMergeKind, AiMergeState } from "./types";
import { agentPromptUsesFile, splitAgentPrompt } from "./agent-prompt";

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
  if (source.startsWith("refs/remotes/")) return true;
  if (shell.refs?.branches.some((branch) => branch.name === source)) return false;
  return shell.refs?.remotes.some((remote) =>
    source.startsWith(remote.name + "/") && remote.branches.includes(source.slice(remote.name.length + 1))) ?? false;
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
    fakeignore: state.fakeRules,
  };
  let text = template.replace(/\{(source|target|directory|situation|remoteNote|fakeignore)\}/g, (_, key: string) => values[key]);
  const fake = values.fakeignore.trim();
  if (fake && !template.includes("{fakeignore}")) text = `${text.trimEnd()}\n\n${fake}`;
  return text;
}

function updatePrompt(shell: ShellState, state: AiMergeState) {
  if (state.promptTouched) return;
  state.promptFile = "";
  state.promptPages = splitAgentPrompt(promptText(shell, state).replace(/\r\n?/g, "\n"));
  state.promptRevision++;
}

async function readFakeRules(shell: ShellState, state: AiMergeState) {
  const request = ++state.rulesRead;
  state.fakeRules = "";
  state.rulesError = "";
  state.rulesPending = !!state.directory && shell.settings.fakeIgnore !== false;
  if (!state.rulesPending) return;
  const current = () => shell.dialog === "aiMerge" && shell.aiMerge === state && state.rulesRead === request;
  try {
    const rules = await invoke<string>("fakeignore_prompt", { path: state.directory, locale: shell.activeLocale, purpose: "merge" });
    if (!current()) return;
    state.fakeRules = rules.trimEnd();
    updatePrompt(shell, state);
  } catch (error) {
    if (current()) state.rulesError = shell.message(error);
  } finally {
    if (current()) state.rulesPending = false;
  }
}

function updatePlace(shell: ShellState, state: AiMergeState, reloadRules = false) {
  const place = directoryFor(shell, state.target);
  reloadRules ||= place.directory !== state.directory;
  state.directory = place.directory;
  state.checkedOut = place.checkedOut;
  if (reloadRules) void readFakeRules(shell, state);
  updatePrompt(shell, state);
}

export function beginAiMerge(shell: ShellState, input: { source: string; target: string; kind: AiMergeKind; worktreePath?: string }): void {
  shell.actionError = null;
  const agent = defaultAgent(shell);
  shell.aiMerge = {
    source: input.kind === "remote" && targetIsLocal(shell, input.source) ? "refs/remotes/" + input.source : input.source,
    target: input.target,
    kind: input.kind,
    worktreePath: input.worktreePath ?? "",
    directory: "",
    checkedOut: false,
    remoteSource: input.kind === "remote",
    promptPages: [""],
    promptRevision: 0,
    promptTouched: false,
    promptFile: "",
    fakeRules: "",
    rulesRead: 0,
    rulesPending: false,
    rulesError: "",
    agentKind: agent.agentKind,
    agentId: agent.agentId,
  };
  shell.dialog = "aiMerge";
  updatePlace(shell, shell.aiMerge, true);
}

export function setAiMergeSource(shell: ShellState, source: string): void {
  const state = shell.aiMerge;
  if (!state || state.source === source) return;
  state.source = source;
  state.remoteSource = isRemoteSource(shell, source);
  state.kind = state.remoteSource ? "remote" : "branch";
  state.worktreePath = "";
  updatePrompt(shell, state);
}

export function setAiMergeTarget(shell: ShellState, target: string): void {
  const state = shell.aiMerge;
  if (!state) return;
  state.target = target;
  updatePlace(shell, state);
}

export function touchAiMergePrompt(shell: ShellState, page: number, text: string): void {
  if (!shell.aiMerge) return;
  shell.aiMerge.promptTouched = true;
  shell.aiMerge.promptFile = "";
  shell.aiMerge.promptPages[page] = text;
}

export function regenerateAiMergePrompt(shell: ShellState): void {
  if (!shell.aiMerge) return;
  shell.aiMerge.promptTouched = false;
  updatePlace(shell, shell.aiMerge, true);
}

export function setAiMergeAgent(shell: ShellState, agentKind: "desktop" | "cli", agentId: string): void {
  if (!shell.aiMerge) return;
  shell.aiMerge.agentKind = agentKind;
  shell.aiMerge.agentId = agentId;
}

export function aiMergeBranchOptions(refs: RefSnapshot | null) {
  const targets = new Set(refs?.branches.map((branch) => branch.name));
  const sources = new Set(targets);
  for (const remote of refs?.remotes ?? []) {
    for (const branch of remote.branches) {
      const name = `${remote.name}/${branch}`;
      sources.add(targets.has(name) ? "refs/remotes/" + name : name);
    }
  }
  return { sources: [...sources], targets: [...targets] };
}

export function targetIsLocal(shell: ShellState, target: string): boolean {
  const name = target.trim();
  if (!name) return false;
  return !!shell.refs?.branches.some((branch) => branch.name === name) || shell.snapshot?.branch === name;
}

export function aiMergeCanLaunch(shell: ShellState): boolean {
  const state = shell.aiMerge;
  if (!state?.directory || state.rulesPending || (state.rulesError && !state.promptTouched)) return false;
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
  return state.promptPages.some((page) => /\S/.test(page));
}

export async function launchAiMerge(shell: ShellState): Promise<void> {
  const state = shell.aiMerge;
  if (!state || shell.dialogLoading === "aiMerge" || !aiMergeCanLaunch(shell)) return;
  const prompt = state.promptPages.join("");
  shell.dialogLoading = "aiMerge";
  shell.actionError = null;
  state.promptFile = "";
  try {
    if (state.agentKind === "cli") {
      const cli = shell.settings.terminalClis.find((item) => item.id === state.agentId);
      if (!cli) throw new Error("terminal-cli-missing");
      await invoke("open_terminal", { path: state.directory, cli, prompt });
    } else if (state.agentKind === "desktop") {
      const app = shell.settings.agentDesktops.find((item) => item.id === state.agentId);
      const found = shell.settings.agentDesktopFound?.[state.agentId] ?? "";
      if (!app) throw new Error("agent-desktop-missing");
      const useFile = agentPromptUsesFile(prompt);
      if (!useFile) await shell.copyText(prompt);
      if (shell.dialog !== "aiMerge" || shell.aiMerge !== state) return;
      const opened = await invoke<{ prefilled: boolean; promptFile?: string }>("open_agent_desktop", { path: state.directory, app, found, prompt });
      if (useFile && opened.promptFile && shell.dialog === "aiMerge" && shell.aiMerge === state) {
        state.promptFile = opened.promptFile;
        await shell.copyText(opened.promptFile);
        if (!opened.prefilled) return;
      }
    } else {
      return;
    }
    if (shell.dialog === "aiMerge" && shell.aiMerge === state) shell.dialog = null;
  } catch (error) {
    if (shell.dialog !== "aiMerge" || shell.aiMerge !== state) return;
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
