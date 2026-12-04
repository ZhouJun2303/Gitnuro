<script lang="ts">
  import type { Snippet } from "svelte";
  import WrappedRows from "../WrappedRows.svelte";
  import type { DiffLine } from "../status";
  import type { SplitRow } from "../view";
  import { getShell } from "./context";
  import { historyDiffLineMenu } from "./menus";

  type RowWindow<T> = { start: number; rows: T[] };
  type Layout =
    | { style: "split"; rows: SplitRow[]; window?: RowWindow<SplitRow> }
    | { style: "unified"; rows: DiffLine[]; window?: RowWindow<DiffLine> };
  type Props = {
    source: "worktree" | "revision" | "file-history" | "sample";
    file: string;
    layout: Layout;
    hunkStart?: number;
    hunkEnd?: number;
    wrapped?: { scrollTo: (index: number) => Promise<void> };
    footer?: Snippet;
  };

  let { source, file, layout, hunkStart = -1, hunkEnd = -1, wrapped = $bindable(), footer }: Props = $props();
  const shell = getShell();
  const worktree = $derived(source === "worktree");
  const fileHistory = $derived(source === "file-history");
  const wrap = $derived(source !== "sample" && shell.settings.diffWordWrap);
  const rowHeight = $derived(layout.style === "split" ? shell.splitRowHeight : shell.diffRowHeight);
  const rowCount = $derived(layout.rows.length);
  const hasLineMenu = $derived(worktree || source === "revision");

  function litOn(at: number | null) {
    return worktree && at != null && at >= hunkStart && at <= hunkEnd;
  }

  function openLineMenu(event: MouseEvent, at: number) {
    shell.openMenu(event, worktree ? shell.diffLineMenu(at) : historyDiffLineMenu(shell, file, at));
  }

  function trackUnifiedPatch(node: HTMLElement, spec?: { file: string; count: number; rowHeight: number }) {
    if (spec) return shell.trackPatch(node, spec);
  }
</script>

