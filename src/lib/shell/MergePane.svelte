<script lang="ts">
  import { tick } from "svelte";
  import { getShell } from "./context";
  import type { MergeDocument, MergeRow, MergeSide, MergeSourceSide } from "./mergeLayout";

  let { document, revision, side, rowHeight, minHeight, onpick, onedit, onscroll, onoverview }: {
    document: MergeDocument;
    revision: number;
    side: MergeSide;
    rowHeight: number;
    minHeight: number;
    onpick: (chunk: number, side: MergeSourceSide, line?: number) => void;
    onedit?: (chunk: number, line: number, text: string) => void;
    onscroll?: (viewport: HTMLElement) => void;
    onoverview?: (line: number) => void;
  } = $props();

  const shell = getShell();
  let viewport: HTMLDivElement;
  let viewportHeight = $state(0);
  let viewportWidth = $state(0);
  let top = $state(0);
  let frame = 0;
  let map = $state<HTMLCanvasElement>();
  let editor = $state<HTMLTextAreaElement>();
  let editing = $state<{ chunk: number; line: number; row: number; original: string; value: string } | null>(null);
  const lineCount = $derived.by(() => { revision; return document.lineCount; });
  const columns = $derived.by(() => { revision; return document.columns; });
  const range = $derived({
    start: Math.min(lineCount, Math.max(0, Math.floor(top / rowHeight) - 12)),
    end: Math.min(lineCount, Math.ceil((top + viewportHeight) / rowHeight) + 12),
  });
  const blocks = $derived.by(() => { revision; return document.visible(side, range.start, range.end); });

  function scrolled() {
    if (onscroll) { onscroll(viewport); return; }
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      refreshViewport();
    });
  }

  export function element() { return viewport; }
  export function height() { return viewportHeight; }

  export function refreshViewport() {
    top = viewport.scrollTop;
    if (editing && (editing.row < range.start || editing.row >= range.end)) finishEdit();
  }

  export function finishEdit() {
    if (!editing) return;
    const { chunk, line, original, value } = editing;
    editing = null;
    if (value !== original) onedit?.(chunk, line, value);
  }

  async function edit(chunk: number, row: MergeRow) {
    if (!onedit || shell.mergeApplying) return;
    finishEdit();
    const value = row.kind === "pending" ? "" : row.text.replace(/\r$/, "");
    editing = { chunk, line: row.index, row: document.start(chunk) + row.index, original: value, value };
    await tick();
    editor?.focus({ preventScroll: true });
    editor?.setSelectionRange(value.length, value.length);
  }

  function editKey(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      editing = null;
      viewport.focus({ preventScroll: true });
    } else if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      event.stopPropagation();
      finishEdit();
      viewport.focus({ preventScroll: true });
    }
  }

  function editFocusedRow(event: KeyboardEvent) {
    if (event.target !== viewport || event.key !== "Enter" || !onedit) return;
    const row = Math.floor(top / rowHeight);
    for (const block of blocks) {
      const line = block.rows.find((item) => document.start(block.chunk) + item.index >= row && item.kind !== "padding");
      if (!line) continue;
      event.preventDefault();
      event.stopPropagation();
      void edit(block.chunk, line);
      break;
    }
  }

  $effect(() => () => cancelAnimationFrame(frame));

  $effect(() => {
    revision;
    shell.settings.theme;
    if (!map || viewportHeight < 1) return;
    const context = map.getContext("2d");
    if (!context) return;
    const colors = getComputedStyle(map);
    const scale = window.devicePixelRatio || 1;
    const width = 6, usable = Math.max(1, viewportHeight - 4);
    map.width = Math.ceil(width * scale);
    map.height = Math.ceil(usable * scale);
    context.scale(scale, scale);
    const count = Math.max(1, document.lineCount);
    const pending = colors.getPropertyValue("--merge-map-pending");
    const resolved = colors.getPropertyValue("--merge-map-resolved");
    for (const chunk of document.conflicts) {
      const start = document.start(chunk), end = document.end(chunk);
      context.fillStyle = document.isResolved(chunk) ? resolved : pending;
      context.fillRect(0, Math.min(usable - 2, start / count * usable), width, Math.max(2, (end - start) / count * usable));
    }
  });

  function jumpFromMap(event: MouseEvent) {
    if (!onoverview) return;
    if (event.detail === 0) {
      const next = document.conflicts.find((chunk) => document.start(chunk) > Math.floor(top / rowHeight));
      onoverview(next === undefined ? 0 : document.start(next));
      return;
    }
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const offset = event.clientY - rect.top;
    onoverview(offset <= 2 ? 0 : offset >= rect.height - 2 ? lineCount : offset / rect.height * lineCount);
  }

  function display(text: string) {
    return text.endsWith("\r") ? text.slice(0, -1) : text;
  }
