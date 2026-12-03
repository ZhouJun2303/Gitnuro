<script lang="ts">
  import { tick, untrack } from "svelte";
  import { invoke } from "../perf";
  import { getShell } from "./context";
  import BinaryDiff from "./BinaryDiff.svelte";
  import {
    excelCellReference,
    excelColumnName,
    type ExcelCellChange,
    type ExcelDiffData,
    type ExcelSheetDiff,
    type ExcelSheetGrid,
    type ExcelSource,
  } from "../excel";
  import "./ExcelDiff.css";

  let {
    file,
    before = null,
    after = null,
    oldFile = null,
    oldBytes = null,
    newBytes = null,
    oldLabel = "",
    newLabel = "",
  }: {
    file: string;
    before?: ExcelSource | null;
    after?: ExcelSource | null;
    oldFile?: string | null;
    oldBytes?: number | null;
    newBytes?: number | null;
    oldLabel?: string;
    newLabel?: string;
  } = $props();

  const shell = getShell();
  const ROW_H = 24;
  const COL_W = 132;
  const GUTTER = 52;
  const HEAD_H = 24;
  const OVERSCAN = 8;
  const MARK_KEY = 512;

  let data = $state<ExcelDiffData | null>(null);
  let error = $state("");
  let loading = $state(true);
  let retry = $state(0);
  let generation = 0;
  let mode = $state<"split" | "file">("split");
  let sheetIndex = $state(0);
  let changeIndex = $state(0);
  let detailsOpen = $state(false);
  let selectedOld = $state<{ row: number; col: number } | null>(null);
  let selectedNew = $state<{ row: number; col: number } | null>(null);

  let oldPane = $state<HTMLDivElement | null>(null);
  let newPane = $state<HTMLDivElement | null>(null);
  let oldTop = $state(0);
  let oldLeft = $state(0);
  let newTop = $state(0);
  let newLeft = $state(0);
  let oldWidth = $state(0);
  let oldHeight = $state(0);
  let newWidth = $state(0);
  let newHeight = $state(0);

  function sourceKey(source: ExcelSource | null) {
    if (!source) return "-";
    return source.kind === "rev" ? `rev:${source.rev}` : source.kind === "stage" ? `stage:${source.stage}` : source.kind;
  }

  const beforeKind = $derived(before?.kind ?? null);
  const beforeRev = $derived(before?.kind === "rev" ? before.rev : "");
  const beforeStage = $derived(before?.kind === "stage" ? before.stage : 0);
  const afterKind = $derived(after?.kind ?? null);
  const afterRev = $derived(after?.kind === "rev" ? after.rev : "");
  const afterStage = $derived(after?.kind === "stage" ? after.stage : 0);
  const oldSource = $derived<ExcelSource | null>(
    beforeKind === "rev"
      ? { kind: "rev", rev: beforeRev }
      : beforeKind === "index"
        ? { kind: "index" }
        : beforeKind === "worktree"
          ? { kind: "worktree" }
          : beforeKind === "stage" && beforeStage
            ? { kind: "stage", stage: beforeStage as 1 | 2 | 3 }
            : null,
  );
  const newSource = $derived<ExcelSource | null>(
    afterKind === "rev"
      ? { kind: "rev", rev: afterRev }
      : afterKind === "index"
        ? { kind: "index" }
        : afterKind === "worktree"
          ? { kind: "worktree" }
          : afterKind === "stage" && afterStage
            ? { kind: "stage", stage: afterStage as 1 | 2 | 3 }
            : null,
  );

  const localKey = $derived(
    oldSource?.kind === "index" || oldSource?.kind === "worktree" || newSource?.kind === "index" || newSource?.kind === "worktree"
      ? shell.statusGen
      : 0,
  );
  const loadKey = $derived(
    [
      file,
      oldFile ?? "",
      sourceKey(oldSource),
      sourceKey(newSource),
      shell.repoPath() ?? "",
      localKey,
      shell.openGen,
      retry,
    ].join("\0"),
  );

  $effect(() => {
    const key = loadKey;
    void key;
    const path = shell.repoPath();
    if (!path || (!oldSource && !newSource)) {
      data = null;
      error = "";
      loading = false;
      return;
    }
    const token = ++generation;
    // Reading the workbook or mode here would make this effect reload on its own writes.
    const priorSheet = untrack(() => data?.sheets[sheetIndex]?.name ?? "");
    const priorMode = untrack(() => mode);
    loading = true;
    error = "";
    data = null;
    void invoke<ExcelDiffData>("excel_diff", {
      path,
      file,
      oldFile: oldFile || null,
      old: oldSource,
      new: newSource,
    })
      .then(async (value) => {
        if (token !== generation) return;
        data = value;
        loading = false;
        selectInitial(value, priorSheet, priorMode);
        await tick();
        if (token !== generation) return;
        focusChange(0);
      })
      .catch((cause) => {
        if (token !== generation) return;
        data = null;
        error = shell.message(cause);
        loading = false;
      });
  });

  function selectInitial(value: ExcelDiffData, priorSheet: string, priorMode: "split" | "file") {
    const kept = priorSheet ? value.sheets.findIndex((item) => item.name === priorSheet) : -1;
    const changed = value.sheets.findIndex((item) => item.status !== "equal");
    sheetIndex = kept >= 0 ? kept : changed >= 0 ? changed : 0;
    changeIndex = 0;
    detailsOpen = false;
    selectedOld = null;
    selectedNew = null;
    mode = value.old && value.new ? priorMode : "file";
    if (oldPane) oldPane.scrollTop = 0;
    if (newPane) newPane.scrollTop = 0;
  }

  const sheet = $derived<ExcelSheetDiff | null>(data?.sheets[sheetIndex] ?? null);
  const oldGrid = $derived<ExcelSheetGrid | null>(
    sheet && typeof sheet.oldIndex === "number" ? data?.old?.sheets[sheet.oldIndex] ?? null : null,
  );
  const newGrid = $derived<ExcelSheetGrid | null>(
    sheet && typeof sheet.newIndex === "number" ? data?.new?.sheets[sheet.newIndex] ?? null : null,
  );
  const singleGrid = $derived(newGrid ?? oldGrid);
  const changes = $derived<ExcelCellChange[]>(sheet?.changes ?? []);
  const canSplit = $derived(!!data?.old && !!data?.new);
  const changedSheets = $derived.by(() =>
    (data?.sheets ?? []).map((item, index) => ({ item, index })).filter(({ item }) => item.status !== "equal"),
  );
  const sheetPosition = $derived(changedSheets.findIndex(({ index }) => index === sheetIndex));
  const sheetLabel = $derived(
    changedSheets.length === 0 ? "0/0" : `${sheetPosition >= 0 ? sheetPosition + 1 : "–"}/${changedSheets.length}`,
  );
  const cellLabel = $derived(changes.length === 0 ? "0/0" : `${changeIndex + 1}/${changes.length}`);

  const activeChange = $derived<ExcelCellChange | null>(changes[changeIndex] ?? null);
  const detail = $derived.by(() => {
    const change = activeChange;
    if (!change) return null;
    const oldValue = change.oldRow != null && oldGrid ? gridValue(oldGrid, change.oldRow, change.oldCol ?? 0) : null;
    const newValue = change.newRow != null && newGrid ? gridValue(newGrid, change.newRow, change.newCol ?? 0) : null;
    const oldRef = change.oldRow != null && oldGrid
      ? excelCellReference(change.oldRow, change.oldCol ?? 0, oldGrid.startRow, oldGrid.startCol)
      : null;
    const newRef = change.newRow != null && newGrid
      ? excelCellReference(change.newRow, change.newCol ?? 0, newGrid.startRow, newGrid.startCol)
      : null;
    return { oldValue, newValue, oldRef, newRef };
  });

  function gridValue(grid: ExcelSheetGrid, row: number, column: number) {
    return grid.rows[row]?.[column] ?? "";
  }

  function cellText(value: string) {
    return value.replace(/\r?\n/g, " ");
  }

  function markKey(row: number, column: number) {
    return row * MARK_KEY + column;
  }

  function markMap(changes: ExcelCellChange[], side: "old" | "new") {
    const marks = new Map<number, number>();
    for (const change of changes) {
      const row = side === "old" ? change.oldRow : change.newRow;
      const column = side === "old" ? change.oldCol : change.newCol;
      if (row != null && column != null) marks.set(markKey(row, column), change.status);
    }
    return marks;
  }

  function counterpartMap(changes: ExcelCellChange[], side: "old" | "new") {
    const map = new Map<number, { row: number; col: number }>();
    for (const change of changes) {
      if (side === "old" && change.oldRow != null && change.newRow != null) {
        map.set(markKey(change.oldRow, change.oldCol ?? 0), { row: change.newRow, col: change.newCol ?? 0 });
      } else if (side === "new" && change.oldRow != null && change.newRow != null) {
        map.set(markKey(change.newRow, change.newCol ?? 0), { row: change.oldRow, col: change.oldCol ?? 0 });
      }
    }
    return map;
  }

  const oldMarks = $derived(markMap(changes, "old"));
  const newMarks = $derived(markMap(changes, "new"));
  const oldToNew = $derived(counterpartMap(changes, "old"));
  const newToOld = $derived(counterpartMap(changes, "new"));

  function rowRange(count: number, top: number, height: number) {
    const bodyTop = Math.max(0, top - HEAD_H);
    const start = Math.max(0, Math.floor(bodyTop / ROW_H) - OVERSCAN);
    const end = Math.min(count, Math.ceil((bodyTop + height) / ROW_H) + OVERSCAN);
    return { start, end };
  }

  function indexRange(start: number, end: number) {
    return Array.from({ length: Math.max(0, end - start) }, (_, offset) => start + offset);
  }

  function columnRange(grid: ExcelSheetGrid, left: number, width: number) {
    const bodyLeft = Math.max(0, left - GUTTER);
    const start = Math.max(0, Math.floor(bodyLeft / COL_W) - 2);
    const end = Math.min(grid.cols, Math.ceil((bodyLeft + Math.max(width, 0)) / COL_W) + 2);
    return indexRange(start, end);
  }

  const oldRows = $derived(oldGrid ? rowRange(oldGrid.rows.length, oldTop, oldHeight) : { start: 0, end: 0 });
  const newRows = $derived(newGrid ? rowRange(newGrid.rows.length, newTop, newHeight) : { start: 0, end: 0 });
  const oldRowIndexes = $derived(indexRange(oldRows.start, oldRows.end));
  const newRowIndexes = $derived(indexRange(newRows.start, newRows.end));
  const oldColumnIndexes = $derived(oldGrid ? columnRange(oldGrid, oldLeft, oldWidth) : []);
  const newColumnIndexes = $derived(newGrid ? columnRange(newGrid, newLeft, newWidth) : []);
  const singleIsOld = $derived(singleGrid === oldGrid);
  const singleRows = $derived(
    singleGrid
      ? rowRange(
          singleGrid.rows.length,
          singleIsOld ? oldTop : newTop,
          singleIsOld ? oldHeight : newHeight,
        )
      : { start: 0, end: 0 },
  );
  const singleRowIndexes = $derived(indexRange(singleRows.start, singleRows.end));
  const singleColumnIndexes = $derived(
    singleGrid
      ? columnRange(
          singleGrid,
          singleIsOld ? oldLeft : newLeft,
          singleIsOld ? oldWidth : newWidth,
        )
      : [],
  );

  let scrollFrame = 0;
  let scrollSide: "old" | "new" = "old";
  let pendingOld = { top: 0, left: 0 };
  let pendingNew = { top: 0, left: 0 };

  function onPaneScroll(side: "old" | "new", event: Event) {
    const element = event.currentTarget as HTMLDivElement;
    scrollSide = side;
    if (side === "old") pendingOld = { top: element.scrollTop, left: element.scrollLeft };
    else pendingNew = { top: element.scrollTop, left: element.scrollLeft };
    if (scrollFrame) return;
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      oldTop = pendingOld.top;
      oldLeft = pendingOld.left;
      newTop = pendingNew.top;
      newLeft = pendingNew.left;
      const source = scrollSide === "old" ? oldPane : newPane;
      const target = scrollSide === "old" ? newPane : oldPane;
      if (!source || !target) return;
      if (Math.abs(target.scrollTop - source.scrollTop) > 1) target.scrollTop = source.scrollTop;
      if (Math.abs(target.scrollLeft - source.scrollLeft) > 1) target.scrollLeft = source.scrollLeft;
    });
  }

  function scrollToCell(pane: HTMLDivElement | null, row: number, column: number, width: number, height: number) {
    if (!pane) return;
    const top = HEAD_H + row * ROW_H;
    if (top < pane.scrollTop + HEAD_H) pane.scrollTop = Math.max(0, top - HEAD_H);
    else if (top + ROW_H > pane.scrollTop + height) pane.scrollTop = top + ROW_H - height;
    const left = GUTTER + column * COL_W;
    if (left < pane.scrollLeft + GUTTER) pane.scrollLeft = Math.max(0, left - GUTTER);
    else if (left + COL_W > pane.scrollLeft + width) pane.scrollLeft = left + COL_W - width;
  }

  function focusChange(index: number) {
    if (!changes.length) {
      changeIndex = 0;
      selectedOld = null;
      selectedNew = null;
      return;
    }
    const wrapped = ((index % changes.length) + changes.length) % changes.length;
    changeIndex = wrapped;
    const change = changes[wrapped];
    if (change.oldRow != null && oldGrid) {
      selectedOld = { row: change.oldRow, col: change.oldCol ?? 0 };
      scrollToCell(oldPane, change.oldRow, change.oldCol ?? 0, oldWidth, oldHeight);
    } else {
      selectedOld = null;
    }
    if (change.newRow != null && newGrid) {
      selectedNew = { row: change.newRow, col: change.newCol ?? 0 };
      scrollToCell(newPane, change.newRow, change.newCol ?? 0, newWidth, newHeight);
    } else {
      selectedNew = null;
    }
  }

  function stepChange(delta: number) {
    if (!changes.length) return;
    focusChange(changeIndex + delta);
  }

  function selectSheet(index: number) {
    sheetIndex = index;
    changeIndex = 0;
    detailsOpen = false;
    selectedOld = null;
    selectedNew = null;
    if (oldPane) {
      oldPane.scrollTop = 0;
      oldPane.scrollLeft = 0;
    }
    if (newPane) {
      newPane.scrollTop = 0;
      newPane.scrollLeft = 0;
    }
    void tick().then(() => focusChange(0));
  }

  function stepSheet(delta: number) {
    if (!changedSheets.length) return;
    const position = sheetPosition >= 0 ? sheetPosition : (delta > 0 ? -1 : 0);
    const next = (position + delta + changedSheets.length) % changedSheets.length;
    selectSheet(changedSheets[next].index);
  }

  function setMode(next: "split" | "file") {
    if (next === "split" && !canSplit) return;
    mode = next;
    if (next === "split") void tick().then(() => focusChange(changeIndex));
  }

  function clickCell(side: "old" | "new", row: number, column: number) {
    if (side === "old") {
      selectedOld = { row, col: column };
      const other = oldToNew.get(markKey(row, column));
      selectedNew = other ? { row: other.row, col: other.col } : { row, col: column };
      if (other) scrollToCell(newPane, other.row, other.col, newWidth, newHeight);
    } else {
      selectedNew = { row, col: column };
      const other = newToOld.get(markKey(row, column));
      selectedOld = other ? { row: other.row, col: other.col } : { row, col: column };
      if (other) scrollToCell(oldPane, other.row, other.col, oldWidth, oldHeight);
    }
  }

  function isSelected(side: "old" | "new", row: number, column: number) {
    const selected = side === "old" ? selectedOld : selectedNew;
    return selected?.row === row && selected.col === column;
  }

  function statusLabel(status: ExcelSheetDiff["status"]) {
    switch (status) {
      case "inserted":
        return shell.tr("chrome.excelSheetInserted");
      case "deleted":
        return shell.tr("chrome.excelSheetDeleted");
      case "modified":
        return shell.tr("chrome.excelSheetModified");
      default:
        return shell.tr("chrome.excelSheetEqual");
    }
  }

  function statusSummary(item: ExcelSheetDiff) {
    if (item.status === "inserted") return shell.tr("chrome.excelSummaryAdded", { rows: String(item.addedRows) });
    if (item.status === "deleted") return shell.tr("chrome.excelSummaryRemoved", { rows: String(item.removedRows) });
    if (item.status === "modified") {
      return shell.tr("chrome.excelSummaryModified", {
        added: String(item.addedRows),
        removed: String(item.removedRows),
        modified: String(item.modifiedRows),
      });
    }
    return "";
  }
