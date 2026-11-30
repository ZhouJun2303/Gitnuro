import type { AgentDesktop, Settings, TerminalCli } from "../status";
import { availableAgents } from "./agent-profiles";

export type AgentKind = "desktop" | "cli";

type AgentOption = { name: string; found: string } & (
  | { kind: "desktop"; profile: AgentDesktop }
  | { kind: "cli"; profile: TerminalCli }
);

type AgentPickerPreferences = { tab?: AgentKind } & Partial<Record<AgentKind, string>>;

function readPreferences(key: string): AgentPickerPreferences {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null") as Record<string, unknown> | null;
    const preferences: AgentPickerPreferences = {};
    if (saved?.tab === "desktop" || saved?.tab === "cli") preferences.tab = saved.tab;
    if (typeof saved?.desktop === "string") preferences.desktop = saved.desktop;
    if (typeof saved?.cli === "string") preferences.cli = saved.cli;
    return preferences;
  } catch {
    return {};
  }
}

function agentOptions(settings: Settings): Record<AgentKind, AgentOption[]> {
  const desktop = availableAgents(settings.agentDesktops, settings.agentDesktopFound).map<AgentOption>(({ profile, found }) => ({
    kind: "desktop", profile, found, name: profile.name.trim() || profile.url.trim() || profile.id,
  }));
  const cli = availableAgents(settings.terminalClis, settings.terminalCliFound).map<AgentOption>(({ profile, found }) => ({
    kind: "cli", profile, found, name: profile.name.trim() || profile.path.trim() || profile.id,
  }));
  return { desktop, cli };
}

export class AgentPickerState {
  private readonly key: string;
  private preferences = $state.raw<AgentPickerPreferences>({});

  options = $derived.by(() => agentOptions(this.settings()));
  tab = $derived.by(() => {
    if (this.preferences.tab) return this.preferences.tab;
    return this.options.desktop.length > 0 && this.options.cli.length === 0 ? "desktop" : "cli";
  });
  selected = $derived.by(() => {
    const options = this.options[this.tab];
    return options.find((option) => option.profile.id === this.preferences[this.tab]) ?? options[0];
  });

  constructor(dialog: "aiMerge" | "conflictAgent", private readonly settings: () => Settings) {
    this.key = `awegit.agent-picker.${dialog}`;
    this.preferences = readPreferences(this.key);
  }

  choose(tab: AgentKind, id?: string) {
    const preferences = { ...this.preferences, ...readPreferences(this.key), tab };
    if (id !== undefined) preferences[tab] = id;
    this.preferences = preferences;
    try {
      localStorage.setItem(this.key, JSON.stringify(preferences));
    } catch { /* Keep the choice usable when storage is unavailable. */ }
  }
}
