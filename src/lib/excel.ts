export type ExcelSource =
  | { kind: "rev"; rev: string }
  | { kind: "index" }
  | { kind: "worktree" }
  | { kind: "stage"; stage: 1 | 2 | 3 };

export type ExcelCellChange = {
  status: 1 | 2 | 3;
  oldRow?: number;
  oldCol?: number;
  newRow?: number;
  newCol?: number;
};

export type ExcelSheetStatus = "equal" | "inserted" | "deleted" | "modified";

export type ExcelSheetDiff = {
  name: string;
  status: ExcelSheetStatus;
  oldIndex?: number;
  newIndex?: number;
  changes: ExcelCellChange[];
  addedRows: number;
  removedRows: number;
  modifiedRows: number;
};

export type ExcelSheetGrid = {
  name: string;
  startRow: number;
  startCol: number;
  cols: number;
  rows: string[][];
};

export type ExcelWorkbook = {
  sheets: ExcelSheetGrid[];
  truncated: boolean;
};

export type ExcelDiffData = {
  old: ExcelWorkbook | null;
  new: ExcelWorkbook | null;
  sheets: ExcelSheetDiff[];
  changedSheets: number;
  changedCells: number;
  truncated: boolean;
  tooLarge: boolean;
};

/** The changes pane compares the index with the work tree, or HEAD with the index when staged. */
export function changesExcelSides(staged: boolean): { before: ExcelSource; after: ExcelSource } {
  return staged
    ? { before: { kind: "rev", rev: "HEAD" }, after: { kind: "index" } }
    : { before: { kind: "index" }, after: { kind: "worktree" } };
}

/** A commit compares its first parent with the commit itself. */
export function revisionExcelSides(rev: string, parent: string | null | undefined): { before: ExcelSource | null; after: ExcelSource } {
  return {
    before: parent ? { kind: "rev", rev: parent } : null,
    after: { kind: "rev", rev },
  };
}

/** An unmerged path compares the incoming side (stage 3) with the current side (stage 2). */
export function conflictExcelSides(): { before: ExcelSource; after: ExcelSource } {
  return {
    before: { kind: "stage", stage: 3 },
    after: { kind: "stage", stage: 2 },
  };
}

const previewExtensions = new Set(["xlsx", "xlsm", "xlsb", "xls", "xltx", "xltm", "xlt", "ods", "xla", "xlam"]);

export function isExcelPreviewPath(path: string) {
  const name = path.split(/[\\/]/).pop() ?? "";
  const dot = name.lastIndexOf(".");
  return dot > 0 && previewExtensions.has(name.slice(dot + 1).toLowerCase());
}

/** 0-based column index to its Excel letter. */
export function excelColumnName(column: number) {
  let name = "";
  let current = column + 1;
  while (current > 0) {
    const rest = (current - 1) % 26;
    name = String.fromCharCode(65 + rest) + name;
    current = (current - 1 - rest) / 26;
  }
  return name;
}

/** Display reference such as `C7`, including the sheet's first shown row and column. */
export function excelCellReference(row: number, column: number, startRow = 0, startCol = 0) {
  return `${excelColumnName(startCol + column)}${startRow + row + 1}`;
}
