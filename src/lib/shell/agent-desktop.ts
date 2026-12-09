import { invoke } from "../perf";
import type { AgentDesktop } from "../status";
import type { ShellState } from "./state.svelte";
import type { MenuItem } from "./types";
import { availableAgents } from "./agent-profiles";
import { rememberLaunch } from "./launch-memory.svelte";

/** Parent menu for enabled desktops the last scan found. */
export function agentDesktopMenu(shell: ShellState, path: string): MenuItem | null {
  const installed = availableAgents(shell.settings.agentDesktops, shell.settings.agentDesktopFound);
  if (installed.length === 0) return null;
  return {
    label: shell.tr("menu.agentGui"),
    icon: { kind: "desktop" },
    children: installed.map(({ profile: app, found }) => ({
      label: app.name.trim() || app.url.trim() || app.id,
      icon: { id: app.id, kind: "desktop" as const },
      run: () => void openAgentDesktop(shell, path, app, found),
    })),
  };
}

export async function openAgentDesktop(shell: ShellState, path: string, app: AgentDesktop, located: string) {
  try {
    await invoke("open_agent_desktop", { path, app, found: located });
    rememberLaunch(path, "desktop", app.id);
  } catch (error) {
    const message = shell.message(error);
    if (message === "agent-desktop-missing") {
      const found = shell.settings.agentDesktopFound;
      if (found?.[app.id]) {
        const next = { ...found };
        delete next[app.id];
        shell.settings.agentDesktopFound = next;
      }
      shell.actionError = shell.tr("dialog.agentDesktopLaunchMissing", { app: app.name.trim() || app.url.trim() || app.id });
      void shell.savePrefs(false);
    } else {
      shell.actionError = message;
    }
  }
}
