<script lang="ts">
  import { agentIconUrl, type AgentIconKind } from "./agent-icons";

  let { id, kind, size = 16 }: { id?: string; kind: AgentIconKind; size?: number } = $props();
  const src = $derived(agentIconUrl(id, kind));
</script>

<span
  class="agent-icon"
  class:agent-icon-desktop={kind === "desktop"}
  class:agent-icon-cli={kind === "cli"}
  style={`--agent-icon-size:${size}px`}
  aria-hidden="true"
>
  <img {src} alt="" draggable="false" />
  <span class="agent-icon-badge">
    {#if kind === "desktop"}
      <svg viewBox="0 0 10 10"><rect x="1.6" y="2" width="6.8" height="4.8" rx="0.9" /><path d="M5 6.8v1.5M3.5 8.6h3" /></svg>
    {:else}
      <svg viewBox="0 0 10 10"><path d="M2.2 2.9 4.5 5 2.2 7.1" /><path d="M5.3 7.1h2.6" /></svg>
    {/if}
  </span>
</span>

<style>
  .agent-icon {
    position: relative;
    display: inline-block;
    flex: none;
    width: var(--agent-icon-size, 16px);
    height: var(--agent-icon-size, 16px);
    vertical-align: middle;
    line-height: 0;
  }

  .agent-icon img {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: 22%;
    user-select: none;
  }

  .agent-icon-badge {
    position: absolute;
    right: -10%;
    bottom: -10%;
    width: 56%;
    height: 56%;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: #2563eb;
    color: #ffffff;
    box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.6), 0 0 0 2px rgba(0, 0, 0, 0.12);
  }

  .agent-icon-cli .agent-icon-badge {
    border-radius: 32%;
    background: #16a34a;
  }

  .agent-icon-badge svg {
    width: 78%;
    height: 78%;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
