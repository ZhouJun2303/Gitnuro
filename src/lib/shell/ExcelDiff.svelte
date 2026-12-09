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

  type ExcelView = "changes" | "split" | "file";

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
  const CHANGES_PER_PAGE = 50;

  let data = $state<ExcelDiffData | null>(null);
  let error = $state("");
  let loading = $state(true);
  let retry = $state(0);
  let generation = 0;
  const viewKey = "awegit.excelDiff.view";
  let preferredView = $state<ExcelView | null>(readPreferredView());

  function readPreferredView(): ExcelView | null {
    try {
      const view = localStorage.getItem(viewKey);
      return view === "changes" || view === "split" || view === "file" ? view : null;
    } catch {
      return null;
    }
  }

  function selectView(view: ExcelView) {
    preferredView = view;
    try { localStorage.setItem(viewKey, view); } catch { /* The current view still changes. */ }
  }
  let panelWidth = $state(0);
  let sheetIndex = $state(0);
  let changeIndex = $state(0);
  let changePage = $state(0);
  let changeList = $state<HTMLDivElement | null>(null);
  let detailsOpen = $state(false);
  let selectedOld = $state<{ row: number; col: number } | null>(null);
  let selectedNew = $state<{ row: number; col: number } | null>(null);
  let activeSide = $state<"old" | "new">("new");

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
    // Reading the workbook here would make this effect reload on its own writes.
    const priorSheet = untrack(() => data?.sheets[sheetIndex]?.name ?? "");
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
      .then((value) => {
        if (token !== generation) return;
        data = value;
        loading = false;
        const kept = priorSheet ? value.sheets.findIndex((item) => item.name === priorSheet) : -1;
        const changed = value.sheets.findIndex((item) => item.status !== "equal");
        selectSheet(kept >= 0 ? kept : changed >= 0 ? changed : 0);
      })
      .catch((cause) => {
        if (token !== generation) return;
        data = null;
        error = shell.message(cause);
        loading = false;
      });
  });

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
  const mode = $derived.by((): ExcelView => {
    if (!canSplit) return "file";
    if (preferredView) return preferredView;
    const cols = Math.max(oldGrid?.cols ?? 0, newGrid?.cols ?? 0);
    const splitWidth = 2 * (GUTTER + cols * COL_W) + 1;
    return changes.length > 0 && panelWidth > 0 && panelWidth < splitWidth ? "changes" : "split";
  });
  const pageStart = $derived(changePage * CHANGES_PER_PAGE);
  const pageEnd = $derived(Math.min(pageStart + CHANGES_PER_PAGE, changes.length));
  const pageChanges = $derived(changes.slice(pageStart, pageEnd));
  const changedSheets = $derived.by(() =>
    (data?.sheets ?? []).map((item, index) => ({ item, index })).filter(({ item }) => item.status !== "equal"),
  );
  const sheetPosition = $derived(changedSheets.findIndex(({ index }) => index === sheetIndex));
  const sheetLabel = $derived(
    changedSheets.length === 0 ? "0/0" : `${sheetPosition >= 0 ? sheetPosition + 1 : "–"}/${changedSheets.length}`,
  );
  const cellLabel = $derived(changes.length === 0 ? "0/0" : `${changeIndex + 1}/${changes.length}`);

  const activeChange = $derived<ExcelCellChange | null>(changes[changeIndex] ?? null);
  const detail = $derived(activeChange ? changeDetail(activeChange) : null);

  function changeDetail(change: ExcelCellChange) {
    const oldValue = change.oldRow != null && oldGrid ? gridValue(oldGrid, change.oldRow, change.oldCol ?? 0) : null;
    const newValue = change.newRow != null && newGrid ? gridValue(newGrid, change.newRow, change.newCol ?? 0) : null;
    const oldRef = change.oldRow != null && oldGrid
      ? excelCellReference(change.oldRow, change.oldCol ?? 0, oldGrid.startRow, oldGrid.startCol)
      : null;
    const newRef = change.newRow != null && newGrid
      ? excelCellReference(change.newRow, change.newCol ?? 0, newGrid.startRow, newGrid.startCol)
      : null;
    return { oldValue, newValue, oldRef, newRef };
  }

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
  const singleRows = $derived(singleGrid ? rowRange(singleGrid.rows.length, oldTop, oldHeight) : { start: 0, end: 0 });
  const singleRowIndexes = $derived(indexRange(singleRows.start, singleRows.end));
  const singleColumnIndexes = $derived(singleGrid ? columnRange(singleGrid, oldLeft, oldWidth) : []);

  let scrollFrame = 0;
  let scrollSide: "old" | "new" = "old";

  function readPaneOffsets() {
    oldTop = oldPane?.scrollTop ?? 0;
    oldLeft = oldPane?.scrollLeft ?? 0;
    newTop = newPane?.scrollTop ?? 0;
    newLeft = newPane?.scrollLeft ?? 0;
  }

  $effect(() => {
    readPaneOffsets();
    return () => {
      cancelAnimationFrame(scrollFrame);
      scrollFrame = 0;
    };
  });

  function onPaneScroll(side: "old" | "new") {
    scrollSide = side;
    if (scrollFrame) return;
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      const source = scrollSide === "old" ? oldPane : newPane;
      const target = scrollSide === "old" ? newPane : oldPane;
      if (source && target) {
        if (Math.abs(target.scrollTop - source.scrollTop) > 1) target.scrollTop = source.scrollTop;
        if (Math.abs(target.scrollLeft - source.scrollLeft) > 1) target.scrollLeft = source.scrollLeft;
      }
      readPaneOffsets();
    });
  }

  function scrollToCell(pane: HTMLDivElement | null, row: number, column: number) {
    if (!pane) return;
    const { clientWidth: width, clientHeight: height } = pane;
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
      scrollToCell(oldPane, change.oldRow, change.oldCol ?? 0);
    } else {
      selectedOld = null;
    }
    if (change.newRow != null && newGrid) {
      selectedNew = { row: change.newRow, col: change.newCol ?? 0 };
      scrollToCell(newPane, change.newRow, change.newCol ?? 0);
    } else {
      selectedNew = null;
    }
  }

  function stepChange(delta: number) {
    if (!changes.length) return;
    focusChange(changeIndex + delta);
  }

  function selectChangePage(page: number) {
    changePage = page;
    if (changeList) changeList.scrollTop = 0;
  }

  function selectSheet(index: number) {
    sheetIndex = index;
    changeIndex = 0;
    selectChangePage(0);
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
  }

  $effect(() => {
    const viewedSheet = sheet;
    if (!viewedSheet || mode !== "split") return;
    void tick().then(() => {
      if (sheet === viewedSheet && mode === "split") focusChange(changeIndex);
    });
  });

  function stepSheet(delta: number) {
    if (!changedSheets.length) return;
    const position = sheetPosition >= 0 ? sheetPosition : (delta > 0 ? -1 : 0);
    const next = (position + delta + changedSheets.length) % changedSheets.length;
    selectSheet(changedSheets[next].index);
  }

  function clickCell(side: "old" | "new", row: number, column: number) {
    activeSide = side;
    if (side === "old") {
      selectedOld = { row, col: column };
      const other = oldToNew.get(markKey(row, column));
      selectedNew = other ? { row: other.row, col: other.col } : { row, col: column };
      if (other) scrollToCell(newPane, other.row, other.col);
    } else {
      selectedNew = { row, col: column };
      const other = newToOld.get(markKey(row, column));
      selectedOld = other ? { row: other.row, col: other.col } : { row, col: column };
      if (other) scrollToCell(oldPane, other.row, other.col);
    }
    const pane = side === "old" ? oldPane : newPane ?? oldPane;
    pane?.focus({ preventScroll: true });
  }

  function selectedCell() {
    if (mode === "file") {
      const side = singleIsOld ? "old" : "new";
      const grid = side === "old" ? oldGrid : newGrid;
      const selection = side === "old" ? selectedOld : selectedNew;
      return grid && selection ? { grid, row: selection.row, column: selection.col } : null;
    }
    const sides: ("old" | "new")[] = activeSide === "old" ? ["old", "new"] : ["new", "old"];
    for (const side of sides) {
      const grid = side === "old" ? oldGrid : newGrid;
      const selection = side === "old" ? selectedOld : selectedNew;
      if (grid && selection) return { grid, row: selection.row, column: selection.col };
    }
    return null;
  }

  function copySelectedCell() {
    const cell = selectedCell();
    if (!cell) return;
    void shell.copyText(gridValue(cell.grid, cell.row, cell.column));
  }

  function onGridKeydown(event: KeyboardEvent) {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
    if (event.key.toLowerCase() !== "c") return;
    // Let the browser copy a real text selection inside the grid.
    if ((window.getSelection?.()?.toString() ?? "").length > 0) return;
    if (!selectedCell()) return;
    event.preventDefault();
    event.stopPropagation();
    copySelectedCell();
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

<div class="excel-diff" data-excel-diff bind:clientWidth={panelWidth}>
  <div class="excel-toolbar" role="toolbar" aria-label={shell.tr("chrome.excelToolbar")}>
    <div class="excel-group" role="group" aria-label={shell.tr("chrome.excelView")}>
      <button type="button" class:active={mode === "changes"} aria-pressed={mode === "changes"} disabled={!canSplit} onclick={() => selectView("changes")}>{shell.tr("chrome.excelChangesView")}</button>
      <button type="button" class:active={mode === "split"} aria-pressed={mode === "split"} disabled={!canSplit} onclick={() => selectView("split")}>{shell.tr("chrome.excelSplitView")}</button>
      <button type="button" class:active={mode === "file"} aria-pressed={mode === "file"} onclick={() => selectView("file")}>{shell.tr("chrome.excelFileView")}</button>
    </div>
    {#if mode !== "file" && sheet}
      <div class="excel-group excel-nav" role="group" aria-label={shell.tr("chrome.excelSheets")}>
        <button type="button" disabled={changedSheets.length === 0} aria-label={shell.tr("chrome.excelPreviousSheet")} title={shell.tr("chrome.excelPreviousSheet")} onclick={() => stepSheet(-1)}>‹</button>
        <span class="excel-count">{sheetLabel}</span>
        <button type="button" disabled={changedSheets.length === 0} aria-label={shell.tr("chrome.excelNextSheet")} title={shell.tr("chrome.excelNextSheet")} onclick={() => stepSheet(1)}>›</button>
      </div>
    {/if}
    {#if mode === "split" && sheet}
      <div class="excel-group excel-nav" role="group" aria-label={shell.tr("chrome.excelCells")}>
        <button type="button" disabled={changes.length === 0} aria-label={shell.tr("chrome.excelPreviousCell")} title={shell.tr("chrome.excelPreviousCell")} onclick={() => stepChange(-1)}>↑</button>
        <span class="excel-count">{cellLabel}</span>
        <button type="button" disabled={changes.length === 0} aria-label={shell.tr("chrome.excelNextCell")} title={shell.tr("chrome.excelNextCell")} onclick={() => stepChange(1)}>↓</button>
        <button type="button" class:active={detailsOpen} disabled={!activeChange} aria-pressed={detailsOpen} aria-label={shell.tr("chrome.excelCellDetails")} title={shell.tr("chrome.excelCellDetails")} onclick={() => (detailsOpen = !detailsOpen)}>…</button>
      </div>
    {:else if mode === "changes" && changes.length > CHANGES_PER_PAGE}
      <div class="excel-group excel-nav" role="group" aria-label={shell.tr("chrome.excelCells")}>
        <button type="button" disabled={changePage === 0} aria-label={shell.tr("chrome.excelPreviousChangesPage")} title={shell.tr("chrome.excelPreviousChangesPage")} onclick={() => selectChangePage(changePage - 1)}>‹</button>
        <span class="excel-count" aria-live="polite">{pageStart + 1}–{pageEnd}/{changes.length}</span>
        <button type="button" disabled={pageEnd === changes.length} aria-label={shell.tr("chrome.excelNextChangesPage")} title={shell.tr("chrome.excelNextChangesPage")} onclick={() => selectChangePage(changePage + 1)}>›</button>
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
        <div class="excel-error-binary"><BinaryDiff path={file} {oldBytes} {newBytes} {before} {after} {oldFile} /></div>
      {/if}
    </div>
  {:else if loading && !data}
    <p class="excel-empty" role="status">{shell.tr("chrome.reading")}</p>
  {:else if data?.tooLarge && !data.old && !data.new}
    <p class="excel-empty" data-excel-too-large>{shell.tr("chrome.excelTooLarge")}</p>
  {:else if data && !data.sheets.length}
    <p class="excel-empty">{shell.tr("chrome.excelNoSheets")}</p>
  {:else if data && sheet}
    {#if mode === "changes"}
      {#if changes.length}
        <div class="excel-change-list" bind:this={changeList}>
          <table aria-label={shell.tr("chrome.excelChangesView")}>
            <thead>
              <tr><th scope="col">{oldLabel || shell.tr("chrome.binaryOld")}</th><th scope="col">{newLabel || shell.tr("chrome.binaryNew")}</th></tr>
            </thead>
            <tbody>
              {#each pageChanges as change, index (pageStart + index)}
                {@const cell = changeDetail(change)}
                <tr class="excel-change" class:added={change.status === 1} class:removed={change.status === 2} class:modified={change.status === 3}>
                  {@render changeCell(cell.oldRef, cell.oldValue)}
                  {@render changeCell(cell.newRef, cell.newValue)}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <p class="excel-empty">{shell.tr("chrome.noChanges")}</p>
      {/if}
    {:else if mode === "split"}
      <div class="excel-split">
        <section class="excel-side" aria-label={shell.tr("chrome.binaryOld")}>
          <header class="excel-side-head"><span>{oldLabel || shell.tr("chrome.binaryOld")}</span><strong>{oldGrid ? sheet.name : ""}</strong></header>
          {#if oldGrid}
            <div class="excel-pane" role="grid" tabindex="-1" bind:this={oldPane} bind:clientWidth={oldWidth} bind:clientHeight={oldHeight} onscroll={() => onPaneScroll("old")} onkeydown={onGridKeydown}>
              {@render grid(oldGrid, oldMarks, oldRowIndexes, oldColumnIndexes, "old")}
            </div>
          {:else}
            <p class="excel-missing">{shell.tr(data.tooLarge ? "chrome.excelTooLarge" : "chrome.excelMissingSheet")}</p>
          {/if}
        </section>
        <section class="excel-side" aria-label={shell.tr("chrome.binaryNew")}>
          <header class="excel-side-head"><span>{newLabel || shell.tr("chrome.binaryNew")}</span><strong>{newGrid ? sheet.name : ""}</strong></header>
          {#if newGrid}
            <div class="excel-pane" role="grid" tabindex="-1" bind:this={newPane} bind:clientWidth={newWidth} bind:clientHeight={newHeight} onscroll={() => onPaneScroll("new")} onkeydown={onGridKeydown}>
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
          <div class="excel-pane" role="grid" tabindex="-1" bind:this={oldPane} bind:clientWidth={oldWidth} bind:clientHeight={oldHeight} onscroll={() => onPaneScroll("old")} onkeydown={onGridKeydown}>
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
          oncontextmenu={(event) => shell.openMenu(event, [{ label: shell.tr("menu.copySheetName"), run: () => void shell.copyText(item.name) }])}
        >
          {item.name}
        </button>
      {/each}
    </div>
  {/if}

  {#if mode === "split" && detailsOpen && detail}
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

{#snippet changeCell(reference: string | null, value: string | null)}
  <td>
    {#if reference}<span class="excel-change-ref">{reference}</span>{/if}
    <span class="excel-change-value">{value || "—"}</span>
  </td>
{/snippet}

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
            oncontextmenu={(event) => {
              clickCell(side, row, column);
              shell.openMenu(event, [{ label: shell.tr("menu.copyCellValue"), run: copySelectedCell }]);
            }}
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
