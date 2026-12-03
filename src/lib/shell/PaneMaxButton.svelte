<script lang="ts">
  import { shortcutLabel } from "../keys";
  import { getShell } from "./context";
  import type { PaneId } from "./types";

  let { pane }: { pane: PaneId } = $props();
  const shell = getShell();
  const active = $derived(shell.maximizedPane === pane);
  const label = $derived(shell.tr(active ? "chrome.restorePane" : "chrome.maximizePane"));
  const shortcut = shortcutLabel("maximize");
</script>

<button
  class="icon-btn pane-max"
  class:on={active}
  type="button"
  data-pane={pane}
  aria-label={label}
  aria-pressed={active}
  title={shortcut ? `${label} (${shortcut})` : label}
  onmousedown={(event) => event.preventDefault()}
  onclick={() => shell.toggleMaximizedPane(pane)}
>
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    {#if active}
      <path d="M6 2.8v3.2H2.8M10 2.8v3.2h3.2M6 13.2V10H2.8M10 13.2V10h3.2" />
    {:else}
      <path d="M2.8 6V2.8H6M10 2.8h3.2V6M2.8 10v3.2H6M13.2 10v3.2H10" />
    {/if}
  </svg>
</button>

<style>
  .pane-max {
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
  }

  .pane-max.on {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }

  .pane-max svg {
    width: 14px;
    height: 14px;
  }
</style>
