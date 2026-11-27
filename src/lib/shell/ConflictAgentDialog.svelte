<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "../perf";
  import type { AgentDesktop, TerminalCli } from "../status";
  import { getShell } from "./context";

  type ConflictTask = {
    path: string;
    kind: string;
    binary?: boolean;
    ours?: boolean;
    theirs?: boolean;
    base?: boolean;
    previousPath?: string | null;
    fakeignore?: boolean;
  };

  type ConflictPlan = {
    operation?: string;
    branch?: string;
    tasks?: ConflictTask[];
    prompt?: string;
  };

  type ConflictLaunch = {
    briefPath?: string;
    instruction?: string;
    opened?: string;
  };

  type AgentChoice = {
    kind: "cli" | "desktop";
    id: string;
    name: string;
    found: string;
    cli: TerminalCli | null;
    app: AgentDesktop | null;
  };

  const shell = getShell();
  const kindKeys: Record<string, string> = {
    content: "dialog.conflictAgentKindContent",
    addAdd: "dialog.conflictAgentKindAddAdd",
    modifyDelete: "dialog.conflictAgentKindModifyDelete",
    deleteModify: "dialog.conflictAgentKindDeleteModify",
    bothDeleted: "dialog.conflictAgentKindBothDeleted",
    addedByUs: "dialog.conflictAgentKindAddedByUs",
    addedByThem: "dialog.conflictAgentKindAddedByThem",
    rename: "dialog.conflictAgentKindRename",
    submodule: "dialog.conflictAgentKindSubmodule",
    symlink: "dialog.conflictAgentKindSymlink",
    typeChange: "dialog.conflictAgentKindTypeChange",
  };

  let loading = $state(true);
  let launching = $state(false);
  let accepted = $state(false);
  let prompt = $state("");
  let promptTouched = $state(false);
  let error = $state("");
  let operation = $state("");
  let branch = $state("");
  let tasks = $state<ConflictTask[]>([]);
  let pickedKey = $state("");
  let picked = $state(false);
  let launched = $state<{ name: string; briefPath: string } | null>(null);

  const agents = $derived.by(() => {
    const clis = shell.settings.terminalCliFound ?? {};
    const apps = shell.settings.agentDesktopFound ?? {};
    const choices: AgentChoice[] = [];
    for (const cli of shell.settings.terminalClis) {
      const found = clis[cli.id]?.trim() ?? "";
      if (!found) continue;
      choices.push({ kind: "cli", id: cli.id, name: cli.name.trim() || cli.path.trim() || cli.id, found, cli, app: null });
    }
    for (const app of shell.settings.agentDesktops) {
      const found = apps[app.id]?.trim() ?? "";
      if (!found) continue;
      choices.push({ kind: "desktop", id: app.id, name: app.name.trim() || app.url.trim() || app.id, found, cli: null, app });
    }
    return choices;
  });

  const selectedKey = $derived.by(() => {
    if (picked && agents.some((agent) => agentKey(agent) === pickedKey)) return pickedKey;
    const first = agents.find((agent) => agent.kind === "cli") ?? agents[0];
    return first ? agentKey(first) : "";
  });
  const chosen = $derived(agents.find((agent) => agentKey(agent) === selectedKey) ?? null);
  const context = $derived([operation, branch].filter(Boolean).join(" · "));
  const canConfirm = $derived(accepted && !!chosen && prompt.trim().length > 0 && !launching && !launched);

  function agentKey(agent: AgentChoice) {
    return `${agent.kind}:${agent.id}`;
  }

  function kindLabel(kind: string) {
    const camel = kind.trim().replace(/[-_\s/]+([a-zA-Z])/g, (_, char: string) => char.toUpperCase());
    const key = kindKeys[camel] ?? kindKeys[camel.charAt(0).toLowerCase() + camel.slice(1)];
    return shell.tr(key ?? "dialog.conflictAgentKindOther");
  }

  function launchError(cause: unknown) {
    const raw = shell.rawError(cause);
    if (raw === "terminal-cli-missing") return shell.tr("dialog.conflictAgentCliMissing");
    if (raw === "agent-desktop-missing") return shell.tr("dialog.conflictAgentDesktopMissing");
    const text = shell.message(cause);
    if (text === "terminal-cli-missing") return shell.tr("dialog.conflictAgentCliMissing");
    if (text === "agent-desktop-missing") return shell.tr("dialog.conflictAgentDesktopMissing");
    return text;
  }

  function choose(agent: AgentChoice) {
    picked = true;
    pickedKey = agentKey(agent);
  }

  async function confirm() {
    const agent = chosen;
    const text = prompt;
    const path = shell.repoPath() ?? "";
    if (!agent || !accepted || !text.trim() || launching) return;
    launching = true;
    error = "";
    launched = null;
    try {
      const cli = agent.kind === "cli" ? shell.settings.terminalClis.find((item) => item.id === agent.id) ?? null : null;
      const app = agent.kind === "desktop" ? shell.settings.agentDesktops.find((item) => item.id === agent.id) ?? null : null;
      const found = (agent.kind === "cli" ? shell.settings.terminalCliFound?.[agent.id] : shell.settings.agentDesktopFound?.[agent.id]) ?? agent.found;
      const result = await invoke<ConflictLaunch>("launch_conflict_agent", {
        path,
        prompt: text,
        kind: agent.kind,
        cli,
        app,
        found,
      });
      if (shell.dialog !== "conflictAgent") return;
      const instruction = result.instruction ?? "";
      const briefPath = result.briefPath ?? "";
      launched = { name: agent.name, briefPath };
      if (agent.kind === "desktop") {
        try {
          await navigator.clipboard.writeText(`${instruction}\n\n${text}`);
        } catch {
          /* clipboard can be denied */
        }
      }
    } catch (cause) {
      if (shell.dialog !== "conflictAgent") return;
      error = launchError(cause);
    } finally {
      if (shell.dialog === "conflictAgent") launching = false;
    }
  }

  onMount(() => {
    const path = shell.repoPath() ?? "";
    const locale = shell.activeLocale;
    const template = shell.settings.conflictPrompt;
    const fakeignore = shell.settings.fakeIgnore !== false;
    let alive = true;
    void invoke<ConflictPlan>("conflict_agent_plan", { path, locale, template, fakeignore }).then((plan) => {
      if (!alive || shell.dialog !== "conflictAgent") return;
      operation = plan.operation ?? "";
      branch = plan.branch ?? "";
      tasks = Array.isArray(plan.tasks) ? plan.tasks : [];
      if (!promptTouched) prompt = plan.prompt ?? "";
    }).catch((cause) => {
      if (!alive || shell.dialog !== "conflictAgent") return;
      error = shell.message(cause);
    }).finally(() => {
      if (alive && shell.dialog === "conflictAgent") loading = false;
    });
    return () => { alive = false; };
  });
