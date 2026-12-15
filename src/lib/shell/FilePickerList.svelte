<script lang="ts">
  import { onDestroy, type Snippet } from "svelte";

  let { files, class: listClass, children }: {
    files: string[];
    class?: string;
    children: Snippet<[string]>;
  } = $props();

  // Both pickers use 18px rows with a 3px gap, at most 420px high.
  const stride = 21;
  const overscan = 10;
  const windowSize = 42;
  let list: HTMLOListElement;
  let frame = 0;
  let top = $state(0);
  const virtual = $derived(files.length > 128);
  const start = $derived(virtual ? Math.min(files.length - windowSize, Math.max(0, Math.floor(top / stride) - overscan)) : 0);
  const visible = $derived(virtual ? files.slice(start, start + windowSize) : files);

  function scroll() {
    if (!virtual || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      top = list.scrollTop;
    });
  }
  onDestroy(() => cancelAnimationFrame(frame));
</script>

<ol bind:this={list} class={listClass} onscroll={scroll} class:virtual>
  {#if start}
    <li role="presentation" style:height={start * stride - 3 + "px"}></li>
  {/if}
  {#each visible as file, index (file)}
    <li title={file} aria-posinset={start + index + 1} aria-setsize={files.length}>
      {@render children(file)}
    </li>
  {/each}
  {#if start + visible.length < files.length}
    <li role="presentation" style:height={(files.length - start - visible.length) * stride - 3 + "px"}></li>
  {/if}
</ol>

<style>
  .virtual {
    overflow-anchor: none;
  }

  .virtual > li {
    height: 18px;
  }
</style>