</script>

<div class="excel-diff" data-excel-diff>
  <div class="excel-toolbar" role="toolbar" aria-label={shell.tr("chrome.excelToolbar")}>
    <div class="excel-group" role="group" aria-label={shell.tr("chrome.excelView")}>
      <button type="button" class:active={mode === "split"} disabled={!canSplit} title={shell.tr("chrome.excelSplitView")} onclick={() => setMode("split")}>{shell.tr("chrome.excelSplitView")}</button>
      <button type="button" class:active={mode === "file"} title={shell.tr("chrome.excelFileView")} onclick={() => setMode("file")}>{shell.tr("chrome.excelFileView")}</button>
    </div>
    {#if mode === "split" && sheet}
      <div class="excel-group excel-nav" role="group" aria-label={shell.tr("chrome.excelSheets")}>
        <button type="button" disabled={changedSheets.length === 0} aria-label={shell.tr("chrome.excelPreviousSheet")} title={shell.tr("chrome.excelPreviousSheet")} onclick={() => stepSheet(-1)}>‹</button>
        <span class="excel-count">{sheetLabel}</span>
        <button type="button" disabled={changedSheets.length === 0} aria-label={shell.tr("chrome.excelNextSheet")} title={shell.tr("chrome.excelNextSheet")} onclick={() => stepSheet(1)}>›</button>
      </div>
      <div class="excel-group excel-nav" role="group" aria-label={shell.tr("chrome.excelCells")}>
        <button type="button" disabled={changes.length === 0} aria-label={shell.tr("chrome.excelPreviousCell")} title={shell.tr("chrome.excelPreviousCell")} onclick={() => stepChange(-1)}>↑</button>
        <span class="excel-count">{cellLabel}</span>
        <button type="button" disabled={changes.length === 0} aria-label={shell.tr("chrome.excelNextCell")} title={shell.tr("chrome.excelNextCell")} onclick={() => stepChange(1)}>↓</button>
        <button type="button" class:active={detailsOpen} disabled={!activeChange} aria-pressed={detailsOpen} aria-label={shell.tr("chrome.excelCellDetails")} title={shell.tr("chrome.excelCellDetails")} onclick={() => (detailsOpen = !detailsOpen)}>…</button>
      </div>
    {/if}
    <span class="excel-summary" title={sheet ? statusSummary(sheet) : ""}>
      {#if sheet}
        {sheet.name}
        {#if sheet.status !== "equal"} · {statusSummary(sheet)}{/if}
      {:else if data}
        {shell.tr("chrome.excelNoSheets")}
      {/if}
    </span>
  </div>

  {#if error}
    <div class="excel-empty" role="alert">
      <p>{shell.tr("chrome.excelParseFailed")}</p>
      <p class="excel-error-detail">{error}</p>
      <button class="excel-retry" type="button" onclick={() => (retry += 1)}>{shell.tr("chrome.excelRetry")}</button>
      {#if oldBytes != null || newBytes != null}
        <div class="excel-error-binary"><BinaryDiff path={file} {oldBytes} {newBytes} compact /></div>
      {/if}
    </div>
  {:else if loading && !data}
    <p class="excel-empty" role="status">{shell.tr("chrome.reading")}</p>
  {:else if data?.tooLarge && !data.old && !data.new}
    <p class="excel-empty" data-excel-too-large>{shell.tr("chrome.excelTooLarge")}</p>
  {:else if data && !data.sheets.length}
    <p class="excel-empty">{shell.tr("chrome.excelNoSheets")}</p>
  {:else if data && sheet}
    {#if mode === "split"}
      <div class="excel-split">
        <section class="excel-side" aria-label={shell.tr("chrome.binaryOld")}>
          <header class="excel-side-head"><span>{oldLabel || shell.tr("chrome.binaryOld")}</span><strong>{oldGrid ? sheet.name : ""}</strong></header>
          {#if oldGrid}
            <div class="excel-pane" bind:this={oldPane} bind:clientWidth={oldWidth} bind:clientHeight={oldHeight} onscroll={(event) => onPaneScroll("old", event)}>
              {@render grid(oldGrid, oldMarks, oldRowIndexes, oldColumnIndexes, "old")}
            </div>
          {:else}
            <p class="excel-missing">{shell.tr(data.tooLarge ? "chrome.excelTooLarge" : "chrome.excelMissingSheet")}</p>
          {/if}
        </section>
        <section class="excel-side" aria-label={shell.tr("chrome.binaryNew")}>
          <header class="excel-side-head"><span>{newLabel || shell.tr("chrome.binaryNew")}</span><strong>{newGrid ? sheet.name : ""}</strong></header>
          {#if newGrid}
            <div class="excel-pane" bind:this={newPane} bind:clientWidth={newWidth} bind:clientHeight={newHeight} onscroll={(event) => onPaneScroll("new", event)}>
              {@render grid(newGrid, newMarks, newRowIndexes, newColumnIndexes, "new")}
            </div>
          {:else}
            <p class="excel-missing">{shell.tr(data.tooLarge ? "chrome.excelTooLarge" : "chrome.excelMissingSheet")}</p>
          {/if}
        </section>
      </div>
    {:else}
      <div class="excel-single">
        {#if singleGrid}
          <div class="excel-pane" bind:this={oldPane} bind:clientWidth={oldWidth} bind:clientHeight={oldHeight} onscroll={(event) => onPaneScroll("old", event)}>
            {@render grid(singleGrid, new Map(), singleRowIndexes, singleColumnIndexes, singleIsOld ? "old" : "new")}
          </div>
        {:else}
          <p class="excel-empty">{shell.tr("chrome.excelMissingSheet")}</p>
        {/if}
      </div>
    {/if}
  {/if}

  {#if data?.truncated && !data.tooLarge}
    <p class="excel-note">{shell.tr("chrome.excelTruncated")}</p>
  {:else if data?.tooLarge && (data.old || data.new)}
    <p class="excel-note">{shell.tr("chrome.excelTooLarge")}</p>
  {/if}

  {#if data && data.sheets.length}
    <div class="excel-tabs" role="tablist" aria-label={shell.tr("chrome.excelSheets")}>
      {#each data.sheets as item, index (item.name + index)}
        <button
          type="button"
          role="tab"
          aria-selected={index === sheetIndex}
          class="excel-tab {item.status}"
          class:active={index === sheetIndex}
          title={`${statusLabel(item.status)}${statusSummary(item) ? ` · ${statusSummary(item)}` : ""}`}
          onclick={() => selectSheet(index)}
        >
          {item.name}
        </button>
      {/each}
    </div>
  {/if}

  {#if detailsOpen && detail}
    <div class="excel-details" role="dialog" aria-label={shell.tr("chrome.excelCellDetails")}>
      <header>
        <span>{shell.tr("chrome.excelCellDetails")}</span>
        <button type="button" aria-label={shell.tr("chrome.close")} title={shell.tr("chrome.close")} onclick={() => (detailsOpen = false)}>×</button>
      </header>
      {#if detail.oldRef}
        <div class="excel-detail-row">
          <span>{shell.tr("chrome.binaryOld")} · {detail.oldRef}</span>
          <pre>{detail.oldValue || "—"}</pre>
        </div>
      {/if}
      {#if detail.newRef}
        <div class="excel-detail-row">
          <span>{shell.tr("chrome.binaryNew")} · {detail.newRef}</span>
          <pre>{detail.newValue || "—"}</pre>
        </div>
      {/if}
    </div>
  {/if}
</div>

{#snippet grid(grid: ExcelSheetGrid, marks: Map<number, number>, rows: number[], columns: number[], side: "old" | "new")}
  <div class="excel-canvas" style:width="{GUTTER + grid.cols * COL_W}px" style:height="{HEAD_H + grid.rows.length * ROW_H}px">
    <div class="excel-head">
      <div class="excel-corner" style:width="{GUTTER}px" aria-hidden="true"></div>
      {#each columns as column (column)}
        <div class="excel-col-head" style:left="{GUTTER + column * COL_W}px" style:width="{COL_W}px">{excelColumnName(grid.startCol + column)}</div>
      {/each}
    </div>
    {#each rows as row (row)}
      <div class="excel-row" style:top="{HEAD_H + row * ROW_H}px" style:height="{ROW_H}px">
        <div class="excel-gutter" style:width="{GUTTER}px">{grid.startRow + row + 1}</div>
        {#each columns as column (column)}
          {@const value = gridValue(grid, row, column)}
          {@const mark = marks.get(markKey(row, column))}
          <div
            class="excel-cell"
            class:added={mark === 1}
            class:removed={mark === 2}
            class:modified={mark === 3}
            class:selected={isSelected(side, row, column)}
            style:left="{GUTTER + column * COL_W}px"
            style:width="{COL_W}px"
            title={value.length > 2000 ? `${value.slice(0, 2000)}…` : value}
            role="gridcell"
            tabindex="-1"
            aria-selected={isSelected(side, row, column)}
            onclick={() => clickCell(side, row, column)}
            onkeydown={(event) => {
              if (event.key === "Enter" || event.key === " ") {
                event.preventDefault();
                clickCell(side, row, column);
              }
            }}
          >{cellText(value)}</div>
        {/each}
      </div>
    {/each}
  </div>
{/snippet}
