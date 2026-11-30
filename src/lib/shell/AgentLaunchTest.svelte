<script lang="ts">
  import { onDestroy } from "svelte";
  import { invoke } from "../perf";
  import { getShell } from "./context";

  let { path, disabled, testing = $bindable(false) }: {
    path: string;
    disabled: boolean;
    testing?: boolean;
  } = $props();

  const shell = getShell();
  const prompt = "你好";
  const targets = $derived([
    ...shell.settings.terminalClis.filter((cli) => shell.settings.terminalCliFound?.[cli.id]?.trim())
      .map((cli) => ({ name: cli.name.trim() || cli.path.trim() || cli.id, cmd: "open_terminal", args: { cli } })),
    ...shell.settings.agentDesktops.flatMap((app) => {
      const found = shell.settings.agentDesktopFound?.[app.id]?.trim();
      return found ? [{ name: app.name.trim() || app.url.trim() || app.id, cmd: "open_agent_desktop", args: { app, found } }] : [];
    }),
  ]);
  let result = $state.raw<{ total: number; failures: string[]; pasteRequired: boolean } | null>(null);
  let closed = false;
  onDestroy(() => {
    closed = true;
    if (testing) testing = false;
  });

  async function launchAll() {
    if (!shell.appInfo?.debug || !path || disabled || testing || targets.length === 0) return;
    const directory = path;
    const launchTargets = targets;
    const failures: string[] = [];
    let pasteRequired = false;
    result = null;
    testing = true;
    try {
      if (launchTargets.some((target) => target.cmd === "open_agent_desktop")) await shell.copyText(prompt);
      for (const { name, cmd, args } of launchTargets) {
        if (closed) return;
        try {
          const opened = await invoke<{ prefilled: boolean } | null>(cmd, { path: directory, prompt, ...args });
          pasteRequired ||= cmd === "open_agent_desktop" && !opened?.prefilled;
        } catch (error) {
          failures.push(`${name} · ${shell.message(error)}`);
        }
      }
      if (!closed) result = { total: launchTargets.length, failures, pasteRequired };
    } finally {
      if (!closed) testing = false;
    }
  }
</script>

{#if shell.appInfo?.debug}
  {#if result}
    <div class="agent-test-result" role="status" data-agent-test-result>
      <p>{shell.tr("dialog.agentTestResult", { count: String(result.total - result.failures.length), total: String(result.total) })}</p>
      {#each result.failures as failure}
        <p class="dialog-error">{failure}</p>
      {/each}
      {#if result.pasteRequired}<p>{shell.tr("dialog.agentTestPaste")}</p>{/if}
    </div>
  {/if}
  <button class="text-button" type="button" data-agent-launch-test title={shell.tr("dialog.agentTestHint")} disabled={disabled || testing || !path || targets.length === 0} onclick={() => void launchAll()}>
    {shell.tr(testing ? "dialog.agentTesting" : "dialog.agentTest")}
  </button>
{/if}

<style>
  .agent-test-result {
    flex: 0 0 100%;
    max-height: min(120px, 20vh);
    overflow: auto;
    overflow-wrap: anywhere;
    text-align: start;
  }
</style>
