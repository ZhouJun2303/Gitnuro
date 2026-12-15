import { invoke } from "../perf";
import { translate } from "../i18n";
import type { RefSnapshot } from "../status";
import type { ShellState } from "./state.svelte";
import type { AiMergeKind, AiMergePromptLanguage, AiMergeState } from "./types";
import { AgentPickerState } from "./agent-picker.svelte";
import { agentPromptUsesFile, splitAgentPrompt } from "./agent-prompt";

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

function promptLocale(shell: ShellState, state: AiMergeState) {
  return state.promptLanguage === "custom" ? shell.activeLocale : state.promptLanguage;
}

function promptText(shell: ShellState, state: AiMergeState): string {
  const locale = promptLocale(shell, state);
  const targetNote = translate(locale, state.checkedOut ? "dialog.aiMergeSituationCheckedOut" : "dialog.aiMergeSituationCheckout");
  const situation = state.kind === "worktree" && state.worktreePath
    ? translate(locale, "dialog.aiMergeSituationWorktree").replace("{path}", () => state.worktreePath) + "\n" + targetNote
    : targetNote;
  const remoteNote = state.remoteSource ? translate(locale, "dialog.aiMergeRemoteSource") : "";
  const custom = state.promptLanguage === "custom" ? shell.settings.aiMergePrompt.trim() : "";
  const template = custom || translate(locale, "dialog.aiMergePromptBody");
  const values: Record<string, string> = {
    source: state.source,
    target: state.target,
    directory: state.directory,
    git: shell.gitRuntime?.program || "git",
    situation,
    remoteNote,
    fakeignore: state.fakeRules,
  };
  let text = template.replace(/\{(source|target|directory|git|situation|remoteNote|fakeignore)\}/g, (_, key: string) => values[key]);
  const fake = values.fakeignore.trim();
  if (fake && !template.includes("{fakeignore}")) text = `${text.trimEnd()}\n\n${fake}`;
  return text;
}

function replacePrompt(state: AiMergeState, pages: string[]) {
  state.promptFile = "";
  state.promptPages = pages;
  state.promptRevision++;
}

function updatePrompt(shell: ShellState, state: AiMergeState) {
  if (state.promptDrafts[state.promptLanguage]) return;
  replacePrompt(state, splitAgentPrompt(promptText(shell, state).replace(/\r\n?/g, "\n")));
}

async function readFakeRules(shell: ShellState, state: AiMergeState) {
  const request = ++state.rulesRead;
  state.fakeRules = "";
  state.rulesError = "";
  state.rulesPending = !!state.directory && shell.settings.fakeIgnore !== false;
  if (!state.rulesPending) return;
  const current = () => shell.dialog === "aiMerge" && shell.aiMerge === state && state.rulesRead === request;
  try {
    const rules = await invoke<string>("fakeignore_prompt", { path: state.directory, locale: promptLocale(shell, state), purpose: "merge" });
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
  shell.aiMerge = {
    source: input.kind === "remote" && targetIsLocal(shell, input.source) ? "refs/remotes/" + input.source : input.source,
    target: input.target,
    kind: input.kind,
    worktreePath: input.worktreePath ?? "",
    directory: "",
    checkedOut: false,
    remoteSource: input.kind === "remote",
    promptLanguage: shell.settings.aiMergePrompt.trim() ? "custom" : shell.activeLocale,
    promptDrafts: {},
    promptPages: [""],
    promptRevision: 0,
    promptFile: "",
    fakeRules: "",
    rulesRead: 0,
    rulesPending: false,
    rulesError: "",
    agentPicker: new AgentPickerState("aiMerge", () => shell.settings),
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
  const state = shell.aiMerge;
  if (!state) return;
  state.promptFile = "";
  state.promptPages[page] = text;
  state.promptDrafts[state.promptLanguage] = state.promptPages;
}

export function setAiMergePromptLanguage(shell: ShellState, language: AiMergePromptLanguage): void {
  const state = shell.aiMerge;
  if (!state || state.promptLanguage === language) return;
  state.promptLanguage = language;
  void readFakeRules(shell, state);
  const draft = state.promptDrafts[language];
  if (draft) replacePrompt(state, draft);
  else updatePrompt(shell, state);
}

export function regenerateAiMergePrompt(shell: ShellState): void {
  if (!shell.aiMerge) return;
  delete shell.aiMerge.promptDrafts[shell.aiMerge.promptLanguage];
  updatePlace(shell, shell.aiMerge, true);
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
  if (!state?.directory || state.rulesPending || (state.rulesError && !state.promptDrafts[state.promptLanguage])) return false;
  const source = state.source.trim();
  const target = state.target.trim();
  if (!source || !target || source === target) return false;
  if (!targetIsLocal(shell, target)) return false;
  if (!state.agentPicker.selected) return false;
  return state.promptPages.some((page) => /\S/.test(page));
}

export async function launchAiMerge(shell: ShellState): Promise<void> {
  const state = shell.aiMerge;
  const agent = state?.agentPicker.selected;
  if (!state || !agent || shell.dialogLoading === "aiMerge" || !aiMergeCanLaunch(shell)) return;
  const prompt = state.promptPages.join("");
  shell.dialogLoading = "aiMerge";
  shell.actionError = null;
  state.promptFile = "";
  try {
    if (agent.kind === "cli") {
      await invoke("open_terminal", { path: state.directory, cli: agent.profile, prompt });
    } else {
      const useFile = agentPromptUsesFile(prompt);
      if (!useFile) await shell.copyText(prompt);
      if (shell.dialog !== "aiMerge" || shell.aiMerge !== state) return;
      const opened = await invoke<{ prefilled: boolean; promptFile?: string }>("open_agent_desktop", {
        path: state.directory, app: agent.profile, found: agent.found, prompt,
      });
      if (useFile && opened.promptFile && shell.dialog === "aiMerge" && shell.aiMerge === state) {
        state.promptFile = opened.promptFile;
        await shell.copyText(opened.promptFile);
        if (!opened.prefilled) return;
      }
    }
    if (shell.dialog === "aiMerge" && shell.aiMerge === state) shell.dialog = null;
  } catch (error) {
    if (shell.dialog !== "aiMerge" || shell.aiMerge !== state) return;
    const message = shell.message(error);
    const { id } = agent.profile;
    if (agent.kind === "cli" && message === "terminal-cli-missing") {
      const found = shell.settings.terminalCliFound;
      if (found?.[id]) {
        const next = { ...found };
        delete next[id];
        shell.settings.terminalCliFound = next;
      }
      shell.actionError = shell.tr("dialog.terminalCliLaunchMissing", { cli: agent.name });
      void shell.savePrefs(false);
    } else if (agent.kind === "desktop" && message === "agent-desktop-missing") {
      const found = shell.settings.agentDesktopFound;
      if (found?.[id]) {
        const next = { ...found };
        delete next[id];
        shell.settings.agentDesktopFound = next;
      }
      shell.actionError = shell.tr("dialog.agentDesktopLaunchMissing", { app: agent.name });
      void shell.savePrefs(false);
    } else {
      shell.actionError = message;
    }
  } finally {
    if (shell.dialogLoading === "aiMerge") shell.dialogLoading = null;
  }
}
