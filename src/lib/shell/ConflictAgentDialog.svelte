<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "../perf";
  import { onVirtualScroll, windowSlice } from "../view";
  import { getShell } from "./context";
  import AgentPromptEditor from "./AgentPromptEditor.svelte";
  import AgentLaunchTest from "./AgentLaunchTest.svelte";
  import AgentPicker from "./AgentPicker.svelte";
  import { AgentPickerState } from "./agent-picker.svelte";
  import { agentPromptUsesFile, splitAgentPrompt } from "./agent-prompt";

  type ConflictTask = {
    path: string;
    kind: string;
    binary?: boolean;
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
    pasteRequired?: boolean;
  };

  const shell = getShell();
  const agentPicker = new AgentPickerState("conflictAgent", () => shell.settings);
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
  let testingAgents = $state(false);
  let accepted = $state(false);
  let promptPages = $state.raw<string[]>([""]);
  let promptTouched = $state(false);
  const promptEmpty = $derived(!promptPages.some((page) => /\S/.test(page)));
  let error = $state("");
  let operation = $state("");
  let branch = $state("");
  let tasks = $state.raw<ConflictTask[]>([]);
  let taskTop = $state(0);
  const taskHeight = 30;
  const visibleTasks = $derived(windowSlice(tasks, taskTop, taskHeight));
  const scrollTasks = onVirtualScroll((top) => { taskTop = top; });
  let repo = "";
  let alive = false;
  let launched = $state<{ name: string; briefPath: string; pasteRequired: boolean; pasteFile: boolean } | null>(null);

  const context = $derived([operation, branch].filter(Boolean).join(" · "));
  const canConfirm = $derived(!loading && tasks.length > 0 && accepted && !!agentPicker.selected && !promptEmpty && !launching && !testingAgents && !launched);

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

  function editPrompt(page: number, text: string) {
    promptTouched = true;
    const pages = [...promptPages];
    pages[page] = text;
    promptPages = pages;
  }

  async function confirm() {
    const agent = agentPicker.selected;
    if (!canConfirm || !agent || !shell.viewing(repo)) return;
    const text = promptPages.join("");
    const pasteFile = agent.kind === "desktop" && agentPromptUsesFile(text);
    launching = true;
    error = "";
    launched = null;
    try {
      if (agent.kind === "desktop" && !pasteFile) {
        await shell.copyText(text);
        if (!alive || !shell.viewing(repo)) return;
      }
      const result = await invoke<ConflictLaunch>("launch_conflict_agent", {
        path: repo,
        prompt: text,
        kind: agent.kind,
        cli: agent.kind === "cli" ? agent.profile : null,
        app: agent.kind === "desktop" ? agent.profile : null,
        found: agent.found,
      });
      if (!alive || !shell.viewing(repo)) return;
      const briefPath = result.briefPath ?? "";
      launched = { name: agent.name, briefPath, pasteRequired: !!result.pasteRequired, pasteFile };
      if (pasteFile && briefPath) await shell.copyText(briefPath);
    } catch (cause) {
      if (!alive || !shell.viewing(repo)) return;
      error = launchError(cause);
    } finally {
      if (alive) launching = false;
    }
  }

  onMount(() => {
    repo = shell.repoPath() ?? "";
    const locale = shell.activeLocale;
    const template = shell.settings.conflictPrompt;
    const fakeignore = shell.settings.fakeIgnore !== false;
    alive = true;
    void invoke<ConflictPlan>("conflict_agent_plan", { path: repo, locale, template, fakeignore }).then((plan) => {
      if (!alive || !shell.viewing(repo)) return;
      operation = plan.operation ?? "";
      branch = plan.branch ?? "";
      tasks = Array.isArray(plan.tasks) ? plan.tasks : [];
      if (!promptTouched) {
        promptPages = splitAgentPrompt((plan.prompt ?? "").replace(/\r\n?/g, "\n"));
      }
    }).catch((cause) => {
      if (!alive || !shell.viewing(repo)) return;
      error = shell.message(cause);
    }).finally(() => {
      if (alive) loading = false;
    });
    return () => { alive = false; };
  });
