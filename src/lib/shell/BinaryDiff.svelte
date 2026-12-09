<script lang="ts">
  import { getShell } from "./context";
  import FileMark from "./FileMark.svelte";
  import { fileExtension } from "../fileType";
  import { formatBytes, formatInt } from "../format";
  import { invoke } from "../perf";
  import type { ExcelSource } from "../excel";
  import type { FileDiff } from "../status";
  import "./BinaryDiff.css";

  let {
    path,
    oldBytes = null,
    newBytes = null,
    compact = false,
    before,
    after,
    oldFile = null,
    diff,
  }: {
    path: string;
    oldBytes?: number | null;
    newBytes?: number | null;
    compact?: boolean;
    before?: ExcelSource | null;
    after?: ExcelSource | null;
    oldFile?: string | null;
    diff?: FileDiff;
  } = $props();

  const shell = getShell();
  const extension = $derived(fileExtension(path));
  const locale = $derived(shell.activeLocale);
  type ByteRow = { offset: number; old: number[]; new: number[] };
  type ByteDiff = { rows: ByteRow[]; truncated: boolean; tooLarge: boolean };
  let expanded = $state(false);
  let result = $state.raw<ByteDiff | null>(null);
  let error = $state("");
  const columns = Array.from({ length: 16 }, (_, index) => index);
  const hex = (value: number | undefined) => value?.toString(16).toUpperCase().padStart(2, "0") ?? "  ";

  $effect(() => {
    const repo = shell.repoPath();
    const args = { path: repo, file: path, oldFile, old: before ?? null, new: after ?? null };
    // A refreshed patch can change the bytes even when both paths and sizes match.
    void diff;
    result = null;
    error = "";
    if (!expanded || !repo || (!before && !after)) return;
    let current = true;
    void invoke<ByteDiff>("binary_diff", args).then((data) => {
      if (current) result = data;
    }).catch((reason) => {
      if (current) error = shell.message(reason);
    });
    return () => { current = false; };
  });

  function sideLabel(side: "old" | "new") {
    return shell.tr(side === "old" ? "chrome.binaryOld" : "chrome.binaryNew");
  }

  function absentLabel(side: "old" | "new") {
    return shell.tr(side === "old" ? "chrome.binaryAdded" : "chrome.binaryDeleted");
  }
</script>

{#if compact}
  <div class="binary-summary">
    <FileMark {path} size={18} />
    <span class="binary-summary-title">{shell.tr("chrome.binary")}</span>
    {#if oldBytes == null && newBytes == null}
      <span class="binary-summary-size">—</span>
    {:else if oldBytes == null}
      <span class="binary-summary-size">{shell.tr("chrome.binaryAdded")} · {formatBytes(newBytes ?? 0, locale)}</span>
    {:else if newBytes == null}
      <span class="binary-summary-size">{shell.tr("chrome.binaryDeleted")} · {formatBytes(oldBytes, locale)}</span>
    {:else}
      <span class="binary-summary-size">{sideLabel("old")} {formatBytes(oldBytes, locale)} → {sideLabel("new")} {formatBytes(newBytes, locale)}</span>
    {/if}
    {@render compareButton()}
  </div>
{:else}
  <div class="binary-diff">
    <div class="binary-cards">
      {@render sideCard("old", oldBytes)}
      {@render sideCard("new", newBytes)}
    </div>
    {@render compareButton()}
    {#if expanded}{@render bytesPanel()}{/if}
  </div>
{/if}
{#if compact && expanded}{@render bytesPanel()}{/if}

{#snippet compareButton()}
  {#if before || after}
    <button class="pane-chip binary-compare" type="button" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
      {shell.tr("chrome.binaryCompare")}
    </button>
  {/if}
{/snippet}

{#snippet bytesPanel()}
  {#if error}
    <p class="binary-hint" role="status">{error}</p>
  {:else if !result}
    <p class="binary-hint" role="status">{shell.tr("chrome.reading")}</p>
  {:else if result.tooLarge}
    <p class="binary-hint" role="status">{shell.tr("chrome.binaryTooLarge")}</p>
  {:else if result.rows.length === 0}
    <p class="binary-hint" role="status">{shell.tr("chrome.noChanges")}</p>
  {:else}
    <div class="binary-bytes">
      <table aria-label={shell.tr("chrome.binaryCompare")}>
        <thead><tr><th scope="col">{shell.tr("chrome.binaryOffset")}</th><th scope="col">{sideLabel("old")}</th><th scope="col">{sideLabel("new")}</th></tr></thead>
        <tbody>
          {#each result.rows as row (row.offset)}
            <tr>
              <th scope="row">{row.offset.toString(16).toUpperCase().padStart(8, "0")}</th>
              {@render byteSide(row.old, row.new, "old")}
              {@render byteSide(row.new, row.old, "new")}
            </tr>
          {/each}
        </tbody>
      </table>
      {#if result.truncated}<p class="binary-hint">{shell.tr("chrome.binaryRowsLimited")}</p>{/if}
    </div>
  {/if}
{/snippet}

{#snippet byteSide(bytes: number[], other: number[], side: "old" | "new")}
  <td>{#each columns as index (index)}<span class:del={side === "old" && bytes[index] !== undefined && bytes[index] !== other[index]} class:add={side === "new" && bytes[index] !== undefined && bytes[index] !== other[index]}>{hex(bytes[index])}</span>{/each}</td>
{/snippet}

{#snippet sideCard(side: "old" | "new", bytes: number | null)}
  <figure class="binary-card" class:absent={bytes == null}>
    <figcaption class="binary-side">{sideLabel(side)}</figcaption>
    {#if bytes == null}
      <span class="binary-dash" aria-hidden="true">—</span>
      <span class="binary-extension">{absentLabel(side)}</span>
    {:else}
      <FileMark {path} size={56} />
      <span class="binary-extension">{extension ? `.${extension}` : "—"}</span>
      <span class="binary-size">
        {formatBytes(bytes, locale)}
        {#if bytes >= 1024}<span class="binary-exact">({formatInt(bytes, locale)} B)</span>{/if}
      </span>
    {/if}
  </figure>
{/snippet}
