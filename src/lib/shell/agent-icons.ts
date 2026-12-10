/** PNG brand tiles rendered by `scripts/agent-icons.mjs`; custom or unknown
 * profiles fall back to the generic desktop/terminal tile.
 *
 * Each map entry is a static `new URL` so Vite fingerprints the asset. */
const aliases: Record<string, string> = {
  "claude-desktop": "claude",
  codex: "openai",
  "codex-desktop": "openai",
  "cursor-agent": "cursor",
  mcode: "minimax",
  dsh: "deepseek",
  "codebuddy-cn": "codebuddy",
  "trae-cn": "trae",
};

const urls: Record<string, string> = {
  claude: new URL("./agent-icons/claude.png", import.meta.url).href,
  openai: new URL("./agent-icons/openai.png", import.meta.url).href,
  gemini: new URL("./agent-icons/gemini.png", import.meta.url).href,
  grok: new URL("./agent-icons/grok.png", import.meta.url).href,
  opencode: new URL("./agent-icons/opencode.png", import.meta.url).href,
  copilot: new URL("./agent-icons/copilot.png", import.meta.url).href,
  cursor: new URL("./agent-icons/cursor.png", import.meta.url).href,
  qwen: new URL("./agent-icons/qwen.png", import.meta.url).href,
  kimi: new URL("./agent-icons/kimi.png", import.meta.url).href,
  minimax: new URL("./agent-icons/minimax.png", import.meta.url).href,
  deepseek: new URL("./agent-icons/deepseek.png", import.meta.url).href,
  codebuddy: new URL("./agent-icons/codebuddy.png", import.meta.url).href,
  trae: new URL("./agent-icons/trae.png", import.meta.url).href,
  windsurf: new URL("./agent-icons/windsurf.png", import.meta.url).href,
  zed: new URL("./agent-icons/zed.png", import.meta.url).href,
  "generic-desktop": new URL("./agent-icons/generic-desktop.png", import.meta.url).href,
  "generic-cli": new URL("./agent-icons/generic-cli.png", import.meta.url).href,
};

export type AgentIconKind = "desktop" | "cli";

export function agentIconUrl(id: string | undefined, kind: AgentIconKind): string {
  const name = id ? aliases[id] ?? id : "";
  return urls[name] ?? urls[kind === "desktop" ? "generic-desktop" : "generic-cli"];
}