</script>

<div class="conflict-agent">
  <h2>{shell.tr("dialog.conflictAgentTitle")}</h2>
  <div class="agent-dialog-body">
    <p class="empty">{shell.tr("dialog.conflictAgentBody")}</p>
    {#if context}<p class="conflict-agent-context">{context}</p>{/if}

    <AgentPicker picker={agentPicker} disabled={launching || testingAgents} />

    <p class="conflict-agent-label" id="conflict-agent-files">{shell.tr("dialog.conflictAgentTasks")}{#if tasks.length} ({tasks.length}){/if}</p>
    {#if loading}
      <p class="empty" role="status">{shell.tr("dialog.conflictAgentLoading")}</p>
    {:else if tasks.length > 0}
      <div class="conflict-agent-tasks" role="list" aria-labelledby="conflict-agent-files" onscroll={scrollTasks}>
        {#if visibleTasks.start > 0}<div aria-hidden="true" style:height="{visibleTasks.start * taskHeight}px"></div>{/if}
        {#each visibleTasks.rows as task, index (task.path)}
          <div class="conflict-agent-task" role="listitem" aria-setsize={tasks.length} aria-posinset={visibleTasks.start + index + 1} data-conflict-task style:height="{taskHeight}px">
            <span class="conflict-agent-path" title={task.path}>{task.path}</span>
            <span class="conflict-agent-kind">{kindLabel(task.kind)}</span>
            {#if task.binary}<span class="conflict-agent-binary">{shell.tr("dialog.conflictAgentBinary")}</span>{/if}
            {#if task.fakeignore}<span class="conflict-agent-binary" title={shell.tr("dialog.conflictAgentFakeignoreHint")}>{shell.tr("dialog.conflictAgentFakeignore")}</span>{/if}
          </div>
        {/each}
        <div aria-hidden="true" style:height="{(tasks.length - visibleTasks.start - visibleTasks.rows.length) * taskHeight}px"></div>
      </div>
    {:else}
      <p class="empty">{shell.tr("dialog.conflictAgentEmpty")}</p>
    {/if}

    {#if launched}
      <div class="conflict-agent-launched" role="status">
        <p>{shell.tr("dialog.conflictAgentHanded", { name: launched.name })}</p>
        <p class="conflict-agent-brief">{shell.tr("dialog.conflictAgentBrief", { path: launched.briefPath })}</p>
        <p class="empty">{shell.tr(launched.pasteRequired ? (launched.pasteFile ? "dialog.agentPastePromptFile" : "dialog.conflictAgentPaste") : "dialog.conflictAgentLaunched")}</p>
        {#if launched.pasteFile}
          {@const file = launched.briefPath}
          <button class="text-button" type="button" data-agent-copy-file onclick={() => shell.copyText(file)}>{shell.tr("dialog.agentCopyPromptFile")}</button>
        {/if}
      </div>
    {/if}

    <AgentPromptEditor id="conflict-agent-prompt" label={shell.tr("dialog.conflictAgentPrompt")} pages={promptPages} disabled={launching || !!launched} onedit={editPrompt} />
  </div>
  <label class="check conflict-agent-accept">
    <input type="checkbox" data-conflict-accept bind:checked={accepted} />
    {shell.tr("dialog.conflictAgentAccept")}
  </label>
  {#if error}<p class="dialog-error" role="alert">{error}</p>{/if}
  <div class="composer-row actions">
    <AgentLaunchTest path={shell.repoPath() ?? ""} disabled={launching} bind:testing={testingAgents} />
    <button class="text-button" type="button" data-conflict-cancel onclick={() => (shell.dialog = null)}>{shell.tr("dialog.conflictAgentCancel")}</button>
    <button class="commit" type="button" data-conflict-confirm disabled={!canConfirm} onclick={() => void confirm()}>{shell.tr(launching ? "dialog.conflictAgentWorking" : "dialog.conflictAgentConfirm")}</button>
  </div>
</div>
