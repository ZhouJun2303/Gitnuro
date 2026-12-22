<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { getShell } from "./context";
  import { invoke } from "../perf";
  import { excelColumnName, type ExcelSheetGrid, type ExcelWorkbook } from "../excel";
  import "./ExcelDiff.css";
  import "./ExcelMergePanel.css";

  type Source = "base" | "current" | "incoming";
  type Choice = Source | "empty" | "merged";
  type DecisionTab = "conflicts" | "columns";
  type Pane = "current" | "incoming" | "result";
  type FocusVersion = Choice | "result";
  type Axis = [number | null, number | null, number | null];
  const sideIndex = { base: 0, current: 1, incoming: 2 } as const;
  const sides: Source[] = ["current", "incoming"];
  const choices: Choice[] = ["base", "current", "incoming", "empty", "merged"];
  type ExcelMergeConflict = { sheet: string; row: number; col: number; base: string; current: string; incoming: string; kind?: string };
  type ExcelMergeEdit = { sheet: string; row: number; col: number; value: string; source?: Choice; operation?: string };
  type ExcelMergeOperation = { id: string; kind: string; sheet: string; detail: string; row?: number; col?: number; key?: string; required: boolean };
  type ExcelMergePreview = {
    mappings: Record<string, { rows: Axis[]; cols: Axis[] }>;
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
  const FOCUS_CONTEXT_ROWS = 6;
  const FOCUS_CONTEXT_COLUMNS = 4;
  const FOCUS_CELL_THRESHOLD = 50_000;
  let baseline = $state<"ours" | "theirs">("ours");
  let columns = $state(readColumnsLayout());
  let preview = $state.raw<ExcelMergePreview | null>(null);
  let loading = $state(false);
  let error = $state("");
  let sheetIndex = $state(0);
  let scrollTop = $state(0);
  let scrollLeft = $state(0);
  let paneHeight = $state(520);
  let paneWidth = $state(640);
  let resultWidth = $state(640);
  let resultHeight = $state(520);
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
  let hoverFocus = $state<{ pane: Pane; version: FocusVersion; row: number; col: number } | null>(null);
  let operationEdits = $state<Record<string, ExcelMergeEdit & { source: Source | "empty" }>>({});
  let decisionTab = $state<DecisionTab>("conflicts");
  let decisionPane = $state<HTMLDivElement>();
  let panel = $state<HTMLDivElement | null>(null);
  let loadedFile = "";
  let generation = 0;
  let scrollFrame = 0;

  onDestroy(() => {
    generation++;
    if (scrollFrame) cancelAnimationFrame(scrollFrame);
  });

  onMount(() => {
    panel?.addEventListener("wheel", onFileNavWheel, { capture: true, passive: false });
    return () => panel?.removeEventListener("wheel", onFileNavWheel, true);
  });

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
  const mapping = $derived(activeSheet && preview?.mappings[activeSheet.name]);
  const activeOperations = $derived((preview?.operations ?? []).filter((op) => op.sheet === activeSheet?.name));
  const rowOps = $derived(new Map(activeOperations.filter((op) => op.row != null).map((op) => [op.row!, op])));
  const colOps = $derived(new Map(activeOperations.filter((op) => op.col != null).map((op) => [op.col!, op])));
  const hidden = $derived.by(() => {
    const rows = new Set<number>();
    const cols = new Set<number>();
    let sheet = false;
    for (const op of activeOperations) {
      if (!isDeleted(op)) continue;
      if (op.row != null) rows.add(op.row);
      else if (op.col != null) cols.add(op.col);
      else sheet = true;
    }
    return { rows, cols, sheet };
  });
  const conflictIndex = $derived(new Map((preview?.conflicts ?? []).map((c) => [conflictKey(c), c])));
  const activeConflicts = $derived((preview?.conflicts ?? []).filter((c) => c.sheet === activeSheet?.name && !hidden.rows.has(c.row) && !hidden.cols.has(c.col)));
  // Grid positions can change. Selections, edits and decisions always use the
  // immutable union indices from the preview, including after a key is edited.
  const rowIds = $derived((mapping?.rows ?? []).flatMap((_, i) => hidden.rows.has(i) ? [] : [i]));
  const colIds = $derived((mapping?.cols ?? []).flatMap((_, i) => hidden.cols.has(i) ? [] : [i]));
  const fullRowCount = $derived(rowIds.length);
  const fullColCount = $derived(colIds.length);
  const compactGrid = $derived(
    shell.settings.excelMergeFocusMode
      && (fullRowCount * fullColCount >= FOCUS_CELL_THRESHOLD || fullRowCount >= 2_000 || fullColCount >= 250),
  );
  const displayColIds = $derived.by(() => {
    if (!compactGrid) return colIds;
    const keep = new Set<number>(colIds.slice(0, FOCUS_CONTEXT_COLUMNS));
    for (const conflict of activeConflicts) keep.add(conflict.col);
    for (const operation of activeOperations) if (operation.col != null) keep.add(operation.col);
    return colIds.filter((id) => keep.has(id));
  });
  const displayRowIds = $derived.by(() => {
    if (!compactGrid) return rowIds;
    const keep = new Set<number>(rowIds.slice(0, FOCUS_CONTEXT_ROWS));
    for (const conflict of activeConflicts) {
      // A column conflict is represented once per changed row. Drawing every
      // one defeats the compact view, while the whole-column tab still exposes
      // the complete decision.
      if (conflict.kind !== "column") keep.add(conflict.row);
    }
    for (const operation of activeOperations) if (operation.row != null) keep.add(operation.row);
    return rowIds.filter((id) => keep.has(id));
  });
  const rowPositions = $derived(new Map(rowIds.map((id, i) => [id, i + (activeSheet?.startRow ?? 0)])));
  const colPositions = $derived(new Map(colIds.map((id, i) => [id, i + (activeSheet?.startCol ?? 0)])));
  const rowCount = $derived(displayRowIds.length);
  const colCount = $derived(displayColIds.length);
  const visibleRows = $derived.by(() => {
    const start = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
    const end = Math.min(rowCount, Math.ceil((scrollTop + Math.max(paneHeight, resultHeight)) / ROW_H) + OVERSCAN);
    return Array.from({ length: Math.max(0, end - start) }, (_, index) => start + index);
  });
  const visibleColumns = $derived.by(() => {
    const bodyLeft = Math.max(0, scrollLeft - GUTTER);
    const start = Math.max(0, Math.floor(bodyLeft / COL_W) - 2);
    const end = Math.min(colCount, Math.ceil((bodyLeft + Math.max(paneWidth, resultWidth)) / COL_W) + 2);
    return Array.from({ length: Math.max(0, end - start) }, (_, index) => start + index);
  });
  const required = $derived((preview?.operations ?? []).filter((op) => op.required));
  const total = $derived((preview?.conflicts.length ?? 0) + required.length);
  const covered = $derived.by(() => {
    const axes = new Set<string>();
    for (const op of preview?.operations ?? []) {
      if (!operationChoice(op)) continue;
      if (op.row != null) axes.add(`r:${op.sheet}:${op.row}`);
      if (op.col != null) axes.add(`c:${op.sheet}:${op.col}`);
    }
    return axes;
  });
  function decided(c: ExcelMergeConflict) {
    return !!edits[conflictKey(c)] || covered.has(`r:${c.sheet}:${c.row}`) || covered.has(`c:${c.sheet}:${c.col}`);
  }
  const pending = $derived.by(() => {
    const counts = new Map<string, number>();
    const add = (name: string) => counts.set(name, (counts.get(name) ?? 0) + 1);
    for (const op of required) if (!operationChoice(op)) add(op.sheet);
    for (const conflict of preview?.conflicts ?? []) if (!decided(conflict)) add(conflict.sheet);
    return counts;
  });
  const unresolved = $derived(Array.from(pending.values()).reduce((a, b) => a + b, 0));
  const keptSheets = $derived(resultSheets.length - (preview?.operations ?? []).filter((op) => op.kind.startsWith("sheet") && isDeleted(op)).length);
  const deleteFile = $derived.by(() => {
    if (!preview || (preview.current && preview.incoming)) return false;
    const sheetOperations = preview.operations.filter((op) => op.kind.startsWith("sheet"));
    return resultSheets.length > 0
      && sheetOperations.length === resultSheets.length
      && resultSheets.every((sheet) => {
        const operation = sheetOperations.find((op) => op.sheet === sheet.name);
        return !!operation && isDeleted(operation);
      });
  });
  const canApply = $derived(!!preview?.result && !preview.truncated && (keptSheets > 0 || deleteFile) && !loading && unresolved === 0 && !shell.mergeApplying);
  const waitingForLargeFileConfirmation = $derived(shell.mergeExcelNeedsConfirm && !shell.mergeExcelLoadApproved);
  const excelFileSize = $derived(shell.mergeFileMeta[shell.mergeFile] ?? {});
  const focusedConflict = $derived(hoverFocus ? conflictIndex.get(`${activeSheet?.name}:${hoverFocus.row}:${hoverFocus.col}`) : undefined);
  const focusedRegionLabel = $derived.by(() => {
    if (!hoverFocus || !activeSheet) return shell.tr("dialog.excelHoverHint");
    const reference = detailReference(hoverFocus.row, hoverFocus.col);
    const conflict = focusedConflict;
    const operation = rowOps.get(hoverFocus.row) ?? colOps.get(hoverFocus.col);
    return `${reference} · ${conflict ? conflictType(conflict) : operation ? operationLabel(operation) : shell.tr("dialog.excelRegion")}`;
  });
  const focusedVersionLabel = $derived.by(() => {
    if (!hoverFocus) return "";
    if (hoverFocus.version === "result") return shell.tr("dialog.result");
    return choiceLabel(hoverFocus.version);
  });
  const focusedSummary = $derived(hoverFocus
    ? `${shell.tr("dialog.excelFocusedRegion")}：${focusedRegionLabel} · ${focusedVersionLabel}`
    : shell.tr("dialog.excelHoverHint"));

  function findSheet(book: ExcelWorkbook | null | undefined, name: string | undefined) {
    return name ? book?.sheets.find((sheet) => sheet.name === name) ?? null : null;
  }

  function conflictKey(item: Pick<ExcelMergeConflict, "sheet" | "row" | "col">) {
    return `${item.sheet}:${item.row}:${item.col}`;
  }

  function isFocusedRegion(row: number, col: number) {
    if (!hoverFocus) return false;
    const focus = conflictIndex.get(`${activeSheet?.name}:${hoverFocus.row}:${hoverFocus.col}`);
    const conflict = conflictIndex.get(`${activeSheet?.name}:${row}:${col}`);
    if (focus?.kind === "row") return conflict?.kind === "row" && conflict.row === focus.row;
    if (focus?.kind === "column") return conflict?.kind === "column" && conflict.col === focus.col;
    return hoverFocus.row === row && hoverFocus.col === col;
  }

  function focusCell(pane: Pane, row: number, col: number, version: FocusVersion = pane === "result" ? "result" : pane) {
    hoverFocus = { pane, version, row, col };
  }

  function clearFocus(pane: Pane, row: number, col: number) {
    if (hoverFocus?.pane === pane && hoverFocus.row === row && hoverFocus.col === col) hoverFocus = null;
  }

  function clearFocusRegion(row: number, col: number) {
    if (hoverFocus?.row === row && hoverFocus.col === col) hoverFocus = null;
  }

  function focusChoice(row: number, col: number, choice: Choice) {
    const pane: Pane = choice === "current" ? "current" : choice === "incoming" ? "incoming" : "result";
    focusCell(pane, row, col, choice === "empty" || choice === "merged" ? "result" : choice);
  }

  function mapped(side: Source, row: number, col: number) {
    const i = sideIndex[side];
    const r = mapping?.rows[row]?.[i];
    const c = mapping?.cols[col]?.[i];
    return r == null || c == null ? null : { row: r, col: c };
  }

  function sourceValueAtOutput(side: Source, row: number, col: number) {
    const pos = mapped(side, row, col);
    if (!pos) return "";
    const sheet = side === "base" ? baseSheet : side === "current" ? currentSheet : incomingSheet;
    return sourceEdits[`${side}:${sheet?.name}:${row}:${col}`] ?? sheet?.rows[pos.row]?.[pos.col] ?? "";
  }

  function operationChoice(op?: ExcelMergeOperation) {
    return op ? operationEdits[op.id]?.source : undefined;
  }

  function present(op: ExcelMergeOperation, source: Source) {
    const map = preview?.mappings[op.sheet];
    const side = sideIndex[source];
    if (op.row != null) return map?.rows[op.row][side] != null;
    if (op.col != null) return map?.cols[op.col][side] != null;
    return !!findSheet(preview?.[source], op.sheet);
  }

  function isDeleted(op: ExcelMergeOperation) {
    const choice = operationChoice(op);
    return choice === "empty" || !!choice && !present(op, choice);
  }

  function resultValue(row: number, col: number) {
    const edit = edits[`${activeSheet?.name}:${row}:${col}`];
    if (edit) return edit.value;
    const source = operationChoice(rowOps.get(row)) ?? operationChoice(colOps.get(col));
    if (source && source !== "empty" && mapped(source, row, col)) return sourceValueAtOutput(source, row, col);
    return activeSheet?.rows[row]?.[col] ?? "";
  }

  function markDirty() {
    shell.mergeDirty = Object.keys(edits).length > 0 || Object.keys(operationEdits).length > 0 || Object.keys(sourceEdits).length > 0;
    shell.mergeDraftSaved = false;
  }

  function setEdit(row: number, col: number, value: string, source?: Choice) {
    const sheet = activeSheet?.name;
    if (!sheet || loading || shell.mergeApplying) return;
    edits[conflictKey({ sheet, row, col })] = { sheet, row, col, value, source };
    shell.mergeDirty = true;
    shell.mergeDraftSaved = false;
  }

  function onInput(side: Pane, row: number, col: number, event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value;
    if (side !== "result") {
      sourceEdits[`${side}:${activeSheet?.name}:${row}:${col}`] = value;
      detailCell = { side, row, col };
    }
    setEdit(row, col, value, side === "result" ? undefined : side);
  }

  function chooseSource(row: number, col: number, source: Choice) {
    const value = source === "empty" ? "" : source === "merged" ? activeSheet?.rows[row][col] ?? "" : sourceValueAtOutput(source, row, col);
    setEdit(row, col, value, source);
  }

  function chooseOperation(op: ExcelMergeOperation, source?: Source | "empty") {
    if (source) {
      operationEdits[op.id] = { operation: op.id, sheet: op.sheet, row: op.row ?? 0, col: op.col ?? 0, value: "", source };
    } else {
      delete operationEdits[op.id];
    }
    detailCell = null;
    clearSelection();
    markDirty();
  }

  function compatible(c: ExcelMergeConflict) {
    return c.current === c.base || c.incoming === c.base;
  }

  const mergeable = $derived(activeConflicts.filter((c) => compatible(c) && !decided(c)));

  function applyGroup(items: ExcelMergeConflict[], source: Choice) {
    if (loading || shell.mergeApplying) return;
    for (const c of items) {
      if (source === "merged" && !compatible(c)) continue;
      const { sheet, row, col } = c;
      const value = source === "merged" ? activeSheet!.rows[row][col] : source === "empty" ? "" : sourceValueAtOutput(source, row, col);
      edits[conflictKey(c)] = { sheet, row, col, value, source };
    }
    markDirty();
  }

  const groups = $derived.by(() => {
    const groups = new Map<string, ExcelMergeConflict[]>();
    for (const c of activeConflicts) {
      const key = c.kind === "row" ? "r" + c.row : c.kind === "column" ? "c" + c.col : conflictKey(c);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(c);
    }
    return Array.from(groups.values());
  });
  const columnGroups = $derived(groups.filter((group) => group[0]?.kind === "column"));
  const bulkOperations = $derived(activeOperations.filter((operation) => operation.col != null));
  const bulkAvailable = $derived(columnGroups.length > 0 || bulkOperations.length > 0);
  const hasConflictTabContent = $derived(activeOperations.some((operation) => operation.col == null) || groups.some((group) => group[0]?.kind !== "column"));
  const visibleDecisionTab = $derived<DecisionTab>(
    decisionTab === "columns" && bulkAvailable
      ? "columns"
      : decisionTab === "conflicts" && (hasConflictTabContent || !bulkAvailable)
        ? "conflicts"
        : bulkAvailable ? "columns" : "conflicts",
  );
  const bulkPending = $derived(
    columnGroups.reduce((count, group) => count + group.filter((conflict) => !decided(conflict)).length, 0)
      + bulkOperations.filter((operation) => operation.required && !operationChoice(operation)).length,
  );

  function applySourceToSelection(source: Source | "empty") {
    const sheet = activeSheet?.name;
    if (!sheet || loading || shell.mergeApplying || (!selectedRows.length && !selectedCols.length)) return;
    const fullRow = !selectedCols.length;
    const fullCol = !selectedRows.length;
    const rows = selectedRows.length ? selectedRows : rowIds;
    const cols = selectedCols.length ? selectedCols : colIds;
    for (const row of rows) {
      const rowOp = fullRow && rowOps.get(row);
      if (rowOp) {
        chooseOperation(rowOp, source === "base" && !present(rowOp, "base") ? undefined : source);
        continue;
      }
      for (const col of cols) {
        const colOp = fullCol && colOps.get(col);
        if (colOp) {
          if (row === rows[0]) chooseOperation(colOp, source === "base" && !present(colOp, "base") ? undefined : source);
          continue;
        }
        if (source !== "empty" && !mapped(source, row, col)) continue;
        const value = source === "empty" ? "" : sourceValueAtOutput(source, row, col);
        edits[conflictKey({ sheet, row, col })] = { sheet, row, col, value, source };
      }
    }
    markDirty();
  }

  function acceptAllMerged() {
    if (!preview || loading || shell.mergeApplying) return;
    for (const conflict of preview.conflicts) {
      if (decided(conflict)) continue;
      const sheet = preview.result?.sheets.find((item) => item.name === conflict.sheet);
      const value = sheet?.rows[conflict.row]?.[conflict.col] ?? "";
      edits[conflictKey(conflict)] = { sheet: conflict.sheet, row: conflict.row, col: conflict.col, value, source: "merged" };
    }
    for (const op of preview.operations) {
      if (!op.required || operationChoice(op)) continue;
      const side = present(op, "current") ? "current" : present(op, "incoming") ? "incoming" : null;
      if (!side) continue;
      operationEdits[op.id] = { operation: op.id, sheet: op.sheet, row: op.row ?? 0, col: op.col ?? 0, value: "", source: side };
    }
    detailCell = null;
    clearSelection();
    markDirty();
  }

  function selectRange(anchor: number | null, value: number, count: number) {
    if (anchor == null) return [value];
    const start = Math.max(0, Math.min(anchor, value));
    const end = Math.min(count - 1, Math.max(anchor, value));
    return Array.from({ length: Math.max(0, end - start + 1) }, (_, index) => start + index);
  }

  function toggleRowSelection(row: number, event: MouseEvent) {
    if (event.shiftKey) {
      selectedRows = selectRange(rowAnchor, row, mapping?.rows.length ?? 0).filter((i) => !hidden.rows.has(i));
    } else if (event.ctrlKey || event.metaKey) {
      selectedRows = selectedRows.includes(row) ? selectedRows.filter((item) => item !== row) : [...selectedRows, row].sort((a, b) => a - b);
    } else {
      selectedRows = [row];
    }
    rowAnchor = row;
  }

  function toggleColumnSelection(col: number, event: MouseEvent) {
    if (event.shiftKey) {
      selectedCols = selectRange(colAnchor, col, mapping?.cols.length ?? 0).filter((i) => !hidden.cols.has(i));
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

  function detailReference(row: number, col: number) {
    return `${activeSheet?.name ?? ""}!${excelColumnName(colPositions.get(col) ?? col)}${(rowPositions.get(row) ?? row) + 1}`;
  }

  function choiceLabel(source: Choice) {
    switch (source) {
      case "base": return "BASE";
      case "current": return shell.tr("dialog.mergeCurrent");
      case "incoming": return shell.tr("dialog.mergeIncoming");
      case "empty": return shell.tr("dialog.excelEmpty");
      case "merged": return shell.tr("dialog.excelKeepMerged");
    }
  }

  function operationLabel(op: ExcelMergeOperation) {
    const side = present(op, "current") === present(op, "incoming") ? shell.tr("dialog.excelBoth")
      : choiceLabel(present(op, "current") !== op.required ? "current" : "incoming");
    const kind = op.row != null ? shell.tr(op.required ? "dialog.excelDeletedRow" : "dialog.excelAddedRow")
      : op.col != null ? shell.tr(op.required ? "dialog.excelDeletedColumn" : "dialog.excelAddedColumn")
      : shell.tr(op.required ? "dialog.excelDeletedSheet" : "dialog.excelAddedSheet");
    return `${side} · ${kind} ${op.key || op.detail}`;
  }

  function nextPending() {
    for (let i = 1; i <= resultSheets.length; ++i) {
      const index = (sheetIndex + i) % resultSheets.length;
      if (!pending.has(resultSheets[index].name)) continue;
      if (index !== sheetIndex) selectSheet(index);
      requestAnimationFrame(() => decisionPane?.querySelector(".pending")?.scrollIntoView({ block: "nearest" }));
      return;
    }
  }

  function resultSourceClass(row: number, col: number) {
    const edit = edits[`${activeSheet?.name ?? ""}:${row}:${col}`];
    const source = edit?.source;
    if (source === "current") return "excel-merge-result-from-current";
    if (source === "incoming") return "excel-merge-result-from-incoming";
    if (source === "base") return "excel-merge-result-from-base";
    if (source === "empty") return "excel-merge-result-empty";
    if (edit && source !== "merged") return "excel-merge-result-manual";
    return "";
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

  function sourceClass(row: number, col: number, side: "incoming" | "current") {
    if (conflictIndex.has(`${activeSheet?.name}:${row}:${col}`)) return "excel-merge-conflict-" + side;
    const value = sourceValueAtOutput(side, row, col);
    const base = sourceValueAtOutput("base", row, col);
    if (value === base) return "";
    if (!base && value) return "added";
    if (base && !value) return "removed";
    return "modified";
  }

  function paneLength(ids: number[], axis: Axis[] | undefined, side: Pane) {
    let n = ids.length;
    if (side !== "result") {
      while (n && axis?.[ids[n - 1]][sideIndex[side]] == null) n--;
    }
    return n;
  }

  function titleFor(value: string) {
    return value.length > 2000 ? `${value.slice(0, 2000)}…` : value;
  }

  function formatBytes(bytes: number | undefined) {
    if (!bytes || bytes <= 0) return "0 B";
    if (bytes < 1024) return `${bytes} B`;
    const units = ["KB", "MB", "GB"];
    let value = bytes;
    let unit = -1;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit += 1;
    }
    return `${value.toFixed(value >= 10 ? 0 : 1)} ${units[unit]}`;
  }

  function largeFileDetail() {
    return shell.tr("dialog.excelLargeDetail", {
      current: formatBytes(excelFileSize.oursBytes),
      incoming: formatBytes(excelFileSize.theirsBytes),
    });
  }

  function requestPreview(next = baseline) {
    if (waitingForLargeFileConfirmation) {
      const file = shell.mergeFile;
      shell.ask(
        shell.tr("dialog.excelLargeTitle"),
        shell.tr("dialog.excelLargeBody"),
        () => {
          if (shell.mergeFile !== file) return;
          shell.mergeExcelNeedsConfirm = false;
          shell.mergeExcelLoadApproved = true;
          void loadPreview(next);
        },
        [],
        {
          subject: file,
          detail: largeFileDetail(),
          confirmLabel: shell.tr("dialog.excelLoadLarge"),
          focusConfirm: true,
        },
      );
      return;
    }
    void loadPreview(next);
  }

  async function loadPreview(next = baseline) {
    const file = shell.mergeFile;
    const path = shell.repoPath();
    if (!file || !path || (shell.mergeExcelNeedsConfirm && !shell.mergeExcelLoadApproved)) return;
    const token = ++generation;
    loading = true;
    error = "";
    try {
      const value = await invoke<ExcelMergePreview>("excel_merge_preview", { path, file, baseSide: next });
      if (token !== generation || shell.mergeFile !== file) return;
      preview = value;
      baseline = next;
      operationEdits = {};
      edits = {};
      sourceEdits = {};
      clearSelection();
      detailCell = null;
      hoverFocus = null;
      selectSheet(0);
      shell.mergeDirty = false;
    } catch (cause) {
      if (token === generation) {
        markDirty();
        error = shell.message(cause);
      }
    } finally {
      if (token === generation) loading = false;
    }
  }

  function selectBaseline(value: "ours" | "theirs") {
    if (value === baseline) return;
    shell.guardMerge(() => requestPreview(value));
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
    if (decisionPane) decisionPane.scrollTop = 0;
    sheetIndex = index;
    scrollTop = 0;
    scrollLeft = 0;
    clearSelection();
    detailCell = null;
    hoverFocus = null;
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
    // Synchronizing a shorter pane can clamp its scroll offsets. Ignore
    // those programmatic events so they cannot drag the wider pane back.
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      if (target.scrollTop === Math.min(scrollTop, target.scrollHeight - target.clientHeight)
        && target.scrollLeft === Math.min(scrollLeft, target.scrollWidth - target.clientWidth)) return;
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

  function onPaneWheel(event: WheelEvent) {
    const node = event.currentTarget as HTMLElement;
    const deltaX = event.shiftKey && !event.deltaX ? event.deltaY : event.deltaX;
    const deltaY = event.shiftKey && !event.deltaX ? 0 : event.deltaY;
    const maxLeft = Math.max(0, node.scrollWidth - node.clientWidth);
    const maxTop = Math.max(0, node.scrollHeight - node.clientHeight);
    const nextLeft = Math.max(0, Math.min(maxLeft, node.scrollLeft + deltaX));
    const nextTop = Math.max(0, Math.min(maxTop, node.scrollTop + deltaY));
    if (nextLeft === node.scrollLeft && nextTop === node.scrollTop) return;
    event.preventDefault();
    node.scrollLeft = nextLeft;
    node.scrollTop = nextTop;
  }

  function onFileNavWheel(event: WheelEvent) {
    const node = (event.target as HTMLElement | null)?.closest<HTMLElement>(".merge-file-nav-list");
    if (!node || node.scrollWidth <= node.clientWidth) return;
    const delta = Math.abs(event.deltaX) >= Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
    if (!delta) return;
    const next = Math.max(0, Math.min(node.scrollWidth - node.clientWidth, node.scrollLeft + delta));
    if (next === node.scrollLeft) return;
    event.preventDefault();
    node.scrollLeft = next;
  }

  async function apply() {
    if (!preview || !canApply) return;
    const ok = await shell.applyExcelMerge(preview.sessionId, [...Object.values(operationEdits), ...Object.values(edits)]);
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
      operationEdits = {};
      edits = {};
      sourceEdits = {};
      clearSelection();
      detailCell = null;
      requestPreview();
    }
  });
</script>

<div class="merge-panel standalone excel-merge-panel" data-layer="text-merge" bind:this={panel} role="dialog" aria-modal="false" aria-label={shell.tr("dialog.mergeTitle")} tabindex="-1">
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
            <button class="merge-file-nav-item" class:active={entry.path === shell.mergeFile} class:resolved={entry.kind === "resolved"} type="button" aria-current={entry.path === shell.mergeFile ? "true" : undefined} onclick={() => openMergeFile(entry.path)}>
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
        {#if preview}<div class="merge-nav"><span class="merge-count" class:done={unresolved === 0} role="status">{total - unresolved}/{total}</span></div>{/if}
      </div>
    </div>
    <div class="excel-merge-controls" role="toolbar" aria-label={shell.tr("dialog.excelBaseline")}>
      <span class="excel-merge-control-label">{shell.tr("dialog.excelBaseline")}</span>
      <div class="excel-group">
        <button type="button" class:active={baseline === "ours"} aria-pressed={baseline === "ours"} disabled={loading || shell.mergeApplying} onclick={() => selectBaseline("ours")}>{shell.tr("dialog.mergeCurrent")}</button>
        <button type="button" class:active={baseline === "theirs"} aria-pressed={baseline === "theirs"} disabled={loading || shell.mergeApplying} onclick={() => selectBaseline("theirs")}>{shell.tr("dialog.mergeIncoming")}</button>
      </div>
      <button class="pane-chip" type="button" disabled={loading || shell.mergeApplying} onclick={() => shell.guardMerge(() => requestPreview())}>{loading ? shell.tr("chrome.reading") : shell.tr("dialog.excelPreview")}</button>
      <button class="pane-chip" type="button" disabled={!detailCell} onclick={() => { if (detailCell) openDetails(detailCell.side, detailCell.row, detailCell.col); }}>{shell.tr("dialog.excelViewFull")}</button>
      {#if mergeable.length}
        <button class="pane-chip keep-compatible" type="button" onclick={() => applyGroup(mergeable, "merged")}>{shell.tr("dialog.excelKeepSheet")} ({mergeable.length})</button>
      {/if}
      {#if unresolved}
        <button class="pane-chip" type="button" onclick={nextPending}>{shell.tr("dialog.excelNextPending")}</button>
        <button class="pane-chip" type="button" disabled={loading || shell.mergeApplying} onclick={acceptAllMerged}>{shell.tr("dialog.excelAcceptAll")}</button>
      {/if}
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
      {#if preview}<span class="excel-merge-type-summary">{activeConflicts.length ? conflictSummary() : activeOperations.some((op) => op.required) ? shell.tr("dialog.excelOperation") : shell.tr("dialog.excelAutoMerge")}</span>{/if}
      {#if compactGrid}<span class="excel-merge-focus-mode" title={shell.tr("dialog.excelMergeFocusModeHint")}>{shell.tr("dialog.excelMergeFocusMode")}</span>{/if}
      <span class="excel-merge-focus-status" aria-live="polite" title={focusedSummary}>{focusedSummary}</span>
    </div>
    {#if loading}
      <div class="excel-merge-status loading" role="status">{shell.tr("dialog.excelLoading")}</div>
    {:else if waitingForLargeFileConfirmation}
      <div class="excel-merge-status waiting" role="status">{shell.tr("dialog.excelLargeWaiting")}</div>
    {:else if preview?.result && preview.conflicts.length === 0 && preview.operations.length === 0}
      <div class="excel-merge-status ready" role="status">{shell.tr("dialog.excelNoConflicts")}</div>
    {:else if preview?.result}
      <div class="excel-merge-status ready" role="status">{shell.tr("dialog.excelReady")}</div>
    {/if}
  </div>

  {#if error}<p class="merge-error" role="alert">{error}</p>{/if}
  {#if preview?.truncated}<p class="merge-error" role="alert">{shell.tr("dialog.excelTruncated")}</p>
  {:else if preview && !keptSheets}<p class="merge-error" role="alert">{shell.tr("dialog.excelNoSheets")}</p>{/if}
  {#if waitingForLargeFileConfirmation && !preview}
    <div class="merge-stage excel-merge-large-gate" role="status">
      <div class="excel-merge-large-card">
        <div class="excel-merge-large-icon" aria-hidden="true">!</div>
        <h2>{shell.tr("dialog.excelLargeTitle")}</h2>
        <p>{shell.tr("dialog.excelLargeBody")}</p>
        <p class="excel-merge-large-detail">{largeFileDetail()}</p>
        <button class="commit" type="button" disabled={loading || shell.mergeApplying} onclick={() => requestPreview()}>{shell.tr("dialog.excelLoadLarge")}</button>
      </div>
    </div>
  {:else if loading && !preview}
    <div class="merge-stage merge-loading-state" role="status"><p>{shell.tr("chrome.reading")}</p></div>
  {:else if preview?.result}
    <div class="merge-top excel-merge-top" class:columns style:--merge-split="1fr" style:--merge-rest="1fr">
      <div class="merge-column incoming excel-merge-source-section" class:excel-merge-pane-focused={hoverFocus?.pane === "incoming"}>
        <div class="excel-merge-pane-head"><strong>{shell.tr("dialog.mergeIncoming")}</strong><span>{focusedRegionLabel} · {focusedVersionLabel || shell.tr("dialog.mergeIncoming")}</span></div>
        {#if incomingSheet}<div class="excel-pane excel-merge-source-grid" role="grid" tabindex="-1" bind:this={incomingPane} bind:clientHeight={paneHeight} bind:clientWidth={paneWidth} onscroll={onPaneScroll} onwheel={onPaneWheel}>{@render grid(incomingSheet, "incoming")}</div>{:else}<p class="excel-missing">{shell.tr("chrome.excelMissingSheet")}</p>{/if}
      </div>
      <div class="merge-column current excel-merge-source-section" class:excel-merge-pane-focused={hoverFocus?.pane === "current"}>
        <div class="excel-merge-pane-head"><strong>{shell.tr("dialog.mergeCurrent")}</strong><span>{focusedRegionLabel} · {focusedVersionLabel || shell.tr("dialog.mergeCurrent")}</span></div>
        {#if currentSheet}<div class="excel-pane excel-merge-source-grid" role="grid" tabindex="-1" bind:this={currentPane} onscroll={onPaneScroll} onwheel={onPaneWheel}>{@render grid(currentSheet, "current")}</div>{:else}<p class="excel-missing">{shell.tr("chrome.excelMissingSheet")}</p>{/if}
      </div>
      {#if !columns}<div class="merge-divider" aria-hidden="true"></div>{/if}
      <div class="merge-result-pane excel-merge-result-section" class:excel-merge-pane-focused={hoverFocus?.pane === "result"}>
        <div class="merge-result-head"><span>{shell.tr("dialog.result")}</span><strong>{activeSheet?.name ?? ""}</strong><span class="excel-merge-pane-location">{focusedRegionLabel} · {focusedVersionLabel || shell.tr("dialog.result")}</span><span class:excel-merge-result-status={unresolved === 0}>{unresolved > 0 ? `${unresolved} ${shell.tr("dialog.excelUnresolved")}` : shell.tr("dialog.editingAllowed")}</span></div>
        <div class="excel-tabs" role="tablist" aria-label={shell.tr("dialog.excelSheets")}>
          {#each resultSheets as sheet, index (sheet.name)}
            <button type="button" role="tab" aria-selected={index === sheetIndex} class="excel-tab" class:active={index === sheetIndex} onclick={() => selectSheet(index)}>{sheet.name}{#if pending.has(sheet.name)}<span class="excel-merge-badge" title={shell.tr("dialog.excelUnresolved")}>{pending.get(sheet.name)}</span>{/if}</button>
          {/each}
        </div>
        <div class="excel-pane excel-merge-result-grid" role="grid" tabindex="-1" bind:this={resultPane} bind:clientWidth={resultWidth} bind:clientHeight={resultHeight} onscroll={onPaneScroll} onwheel={onPaneWheel}>{#if hidden.sheet}<p class="excel-missing">{shell.tr("dialog.excelDeleted")}</p>{:else}{@render grid(activeSheet, "result")}{/if}</div>
      </div>
    </div>
    {#if activeConflicts.length > 0 || activeOperations.length > 0}
      <div class="excel-merge-decisions" inert={loading || shell.mergeApplying} bind:this={decisionPane} aria-label={shell.tr("dialog.excelConflictType")}>
        {#if bulkAvailable}
          <div class="excel-merge-decision-tabs" role="tablist" aria-label={shell.tr("dialog.excelConflictType")}>
            <button type="button" role="tab" aria-selected={visibleDecisionTab === "conflicts"} class:active={visibleDecisionTab === "conflicts"} onclick={() => (decisionTab = "conflicts")}>
              {shell.tr("dialog.excelConflictTab")}
            </button>
            <button type="button" role="tab" aria-selected={visibleDecisionTab === "columns"} class:active={visibleDecisionTab === "columns"} onclick={() => (decisionTab = "columns")}>
              {shell.tr("dialog.excelColumnBatchTab")}
              {#if bulkPending}<span class="excel-merge-badge">{bulkPending}</span>{/if}
            </button>
          </div>
        {/if}
        {#each (visibleDecisionTab === "columns" ? bulkOperations : activeOperations.filter((operation) => operation.col == null)) as op (op.id)}
          {@const choice = operationChoice(op)}
          <div class="excel-merge-decision operation" role="group" class:pending={op.required && !choice} onmouseenter={() => focusCell("result", op.row ?? 0, op.col ?? 0)} onmouseleave={() => clearFocusRegion(op.row ?? 0, op.col ?? 0)}>
            <span class="excel-merge-decision-kind">{!choice && op.required ? shell.tr("dialog.excelPending") : isDeleted(op) ? shell.tr("dialog.excelDeleted") : shell.tr("dialog.excelOperation")}</span>
            <span class="excel-merge-decision-values">{operationLabel(op)}</span>
            <div class="excel-merge-decision-actions">
                <button type="button" class:active={!op.required && !choice} disabled={op.required && !choice} onmouseenter={() => focusCell("result", op.row ?? 0, op.col ?? 0, "result")} onclick={() => chooseOperation(op)}>{shell.tr(op.required ? "dialog.excelReset" : "dialog.excelAutoMerge")}</button>
              {#if op.required && (op.row != null || op.col != null)}
                <button type="button" class:active={choice === "base"} onmouseenter={() => focusCell("result", op.row ?? 0, op.col ?? 0, "base")} onclick={() => chooseOperation(op, "base")}>BASE</button>
              {/if}
              {#each sides as side}
                <button type="button" class:active={choice === side} onmouseenter={() => focusChoice(op.row ?? 0, op.col ?? 0, side)} onclick={() => chooseOperation(op, side)}>{choiceLabel(side)}{present(op, side) ? "" : " · " + shell.tr("dialog.excelDelete")}</button>
              {/each}
              <button type="button" class:active={choice === "empty"} onmouseenter={() => focusCell("result", op.row ?? 0, op.col ?? 0, "empty")} onclick={() => chooseOperation(op, "empty")}>{shell.tr("dialog.excelDelete")}</button>
            </div>
          </div>
        {/each}
        {#each (visibleDecisionTab === "columns" ? columnGroups : groups.filter((group) => group[0]?.kind !== "column")) as group (conflictKey(group[0]))}
          {@const first = group[0]}
          {#if group.length > 1 || (visibleDecisionTab === "columns" && first.kind === "column")}
            <div class="excel-merge-decision batch" role="group" onmouseenter={() => focusCell("result", first.row, first.col)} onmouseleave={() => clearFocusRegion(first.row, first.col)}>
              <span class="excel-merge-decision-kind">{first.kind === "row" ? shell.tr("dialog.excelWholeRow") + " " + ((rowPositions.get(first.row) ?? first.row) + 1) : shell.tr("dialog.excelWholeColumn") + " " + excelColumnName(colPositions.get(first.col) ?? first.col)}</span>
              <span class="excel-merge-decision-values">{group.filter(decided).length}/{group.length}</span>
              <div class="excel-merge-decision-actions">
                {#each choices as source}
                  {#if source !== "merged" || group.every(compatible)}
                    <button type="button" class:active={group.every((c) => edits[conflictKey(c)]?.source === source)} onmouseenter={() => focusChoice(first.row, first.col, source)}
                      onclick={() => applyGroup(group, source)}>{choiceLabel(source)}</button>
                  {/if}
                {/each}
              </div>
            </div>
          {/if}
          {#if visibleDecisionTab !== "columns"}
            {#each group as conflict (conflictKey(conflict))}
              <div class="excel-merge-decision conflict" role="group" class:pending={!decided(conflict)} onmouseenter={() => focusCell("result", conflict.row, conflict.col)} onmouseleave={() => clearFocusRegion(conflict.row, conflict.col)}>
                <span class="excel-merge-decision-kind">{conflictType(conflict)}</span>
                <button type="button" class="excel-merge-decision-ref" onclick={() => openDetails("result", conflict.row, conflict.col)}>{detailReference(conflict.row, conflict.col).split("!").pop()}</button>
                <span class="excel-merge-decision-values" title={conflictTitle(conflict)}>BASE「{titleFor(conflict.base)}」 · {shell.tr("dialog.mergeCurrent")}「{titleFor(conflict.current)}」 · {shell.tr("dialog.mergeIncoming")}「{titleFor(conflict.incoming)}」</span>
                {@render actions(conflict.row, conflict.col)}
              </div>
            {/each}
          {/if}
        {/each}
      </div>
    {/if}
    {#if detailCell}
      <div class="excel-merge-details" inert={loading || shell.mergeApplying} role="dialog" aria-label={shell.tr("dialog.excelViewFull")}>
        <header>
          <span>{shell.tr("dialog.excelViewFull")} · {detailReference(detailCell.row, detailCell.col)}</span>
          <button type="button" aria-label={shell.tr("chrome.close")} onclick={() => (detailCell = null)}>×</button>
        </header>
        {@render actions(detailCell.row, detailCell.col)}
        <div class="excel-merge-details-grid">
          <div><strong>BASE</strong><pre>{sourceValueAtOutput("base", detailCell.row, detailCell.col) || "—"}</pre></div>
          <div><strong>{shell.tr("dialog.mergeCurrent")}</strong><pre>{sourceValueAtOutput("current", detailCell.row, detailCell.col) || "—"}</pre></div>
          <div><strong>{shell.tr("dialog.mergeIncoming")}</strong><pre>{sourceValueAtOutput("incoming", detailCell.row, detailCell.col) || "—"}</pre></div>
          <div><strong>{shell.tr("dialog.result")}</strong><pre>{resultValue( detailCell.row, detailCell.col) || "—"}</pre></div>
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

{#snippet actions(row: number, col: number)}
  {@const key = `${activeSheet?.name}:${row}:${col}`}
  {@const conflict = conflictIndex.get(key)}
  {@const chosen = edits[key]?.source ?? operationChoice(rowOps.get(row)) ?? operationChoice(colOps.get(col))}
  <div class="excel-merge-decision-actions">
    {#each choices as source}
      {#if source !== "merged" || (conflict && compatible(conflict))}
      <button type="button" class:active={source === chosen} onmouseenter={() => focusChoice(row, col, source)} onclick={() => chooseSource(row, col, source)}
          disabled={source !== "empty" && source !== "merged" && !mapped(source, row, col)}>{choiceLabel(source)}</button>
      {/if}
    {/each}
  </div>
{/snippet}

{#snippet grid(grid: ExcelSheetGrid | null, side: Pane)}
  {@const totalRows = paneLength(displayRowIds, mapping?.rows, side)}
  {@const totalCols = paneLength(displayColIds, mapping?.cols, side)}
  {@const rows = visibleRows.filter((i) => i < totalRows)}
  {@const columns = visibleColumns.filter((i) => i < totalCols)}
  <div class="excel-canvas" style:width={`${GUTTER + totalCols * COL_W}px`} style:height={`${HEAD_H + totalRows * ROW_H}px`}>
    <div class="excel-head">
      <div class="excel-corner" style:width={`${GUTTER}px`} aria-hidden="true"></div>
      {#each columns as x (displayColIds[x])}
        {@const col = displayColIds[x]}
        {@const op = colOps.get(col)}
        {@const pos = side === "result"
          ? compactGrid ? (colPositions.get(col) ?? col) - (activeSheet?.startCol ?? 0) : x
          : mapping?.cols[col][sideIndex[side]]}
        <button class="excel-col-head" class:selected={isColumnSelected(col)} class:added={op && !op.required} class:removed={pos == null}
          style:left={`${GUTTER + x * COL_W}px`} style:width={`${COL_W}px`} disabled={pos == null}
          title={op ? operationLabel(op) : shell.tr("dialog.excelWholeColumn")} onclick={(event) => toggleColumnSelection(col, event)}>
          {pos == null ? "—" : excelColumnName((grid?.startCol ?? 0) + pos)}
        </button>
      {/each}
    </div>
    {#each rows as y (displayRowIds[y])}
      {@const row = displayRowIds[y]}
      {@const op = rowOps.get(row)}
      {@const pos = side === "result"
        ? compactGrid ? (rowPositions.get(row) ?? row) - (activeSheet?.startRow ?? 0) : y
        : mapping?.rows[row][sideIndex[side]]}
      <div class="excel-row" class:excel-merge-row-added={op && !op.required} class:excel-merge-row-removed={pos == null} class:excel-merge-row-selected={isRowSelected(row)}
        style:top={`${HEAD_H + y * ROW_H}px`} style:height={`${ROW_H}px`}>
        <button class="excel-gutter" class:selected={isRowSelected(row)} style:width={`${GUTTER}px`} disabled={pos == null}
          title={op ? operationLabel(op) : shell.tr("dialog.excelWholeRow")} onclick={(event) => toggleRowSelection(row, event)}>
          {pos == null ? "—" : (grid?.startRow ?? 0) + pos + 1}
        </button>
        {#each columns as x (displayColIds[x])}
          {@const col = displayColIds[x]}
          {@const key = `${activeSheet?.name}:${row}:${col}`}
          {@const conflict = conflictIndex.get(key)}
          {@const coords = side === "result"
            ? {
                row: (rowPositions.get(row) ?? row) - (activeSheet?.startRow ?? 0),
                col: (colPositions.get(col) ?? col) - (activeSheet?.startCol ?? 0),
              }
            : mapped(side, row, col)}
          {@const value = side === "result" ? resultValue(row, col) : sourceValueAtOutput(side, row, col)}
          {#if !coords}
            <div class="excel-cell excel-merge-absent" class:excel-merge-focus-target={isFocusedRegion(row, col)} role="gridcell" aria-disabled="true" title={shell.tr("dialog.excelAbsent")}
              onmouseenter={() => focusCell(side, row, col)} onmouseleave={() => clearFocus(side, row, col)}
              style:left={`${GUTTER + x * COL_W}px`} style:width={`${COL_W}px`}>—</div>
          {:else}
            <div class={`excel-cell ${side === "result" ? "excel-merge-result-cell " + resultSourceClass(row, col) : "excel-merge-source-cell " + sourceClass(row, col, side)}`}
              class:excel-merge-conflict={conflict && (side !== "result" || !decided(conflict))}
              class:excel-merge-resolved={side === "result" && conflict && decided(conflict)}
              class:excel-merge-selected={detailCell?.side === side && detailCell.row === row && detailCell.col === col}
              class:excel-merge-focus-target={isFocusedRegion(row, col)}
              class:excel-merge-focus-origin={hoverFocus?.pane === side && isFocusedRegion(row, col)}
              onmouseenter={() => focusCell(side, row, col)} onmouseleave={() => clearFocus(side, row, col)}
              style:left={`${GUTTER + x * COL_W}px`} style:width={`${COL_W}px`} title={conflict ? conflictTitle(conflict) : titleFor(value)} role="gridcell" tabindex="-1">
              <input {value} disabled={loading || shell.mergeApplying}
                aria-label={`${grid?.name}!${excelColumnName((grid?.startCol ?? 0) + coords.col)}${(grid?.startRow ?? 0) + coords.row + 1}`}
                onclick={() => openDetails(side, row, col)}
                onkeydown={(event) => { if (event.key === "Enter") openDetails(side, row, col); }}
                oninput={(event) => onInput(side, row, col, event)} />
            </div>
          {/if}
        {/each}
      </div>
    {/each}
  </div>
{/snippet}