</script>

<div class="conflict-agent">
  <h2>{shell.tr("dialog.conflictAgentTitle")}</h2>
  <div class="conflict-agent-body">
    <p class="empty">{shell.tr("dialog.conflictAgentBody")}</p>
    {#if context}<p class="conflict-agent-context">{context}</p>{/if}

    <p class="conflict-agent-label" id="conflict-agent-agents">{shell.tr("dialog.conflictAgentAgents")}</p>
    {#if agents.length === 0}
      <p class="empty">{shell.tr("dialog.conflictAgentNone")}</p>
    {:else}
      <div class="conflict-agent-list" role="radiogroup" aria-labelledby="conflict-agent-agents">
        {#each agents as agent (agentKey(agent))}
          <label class="check conflict-agent-option" data-conflict-agent data-agent-kind={agent.kind} data-agent-id={agent.id}>
            <input type="radio" name="conflict-agent" value={agentKey(agent)} checked={selectedKey === agentKey(agent)} onchange={() => choose(agent)} />
            <span class="conflict-agent-name">{agent.name}</span>
            <span class="meta">{shell.tr(agent.kind === "cli" ? "dialog.conflictAgentCli" : "dialog.conflictAgentDesktop")}</span>
          </label>
        {/each}
      </div>
    {/if}

    <p class="conflict-agent-label">{shell.tr("dialog.conflictAgentTasks")}</p>
    {#if loading}
      <p class="empty" role="status">{shell.tr("dialog.conflictAgentLoading")}</p>
    {:else if tasks.length > 0}
      <div class="conflict-agent-tasks">
        {#each tasks as task, index (`${task.path}:${index}`)}
          <div class="conflict-agent-task" data-conflict-task>
            <span class="conflict-agent-path">{task.path}</span>
            <span class="conflict-agent-kind">{kindLabel(task.kind)}</span>
            {#if task.binary}<span class="conflict-agent-binary">{shell.tr("dialog.conflictAgentBinary")}</span>{/if}
            {#if task.fakeignore}<span class="conflict-agent-binary" title={shell.tr("dialog.conflictAgentFakeignoreHint")}>{shell.tr("dialog.conflictAgentFakeignore")}</span>{/if}
          </div>
        {/each}
      </div>
    {:else}
      <p class="empty">{shell.tr("dialog.conflictAgentEmpty")}</p>
    {/if}

    {#if error}<p class="dialog-error" role="alert">{error}</p>{/if}
    {#if launched}
      <div class="conflict-agent-launched" role="status">
        <p>{shell.tr("dialog.conflictAgentHanded", { name: launched.name })}</p>
        <p class="conflict-agent-brief">{shell.tr("dialog.conflictAgentBrief", { path: launched.briefPath })}</p>
        <p class="empty">{shell.tr("dialog.conflictAgentLaunched")}</p>
      </div>
    {/if}

    <label class="conflict-agent-prompt">
      {shell.tr("dialog.conflictAgentPrompt")}
      <textarea data-conflict-prompt rows="8" spellcheck="false" value={prompt} oninput={(event) => { promptTouched = true; prompt = event.currentTarget.value; }}></textarea>
    </label>
  </div>
  <label class="check conflict-agent-accept">
    <input type="checkbox" data-conflict-accept bind:checked={accepted} />
    {shell.tr("dialog.conflictAgentAccept")}
  </label>
  <div class="composer-row actions">
    <button class="text-button" type="button" data-conflict-cancel onclick={() => (shell.dialog = null)}>{shell.tr("dialog.conflictAgentCancel")}</button>
    <button class="commit" type="button" data-conflict-confirm disabled={!canConfirm} onclick={() => void confirm()}>{shell.tr(launching ? "dialog.conflictAgentWorking" : "dialog.conflictAgentConfirm")}</button>
  </div>
</div>
