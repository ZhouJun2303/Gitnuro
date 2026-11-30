<script lang="ts">
  import { tick } from "svelte";
  import { onVirtualScroll, windowSlice } from "../view";

  let { side, label, branches, value, onchange, disabled = false }: {
    side: "source" | "target";
    label: string;
    branches: string[];
    value: string;
    onchange: (branch: string) => void;
    disabled?: boolean;
  } = $props();

  let open = $state(false);
  let query = $state("");
  let active = $state(-1);
  let top = $state(0);
  let list = $state<HTMLDivElement>();
  const rowHeight = 30;
  const options = $derived(value && !branches.includes(value) ? [value, ...branches] : branches);
  const matches = $derived.by(() => {
    const text = open ? query.trim().toLowerCase() : "";
    return text ? options.filter((branch) => branch.toLowerCase().includes(text)) : options;
  });
  const view = $derived(windowSlice(matches, top, rowHeight, 48, 48));
  const scroll = onVirtualScroll((offset) => { top = offset; });
  const inputId = $derived("ai-merge-" + side);
  const listId = $derived(inputId + "-options");

  function reset() {
    if (list) list.scrollTop = 0;
    top = 0;
    active = -1;
  }

  function start() {
    if (open) return;
    query = "";
    reset();
    open = true;
  }

  function select(branch: string) {
    onchange(branch);
    open = false;
  }

  async function keys(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Escape" && open) {
      event.preventDefault();
      event.stopPropagation();
      open = false;
    } else if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      if (open && matches[active]) select(matches[active]);
      else if (!open) start();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      start();
      if (matches.length === 0) return;
      active = active < 0 && event.key === "ArrowUp"
        ? matches.length - 1
        : Math.max(0, Math.min(matches.length - 1, active + (event.key === "ArrowDown" ? 1 : -1)));
      await tick();
      if (!list) return;
      const rowTop = active * rowHeight;
      if (rowTop < list.scrollTop) list.scrollTop = rowTop;
      else if (rowTop + rowHeight > list.scrollTop + list.clientHeight) {
        list.scrollTop = rowTop + rowHeight - list.clientHeight;
      }
      top = list.scrollTop;
    }
  }
</script>

<div class="branch-field">
  <label for={inputId}>{label}</label>
  {#if options.length <= 120}
    <select id={inputId} data-ai-merge-source={side === "source" ? "" : undefined} data-ai-merge-target={side === "target" ? "" : undefined}
      {value} {disabled} onchange={(event) => onchange(event.currentTarget.value)}>
      {#each options as branch (branch)}<option value={branch}>{branch}</option>{/each}
    </select>
  {:else}
    <input id={inputId} data-ai-merge-source={side === "source" ? "" : undefined} data-ai-merge-target={side === "target" ? "" : undefined}
      role="combobox" aria-autocomplete="list" aria-expanded={open}
      aria-controls={open ? listId : undefined}
      aria-activedescendant={open && active >= view.start && active < view.start + view.rows.length ? listId + "-" + active : undefined}
      value={open ? query : value} placeholder={value} title={value} {disabled} autocomplete="off" spellcheck="false"
      onclick={start} onblur={() => { open = false; }} onkeydown={keys}
      oninput={(event) => { const text = event.currentTarget.value; start(); query = text; reset(); }} />
    {#if open}
      <div class="branch-options" id={listId} role="listbox" aria-label={label} onscroll={scroll} bind:this={list}>
        <div aria-hidden="true" style:height="{view.start * rowHeight}px"></div>
        {#each view.rows as branch, offset (branch)}
          {@const index = view.start + offset}
          <button type="button" role="option" id={listId + "-" + index} aria-selected={index === active}
            aria-posinset={index + 1} aria-setsize={matches.length} title={branch} tabindex="-1"
            style:height="{rowHeight}px" onmousedown={(event) => event.preventDefault()} onclick={() => select(branch)}>{branch}</button>
        {/each}
        <div aria-hidden="true" style:height="{(matches.length - view.start - view.rows.length) * rowHeight}px"></div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .branch-field { display: grid; gap: 4px; min-width: 0; }
  .branch-field > :is(input, select) { width: 100%; min-width: 0; }
  .branch-options { max-height: 182px; min-height: 32px; overflow: auto; background: var(--field); border: 1px solid var(--line); border-radius: var(--radius); }
  .branch-options button { display: block; width: 100%; min-width: 0; padding: 0 8px; border: 0; border-radius: 0; background: transparent; text-align: start; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .branch-options button:hover, .branch-options button[aria-selected="true"] { background: var(--hover); }
</style>
