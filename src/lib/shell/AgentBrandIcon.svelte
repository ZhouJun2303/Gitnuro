<script lang="ts">
  import { agentBrand } from "./agent-icons";

  let { id, kind }: { id: string; kind: "desktop" | "cli" } = $props();
  const brand = $derived(agentBrand(id));
</script>

{#if brand}
  <svg class="brand-icon" viewBox={brand.viewBox} aria-hidden="true">
    {#each brand.paths as path}
      <path d={path} />
    {/each}
  </svg>
{:else if kind === "desktop"}
  <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="13" rx="2"/><path d="M9 21h6M12 17v4"/></svg>
{:else}
  <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="3" width="18" height="18" rx="3"/><path d="m7 9 3 3-3 3M12 15h5"/></svg>
{/if}
