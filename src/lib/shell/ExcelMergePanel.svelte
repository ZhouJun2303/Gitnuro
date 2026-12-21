<script lang="ts">
  import { getShell } from "./context";
  import { invoke } from "../perf";
  import { excelColumnName, type ExcelSheetGrid, type ExcelWorkbook } from "../excel";
  import "./ExcelDiff.css";
  import "./ExcelMergePanel.css";

  type ExcelMergeConflict = { sheet: string; row: number; col: number; base: string; current: string; incoming: string; kind?: string };
  type ExcelMergeEdit = { sheet: string; row: number; col: number; value: string; source?: string; displaySource?: string; operation?: string };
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
  let sourceEdits = $state<Record<string, string>>({});
  let selectedRows = $state<number[]>([]);
  let selectedCols = $state<number[]>([]);
  let rowAnchor = $state<number | null>(null);
  let colAnchor = $state<number | null>(null);
  let detailCell = $state<{ side: "current" | "incoming" | "result"; row: number; col: number } | null>(null);
  let originalResult = $state<ExcelWorkbook | null>(null);
  let loadedFile = "";
  let generation = 0;
  let scrollFrame = 0;

  function readColumnsLayout() {
    try { return localStorage.getItem(layoutKey) === "columns"; } catch { return false; }
  }

  const resultSheets = $derived((preview?.result?.sheets ?? []).filter((sheet) => !sheet.name.startsWith("#")));
  const mergeFiles = $derived(shell.conflictFiles);
  const currentFileAt = $derived(Math.max(0, mergeFiles.findIndex((entry) => entry.path === shell.mergeFile)));
  const activeSheet = $derived(resultSheets[sheetIndex] ?? null);
  const baseSheet = $derived(findSheet(preview?.base, activeSheet?.name));
  const currentSheet = $derived(findSheet(preview?.current, activeSheet?.name));
  const incomingSheet = $derived(findSheet(preview?.incoming, activeSheet?.name));
  const rowCount = $derived(activeSheet?.rows.length ?? 0);
  const colCount = $derived(activeSheet?.cols ?? 0);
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
  const unresolved = $derived((preview?.conflicts ?? []).filter((item) => !isConflictResolved(item)).length);
  const activeConflicts = $derived((preview?.conflicts ?? []).filter((item) => item.sheet === activeSheet?.name));
  const activeUnresolved = $derived(activeConflicts.filter((item) => !isConflictResolved(item)).length);
  const activeOperations = $derived((preview?.operations ?? []).filter((item) => item.sheet === activeSheet?.name));
  const canApply = $derived(!!preview?.result && !loading && unresolved === 0 && !shell.mergeApplying);

  function operationCoversConflict(conflict: ExcelMergeConflict) {
    for (const operation of preview?.operations ?? []) {
      if (!edits[`operation:${operation.id}`] || operation.sheet !== conflict.sheet) continue;
      if (operation.kind.startsWith("row") && operation.row === conflict.row) return true;
      if (operation.kind.startsWith("column") && operation.col === conflict.col) return true;
      if (operation.kind.startsWith("sheet") && conflict.kind === "sheet") return true;
    }
    return false;
  }

  function isConflictResolved(conflict: ExcelMergeConflict) {
    return !!edits[conflictKey(conflict)] || operationCoversConflict(conflict);
  }

  function sheetUnresolved(name: string) {
    let count = 0;
    for (const conflict of preview?.conflicts ?? []) {
      if (conflict.sheet === name && !isConflictResolved(conflict)) count += 1;
    }
    return count;
  }

  function findSheet(book: ExcelWorkbook | null | undefined, name: string | undefined) {
    return name ? book?.sheets.find((sheet) => sheet.name === name) ?? null : null;
  }

  function conflictKey(item: Pick<ExcelMergeConflict, "sheet" | "row" | "col">) {
    return `${item.sheet}:${item.row}:${item.col}`;
  }

  function sourceEditKey(side: "current" | "incoming", sheet: string, row: number, col: number) {
    return `${side}:${sheet}:${row}:${col}`;
  }

  function cell(sheet: ExcelSheetGrid | null | undefined, row: number, col: number) {
    return sheet?.rows[row]?.[col] ?? "";
  }

  function sourceValue(sheet: ExcelSheetGrid | null | undefined, side: "current" | "incoming", row: number, col: number) {
    if (!sheet) return "";
    const key = sourceEditKey(side, sheet.name, row, col);
    return sourceEdits[key] ?? cell(sheet, row, col);
  }

  function cloneWorkbook(book: ExcelWorkbook | null): ExcelWorkbook | null {
    return book ? { ...book, sheets: book.sheets.map((sheet) => ({ ...sheet, rows: sheet.rows.map((row) => row.slice()) })) } : null;
  }

  function rebuildResult() {
    if (!preview || !originalResult) return;
    const result = cloneWorkbook(originalResult);
    if (!result) return;
    for (const edit of Object.values(edits)) {
      if (edit.operation) continue;
      setLocalCell(result, edit.sheet, edit.row, edit.col, edit.value);
    }
    for (const edit of Object.values(edits)) {
      if (edit.operation) applyLocalOperation(result, edit);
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

  type SheetLookup = {
    header: number;
    rowByKey: Map<string, number>;
    rowKeyByIndex: string[];
    columnByKey: Map<string, number>;
    columnKeyByIndex: string[];
  };

  const sheetLookups = new WeakMap<object, SheetLookup>();

  function sheetLookup(sheet: ExcelSheetGrid): SheetLookup {
    const cached = sheetLookups.get(sheet);
    if (cached) return cached;
    const header = Math.max(0, headerRow(sheet));
    const rowByKey = new Map<string, number>();
    const rowKeyByIndex: string[] = [];
    const occurrences = new Map<string, number>();
    for (let row = header + 1; row < sheet.rows.length; row += 1) {
      const raw = normalizedHeader(sheet.rows[row]?.[0] ?? "");
      const occurrence = (occurrences.get(raw) ?? 0) + 1;
      occurrences.set(raw, occurrence);
      const key = raw ? `${raw}#${occurrence}` : `@row:${row - header - 1}`;
      rowByKey.set(key, row);
      rowKeyByIndex[row] = key;
    }
    const columnByKey = new Map<string, number>();
    const columnKeyByIndex: string[] = [];
    const headerValues = sheet.rows[header] ?? [];
    for (let col = 0; col < Math.max(sheet.cols, headerValues.length); col += 1) {
      const raw = normalizedHeader(headerValues[col] ?? "");
      const key = raw || `@col:${col}`;
      if (!columnByKey.has(key)) columnByKey.set(key, col);
      columnKeyByIndex[col] = key;
    }
    const lookup = { header, rowByKey, rowKeyByIndex, columnByKey, columnKeyByIndex };
    sheetLookups.set(sheet, lookup);
    return lookup;
  }

  function backendSourceForDisplay(source: "base" | "current" | "incoming") {
    if (source === "base" || preview?.baseSide !== "theirs") return source;
    return source === "current" ? "incoming" : "current";
  }

  function displayedSourceSheet(source: "current" | "incoming") {
    return source === "current" ? currentSheet : incomingSheet;
  }

  function sourceValueAtOutput(source: "base" | "current" | "incoming", row: number, col: number) {
    const sourceSheet = source === "base" ? baseSheet : displayedSourceSheet(source);
    if (!sourceSheet) return "";
    const mapped = sourceToOutputCell(source, row, col);
    return source === "base" ? cell(sourceSheet, mapped.row, mapped.col) : sourceValue(sourceSheet, source, mapped.row, mapped.col);
  }

  function sourceToOutputCell(source: "base" | "current" | "incoming", row: number, col: number) {
    const sourceSheet = source === "base" ? baseSheet : displayedSourceSheet(source);
    const outputSheet = activeSheet;
    if (!sourceSheet || !outputSheet) return { row: -1, col: -1 };
    const sourceLookup = sheetLookup(sourceSheet);
    const outputLookup = sheetLookup(outputSheet);
    let sourceRow = -1;
    if (row <= outputLookup.header) {
      sourceRow = row <= sourceLookup.header && row < sourceSheet.rows.length ? row : -1;
    } else {
      const rowKey = outputLookup.rowKeyByIndex[row];
      sourceRow = rowKey ? sourceLookup.rowByKey.get(rowKey) ?? -1 : -1;
    }
    const outputColumnKey = outputLookup.columnKeyByIndex[col] ?? `@col:${col}`;
    const sourceCol = sourceLookup.columnByKey.get(outputColumnKey) ?? -1;
    return { row: sourceRow, col: sourceCol };
  }

  function sourceSheetFor(operation: ExcelMergeOperation, source: string) {
    const book = source === "base" ? preview?.base : source === "current" ? preview?.current : source === "incoming" ? preview?.incoming : null;
    return book?.sheets.find((sheet) => sheet.name === operation.sheet) ?? null;
  }

  function rowLookupKeyAt(sheet: ExcelSheetGrid, row: number, header: number) {
    const raw = normalizedHeader(sheet.rows[row]?.[0] ?? "");
    if (!raw) return `@row:${row - header - 1}`;
    let occurrence = 0;
    for (let index = header + 1; index <= row; index += 1) {
      if (normalizedHeader(sheet.rows[index]?.[0] ?? "") === raw) occurrence += 1;
    }
    return `${raw}#${occurrence}`;
  }

  function findRowByLookupKey(sheet: ExcelSheetGrid, header: number, key: string) {
    for (let row = header + 1; row < sheet.rows.length; row += 1) {
      if (rowLookupKeyAt(sheet, row, header) === key) return row;
    }
    return -1;
  }

  function findRowByOperationKey(sheet: ExcelSheetGrid, key: string) {
    const header = Math.max(0, headerRow(sheet));
    if (key.startsWith("@row:")) {
      const row = header + 1 + (Number(key.slice(5)) || 0);
      return row < sheet.rows.length ? row : -1;
    }
    const split = key.lastIndexOf("#");
    const rowId = split >= 0 ? key.slice(0, split) : key;
    const occurrence = Math.max(1, Number(split >= 0 ? key.slice(split + 1) : "1") || 1);
    const target = normalizedHeader(rowId);
    let seen = 0;
    for (let index = header + 1; index < sheet.rows.length; index += 1) {
      if (normalizedHeader(sheet.rows[index]?.[0] ?? "") !== target) continue;
      seen += 1;
      if (seen === occurrence) return index;
    }
    return -1;
  }

  function applyLocalOperation(book: ExcelWorkbook, edit: ExcelMergeEdit) {
    const operation = preview?.operations.find((item) => item.id === edit.operation);
    if (!operation) return;
    const source = sourceSheetFor(operation, displaySource(edit));
    if (operation.kind.startsWith("sheet")) {
      const index = book.sheets.findIndex((sheet) => sheet.name === operation.sheet);
      if (index >= 0) book.sheets.splice(index, 1);
      if (source) book.sheets.splice(Math.max(0, index), 0, { ...source, rows: source.rows.map((row) => row.slice()) });
      return;
    }
    const resultSheet = book.sheets.find((sheet) => sheet.name === operation.sheet);
    if (!resultSheet) return;
    const resultHeader = Math.max(0, headerRow(resultSheet));
    if (operation.kind.startsWith("column")) {
      const headerValues = resultSheet.rows[resultHeader] ?? [];
      let targetCol = operation.key ? headerValues.findIndex((value) => normalizedHeader(value) === normalizedHeader(operation.key ?? "")) : -1;
      if (targetCol < 0 && operation.col != null && operation.col < resultSheet.cols) targetCol = operation.col;
      if (targetCol < 0) return;
      const sourceHeader = source ? Math.max(0, headerRow(source)) : 0;
      const sourceCol = source && operation.key ? (source.rows[sourceHeader] ?? []).findIndex((value) => normalizedHeader(value) === normalizedHeader(operation.key ?? "")) : -1;
      if (!source || sourceCol < 0) {
        // Keep row/column coordinates stable while still showing that the column was cleared.
        for (let row = resultHeader + 1; row < resultSheet.rows.length; row += 1) {
          if (targetCol < (resultSheet.rows[row]?.length ?? 0)) setLocalCell(book, resultSheet.name, row, targetCol, "");
        }
        return;
      }
      const values: string[] = [];
      for (let row = 0; row < resultSheet.rows.length; row += 1) {
        let sourceRow = -1;
        if (row <= resultHeader) {
          sourceRow = row <= sourceHeader && row < source.rows.length ? row : -1;
        } else {
          const key = rowLookupKeyAt(resultSheet, row, resultHeader);
          sourceRow = findRowByLookupKey(source, sourceHeader, key);
        }
        values.push(sourceRow >= 0 ? source.rows[sourceRow]?.[sourceCol] ?? "" : "");
      }
      for (let row = 0; row < resultSheet.rows.length; row += 1) setLocalCell(book, resultSheet.name, row, targetCol, values[row]);
      return;
    }
    if (operation.kind.startsWith("row")) {
      let targetRow = operation.key ? findRowByOperationKey(resultSheet, operation.key) : -1;
      if (targetRow < 0 && operation.row != null && operation.row > resultHeader && operation.row < resultSheet.rows.length) targetRow = operation.row;
      if (targetRow < 0) return;
      const sourceHeader = source ? Math.max(0, headerRow(source)) : 0;
      let sourceRow = source && operation.key ? findRowByOperationKey(source, operation.key) : -1;
      if (source && sourceRow < 0 && operation.row != null && operation.row > sourceHeader && operation.row < source.rows.length) sourceRow = operation.row;
      if (!source || sourceRow < 0) {
        // Preserve the key cell so row selection, operations, and conflict addresses stay aligned.
        const rowCells = resultSheet.rows[targetRow] ?? [];
        for (let col = 1; col < Math.max(resultSheet.cols, rowCells.length); col += 1) setLocalCell(book, resultSheet.name, targetRow, col, "");
        return;
      }
      const resultHeaderValues = resultSheet.rows[resultHeader] ?? [];
      const sourceHeaderValues = source.rows[sourceHeader] ?? [];
      const values: string[] = [];
      for (let col = 0; col < resultSheet.cols; col += 1) {
        const headerKey = normalizedHeader(resultHeaderValues[col] ?? "");
        let sourceCol = -1;
        if (headerKey) sourceCol = sourceHeaderValues.findIndex((value) => normalizedHeader(value) === headerKey);
        else if (col < sourceHeaderValues.length) sourceCol = col;
        values.push(sourceCol >= 0 ? source.rows[sourceRow]?.[sourceCol] ?? "" : "");
      }
      for (let col = 0; col < values.length; col += 1) setLocalCell(book, resultSheet.name, targetRow, col, values[col]);
    }
  }

  function setEdit(row: number, col: number, value: string, source?: string, displaySource?: string) {
    const sheet = activeSheet?.name;
    if (!sheet) return;
    edits = { ...edits, [conflictKey({ sheet, row, col })]: { sheet, row, col, value, source, displaySource } };
    rebuildResult();
  }

  function onSourceInput(side: "current" | "incoming", row: number, col: number, event: Event) {
    const target = event.currentTarget as HTMLInputElement;
    const sheet = displayedSourceSheet(side);
    const outputSheet = activeSheet;
    if (!sheet || !outputSheet) return;
    const mapped = sourceToOutputCell(side, row, col);
    sourceEdits = { ...sourceEdits, [sourceEditKey(side, sheet.name, mapped.row, mapped.col)]: target.value };
    edits = {
      ...edits,
      [conflictKey({ sheet: outputSheet.name, row, col })]: {
        sheet: outputSheet.name,
        row,
        col,
        value: target.value,
        source: backendSourceForDisplay(side),
        displaySource: side,
      },
    };
    detailCell = { side, row, col };
    rebuildResult();
  }

  function chooseValue(source: "base" | "current" | "incoming" | "empty", row: number, col: number) {
    if (source === "empty") return "";
    return sourceValueAtOutput(source, row, col);
  }

  function selectedRowsForBatch() {
    return selectedRows.length ? selectedRows : Array.from({ length: rowCount }, (_, index) => index);
  }

  function selectedColsForBatch() {
    return selectedCols.length ? selectedCols : Array.from({ length: colCount }, (_, index) => index);
  }

  function applySourceToSelection(source: "base" | "current" | "incoming" | "empty") {
    const sheet = activeSheet?.name;
    if (!sheet || (!selectedRows.length && !selectedCols.length)) return;
    const next = { ...edits };
    for (const row of selectedRowsForBatch()) {
      for (const col of selectedColsForBatch()) {
        next[conflictKey({ sheet, row, col })] = {
          sheet,
          row,
          col,
          value: chooseValue(source, row, col),
          source: source === "empty" ? "empty" : backendSourceForDisplay(source),
          displaySource: source,
        };
      }
    }
    edits = next;
    rebuildResult();
  }

  function selectRange(anchor: number | null, value: number, count: number) {
    if (anchor == null) return [value];
    const start = Math.max(0, Math.min(anchor, value));
    const end = Math.min(count - 1, Math.max(anchor, value));
    return Array.from({ length: Math.max(0, end - start + 1) }, (_, index) => start + index);
  }

  function toggleRowSelection(row: number, event: MouseEvent) {
    if (event.shiftKey) {
      selectedRows = selectRange(rowAnchor, row, rowCount);
    } else if (event.ctrlKey || event.metaKey) {
      selectedRows = selectedRows.includes(row) ? selectedRows.filter((item) => item !== row) : [...selectedRows, row].sort((a, b) => a - b);
    } else {
      selectedRows = [row];
    }
    rowAnchor = row;
  }

  function toggleColumnSelection(col: number, event: MouseEvent) {
    if (event.shiftKey) {
      selectedCols = selectRange(colAnchor, col, colCount);
    } else if (event.ctrlKey || event.metaKey) {
      selectedCols = selectedCols.includes(col) ? selectedCols.filter((item) => item !== col) : [...selectedCols, col].sort((a, b) => a - b);
    } else {
      selectedCols = [col];
    }
    colAnchor = col;
  }

  function clearSelection() {
    selectedRows = [];
    selectedCols = [];
    rowAnchor = null;
    colAnchor = null;
  }

  function isRowSelected(row: number) {
    return selectedRows.includes(row);
  }

  function isColumnSelected(col: number) {
    return selectedCols.includes(col);
  }

  function openDetails(side: "current" | "incoming" | "result", row: number, col: number) {
    detailCell = { side, row, col };
  }

  function detailValue(side: "current" | "incoming" | "result", row: number, col: number) {
    if (side === "result") return cell(activeSheet, row, col);
    return sourceValueAtOutput(side, row, col);
  }

  function detailReference(row: number, col: number) {
    return `${activeSheet?.name ?? ""}!${excelColumnName(col)}${row + 1}`;
  }

  function chooseSource(row: number, col: number, source: "base" | "current" | "incoming" | "empty") {
    const structural = preview?.conflicts.find((conflict) => conflict.sheet === activeSheet?.name && conflict.row === row && conflict.col === col && (conflict.current.includes("Sheet") || conflict.incoming.includes("Sheet")));
    if (structural) {
      const deleteSheet = source === "empty" || source === "current" && structural.current.includes("删除 Sheet") || source === "incoming" && structural.incoming.includes("删除 Sheet");
      setEdit(row, col, deleteSheet ? "__DELETE_SHEET__" : "__KEEP_SHEET__", source, source);
      return;
    }
    setEdit(row, col, chooseValue(source, row, col), source === "empty" ? "empty" : source === "base" ? "base" : backendSourceForDisplay(source), source);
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
      edits = { ...edits, [key]: { sheet: operation.sheet, row: operation.row ?? 0, col: operation.col ?? 0, value: "", source: backendSource, displaySource: source, operation: operation.id } };
    }
    rebuildResult();
  }

  function displaySource(edit: ExcelMergeEdit | undefined) {
    if (!edit) return "";
    if (edit.displaySource) return edit.displaySource;
    if (edit.source === "base" || edit.source === "empty") return edit.source;
    if (edit.source === "current" || edit.source === "incoming") {
      return preview?.baseSide === "theirs" ? edit.source === "current" ? "incoming" : "current" : edit.source;
    }
    return "";
  }

  function resultSourceClass(row: number, col: number) {
    const edit = edits[`${activeSheet?.name ?? ""}:${row}:${col}`];
    const source = displaySource(edit);
    if (source === "current") return "excel-merge-result-from-current";
    if (source === "incoming") return "excel-merge-result-from-incoming";
    if (source === "base") return "excel-merge-result-from-base";
    if (source === "empty") return "excel-merge-result-empty";
    if (edit) return "excel-merge-result-manual";
    return "";
  }

  function operationChoice(operation: ExcelMergeOperation) {
    return displaySource(edits[`operation:${operation.id}`]) || "base";
  }

  function acceptAllResults() {
    if (!preview?.result) return;
    const next = { ...edits };
    for (const conflict of preview.conflicts) {
      if (isConflictResolved(conflict)) continue;
      const sheet = preview.result.sheets.find((item) => item.name === conflict.sheet);
      const isSheetMarker = conflict.kind === "sheet" && (conflict.current.includes("Sheet") || conflict.incoming.includes("Sheet"));
      const value = isSheetMarker ? "__KEEP_SHEET__" : cell(sheet, conflict.row, conflict.col);
      next[conflictKey(conflict)] = { sheet: conflict.sheet, row: conflict.row, col: conflict.col, value, displaySource: "result" };
    }
    edits = next;
    rebuildResult();
  }

  function conflictType(conflict: ExcelMergeConflict) {
    if (conflict.kind === "sheet") return shell.tr("dialog.excelConflictSheet");
    if (conflict.kind === "row") return shell.tr("dialog.excelConflictRow");
    if (conflict.kind === "column") return shell.tr("dialog.excelConflictColumn");
    return shell.tr("dialog.excelConflictCell");
  }

  function conflictTitle(conflict: ExcelMergeConflict) {
    return `${conflictType(conflict)}\nBASE: ${conflict.base}\n${shell.tr("dialog.mergeCurrent")}: ${conflict.current}\n${shell.tr("dialog.mergeIncoming")}: ${conflict.incoming}`;
  }

  function conflictSummary() {
    const counts = new Map<string, number>();
    for (const conflict of activeConflicts) counts.set(conflictType(conflict), (counts.get(conflictType(conflict)) ?? 0) + 1);
    return Array.from(counts, ([kind, count]) => `${count} ${kind}`).join(" · ");
  }

  function sourceClass(sheet: ExcelSheetGrid | null, row: number, col: number, side: "current" | "incoming" | "result") {
    const key = `${activeSheet?.name ?? ""}:${row}:${col}`;
    if (conflictKeys.has(key)) return side === "current" ? "excel-merge-conflict-current" : side === "incoming" ? "excel-merge-conflict-incoming" : "excel-merge-conflict-result";
    const value = side === "result" || !sheet ? cell(sheet, row, col) : sourceValueAtOutput(side, row, col);
    const base = sourceValueAtOutput("base", row, col);
    if (value === base) return "";
    if (!base && value) return "added";
    if (base && !value) return "removed";
    return "modified";
  }

  function rowMarker(row: number) {
    const operation = activeOperations.find((item) => item.kind.startsWith("row") && item.key && activeSheet?.rows[row]?.[0]
      && normalizedHeader(item.key.split("#")[0]) === normalizedHeader(activeSheet.rows[row][0]));
    if (!operation) return "";
    return operation.kind.startsWith("rowAdded") ? "added" : operation.kind === "rowDeleted" ? "removed" : "structural";
  }

  function columnMarker(col: number) {
    const header = activeSheet?.rows[Math.max(0, headerRow(activeSheet))]?.[col] ?? "";
    const operation = activeOperations.find((item) => item.kind.startsWith("column") && item.key && normalizedHeader(item.key) === normalizedHeader(header));
    if (!operation) return "";
    return operation.kind.startsWith("columnAdded") ? "added" : operation.kind === "columnDeleted" ? "removed" : "structural";
  }

  function rowTitle(row: number) {
    const marker = rowMarker(row);
    return marker === "added" ? "新增行" : marker === "removed" ? "删除行" : marker === "structural" ? "结构变更" : "选择整行";
  }

  function columnTitle(col: number) {
    const marker = columnMarker(col);
    return marker === "added" ? "新增列" : marker === "removed" ? "删除列" : marker === "structural" ? "结构变更" : "选择整列";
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
      sourceEdits = {};
      clearSelection();
      detailCell = null;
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
    shell.guardMerge(() => {
      baseline = value;
      void loadPreview();
    });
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

  function selectSheet(index: number) {
    sheetIndex = index;
    scrollTop = 0;
    scrollLeft = 0;
    clearSelection();
    detailCell = null;
    for (const pane of [currentPane, incomingPane, resultPane]) {
      if (pane) {
        pane.scrollTop = 0;
        pane.scrollLeft = 0;
      }
    }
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
      sourceEdits = {};
      clearSelection();
      detailCell = null;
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
      <button class="pane-chip" type="button" disabled={loading || shell.mergeApplying} onclick={() => shell.guardMerge(() => void loadPreview())}>{loading ? shell.tr("chrome.reading") : shell.tr("dialog.excelPreview")}</button>
      <button class="pane-chip" type="button" disabled={!preview?.result || loading || shell.mergeApplying || unresolved === 0} onclick={acceptAllResults}>{shell.tr("dialog.excelAcceptAll")}</button>
      <button class="pane-chip" type="button" disabled={!detailCell} onclick={() => { if (detailCell) openDetails(detailCell.side, detailCell.row, detailCell.col); }}>{shell.tr("dialog.excelViewFull")}</button>
      {#if selectedRows.length || selectedCols.length}
        <div class="excel-merge-selection-tools" role="group" aria-label={shell.tr("dialog.excelSelection") }>
          <span>{selectedRows.length ? `${selectedRows.length} ${shell.tr("dialog.excelRows")}` : ""}{selectedRows.length && selectedCols.length ? " × " : ""}{selectedCols.length ? `${selectedCols.length} ${shell.tr("dialog.excelColumns")}` : ""}</span>
          <button type="button" onclick={() => applySourceToSelection("base")}>BASE</button>
          <button type="button" onclick={() => applySourceToSelection("current")}>{shell.tr("dialog.mergeCurrent")}</button>
          <button type="button" onclick={() => applySourceToSelection("incoming")}>{shell.tr("dialog.mergeIncoming")}</button>
          <button type="button" onclick={() => applySourceToSelection("empty")}>{shell.tr("dialog.excelEmpty")}</button>
          <button type="button" class="clear" onclick={clearSelection}>×</button>
        </div>
      {/if}
      {#if preview}<span class="excel-merge-type-summary">{activeConflicts.length > 0 ? conflictSummary() : shell.tr("dialog.excelAutoMerge")}</span>{/if}
    </div>
  </div>

  {#if error}<p class="merge-error" role="alert">{error}</p>{/if}
  {#if loading && !preview}
    <div class="merge-stage merge-loading-state" role="status"><p>{shell.tr("chrome.reading")}</p></div>
  {:else if preview?.result}
    <div class="merge-top excel-merge-top" class:columns style:--merge-split="1fr" style:--merge-rest="1fr">
      <div class="merge-column incoming excel-merge-source-section">
        {#if incomingSheet}<div class="excel-pane excel-merge-source-grid" role="grid" tabindex="-1" bind:this={incomingPane} bind:clientHeight={paneHeight} bind:clientWidth={paneWidth} onscroll={onPaneScroll}>{@render grid(incomingSheet, "incoming", true)}</div>{:else}<p class="excel-missing">{shell.tr("chrome.excelMissingSheet")}</p>{/if}
      </div>
      <div class="merge-column current excel-merge-source-section">
        {#if currentSheet}<div class="excel-pane excel-merge-source-grid" role="grid" tabindex="-1" bind:this={currentPane} onscroll={onPaneScroll}>{@render grid(currentSheet, "current", true)}</div>{:else}<p class="excel-missing">{shell.tr("chrome.excelMissingSheet")}</p>{/if}
      </div>
      {#if !columns}<div class="merge-divider" aria-hidden="true"></div>{/if}
      <div class="merge-result-pane excel-merge-result-section">
        <div class="merge-result-head"><span>{shell.tr("dialog.result")}</span><strong>{activeSheet?.name ?? ""}</strong><span class:excel-merge-result-status={activeUnresolved === 0}>{activeUnresolved > 0 ? `${activeUnresolved} ${shell.tr("dialog.excelUnresolved")}` : unresolved > 0 ? shell.tr("dialog.excelSheetResolved") : shell.tr("dialog.editingAllowed")}</span></div>
        <div class="excel-tabs" role="tablist" aria-label={shell.tr("dialog.excelSheets")}>
          {#each resultSheets as sheet, index (sheet.name)}
            <button type="button" role="tab" aria-selected={index === sheetIndex} class="excel-tab" class:active={index === sheetIndex} onclick={() => selectSheet(index)}>{sheet.name}{#if sheetUnresolved(sheet.name) > 0}<span class="excel-merge-tab-badge">{sheetUnresolved(sheet.name)}</span>{/if}</button>
          {/each}
        </div>
        <div class="excel-pane excel-merge-result-grid" role="grid" tabindex="-1" bind:this={resultPane} onscroll={onPaneScroll}>{@render grid(activeSheet, "result", true)}</div>
      </div>
    </div>
    {#if activeConflicts.length > 0 || activeOperations.length > 0}
      <div class="excel-merge-decisions" aria-label={shell.tr("dialog.excelConflictType")}>
        {#each activeConflicts as conflict (conflictKey(conflict))}
          <div class="excel-merge-decision conflict" class:resolved={isConflictResolved(conflict)}>
            <span class="excel-merge-decision-kind">{conflictType(conflict)}</span>
            <span class="excel-merge-decision-ref">{excelColumnName(conflict.col)}{conflict.row + 1}</span>
            <span class="excel-merge-decision-values">BASE「{titleFor(conflict.base)}」 · {shell.tr("dialog.mergeCurrent")}「{titleFor(conflict.current)}」 · {shell.tr("dialog.mergeIncoming")}「{titleFor(conflict.incoming)}」</span>
            <div class="excel-merge-decision-actions"><button type="button" class:active={displaySource(edits[conflictKey(conflict)]) === "base"} onclick={() => chooseSource(conflict.row, conflict.col, "base")}>BASE</button><button type="button" class:active={displaySource(edits[conflictKey(conflict)]) === "current"} onclick={() => chooseSource(conflict.row, conflict.col, "current")}>{shell.tr("dialog.mergeCurrent")}</button><button type="button" class:active={displaySource(edits[conflictKey(conflict)]) === "incoming"} onclick={() => chooseSource(conflict.row, conflict.col, "incoming")}>{shell.tr("dialog.mergeIncoming")}</button><button type="button" class:active={displaySource(edits[conflictKey(conflict)]) === "empty"} onclick={() => chooseSource(conflict.row, conflict.col, "empty")}>{shell.tr("dialog.excelEmpty")}</button></div>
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
    {#if detailCell}
      <div class="excel-merge-details" role="dialog" aria-label={shell.tr("dialog.excelViewFull")}>
        <header>
          <span>{shell.tr("dialog.excelViewFull")} · {detailReference(detailCell.row, detailCell.col)}</span>
          <button type="button" aria-label={shell.tr("chrome.close")} onclick={() => (detailCell = null)}>×</button>
        </header>
        <div class="excel-merge-details-actions">
          <span>{shell.tr("dialog.result")}</span>
          <button type="button" onclick={() => detailCell && chooseSource(detailCell.row, detailCell.col, "base")}>BASE</button>
          <button type="button" onclick={() => detailCell && chooseSource(detailCell.row, detailCell.col, "current")}>{shell.tr("dialog.mergeCurrent")}</button>
          <button type="button" onclick={() => detailCell && chooseSource(detailCell.row, detailCell.col, "incoming")}>{shell.tr("dialog.mergeIncoming")}</button>
          <button type="button" onclick={() => detailCell && chooseSource(detailCell.row, detailCell.col, "empty")}>{shell.tr("dialog.excelEmpty")}</button>
        </div>
        <div class="excel-merge-details-grid">
          <div><strong>BASE</strong><pre>{sourceValueAtOutput("base", detailCell.row, detailCell.col) || "—"}</pre></div>
          <div><strong>{shell.tr("dialog.mergeCurrent")}</strong><pre>{detailValue("current", detailCell.row, detailCell.col) || "—"}</pre></div>
          <div><strong>{shell.tr("dialog.mergeIncoming")}</strong><pre>{detailValue("incoming", detailCell.row, detailCell.col) || "—"}</pre></div>
          <div><strong>{shell.tr("dialog.result")}</strong><pre>{detailValue("result", detailCell.row, detailCell.col) || "—"}</pre></div>
        </div>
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
  {@const headerGrid = side === "result" ? grid : activeSheet}
  <div class="excel-canvas" style:width={`${GUTTER + totalCols * COL_W}px`} style:height={`${HEAD_H + totalRows * ROW_H}px`}>
    <div class="excel-head"><div class="excel-corner" style:width={`${GUTTER}px`} aria-hidden="true"></div>{#each columns as column (column)}<button class="excel-col-head" class:selected={isColumnSelected(column)} class:added={columnMarker(column) === "added"} class:removed={columnMarker(column) === "removed"} style:left={`${GUTTER + column * COL_W}px`} style:width={`${COL_W}px`} title={columnTitle(column)} onclick={(event) => toggleColumnSelection(column, event)}>{excelColumnName((headerGrid?.startCol ?? 0) + column)}</button>{/each}</div>
    {#each rows as row (row)}
      {@const marker = rowMarker(row)}
      <div class="excel-row" class:excel-merge-row-added={marker === "added"} class:excel-merge-row-removed={marker === "removed"} class:excel-merge-row-selected={isRowSelected(row)} style:top={`${HEAD_H + row * ROW_H}px`} style:height={`${ROW_H}px`}>
        <button class="excel-gutter" class:selected={isRowSelected(row)} class:added={marker === "added"} class:removed={marker === "removed"} style:width={`${GUTTER}px`} title={rowTitle(row)} onclick={(event) => toggleRowSelection(row, event)}>{marker === "added" ? "＋" : marker === "removed" ? "−" : (headerGrid?.startRow ?? 0) + row + 1}</button>
        {#each columns as column (column)}
          {@const value = side === "result" ? cell(grid, row, column) : sourceValueAtOutput(side, row, column)}
          {@const key = `${activeSheet?.name ?? ""}:${row}:${column}`}
          {@const conflict = preview?.conflicts.find((item) => conflictKey(item) === key)}
          {#if editable}
            <div class={`excel-cell ${side === "result" ? "excel-merge-result-cell" : "excel-merge-source-cell"} ${side === "result" ? resultSourceClass(row, column) : sourceClass(grid, row, column, side)}`} class:excel-merge-conflict={side === "result" ? !!conflict && !isConflictResolved(conflict) : conflictKeys.has(key)} class:excel-merge-resolved={side === "result" && !!conflict && isConflictResolved(conflict)} class:excel-merge-selected={detailCell?.side === side && detailCell.row === row && detailCell.col === column} style:left={`${GUTTER + column * COL_W}px`} style:width={`${COL_W}px`} title={conflict ? conflictTitle(conflict) : titleFor(value)} role="gridcell" tabindex="-1" onclick={() => openDetails(side, row, column)} onkeydown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); openDetails(side, row, column); } }}>
              <input value={value} disabled={shell.mergeApplying} aria-label={`${activeSheet?.name ?? ""}!${excelColumnName(column)}${row + 1}`} oninput={(event) => side === "result" ? onResultInput(row, column, event) : onSourceInput(side, row, column, event)} />
            </div>
          {:else}<div class={`excel-cell ${sourceClass(grid, row, column, side)}`} class:excel-merge-conflict={conflictKeys.has(key)} style:left={`${GUTTER + column * COL_W}px`} style:width={`${COL_W}px`} title={conflict ? conflictTitle(conflict) : titleFor(value)} role="gridcell" tabindex="-1" onclick={() => openDetails(side, row, column)} onkeydown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); openDetails(side, row, column); } }}>{value}</div>{/if}
        {/each}
      </div>
    {/each}
  </div>
{/snippet}
