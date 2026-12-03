<script lang="ts">
  import { getShell } from "./context";
  import { shortcutLabel } from "../keys";
  import type { DetachedPaneId } from "./types";

  let { pane }: { pane: DetachedPaneId } = $props();
  const shell = getShell();
  const standalone = $derived(shell.standalone === "commits" || shell.standalone === "commit");
  const active = $derived(standalone || shell.detachedPane === pane);
  const label = $derived(shell.tr(active ? "chrome.dockPane" : "chrome.floatPane"));
  const shortcut = shortcutLabel("detach");
  const title = $derived(shortcut ? `${label} (${shortcut})` : label);

  function toggle() {
    if (standalone) void shell.closeStandaloneWindow();
    else void shell.toggleDetachedPane(pane);
  }
</script>

<button
  class="icon-btn pane-float"
  class:on={active}
  type="button"
  data-pane={pane}
  aria-label={label}
  aria-pressed={active}
  title={title}
  onmousedown={(event) => event.preventDefault()}
  onclick={toggle}
>
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <rect x="2.7" y="5.3" width="8" height="8" rx="1.4" />
    {#if active}
      <path d="M13.3 2.7 8.8 7.2M8.8 3.7v3.5h3.5" />
    {:else}
      <path d="M9.4 2.7h3.9v3.9M13.3 2.7 8.8 7.2" />
    {/if}
  </svg>
</button>

<style>
  .pane-float {
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
  }

  .pane-float.on {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }

  .pane-float svg {
    width: 14px;
    height: 14px;
  }
</style>
