<script lang="ts">
  import { getShell } from "./context";
  import type { FloatingPaneId } from "./types";

  let { pane }: { pane: FloatingPaneId } = $props();
  const shell = getShell();
  const active = $derived(shell.detachedPane === pane);
  const label = $derived(shell.tr(active ? "chrome.dockPane" : "chrome.floatPane"));

  function paneRect(button: HTMLElement) {
    if (pane === "detail") return button.closest(".detail")?.getBoundingClientRect();
    const stage = button.closest(".history-stage");
    const head = stage?.querySelector(".history-head")?.getBoundingClientRect();
    const list = stage?.querySelector(".history")?.getBoundingClientRect();
    if (!head || !list) return undefined;
    return { left: head.left, top: head.top, width: Math.max(head.width, list.width), height: list.bottom - head.top };
  }

  function toggle(event: MouseEvent) {
    const button = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    shell.toggleDetachedPane(pane, !active && button ? paneRect(button) : undefined);
  }
</script>

<button
  class="icon-btn pane-float"
  class:on={active}
  type="button"
  data-pane={pane}
  aria-label={label}
  aria-pressed={active}
  title={label}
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
