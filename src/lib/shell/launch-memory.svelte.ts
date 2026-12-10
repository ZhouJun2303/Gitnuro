import { repositoryKey } from "../operation-policy";
import type { AgentDesktop, Settings, TerminalCli } from "../status";
import { availableAgents } from "./agent-profiles";

export type LaunchKind = "desktop" | "cli";

type LaunchMemory = Partial<Record<LaunchKind, string>>;

let revision = $state(0);

function memoryKey(path: string) {
  return `awegit.launch-last.${repositoryKey(path)}`;
}

function readMemory(path: string): LaunchMemory {
  void revision;
  try {
    const saved = JSON.parse(localStorage.getItem(memoryKey(path)) ?? "null") as Record<string, unknown> | null;
    const memory: LaunchMemory = {};
    if (typeof saved?.desktop === "string") memory.desktop = saved.desktop;
    if (typeof saved?.cli === "string") memory.cli = saved.cli;
    return memory;
  } catch {
    return {};
  }
}

export function rememberLaunch(path: string, kind: LaunchKind, id: string) {
  if (!path || !id) return;
  const memory = { ...readMemory(path), [kind]: id };
  try {
    localStorage.setItem(memoryKey(path), JSON.stringify(memory));
  } catch { /* Keep the strip usable when storage is unavailable. */ }
  revision += 1;
}

/** The remembered AgentGUI for this repo, falling back to the first enabled and detected one. */
export function resolvedDesktop(settings: Settings, path: string) {
  const list = availableAgents(settings.agentDesktops, settings.agentDesktopFound);
  const remembered = readMemory(path).desktop;
  return list.find((entry) => entry.profile.id === remembered) ?? list[0] ?? null;
}

/** The remembered CLI for this repo, falling back to the first enabled and detected one. */
export function resolvedCli(settings: Settings, path: string) {
  const list = availableAgents(settings.terminalClis, settings.terminalCliFound);
  const remembered = readMemory(path).cli;
  return list.find((entry) => entry.profile.id === remembered) ?? list[0] ?? null;
}

/** Menu-style label: display name, then launch target, then id. */
export function launchName(kind: LaunchKind, profile: AgentDesktop | TerminalCli) {
  const target = kind === "desktop" ? (profile as AgentDesktop).url : (profile as TerminalCli).path;
  return profile.name.trim() || target.trim() || profile.id;
}
