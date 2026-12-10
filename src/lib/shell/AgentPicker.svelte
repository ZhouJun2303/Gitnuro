<script lang="ts">
  import { getShell } from "./context";
  import AgentIcon from "./AgentIcon.svelte";
  import AgentKindIcon from "./AgentKindIcon.svelte";
  import type { AgentKind, AgentPickerState } from "./agent-picker.svelte";

  let { picker, disabled }: { picker: AgentPickerState; disabled: boolean } = $props();
  const id = $props.id();
  const shell = getShell();
  const tabs = ["desktop", "cli"] as const;
  const labels = $derived({
    desktop: shell.tr("dialog.agentPickerDesktops"),
    cli: shell.tr("dialog.agentPickerClis"),
  });

  function selectTabWithKey(event: KeyboardEvent, tab: AgentKind) {
    let next: AgentKind;
    switch (event.key) {
      case "ArrowLeft":
      case "ArrowRight":
        next = tab === "desktop" ? "cli" : "desktop";
        break;
      case "Home":
        next = "desktop";
        break;
      case "End":
        next = "cli";
        break;
      default:
        return;
    }
    event.preventDefault();
    picker.choose(next);
    document.getElementById(`${id}-${next}`)?.focus();
  }
</script>

<div class="agent-picker">
  <div class="agent-tabs" role="tablist" aria-label={shell.tr("dialog.agentPickerLabel")}>
    {#each tabs as tab (tab)}
      <button
        type="button"
        role="tab"
        id={`${id}-${tab}`}
        aria-controls={`${id}-${tab}-panel`}
        aria-selected={picker.tab === tab}
        tabindex={picker.tab === tab ? 0 : -1}
        class:on={picker.tab === tab}
        {disabled}
        onclick={() => picker.choose(tab)}
        onkeydown={(event) => selectTabWithKey(event, tab)}
      ><AgentKindIcon kind={tab} size={14} />{labels[tab]}</button>
    {/each}
  </div>
  {#each tabs as tab (tab)}
    <div
      role="tabpanel"
      id={`${id}-${tab}-panel`}
      aria-labelledby={`${id}-${tab}`}
      hidden={picker.tab !== tab}
      tabindex={picker.tab === tab && !picker.options[tab].length ? 0 : undefined}
    >
      {#if picker.tab === tab}
        {#if picker.options[tab].length}
          <div class="agent-options" role="radiogroup" aria-labelledby={`${id}-${tab}`}>
            {#each picker.options[tab] as option (option.profile.id)}
              <label class="check agent-option" title={option.name}>
                <input
                  type="radio"
                  name={`${id}-agent`}
                  data-agent-id={option.profile.id}
                  checked={picker.selected?.profile.id === option.profile.id}
                  {disabled}
                  onchange={() => picker.choose(tab, option.profile.id)}
                />
                <AgentIcon id={option.profile.id} kind={option.kind} size={16} />
                <span>{option.name}</span>
              </label>
            {/each}
          </div>
        {:else}
          <p class="empty">{shell.tr("dialog.agentPickerEmpty")}</p>
        {/if}
      {/if}
    </div>
  {/each}
</div>
