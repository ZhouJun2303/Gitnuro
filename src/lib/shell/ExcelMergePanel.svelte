<script lang="ts">
  import { getShell } from "./context";
  import { invoke } from "../perf";
  import { excelColumnName, type ExcelSheetGrid, type ExcelWorkbook } from "../excel";
  import "./ExcelDiff.css";
  import "./ExcelMergePanel.css";

  type ExcelMergeConflict = { sheet: string; row: number; col: number; base: string; current: string; incoming: string; kind?: string };
  type ExcelMergeEdit = { sheet: string; row: number; col: number; value: string; source?: string; operation?: string };
  type ExcelMergeOperation = { id: string; kind: string; sheet: string; detail: string; row?: number; col?: number; key?: string };
  type ExcelMergePreview = {
    sessionId: string;
    baseSide: "ours" | "theirs";
    base: ExcelWorkbook | null;
    current: ExcelWorkbook | null;
    incoming: ExcelWorkbook | null;
    result: ExcelWorkbook | null;
    conflicts: ExcelMergeConflict[];
    operations: ExcelMergeOperation[];
    truncated: boolean;
  };

  const shell = getShell();
  const layoutKey = "awegit.mergeLayout";
  const ROW_H = 24;
  const COL_W = 132;
  const GUTTER = 52;
  const HEAD_H = 24;
  const OVERSCAN = 8;
  let baseline = $state<"ours" | "theirs">("ours");
  let columns = $state(readColumnsLayout());
  let preview = $state<ExcelMergePreview | null>(null);
  let loading = $state(false);
  let error = $state("");
  let sheetIndex = $state(0);
  let scrollTop = $state(0);
  let scrollLeft = $state(0);
  let paneHeight = $state(520);
  let paneWidth = $state(640);
  let currentPane = $state<HTMLDivElement | null>(null);
  let incomingPane = $state<HTMLDivElement | null>(null);
  let resultPane = $state<HTMLDivElement | null>(null);
  let edits = $state<Record<string, ExcelMergeEdit>>({});
  let originalResult = $state<ExcelWorkbook | null>(null);
  let loadedFile = "";
  let generation = 0;
  let scrollFrame = 0;

  function readColumnsLayout() {
    try { return localStorage.getItem(layoutKey) === "columns"; } catch { return false; }
  }

  const resultSheets = $derived(preview?.result?.sheets ?? []);
  const mergeFiles = $derived(shell.conflictFiles);
  const currentFileAt = $derived(Math.max(0, mergeFiles.findIndex((entry) => entry.path === shell.mergeFile)));
  const activeSheet = $derived(resultSheets[sheetIndex] ?? null);
  const baseSheet = $derived(findSheet(preview?.base, activeSheet?.name));
  const currentSheet = $derived(findSheet(preview?.current, activeSheet?.name));
  const incomingSheet = $derived(findSheet(preview?.incoming, activeSheet?.name));
  const rowCount = $derived(Math.max(activeSheet?.rows.length ?? 0, baseSheet?.rows.length ?? 0, currentSheet?.rows.length ?? 0, incomingSheet?.rows.length ?? 0));
  const colCount = $derived(Math.max(activeSheet?.cols ?? 0, baseSheet?.cols ?? 0, currentSheet?.cols ?? 0, incomingSheet?.cols ?? 0));
  const visibleRows = $derived.by(() => {
    const start = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
    const end = Math.min(rowCount, Math.ceil((scrollTop + paneHeight) / ROW_H) + OVERSCAN);
    return Array.from({ length: Math.max(0, end - start) }, (_, index) => start + index);
  });
  const visibleColumns = $derived.by(() => {
    const bodyLeft = Math.max(0, scrollLeft - GUTTER);
    const start = Math.max(0, Math.floor(bodyLeft / COL_W) - 2);
    const end = Math.min(colCount, Math.ceil((bodyLeft + Math.max(paneWidth, 0)) / COL_W) + 2);
    return Array.from({ length: Math.max(0, end - start) }, (_, index) => start + index);
  });
  const conflictKeys = $derived(new Set((preview?.conflicts ?? []).map(conflictKey)));
  const unresolved = $derived((preview?.conflicts ?? []).filter((item) => !edits[conflictKey(item)]).length);
  const activeConflicts = $derived((preview?.conflicts ?? []).filter((item) => item.sheet === activeSheet?.name));
  const activeOperations = $derived((preview?.operations ?? []).filter((item) => item.sheet === activeSheet?.name));
  const canApply = $derived(!!preview?.result && !loading && unresolved === 0 && !shell.mergeApplying);

  function findSheet(book: ExcelWorkbook | null | undefined, name: string | undefined) {
    return name ? book?.sheets.find((sheet) => sheet.name === name) ?? null : null;
  }

  function conflictKey(item: Pick<ExcelMergeConflict, "sheet" | "row" | "col">) {
    return `${item.sheet}:${item.row}:${item.col}`;
  }

  function cell(sheet: ExcelSheetGrid | null | undefined, row: number, col: number) {
    return sheet?.rows[row]?.[col] ?? "";
  }

  function cloneWorkbook(book: ExcelWorkbook | null): ExcelWorkbook | null {
    return book ? { ...book, sheets: book.sheets.map((sheet) => ({ ...sheet, rows: sheet.rows.map((row) => row.slice()) })) } : null;
  }

  function rebuildResult() {
    if (!preview || !originalResult) return;
    const result = cloneWorkbook(originalResult);
    if (!result) return;
    for (const edit of Object.values(edits)) {
      if (edit.operation) applyLocalOperation(result, edit);
    }
    for (const edit of Object.values(edits)) {
      if (!edit.operation) setLocalCell(result, edit.sheet, edit.row, edit.col, edit.value);
    }
    preview = { ...preview, result };
    shell.mergeDirty = Object.keys(edits).length > 0;
    shell.mergeDraftSaved = false;
  }

  function setLocalCell(book: ExcelWorkbook, sheetName: string, row: number, col: number, value: string) {
    const sheet = book.sheets.find((item) => item.name === sheetName);
    if (!sheet) return;
    const rows = sheet.rows.slice();
    const nextRow = (rows[row] ?? []).slice();
    while (nextRow.length <= col) nextRow.push("");
    nextRow[col] = value;
    rows[row] = nextRow;
    sheet.rows = rows;
    sheet.cols = Math.max(sheet.cols, col + 1);
  }

  function headerRow(sheet: ExcelSheetGrid | null | undefined) {
    return sheet?.rows.findIndex((row) => row[0]?.trim().toLowerCase() === "id") ?? -1;
  }

  function normalizedHeader(value: string) {
    return value.trim().toLowerCase().replace(/\s+/g, " ");
  }

  function sourceSheetFor(operation: ExcelMergeOperation, source: string) {
    const book = source === "base" ? preview?.base : source === "current" ? preview?.current : source === "incoming" ? preview?.incoming : null;
    return book?.sheets.find((sheet) => sheet.name === operation.sheet) ?? null;
  }

  function localSourceRow(source: ExcelSheetGrid, output: ExcelSheetGrid, row: number, key: string | undefined) {
    const sourceHeader = Math.max(0, headerRow(source));
    const outputHeader = Math.max(0, headerRow(output));
    if (row <= outputHeader) return Math.min(row, Math.max(0, source.rows.length - 1));
    const id = output.rows[row]?.[0] ?? "";
    const found = source.rows.findIndex((candidate, index) => index > sourceHeader && candidate[0] === id);
    return found >= 0 ? found : Math.min(row, Math.max(0, source.rows.length - 1));
  }

  function applyLocalOperation(book: ExcelWorkbook, edit: ExcelMergeEdit) {
    const operation = preview?.operations.find((item) => item.id === edit.operation);
    if (!operation) return;
    const resultSheet = book.sheets.find((sheet) => sheet.name === operation.sheet);
    const displaySource = preview?.baseSide === "theirs" ? edit.source === "current" ? "incoming" : edit.source === "incoming" ? "current" : edit.source : edit.source;
    const source = displaySource ? sourceSheetFor(operation, displaySource) : null;
    if (operation.kind.startsWith("sheet")) {
      const index = book.sheets.findIndex((sheet) => sheet.name === operation.sheet);
      if (index >= 0) book.sheets.splice(index, 1);
      if (source) book.sheets.splice(Math.max(0, index), 0, { ...source, rows: source.rows.map((row) => row.slice()) });
      return;
    }
    if (!resultSheet) return;
    if (operation.kind.startsWith("column")) {
      const targetCol = operation.key ? (resultSheet.rows[Math.max(0, headerRow(resultSheet))] ?? []).findIndex((value) => normalizedHeader(value) === normalizedHeader(operation.key ?? "")) : -1;
      const col = targetCol >= 0 ? targetCol : operation.col ?? 0;
      if (!source) {
        for (const row of resultSheet.rows) if (col < row.length) row.splice(col, 1);
        resultSheet.cols = Math.max(0, resultSheet.cols - 1);
        return;
      }
      const resultHeader = Math.max(0, headerRow(resultSheet));
      const sourceHeader = source ? Math.max(0, headerRow(source)) : 0;
      const sourceCol = source && operation.key ? (source.rows[sourceHeader] ?? []).findIndex((value) => normalizedHeader(value) === normalizedHeader(operation.key ?? "")) : -1;
      for (let row = 0; row < resultSheet.rows.length; row += 1) {
        const sourceRow = source ? localSourceRow(source, resultSheet, row, operation.key) : -1;
        setLocalCell(book, resultSheet.name, row, col, sourceCol >= 0 ? source.rows[sourceRow]?.[sourceCol] ?? "" : "");
      }
      return;
    }
    if (operation.kind.startsWith("row")) {
      const [rowId, occurrenceText] = operation.key?.split("#") ?? ["", "1"];
      const occurrence = Math.max(1, Number(occurrenceText) || 1);
      const existingRow = rowId ? resultSheet.rows.reduce((found, row, index) => {
        if (found >= 0 || index <= Math.max(0, headerRow(resultSheet)) || normalizedHeader(row[0] ?? "") !== normalizedHeader(rowId)) return found;
        const seen = resultSheet.rows.slice(Math.max(0, headerRow(resultSheet)) + 1, index + 1).filter((candidate) => normalizedHeader(candidate[0] ?? "") === normalizedHeader(rowId)).length;
        return seen === occurrence ? index : -1;
      }, -1) : -1;
      const targetRow = existingRow >= 0 ? existingRow : operation.row ?? resultSheet.rows.length;
      if (!source) {
        if (targetRow < resultSheet.rows.length) resultSheet.rows.splice(targetRow, 1);
        return;
      }
      const sourceHeader = source ? Math.max(0, headerRow(source)) : 0;
      const sourceRow = source && rowId ? source.rows.reduce((found, row, index) => {
        if (found >= 0 || index <= sourceHeader || normalizedHeader(row[0] ?? "") !== normalizedHeader(rowId)) return found;
        const seen = source.rows.slice(sourceHeader + 1, index + 1).filter((candidate) => normalizedHeader(candidate[0] ?? "") === normalizedHeader(rowId)).length;
        return seen === occurrence ? index : -1;
      }, -1) : -1;
      const resultHeader = Math.max(0, headerRow(resultSheet));
      const values: string[] = [];
      for (let col = 0; col < resultSheet.cols; col += 1) {
        const key = resultSheet.rows[resultHeader]?.[col] ?? "";
        const sourceCol = source ? (source.rows[sourceHeader] ?? []).findIndex((value) => normalizedHeader(value) === normalizedHeader(key)) : -1;
        values.push(sourceRow >= 0 && sourceCol >= 0 ? source.rows[sourceRow]?.[sourceCol] ?? "" : "");
      }
      if (targetRow < resultSheet.rows.length) resultSheet.rows[targetRow] = values;
      else resultSheet.rows.splice(Math.min(targetRow, resultSheet.rows.length), 0, values);
    }
  }

  function setEdit(row: number, col: number, value: string, source?: string) {
    const sheet = activeSheet?.name;
    if (!sheet) return;
    edits = { ...edits, [conflictKey({ sheet, row, col })]: { sheet, row, col, value, source } };
    rebuildResult();
  }

  function chooseSource(row: number, col: number, source: "base" | "current" | "incoming" | "empty") {
    const structural = preview?.conflicts.find((conflict) => conflict.sheet === activeSheet?.name && conflict.row === row && conflict.col === col && (conflict.current.includes("Sheet") || conflict.incoming.includes("Sheet")));
    if (structural) {
      const deleteSheet = source === "empty" || source === "current" && structural.current.includes("删除 Sheet") || source === "incoming" && structural.incoming.includes("删除 Sheet");
      setEdit(row, col, deleteSheet ? "__DELETE_SHEET__" : "__KEEP_SHEET__", source);
      return;
    }
    const sheet = source === "base" ? baseSheet : source === "current" ? currentSheet : source === "incoming" ? incomingSheet : null;
    setEdit(row, col, source === "empty" ? "" : cell(sheet, row, col), source);
  }

  function onResultInput(row: number, col: number, event: Event) {
    const target = event.currentTarget as HTMLInputElement;
    const sheet = activeSheet?.name;
    if (!sheet) return;
    edits = { ...edits, [`${sheet}:${row}:${col}`]: { sheet, row, col, value: target.value } };
    rebuildResult();
  }

  function chooseOperation(operation: ExcelMergeOperation, source: "base" | "current" | "incoming" | "empty") {
    const key = `operation:${operation.id}`;
    if (source === "base") {
      const next = { ...edits };
      delete next[key];
      edits = next;
    } else {
      const backendSource = preview?.baseSide === "theirs" ? source === "current" ? "incoming" : source === "incoming" ? "current" : source : source;
      edits = { ...edits, [key]: { sheet: operation.sheet, row: operation.row ?? 0, col: operation.col ?? 0, value: "", source: backendSource, operation: operation.id } };
    }
    rebuildResult();
  }

  function operationChoice(operation: ExcelMergeOperation) {
    const source = edits[`operation:${operation.id}`]?.source;
    return preview?.baseSide === "theirs" ? source === "current" ? "incoming" : source === "incoming" ? "current" : source ?? "base" : source ?? "base";
  }

  function conflictType(conflict: ExcelMergeConflict) {
    if (conflict.kind === "sheet") return shell.tr("dialog.excelConflictSheet");
    return shell.tr("dialog.excelConflictCell");
  }

  function conflictTitle(conflict: ExcelMergeConflict) {
    return `${conflictType(conflict)}\nBASE: ${conflict.base}\n${shell.tr("dialog.mergeCurrent")}: ${conflict.current}\n${shell.tr("dialog.mergeIncoming")}: ${conflict.incoming}`;
  }

  function sourceClass(sheet: ExcelSheetGrid | null, row: number, col: number, side: "current" | "incoming" | "result") {
    const key = `${activeSheet?.name ?? ""}:${row}:${col}`;
    if (conflictKeys.has(key)) return side === "current" ? "excel-merge-conflict-current" : side === "incoming" ? "excel-merge-conflict-incoming" : "excel-merge-conflict-result";
    const value = cell(sheet, row, col);
    const base = cell(baseSheet, row, col);
    if (value === base) return "";
    if (!base && value) return "added";
    if (base && !value) return "removed";
    return "modified";
  }

  function titleFor(value: string) {
    return value.length > 2000 ? `${value.slice(0, 2000)}…` : value;
  }

  async function loadPreview() {
    const file = shell.mergeFile;
    const path = shell.repoPath();
    if (!file || !path) return;
    const token = ++generation;
    loading = true;
    error = "";
    try {
      const value = await invoke<ExcelMergePreview>("excel_merge_preview", { path, file, baseSide: baseline });
      if (token !== generation || shell.mergeFile !== file) return;
      preview = value;
      originalResult = cloneWorkbook(value.result);
      edits = {};
      sheetIndex = 0;
      scrollTop = 0;
      scrollLeft = 0;
      shell.mergeDirty = false;
    } catch (cause) {
      if (token === generation) {
        preview = null;
        originalResult = null;
        error = shell.message(cause);
      }
    } finally {
      if (token === generation) loading = false;
    }
  }

  function selectBaseline(value: "ours" | "theirs") {
    if (value === baseline) return;
    baseline = value;
    void loadPreview();
  }

  function openMergeFile(file: string) {
    if (!file || file === shell.mergeFile || shell.mergeApplying) return;
    shell.guardMerge(() => void shell.openTextMerge(file));
  }

  function stepFile(delta: number) {
    if (mergeFiles.length < 2) return;
    const next = (currentFileAt + delta + mergeFiles.length) % mergeFiles.length;
    const entry = mergeFiles[next];
    if (entry) openMergeFile(entry.path);
  }

  function toggleLayout() {
    columns = !columns;
    try { localStorage.setItem(layoutKey, columns ? "columns" : "stacked"); } catch { /* layout still changes */ }
  }

  function onPaneScroll(event: Event) {
    const target = event.currentTarget as HTMLDivElement;
    if (scrollFrame) return;
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      const top = target.scrollTop;
      const left = target.scrollLeft;
      scrollTop = top;
      scrollLeft = left;
      for (const pane of [currentPane, incomingPane, resultPane]) {
        if (!pane || pane === target) continue;
        if (Math.abs(pane.scrollTop - top) > 1) pane.scrollTop = top;
        if (Math.abs(pane.scrollLeft - left) > 1) pane.scrollLeft = left;
      }
    });
  }

  async function apply() {
    if (!preview || !canApply) return;
    const ok = await shell.applyExcelMerge(preview.sessionId, Object.values(edits));
    if (!ok) error = shell.mergeError || shell.tr("dialog.mergeApplyFailed");
  }

  function close() {
    shell.closeTextMerge();
  }

  $effect(() => {
    const file = shell.mergeFile;
    if (file && file !== loadedFile) {
      loadedFile = file;
      baseline = "ours";
      preview = null;
      edits = {};
      void loadPreview();
    }
  });