{#if layout.style === "split"}
  {#if wrap}
    <WrappedRows items={layout.rows} {rowHeight} split bind:this={wrapped}>
      {#snippet children(row)}{@render splitRow(row)}{/snippet}
    </WrappedRows>
  {:else}
    {@const start = layout.window?.start ?? 0}
    {@const rows = layout.window?.rows ?? layout.rows}
    {@const remaining = rowCount - start - rows.length}
    {#if start > 0}<div class="split-gap" style:height="{start * rowHeight}px"></div>{/if}
    {#each rows as row, index (start + index)}
      {@render splitRow(row)}
    {/each}
    {#if remaining > 0}<div class="split-gap" style:height="{remaining * rowHeight}px"></div>{/if}
  {/if}
  {@render footer?.()}
  <span class="split-bar-pad"></span>
  <div class="split-bar" data-bar="left"><div></div></div>
  <span class="split-bar-pad"></span>
  <div class="split-bar" data-bar="right"><div></div></div>
{:else}
  {#if wrap}
    <WrappedRows items={layout.rows} {rowHeight} bind:this={wrapped}>
      {#snippet children(line, index)}{@render unifiedRow(line, index)}{/snippet}
    </WrappedRows>
  {:else}
    {@const start = layout.window?.start ?? 0}
    {@const rows = layout.window?.rows ?? layout.rows}
    <div class="commit-window" style:height="{rowCount * rowHeight}px"
      use:trackUnifiedPatch={source === "revision" ? { file: file + ":uni", count: rowCount, rowHeight } : undefined}
    >
      {#each rows as line, index (start + index)}
        {@render unifiedRow(line, start + index)}
      {/each}
    </div>
  {/if}
  {@render footer?.()}
{/if}

{#snippet splitRow(row: SplitRow)}
  {@const leftAt = hasLineMenu ? shell.splitLineAt(row, "left") : null}
  {@const rightAt = hasLineMenu ? shell.splitLineAt(row, "right") : null}
  {@const lit = litOn(leftAt) || litOn(rightAt)}
  {@const top = lit && (leftAt === hunkStart || rightAt === hunkStart)}
  {@const bottom = lit && (leftAt === hunkEnd || rightAt === hunkEnd)}
  {#if row.meta}
    <div class="split-meta" class:hunk-hover={lit} class:hunk-top={top} class:hunk-bottom={bottom} data-line={fileHistory ? undefined : row.lineIndex}>{row.left}</div>
  {:else}
    {@const paired = Boolean(row.left && row.right && row.left !== row.right && (row.leftKind === "delete" || row.rightKind === "add"))}
    <div class="split-row" class:hunk-hover={lit} class:hunk-top={top} class:hunk-bottom={bottom}>
      {@render splitCell("left", row.leftKind, row.leftNo, row.left, paired ? row.right : "", leftAt)}
      {@render splitCell("right", row.rightKind, row.rightNo, row.right, paired ? row.left : "", rightAt)}
    </div>
  {/if}
{/snippet}

{#snippet splitCell(side: "left" | "right", kind: string, lineNumber: number | undefined, text: string, other: string, at: number | null)}
  {@const picked = worktree && at != null && shell.diffPicked.has(at)}
  {@const mark = side === "left" ? "delete" : "add"}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="split-no" class:del={kind === "delete"} class:add={kind === "add"} class:meta={kind === "meta"} class:picked
    data-line={at ?? undefined}
    onmousedown={worktree && at != null ? (event) => shell.dragDiffLine(at, event) : undefined}
    oncontextmenu={at != null ? (event) => openLineMenu(event, at) : undefined}
  >{lineNumber ?? ""}</span>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="split-code" data-side={side} class:del={kind === "delete"} class:add={kind === "add"} class:meta={kind === "meta"} class:picked
    data-line={at ?? undefined}
    onclick={worktree && at != null ? (event) => shell.clickDiffLine(at, event) : undefined}
    oncontextmenu={at != null ? (event) => openLineMenu(event, at) : undefined}
  ><span class="split-text">{#if shell.settings.showDiffMarks && kind === mark}{side === "left" ? "-" : "+"}{/if}{#each shell.markedLine(text, other, file) as token, index (index)}<span class={token.cls} class:intra={token.hot}>{token.text}</span>{/each}</span></span>
{/snippet}

{#snippet unifiedRow(line: DiffLine, at: number)}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="virtual-row {line.kind}" class:add={line.kind === "add"} class:del={line.kind === "delete"} class:hunk={line.kind === "hunk"} class:meta={line.kind === "meta"}
    class:picked={worktree && shell.diffPicked.has(at)} class:hunk-hover={litOn(at)}
    class:hunk-top={worktree && at === hunkStart} class:hunk-bottom={worktree && at === hunkEnd}
    data-line={worktree ? at : undefined} style:top="{at * rowHeight}px"
    style:height={fileHistory ? wrap ? "auto" : rowHeight + "px" : undefined}
    style:line-height={fileHistory ? wrap ? "1.45" : rowHeight + "px" : undefined}
    onclick={worktree ? (event) => shell.clickDiffLine(at, event) : undefined}
    oncontextmenu={hasLineMenu ? (event) => openLineMenu(event, at) : undefined}
  >
    {#if worktree}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="gutter" onmousedown={(event) => shell.dragDiffLine(at, event)}>{shell.shownDiffLines[at]?.oldNo ?? ""}</span>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="gutter" onmousedown={(event) => shell.dragDiffLine(at, event)}>{shell.shownDiffLines[at]?.newNo ?? ""}</span>
    {/if}
    <span class="diff-line-text">{#if fileHistory}{line.text}{:else}{#each shell.paint(line.text, file) as token, index (index)}<span class={token.cls}>{token.text}</span>{/each}{/if}</span>
  </span>
{/snippet}
