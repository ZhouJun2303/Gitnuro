import { invoke } from "../perf";
import type { TerminalCli } from "../status";
import { availableAgents } from "./agent-profiles";
import { rememberLaunch } from "./launch-memory.svelte";
import type { ShellState } from "./state.svelte";
import type { MenuItem } from "./types";

export function terminalMenu(shell: ShellState, path: string, disabled: boolean): MenuItem {
  const plain: MenuItem = { label: shell.tr("chrome.terminal"), disabled, icon: { kind: "cli" }, run: () => void openTerminal(shell, path) };
  if (disabled) return plain;
  const installed = availableAgents(shell.settings.terminalClis, shell.settings.terminalCliFound);
  if (installed.length === 0) return plain;
  return {
    label: plain.label,
    icon: { kind: "cli" },
    children: [
      { label: shell.tr("shortcuts.terminal"), icon: { kind: "cli" }, run: plain.run },
      ...installed.map(({ profile: cli }) => ({
        label: cli.name.trim() || cli.path.trim() || cli.id,
        icon: { id: cli.id, kind: "cli" as const },
        run: () => void openTerminal(shell, path, cli),
      })),
    ],
  };
}

export async function openTerminal(shell: ShellState, path: string, cli?: TerminalCli) {
  try {
    await invoke("open_terminal", { path, cli });
    if (cli) rememberLaunch(path, "cli", cli.id);
  } catch (error) {
    const message = shell.message(error);
    if (cli && message === "terminal-cli-missing") {
      const found = shell.settings.terminalCliFound;
      if (found?.[cli.id]) {
        const next = { ...found };
        delete next[cli.id];
        shell.settings.terminalCliFound = next;
      }
      shell.actionError = shell.tr("dialog.terminalCliLaunchMissing", { cli: cli.name.trim() || cli.path.trim() || cli.id });
      void shell.savePrefs(false);
    } else {
      shell.actionError = message;
    }
  }
}