</script>

<div class="merge-editor" class:with-map={!!onoverview}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (The scroll region supports keyboard navigation and opening the result editor.) -->
  <div
    class={side === "result" ? "merge-result-scroll" : side === "theirs" ? "merge-side left" : "merge-side right"}
    role="region" aria-label={side === "result" ? shell.tr("dialog.result") : side === "theirs" ? shell.mergeLeft : shell.mergeRight}
    tabindex="0" bind:this={viewport} bind:clientHeight={viewportHeight} bind:clientWidth={viewportWidth} onscroll={scrolled} onkeydown={editFocusedRow}
    style:--merge-gutter={Math.max(2, String(lineCount).length) + "ch"}
    style:--merge-columns={columns + "ch"}
    style:--merge-viewport={viewportWidth + "px"}
  >
    <div class="merge-document">
      <div class="merge-spacer" style:height={range.start * rowHeight + "px"}></div>
      {#each blocks as block (block.chunk)}
        <div class="merge-block" data-merge-piece={block.chunk}>
          {#if side !== "result" && block.conflict}
            <div class="merge-cell hunk" data-merge-hunk={block.chunk} role="group">
              <div class="merge-hunk-actions">
                <button class="merge-hover-btn" type="button" disabled={shell.mergeApplying}
                  aria-pressed={block.allSelected} onclick={() => onpick(block.chunk, side)}>
                  {shell.tr(block.allSelected ? side === "theirs" ? "dialog.removeLeft" : "dialog.removeRight" : side === "theirs" ? "dialog.selectLeft" : "dialog.selectRight")}
                </button>
              </div>
              {#each block.rows as row (row.index)}
                <div class="merge-row {row.kind}">
                  {#if row.kind === "padding"}
                    <span class="merge-line-number"></span>
                  {:else}
                    <button class="merge-line-number merge-line-pick" type="button" class:selected={row.selected} aria-pressed={row.selected}
                      aria-label={row.number === undefined ? shell.tr("dialog.mergeEmpty") : shell.tr("dialog.mergeSelectLine", { line: String(row.number) })}
                      disabled={shell.mergeApplying} onclick={() => onpick(block.chunk, side, row.index)}>{row.number ?? "–"}</button>
                  {/if}
                  <span class="merge-code" class:empty={row.empty}>{row.empty ? shell.tr("dialog.mergeEmpty") : display(row.text)}</span>
                </div>
              {/each}
            </div>
          {:else}
            <div class={side === "result" ? block.conflict && block.resolved ? "merge-result-hunk" : "merge-result-text" : "merge-cell context"}
              class:merge-pending={side === "result" && block.conflict && !block.resolved}
              data-merge-result={side === "result" && block.conflict ? block.chunk : undefined}>
              {#each block.rows as row (row.index)}
                <div class="merge-row {row.kind}" class:merge-conflict-mark={row.kind === "pending"}>
                  <span class="merge-line-number" aria-hidden="true">{row.number ?? ""}</span>
                  {#if editing?.chunk === block.chunk && editing.line === row.index}
                    <textarea class="merge-inline-edit" bind:this={editor} bind:value={editing.value} rows="1" wrap="off" spellcheck="false"
                      aria-label={shell.tr("dialog.editResult")} onblur={finishEdit} onkeydown={editKey}></textarea>
                  {:else if onedit && row.kind !== "padding"}
                    <button class="merge-code merge-edit-line" tabindex="-1" type="button" disabled={shell.mergeApplying} onclick={() => void edit(block.chunk, row)}>
                      {row.kind === "pending" ? shell.tr("dialog.mergeConflictMark") : display(row.text)}
                    </button>
                  {:else}
                    <span class="merge-code">{display(row.text)}</span>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
      <div class="merge-spacer" style:height={((lineCount - range.end) * rowHeight + (minHeight ? Math.max(0, viewportHeight - minHeight) : 0)) + "px"}></div>
    </div>
  </div>
  {#if onoverview && document.total > 0}
    <button type="button" class="merge-overview" aria-label={shell.tr("dialog.mergeConflictOverview")} disabled={shell.mergeApplying} onclick={jumpFromMap}>
      <canvas class="merge-scroll-map" bind:this={map} aria-hidden="true"></canvas>
    </button>
  {/if}
</div>