</script>

<div class="merge-panel standalone excel-merge-panel" data-layer="text-merge" role="dialog" aria-modal="false" aria-label={shell.tr("dialog.mergeTitle")} tabindex="-1">
  <header class="merge-panel-title">
    <strong>{shell.tr("dialog.mergeTitle")}</strong>
    <span class="merge-title-file"><span class="merge-mark sheet">XLSX</span><span title={shell.mergeFile}>{shell.mergeFile}</span></span>
    {#if mergeFiles.length > 0}
      <div class="merge-file-step" role="group" aria-label={shell.tr("dialog.mergeFiles")}>
        <span class="merge-file-position">{currentFileAt + 1}/{mergeFiles.length}</span>
        <button class="merge-file-nav-btn" type="button" aria-label={shell.tr("dialog.mergePreviousFile")} disabled={shell.mergeApplying} onclick={() => stepFile(-1)}>‹</button>
        <button class="merge-file-nav-btn" type="button" aria-label={shell.tr("dialog.mergeNextFile")} disabled={shell.mergeApplying} onclick={() => stepFile(1)}>›</button>
      </div>
    {/if}
    <button class="merge-close" type="button" disabled={shell.mergeApplying} aria-label={shell.tr("chrome.close")} title={shell.tr("chrome.close")} onclick={close}>×</button>
  </header>

  <div class="merge-head excel-merge-head">
    {#if mergeFiles.length > 1}
      <nav class="merge-file-nav" aria-label={shell.tr("dialog.mergeFiles")}>
        <div class="merge-file-nav-list">
          {#each mergeFiles as entry (entry.path)}
            <button class="merge-file-nav-item" class:active={entry.path === shell.mergeFile} type="button" aria-current={entry.path === shell.mergeFile ? "true" : undefined} onclick={() => openMergeFile(entry.path)}>
              <span class="merge-file-nav-status" class:resolved={entry.kind === "resolved"}>{entry.kind === "resolved" ? "✓" : entry.kind === "draft" ? "✎" : "C"}</span>
              <span class="merge-file-nav-name" title={entry.path}>{entry.path}</span>
            </button>
          {/each}
        </div>
      </nav>
    {/if}
    <div class="merge-parties">
      <div class="merge-party">
        <div class="merge-party-pick"><span>{shell.tr("dialog.mergeIncoming")}</span><span class="merge-party-state">{incomingSheet?.name ?? shell.tr("chrome.excelMissingSheet")}</span></div>
        <div class="merge-party-info"><span class="merge-party-meta">{shell.tr("dialog.excelSourcePane")}</span></div>
      </div>
      <div class="merge-party right">
        <div class="merge-party-pick"><span>{shell.tr("dialog.mergeCurrent")}</span><span class="merge-party-state">{currentSheet?.name ?? shell.tr("chrome.excelMissingSheet")}</span></div>
        <div class="merge-party-info"><span class="merge-party-meta">{shell.tr("dialog.excelSourcePane")}</span></div>
        {#if preview}<div class="merge-nav"><span class="merge-count" class:done={unresolved === 0} role="status">{preview.conflicts.length - unresolved}/{preview.conflicts.length}</span></div>{/if}
      </div>
    </div>
    <div class="excel-merge-controls" role="toolbar" aria-label={shell.tr("dialog.excelBaseline")}>
      <span class="excel-merge-control-label">{shell.tr("dialog.excelBaseline")}</span>
      <div class="excel-group">
        <button type="button" class:active={baseline === "ours"} aria-pressed={baseline === "ours"} disabled={loading || shell.mergeApplying} onclick={() => selectBaseline("ours")}>{shell.tr("dialog.mergeCurrent")}</button>
        <button type="button" class:active={baseline === "theirs"} aria-pressed={baseline === "theirs"} disabled={loading || shell.mergeApplying} onclick={() => selectBaseline("theirs")}>{shell.tr("dialog.mergeIncoming")}</button>
      </div>
      <button class="pane-chip" type="button" disabled={loading || shell.mergeApplying} onclick={() => void loadPreview()}>{loading ? shell.tr("chrome.reading") : shell.tr("dialog.excelPreview")}</button>
      {#if preview}<span class="excel-merge-type-summary">{activeConflicts.length > 0 ? `${activeConflicts.length} ${shell.tr("dialog.excelConflictCell")}` : shell.tr("dialog.excelAutoMerge")}</span>{/if}
    </div>
  </div>

  {#if error}<p class="merge-error" role="alert">{error}</p>{/if}
  {#if loading && !preview}
    <div class="merge-stage merge-loading-state" role="status"><p>{shell.tr("chrome.reading")}</p></div>
  {:else if preview?.result}
    <div class="merge-top excel-merge-top" class:columns style:--merge-split="1fr" style:--merge-rest="1fr">
      <div class="merge-column incoming excel-merge-source-section">
        {#if incomingSheet}<div class="excel-pane excel-merge-source-grid" role="grid" tabindex="-1" bind:this={incomingPane} bind:clientHeight={paneHeight} bind:clientWidth={paneWidth} onscroll={onPaneScroll}>{@render grid(incomingSheet, "incoming", false)}</div>{:else}<p class="excel-missing">{shell.tr("chrome.excelMissingSheet")}</p>{/if}
      </div>
      <div class="merge-column current excel-merge-source-section">
        {#if currentSheet}<div class="excel-pane excel-merge-source-grid" role="grid" tabindex="-1" bind:this={currentPane} onscroll={onPaneScroll}>{@render grid(currentSheet, "current", false)}</div>{:else}<p class="excel-missing">{shell.tr("chrome.excelMissingSheet")}</p>{/if}
      </div>
      {#if !columns}<div class="merge-divider" aria-hidden="true"></div>{/if}
      <div class="merge-result-pane excel-merge-result-section">
        <div class="merge-result-head"><span>{shell.tr("dialog.result")}</span><strong>{activeSheet?.name ?? ""}</strong><span class:excel-merge-result-status={unresolved === 0}>{unresolved > 0 ? `${unresolved} ${shell.tr("dialog.excelUnresolved")}` : shell.tr("dialog.editingAllowed")}</span></div>
        <div class="excel-tabs" role="tablist" aria-label={shell.tr("dialog.excelSheets")}>
          {#each resultSheets as sheet, index (sheet.name)}
            <button type="button" role="tab" aria-selected={index === sheetIndex} class="excel-tab" class:active={index === sheetIndex} onclick={() => { sheetIndex = index; scrollTop = 0; scrollLeft = 0; for (const pane of [currentPane, incomingPane, resultPane]) if (pane) { pane.scrollTop = 0; pane.scrollLeft = 0; } }}>{sheet.name}</button>
          {/each}
        </div>
        <div class="excel-pane excel-merge-result-grid" role="grid" tabindex="-1" bind:this={resultPane} onscroll={onPaneScroll}>{@render grid(activeSheet, "result", true)}</div>
      </div>
    </div>
    {#if activeConflicts.length > 0 || activeOperations.length > 0}
      <div class="excel-merge-decisions" aria-label={shell.tr("dialog.excelConflictType")}>
        {#each activeConflicts as conflict (conflictKey(conflict))}
          <div class="excel-merge-decision conflict">
            <span class="excel-merge-decision-kind">{conflictType(conflict)}</span>
            <span class="excel-merge-decision-ref">{excelColumnName(conflict.col)}{conflict.row + 1}</span>
            <span class="excel-merge-decision-values">BASE「{titleFor(conflict.base)}」 · {shell.tr("dialog.mergeCurrent")}「{titleFor(conflict.current)}」 · {shell.tr("dialog.mergeIncoming")}「{titleFor(conflict.incoming)}」</span>
            <div class="excel-merge-decision-actions"><button type="button" class:active={edits[conflictKey(conflict)]?.source === "base"} onclick={() => chooseSource(conflict.row, conflict.col, "base")}>BASE</button><button type="button" class:active={edits[conflictKey(conflict)]?.source === "current"} onclick={() => chooseSource(conflict.row, conflict.col, "current")}>{shell.tr("dialog.mergeCurrent")}</button><button type="button" class:active={edits[conflictKey(conflict)]?.source === "incoming"} onclick={() => chooseSource(conflict.row, conflict.col, "incoming")}>{shell.tr("dialog.mergeIncoming")}</button><button type="button" class:active={edits[conflictKey(conflict)]?.source === "empty"} onclick={() => chooseSource(conflict.row, conflict.col, "empty")}>{shell.tr("dialog.excelEmpty")}</button></div>
          </div>
        {/each}
        {#each activeOperations as operation (operation.id)}
          <div class="excel-merge-decision operation">
            <span class="excel-merge-decision-kind">{shell.tr("dialog.excelOperation")}</span>
            <span class="excel-merge-decision-values">{operation.detail}</span>
            <div class="excel-merge-decision-actions"><button type="button" class:active={operationChoice(operation) === "base"} onclick={() => chooseOperation(operation, "base")}>{shell.tr("dialog.excelAuto")}</button><button type="button" class:active={operationChoice(operation) === "current"} onclick={() => chooseOperation(operation, "current")}>{shell.tr("dialog.mergeCurrent")}</button><button type="button" class:active={operationChoice(operation) === "incoming"} onclick={() => chooseOperation(operation, "incoming")}>{shell.tr("dialog.mergeIncoming")}</button><button type="button" class:active={operationChoice(operation) === "empty"} onclick={() => chooseOperation(operation, "empty")}>{shell.tr("dialog.excelEmpty")}</button></div>
          </div>
        {/each}
      </div>
    {/if}
  {:else}
    <div class="merge-stage merge-loading-state"><p>{shell.tr("chrome.noChanges")}</p></div>
  {/if}

  <footer class="merge-panel-foot excel-merge-footer">
    <button class="text-button merge-layout-toggle" type="button" aria-label={shell.tr("dialog.mergeSwitchLayout")} title={shell.tr("dialog.mergeSwitchLayout")} aria-pressed={columns} disabled={shell.mergeApplying} onclick={toggleLayout}><span class="merge-layout-icon" class:columns aria-hidden="true"><i></i><i></i><i></i></span></button>
    <span class="merge-edit-hint">{shell.tr("dialog.excelEditableHint")}</span>
    <button type="button" class="text-button" disabled={shell.mergeApplying} onclick={close}>{shell.tr("chrome.cancel")}</button>
    <button type="button" class="commit" disabled={!canApply} onclick={() => void apply()}>{shell.tr("dialog.mergeResolve")}</button>
  </footer>
</div>

{#snippet grid(grid: ExcelSheetGrid | null, side: "current" | "incoming" | "result", editable: boolean)}
  {@const totalRows = rowCount}
  {@const totalCols = colCount}
  {@const rows = visibleRows.filter((row) => row < totalRows)}
  {@const columns = visibleColumns}
  <div class="excel-canvas" style:width={`${GUTTER + totalCols * COL_W}px`} style:height={`${HEAD_H + totalRows * ROW_H}px`}>
    <div class="excel-head"><div class="excel-corner" style:width={`${GUTTER}px`} aria-hidden="true"></div>{#each columns as column (column)}<div class="excel-col-head" style:left={`${GUTTER + column * COL_W}px`} style:width={`${COL_W}px`}>{excelColumnName((grid?.startCol ?? 0) + column)}</div>{/each}</div>
    {#each rows as row (row)}
      <div class="excel-row" style:top={`${HEAD_H + row * ROW_H}px`} style:height={`${ROW_H}px`}>
        <div class="excel-gutter" style:width={`${GUTTER}px`}>{(grid?.startRow ?? 0) + row + 1}</div>
        {#each columns as column (column)}
          {@const value = cell(grid, row, column)}
          {@const key = `${activeSheet?.name ?? ""}:${row}:${column}`}
          {@const conflict = preview?.conflicts.find((item) => conflictKey(item) === key)}
          {#if editable}
            <div class="excel-cell excel-merge-result-cell" class:excel-merge-conflict={conflictKeys.has(key) && !edits[key]} class:excel-merge-resolved={conflictKeys.has(key) && !!edits[key]} style:left={`${GUTTER + column * COL_W}px`} style:width={`${COL_W}px`} title={conflict ? conflictTitle(conflict) : titleFor(value)} role="gridcell"><input value={value} disabled={shell.mergeApplying} aria-label={`${activeSheet?.name ?? ""}!${excelColumnName(column)}${row + 1}`} oninput={(event) => onResultInput(row, column, event)} /><div class="excel-merge-source-actions"><button type="button" title="BASE" disabled={shell.mergeApplying} onclick={() => chooseSource(row, column, "base")}>B</button><button type="button" title={shell.tr("dialog.mergeCurrent")} disabled={shell.mergeApplying} onclick={() => chooseSource(row, column, "current")}>C</button><button type="button" title={shell.tr("dialog.mergeIncoming")} disabled={shell.mergeApplying} onclick={() => chooseSource(row, column, "incoming")}>I</button><button type="button" title={shell.tr("dialog.excelEmpty")} disabled={shell.mergeApplying} onclick={() => chooseSource(row, column, "empty")}>∅</button></div></div>
          {:else}<div class={`excel-cell ${sourceClass(grid, row, column, side)}`} class:excel-merge-conflict={conflictKeys.has(key)} style:left={`${GUTTER + column * COL_W}px`} style:width={`${COL_W}px`} title={conflict ? conflictTitle(conflict) : titleFor(value)} role="gridcell">{value}</div>{/if}
        {/each}
      </div>
    {/each}
  </div>
{/snippet}
