<script lang="ts">
  import type { AgentIconKind } from "./agent-icons";

  let { kind, size = 16 }: { kind: AgentIconKind; size?: number } = $props();
</script>

<svg
  class="agent-kind-icon"
  class:desktop={kind === "desktop"}
  class:cli={kind === "cli"}
  style={`width:${size}px;height:${size}px`}
  viewBox="0 0 24 24"
  aria-hidden="true"
>
  {#if kind === "desktop"}
    <rect x="3" y="4" width="18" height="13" rx="2" /><path d="M9 21h6M12 17v4" />
  {:else}
    <rect x="3" y="3" width="18" height="18" rx="3" /><path d="m7 9 3 3-3 3M12 15h5" />
  {/if}
</svg>

<style>
  .agent-kind-icon {
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .agent-kind-icon.desktop { color: #2563eb; }

  .agent-kind-icon.cli { color: #16a34a; }
</style>
