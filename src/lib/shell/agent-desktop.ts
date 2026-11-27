import { invoke } from "../perf";
import type { AgentDesktop } from "../status";
import type { ShellState } from "./state.svelte";
import type { MenuItem } from "./types";

/** Parent menu for agent desktops the last scan actually found. Hidden until then. */
export function agentDesktopMenu(shell: ShellState, path: string): MenuItem | null {
  const found = shell.settings.agentDesktopFound;
  if (!found) return null;
  const installed = shell.settings.agentDesktops.filter((app) => found[app.id]);
  if (installed.length === 0) return null;
  return {
    label: shell.tr("menu.agentGui"),
    children: installed.map((app) => ({
      label: app.name.trim() || app.url.trim() || app.id,
      run: () => void openAgentDesktop(shell, path, app, found[app.id] ?? ""),
    })),
  };
}

async function openAgentDesktop(shell: ShellState, path: string, app: AgentDesktop, located: string) {
  try {
    await invoke("open_agent_desktop", { path, app, found: located });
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
