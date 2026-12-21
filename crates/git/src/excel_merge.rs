//! Three-way workbook merge support for `.xlsx` and `.xlsm` conflicts.
//!
//! The merge model deliberately works on the same bounded, display-oriented
//! workbook representation used by the Excel diff.  A preview is kept in a
//! short-lived process cache so the UI can edit a result without sending a
//! complete workbook back through IPC.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::cli::{check_path, run};
use crate::excel::{parse_workbook, read_side, ExcelSource, ExcelWorkbook, ExcelSheetGrid};
use crate::Error;

const MAX_MERGE_BYTES: u64 = crate::excel::MAX_EXCEL_BYTES;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelMergeCellEdit {
    pub sheet: String,
    pub row: u32,
    pub col: u32,
    pub value: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub operation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelMergeConflict {
    pub sheet: String,
    pub row: u32,
    pub col: u32,
    pub base: String,
    pub current: String,
    pub incoming: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelMergeOperation {
    pub id: String,
    pub kind: String,
    pub sheet: String,
    pub detail: String,
    #[serde(default)]
    pub row: Option<u32>,
    #[serde(default)]
    pub col: Option<u32>,
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelMergePreview {
    pub session_id: String,
    pub base_side: String,
    pub base: Option<ExcelWorkbook>,
    pub current: Option<ExcelWorkbook>,
    pub incoming: Option<ExcelWorkbook>,
    pub result: Option<ExcelWorkbook>,
    pub conflicts: Vec<ExcelMergeConflict>,
    pub operations: Vec<ExcelMergeOperation>,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
struct CachedMerge {
    repo: PathBuf,
    file: String,
    extension: String,
    fingerprint: String,
    base: Option<ExcelWorkbook>,
    current: Option<ExcelWorkbook>,
    incoming: Option<ExcelWorkbook>,
    result: ExcelWorkbook,
    conflicts: Vec<ExcelMergeConflict>,
    operations: Vec<ExcelMergeOperation>,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, CachedMerge>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, CachedMerge>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Build and cache a preview for the three conflict stages.
pub fn excel_merge_preview(repo: &Path, file: &str, base_side: Option<&str>) -> Result<ExcelMergePreview, Error> {
    let file = check_path(file)?;
    let extension = file.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default();
    if extension != "xlsx" && extension != "xlsm" {
        return Err(Error::Git("Excel 合并目前支持 .xlsx 和 .xlsm".into()));
    }

    let base_bytes = read_stage(repo, &file, 1)?;
    let ours_bytes = read_stage(repo, &file, 2)?;
    let theirs_bytes = read_stage(repo, &file, 3)?;
    let fingerprint = fingerprint(&base_bytes, &ours_bytes, &theirs_bytes);
    let base = parse_optional(&extension, base_bytes.as_deref())?;
    let current = parse_optional(&extension, ours_bytes.as_deref())?;
    let incoming = parse_optional(&extension, theirs_bytes.as_deref())?;
    let base_side = match base_side.unwrap_or("ours").to_ascii_lowercase().as_str() {
        "theirs" | "incoming" | "remote" => "theirs".to_string(),
        _ => "ours".to_string(),
    };
    let (result, conflicts, mut operations) = build_merge(
        base.as_ref(),
        current.as_ref(),
        incoming.as_ref(),
        &base_side,
    );
    for (index, operation) in operations.iter_mut().enumerate() {
        operation.id = format!("op-{index}");
    }
    let display_current = if base_side == "theirs" { incoming.clone() } else { current.clone() };
    let display_incoming = if base_side == "theirs" { current.clone() } else { incoming.clone() };
    let session_id = format!("excel-{}", fingerprint);
    let cached = CachedMerge {
        repo: repo.to_path_buf(),
        file: file.to_string(),
        extension,
        fingerprint,
        base: base.clone(),
        current: current.clone(),
        incoming: incoming.clone(),
        result: result.clone(),
        conflicts: conflicts.clone(),
        operations: operations.clone(),
    };
    let mut store = sessions().lock().map_err(|_| Error::Git("Excel 合并缓存不可用".into()))?;
    store.retain(|_, item| item.repo != repo || item.file != file);
    store.insert(session_id.clone(), cached);
    Ok(ExcelMergePreview {
        session_id,
        base_side,
        base,
        current: display_current,
        incoming: display_incoming,
        truncated: result.truncated,
        result: Some(result),
        conflicts,
        operations,
    })
}

/// Apply the edited preview and stage the resolved workbook.
pub fn resolve_excel(repo: &Path, file: &str, session_id: &str, edits: &[ExcelMergeCellEdit]) -> Result<(), Error> {
    let file = check_path(file)?;
    let mut store = sessions().lock().map_err(|_| Error::Git("Excel 合并缓存不可用".into()))?;
    let session = store
        .get(session_id)
        .cloned()
        .ok_or_else(|| Error::Git("Excel 合并预览已过期，请重新打开".into()))?;
    if session.repo != repo || session.file != file {
        return Err(Error::Git("Excel 合并预览与当前文件不匹配".into()));
    }
    let fingerprint = fingerprint(
        &read_stage(repo, &file, 1)?,
        &read_stage(repo, &file, 2)?,
        &read_stage(repo, &file, 3)?,
    );
    if fingerprint != session.fingerprint {
        return Err(Error::Git("Excel 冲突内容已变化，请重新生成预览".into()));
    }
    let edit_keys = edits
        .iter()
        .filter(|edit| edit.operation.is_none())
        .map(|edit| format!("{}:{}:{}", edit.sheet, edit.row, edit.col))
        .collect::<HashSet<_>>();
    let operation_coverage = edits
        .iter()
        .filter_map(|edit| {
            let operation_id = edit.operation.as_deref()?;
            let operation = session.operations.iter().find(|operation| operation.id == operation_id)?;
            Some((operation.sheet.clone(), operation.kind.clone(), operation.row, operation.col))
        })
        .collect::<Vec<_>>();
    for conflict in &session.conflicts {
        let key = format!("{}:{}:{}", conflict.sheet, conflict.row, conflict.col);
        let covered = operation_coverage.iter().any(|(sheet, kind, row, col)| {
            *sheet == conflict.sheet
                && ((kind.starts_with("row") && *row == Some(conflict.row))
                    || (kind.starts_with("column") && *col == Some(conflict.col))
                    || (kind.starts_with("sheet") && conflict.kind == "sheet"))
        });
        if !edit_keys.contains(&key) && !covered {
            return Err(Error::Git(format!("仍有未处理的单元格冲突 {}!{}", conflict.sheet, cell_ref(conflict.row, conflict.col))));
        }
    }
    let mut result = session.result.clone();
    let mut deleted_sheets = HashSet::new();
    for edit in edits {
        if edit.operation.is_some() { continue; }
        if edit.row == 0 && edit.col == 0 {
            if session.conflicts.iter().any(|conflict| conflict.sheet == edit.sheet && conflict.row == 0 && conflict.col == 0 && (conflict.current.contains("Sheet") || conflict.incoming.contains("Sheet"))) {
                let delete = edit.value.is_empty() || edit.value == "__DELETE_SHEET__";
                if delete {
                    deleted_sheets.insert(edit.sheet.clone());
                }
                // A sheet conflict is resolved by keeping the previewed sheet or deleting it.
                // The marker cell is only a UI address and must never be written into Excel.
                continue;
            }
        }
        let Some(sheet) = result.sheets.iter_mut().find(|sheet| sheet.name == edit.sheet) else {
            return Err(Error::Git(format!("合并结果缺少 Sheet {}", edit.sheet)));
        };
        set_cell(sheet, edit.row as usize, edit.col as usize, edit.value.clone());
    }
    for edit in edits.iter().filter(|edit| edit.operation.is_some()) {
        apply_operation_decision(&mut result, &session, edit)?;
    }
    let edited_operations = edits.iter().filter_map(|edit| edit.operation.as_deref()).collect::<HashSet<_>>();
    for operation in &session.operations {
        if edited_operations.contains(operation.id.as_str()) { continue; }
        match operation.kind.as_str() {
            "rowDeleted" => {
                if let Some(key) = operation.key.as_deref() {
                    remove_result_row(&mut result, &operation.sheet, key);
                }
            }
            "columnDeleted" => {
                if let Some(key) = operation.key.as_deref() {
                    remove_result_column(&mut result, &operation.sheet, key);
                }
            }
            "sheetDeleted" => result.sheets.retain(|sheet| sheet.name != operation.sheet),
            _ => {}
        }
    }
    result.sheets.retain(|sheet| !deleted_sheets.contains(&sheet.name));
    let template = read_stage(repo, &file, 2)?.or_else(|| read_stage(repo, &file, 3).ok().flatten());
    let bytes = write_workbook(&result, session.current.as_ref(), &session.extension, repo, &file, template.as_deref())?;
    let full = repo.join(&file);
    std::fs::write(&full, bytes).map_err(|source| Error::Read { path: file.to_string(), source })?;
    run(repo, &["--literal-pathspecs", "add", "--", &file])?;
    store.remove(session_id);
    Ok(())
}

fn operation(kind: &str, sheet: &str, detail: &str, row: Option<u32>, col: Option<u32>, key: Option<String>) -> ExcelMergeOperation {
    ExcelMergeOperation { id: String::new(), kind: kind.into(), sheet: sheet.into(), detail: detail.into(), row, col, key }
}

fn apply_operation_decision(result: &mut ExcelWorkbook, session: &CachedMerge, edit: &ExcelMergeCellEdit) -> Result<(), Error> {
    let Some(operation_id) = edit.operation.as_deref() else { return Ok(()) };
    let Some(operation) = session.operations.iter().find(|operation| operation.id == operation_id) else {
        return Err(Error::Git(format!("Excel 合并操作不存在 {operation_id}")));
    };
    let source = edit.source.as_deref().unwrap_or("empty");
    let source_book = source_book(&session.base, &session.current, &session.incoming, source);
    if operation.kind.starts_with("sheet") {
        let source_sheet = source_book.and_then(|book| book.sheets.iter().find(|sheet| sheet.name == operation.sheet));
        let index = result.sheets.iter().position(|sheet| sheet.name == operation.sheet).unwrap_or(result.sheets.len());
        result.sheets.retain(|sheet| sheet.name != operation.sheet);
        if let Some(source_sheet) = source_sheet {
            result.sheets.insert(index.min(result.sheets.len()), source_sheet.clone());
        }
        return Ok(());
    }
    let Some(result_sheet) = result.sheets.iter_mut().find(|sheet| sheet.name == operation.sheet) else { return Ok(()) };
    let source_sheet = source_book.and_then(|book| book.sheets.iter().find(|sheet| sheet.name == operation.sheet));
    if operation.kind.starts_with("row") {
        let key = operation.key.as_deref();
        let source_row = match (source_sheet, key) {
            (Some(sheet), Some(key)) => row_index(sheet, header_row(sheet), key).map(|row| (sheet, row)),
            (Some(sheet), None) => operation.row.map(|row| row as usize).filter(|row| *row < sheet.rows.len()).map(|row| (sheet, row)),
            _ => None,
        };
        if let Some((source_sheet, source_row)) = source_row {
            let result_header = header_row(result_sheet);
            let cols = result_sheet.cols.max(result_sheet.rows.iter().map(Vec::len).max().unwrap_or(0)).max(result_sheet.rows.get(result_header).map_or(0, Vec::len));
            let values = (0..cols)
                .map(|col| {
                    let column_key = column_key_at(result_sheet, result_header, col);
                    column_index(source_sheet, header_row(source_sheet), &column_key)
                        .map(|source_col| cell_at(Some(source_sheet), source_row, source_col))
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            if let Some(target_row) = key.and_then(|key| row_index(result_sheet, result_header, key)) {
                result_sheet.rows[target_row] = values;
            } else if let Some(target_row) = operation.row.map(|row| row as usize) {
                result_sheet.rows.insert(target_row.min(result_sheet.rows.len()), values);
            } else {
                result_sheet.rows.push(values);
            }
        } else if let Some(key) = key {
            if let Some(target_row) = row_index(result_sheet, header_row(result_sheet), key) {
                result_sheet.rows.remove(target_row);
            }
        } else if let Some(target_row) = operation.row.map(|row| row as usize) {
            if target_row < result_sheet.rows.len() { result_sheet.rows.remove(target_row); }
        }
        return Ok(());
    }
    if operation.kind.starts_with("column") {
        let key = operation.key.as_deref();
        let source_column = match (source_sheet, key) {
            (Some(sheet), Some(key)) => column_index(sheet, header_row(sheet), key).map(|col| (sheet, col)),
            (Some(sheet), None) => operation.col.map(|col| col as usize).filter(|col| *col < sheet.cols.max(sheet.rows.iter().map(Vec::len).max().unwrap_or(0))).map(|col| (sheet, col)),
            _ => None,
        };
        let result_header = header_row(result_sheet);
        if let Some((source_sheet, source_col)) = source_column {
            let target_col = key
                .and_then(|key| column_index(result_sheet, result_header, key))
                .or_else(|| operation.col.map(|col| col as usize).filter(|col| *col < result_sheet.cols.max(result_sheet.rows.iter().map(Vec::len).max().unwrap_or(0))));
            let Some(target_col) = target_col else { return Ok(()) };
            let source_header = header_row(source_sheet);
            if result_sheet.rows.len() <= result_header {
                result_sheet.rows.resize(result_header + 1, Vec::new());
            }
            let values = (0..result_sheet.rows.len())
                .map(|row| {
                    if row <= result_header {
                        if row <= source_header && row < source_sheet.rows.len() {
                            cell_at(Some(source_sheet), row, source_col)
                        } else {
                            String::new()
                        }
                    } else {
                        let row_key = row_identity(result_sheet, result_header, row);
                        row_index(source_sheet, source_header, &row_key)
                            .map(|source_row| cell_at(Some(source_sheet), source_row, source_col))
                            .unwrap_or_default()
                    }
                })
                .collect::<Vec<_>>();
            for (row, value) in values.into_iter().enumerate() {
                set_cell(result_sheet, row, target_col, value);
            }
        } else if let Some(key) = key {
            if let Some(target_col) = column_index(result_sheet, result_header, key) {
                remove_column(result_sheet, target_col);
            }
        } else if let Some(target_col) = operation.col.map(|col| col as usize) {
            if target_col < result_sheet.cols.max(result_sheet.rows.iter().map(Vec::len).max().unwrap_or(0)) {
                remove_column(result_sheet, target_col);
            }
        }
    }
    Ok(())
}

fn remove_result_row(result: &mut ExcelWorkbook, sheet_name: &str, key: &str) {
    let Some(sheet) = result.sheets.iter_mut().find(|sheet| sheet.name == sheet_name) else { return };
    let header = header_row(sheet);
    if let Some(row) = row_index(sheet, header, key) {
        if row > header && row < sheet.rows.len() { sheet.rows.remove(row); }
    }
}

fn remove_result_column(result: &mut ExcelWorkbook, sheet_name: &str, key: &str) {
    let Some(sheet) = result.sheets.iter_mut().find(|sheet| sheet.name == sheet_name) else { return };
    let header = header_row(sheet);
    if let Some(col) = column_index(sheet, header, key) {
        remove_column(sheet, col);
    }
}

fn remove_column(sheet: &mut ExcelSheetGrid, col: usize) {
    for row in &mut sheet.rows {
        if col < row.len() { row.remove(col); }
    }
    sheet.cols = sheet.cols.saturating_sub(1);
}

fn source_book<'a>(base: &'a Option<ExcelWorkbook>, current: &'a Option<ExcelWorkbook>, incoming: &'a Option<ExcelWorkbook>, source: &str) -> Option<&'a ExcelWorkbook> {
    match source {
        "base" => base.as_ref(),
        "current" | "ours" => current.as_ref(),
        "incoming" | "theirs" => incoming.as_ref(),
        _ => None,
    }
}

fn row_identity(sheet: &ExcelSheetGrid, header: usize, row: usize) -> String {
    let raw = sheet.rows.get(row).and_then(|row| row.first()).map(String::as_str).unwrap_or_default();
    let normalized = normalize_key(raw);
    if normalized.is_empty() { format!("@row:{}", row.saturating_sub(header + 1)) } else { format!("{normalized}#{}", occurrence_before(sheet, header, row, &normalized)) }
}

fn read_stage(repo: &Path, file: &str, stage: u8) -> Result<Option<Vec<u8>>, Error> {
    let source = ExcelSource::Stage { stage };
    let bytes = read_side(repo, file, Some(&source))?;
    if bytes.too_large {
        return Err(Error::Git(format!("Excel 文件超过 {} MB，无法合并", MAX_MERGE_BYTES / 1_000_000)));
    }
    Ok(bytes.bytes)
}

fn parse_optional(extension: &str, bytes: Option<&[u8]>) -> Result<Option<ExcelWorkbook>, Error> {
    bytes
        .map(|bytes| parse_workbook(extension, bytes).map_err(Error::Git))
        .transpose()
}

fn fingerprint(base: &Option<Vec<u8>>, ours: &Option<Vec<u8>>, theirs: &Option<Vec<u8>>) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for bytes in [base, ours, theirs] {
        bytes.hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

fn build_merge(
    base: Option<&ExcelWorkbook>,
    current: Option<&ExcelWorkbook>,
    incoming: Option<&ExcelWorkbook>,
    base_side: &str,
) -> (ExcelWorkbook, Vec<ExcelMergeConflict>, Vec<ExcelMergeOperation>) {
    let selected_current = if base_side == "theirs" { incoming } else { current };
    let selected_incoming = if base_side == "theirs" { current } else { incoming };
    let mut names = Vec::new();
    for book in [selected_current, selected_incoming, base] {
        for sheet in book.into_iter().flat_map(|book| book.sheets.iter()) {
            if !names.iter().any(|name| name == &sheet.name) {
                names.push(sheet.name.clone());
            }
        }
    }
    let mut sheets = Vec::new();
    let mut conflicts = Vec::new();
    let mut operations = Vec::new();
    for name in names {
        let old = base.and_then(|book| book.sheets.iter().find(|sheet| sheet.name == name));
        let current_sheet = selected_current.and_then(|book| book.sheets.iter().find(|sheet| sheet.name == name));
        let incoming_sheet = selected_incoming.and_then(|book| book.sheets.iter().find(|sheet| sheet.name == name));
        if name.starts_with('#') {
            if let Some(sheet) = current_sheet.or(incoming_sheet).or(old) {
                sheets.push(sheet.clone());
            }
            continue;
        }
        match (current_sheet, incoming_sheet, old) {
            (None, Some(sheet), None) => {
                operations.push(operation("sheetAdded", &name, "传入分支新增 Sheet", None, None, None));
                sheets.push(sheet.clone());
            }
            (Some(sheet), None, None) => {
                operations.push(operation("sheetAdded", &name, "当前分支新增 Sheet", None, None, None));
                sheets.push(sheet.clone());
            }
            (Some(sheet), None, Some(old_sheet)) if sheet_equal(sheet, old_sheet) => {
                operations.push(operation("sheetDeleted", &name, "传入分支删除 Sheet", None, None, None));
            }
            (Some(sheet), None, _) => {
                operations.push(operation("sheetConflict", &name, "当前 Sheet 有修改，传入分支删除了 Sheet", None, None, None));
                sheets.push(sheet.clone());
                conflicts.push(ExcelMergeConflict { sheet: name.clone(), row: 0, col: 0, base: "".into(), current: "当前 Sheet".into(), incoming: "删除 Sheet".into(), kind: "sheet".into() });
            }
            (None, Some(sheet), Some(old_sheet)) if sheet_equal(sheet, old_sheet) => {
                operations.push(operation("sheetDeleted", &name, "当前分支删除 Sheet", None, None, None));
            }
            (None, Some(sheet), _) => {
                operations.push(operation("sheetConflict", &name, "传入 Sheet 有修改，当前分支删除了 Sheet", None, None, None));
                sheets.push(sheet.clone());
                conflicts.push(ExcelMergeConflict { sheet: name.clone(), row: 0, col: 0, base: "".into(), current: "删除 Sheet".into(), incoming: "传入 Sheet".into(), kind: "sheet".into() });
            }
            (Some(current_sheet), Some(incoming_sheet), _) => {
                let (merged, mut sheet_conflicts, mut sheet_ops) = merge_sheet(&name, old, current_sheet, incoming_sheet);
                conflicts.append(&mut sheet_conflicts);
                operations.append(&mut sheet_ops);
                sheets.push(merged);
            }
            (None, None, _) => {}
        }
    }
    let truncated = base.is_some_and(|book| book.truncated)
        || current.is_some_and(|book| book.truncated)
        || incoming.is_some_and(|book| book.truncated);
    (ExcelWorkbook { sheets, truncated }, conflicts, operations)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineStatus {
    Normal,
    AddedBoth,
    AddedCurrent,
    AddedIncoming,
    DeletedBoth,
    AutoDeletedCurrent,
    AutoDeletedIncoming,
    ConflictDeletedCurrent,
    ConflictDeletedIncoming,
}

impl LineStatus {
    fn kept_side(self) -> Option<&'static str> {
        match self {
            LineStatus::AutoDeletedCurrent | LineStatus::ConflictDeletedCurrent => Some("incoming"),
            LineStatus::AutoDeletedIncoming | LineStatus::ConflictDeletedIncoming => Some("current"),
            LineStatus::DeletedBoth => Some("base"),
            _ => None,
        }
    }

    fn is_conflict_delete(self) -> bool {
        matches!(self, LineStatus::ConflictDeletedCurrent | LineStatus::ConflictDeletedIncoming)
    }
}

fn upsert_conflict(conflicts: &mut Vec<ExcelMergeConflict>, sheet: &str, row: u32, col: u32, base: String, current: String, incoming: String, kind: &str) {
    if let Some(existing) = conflicts.iter_mut().find(|item| item.sheet == sheet && item.row == row && item.col == col) {
        existing.kind = kind.into();
    } else {
        conflicts.push(ExcelMergeConflict { sheet: sheet.into(), row, col, base, current, incoming, kind: kind.into() });
    }
}

fn column_equal_to_base(sheet: &ExcelSheetGrid, base: &ExcelSheetGrid, key: &str) -> bool {
    let header = header_row(sheet);
    let base_header = header_row(base);
    let (Some(col), Some(base_col)) = (column_index(sheet, header, key), column_index(base, base_header, key)) else { return false };
    if cell_at(Some(sheet), header, col) != cell_at(Some(base), base_header, base_col) {
        return false;
    }
    for row_key in row_keys(base) {
        if let Some(row) = row_index(sheet, header, &row_key) {
            let base_value = row_index(base, base_header, &row_key).map(|row| cell_at(Some(base), row, base_col)).unwrap_or_default();
            if cell_at(Some(sheet), row, col) != base_value {
                return false;
            }
        }
    }
    for row_key in row_keys(sheet) {
        if row_index(base, base_header, &row_key).is_none() {
            if let Some(row) = row_index(sheet, header, &row_key) {
                if !cell_at(Some(sheet), row, col).is_empty() {
                    return false;
                }
            }
        }
    }
    true
}

fn merge_sheet(
    name: &str,
    base: Option<&ExcelSheetGrid>,
    current: &ExcelSheetGrid,
    incoming: &ExcelSheetGrid,
) -> (ExcelSheetGrid, Vec<ExcelMergeConflict>, Vec<ExcelMergeOperation>) {
    let base_header = base.map(header_row).unwrap_or(0);
    let current_header = header_row(current);
    let incoming_header = header_row(incoming);
    let header = current_header.max(incoming_header).max(base_header);
    let columns = union_columns(base, current, incoming, header);
    let rows = union_rows(base, current, incoming, header);
    let mut conflicts = Vec::new();
    let mut operations = Vec::new();

    struct ColEntry {
        key: String,
        status: LineStatus,
        base_col: Option<usize>,
        current_col: Option<usize>,
        incoming_col: Option<usize>,
    }
    struct RowEntry {
        key: String,
        status: LineStatus,
        base_row: Option<usize>,
        current_row: Option<usize>,
        incoming_row: Option<usize>,
    }

    let col_entries = columns
        .iter()
        .map(|key| {
            let base_col = base.and_then(|sheet| column_index(sheet, base_header, key));
            let current_col = column_index(current, current_header, key);
            let incoming_col = column_index(incoming, incoming_header, key);
            let status = match (base_col.is_some(), current_col.is_some(), incoming_col.is_some()) {
                (true, true, true) => LineStatus::Normal,
                (true, false, true) => {
                    if base.is_some_and(|sheet| column_equal_to_base(incoming, sheet, key)) { LineStatus::AutoDeletedCurrent } else { LineStatus::ConflictDeletedCurrent }
                }
                (true, true, false) => {
                    if base.is_some_and(|sheet| column_equal_to_base(current, sheet, key)) { LineStatus::AutoDeletedIncoming } else { LineStatus::ConflictDeletedIncoming }
                }
                (true, false, false) => LineStatus::DeletedBoth,
                (false, true, false) => LineStatus::AddedCurrent,
                (false, false, true) => LineStatus::AddedIncoming,
                (false, true, true) => LineStatus::AddedBoth,
                (false, false, false) => LineStatus::Normal,
            };
            ColEntry { key: key.clone(), status, base_col, current_col, incoming_col }
        })
        .collect::<Vec<_>>();

    let row_entries = rows
        .iter()
        .map(|key| {
            let base_row = base.and_then(|sheet| row_index(sheet, base_header, key));
            let current_row = row_index(current, current_header, key);
            let incoming_row = row_index(incoming, incoming_header, key);
            let status = match (base_row.is_some(), current_row.is_some(), incoming_row.is_some()) {
                (true, true, true) => LineStatus::Normal,
                (true, false, true) => {
                    let unchanged = base.is_some_and(|sheet| rows_equal_shared(incoming, incoming_row.unwrap(), sheet, base_row.unwrap()));
                    if unchanged { LineStatus::AutoDeletedCurrent } else { LineStatus::ConflictDeletedCurrent }
                }
                (true, true, false) => {
                    let unchanged = base.is_some_and(|sheet| rows_equal_shared(current, current_row.unwrap(), sheet, base_row.unwrap()));
                    if unchanged { LineStatus::AutoDeletedIncoming } else { LineStatus::ConflictDeletedIncoming }
                }
                (true, false, false) => LineStatus::DeletedBoth,
                (false, true, false) => LineStatus::AddedCurrent,
                (false, false, true) => LineStatus::AddedIncoming,
                (false, true, true) => LineStatus::AddedBoth,
                (false, false, false) => LineStatus::Normal,
            };
            RowEntry { key: key.clone(), status, base_row, current_row, incoming_row }
        })
        .collect::<Vec<_>>();

    let side_sheet = |side: &str| -> Option<&ExcelSheetGrid> {
        match side {
            "base" => base,
            "current" => Some(current),
            "incoming" => Some(incoming),
            _ => None,
        }
    };
    let kept_col = |entry: &ColEntry, side: &str| -> Option<usize> {
        match side {
            "base" => entry.base_col,
            "current" => entry.current_col,
            "incoming" => entry.incoming_col,
            _ => None,
        }
    };
    let kept_row = |entry: &RowEntry, side: &str| -> Option<usize> {
        match side {
            "base" => entry.base_row,
            "current" => entry.current_row,
            "incoming" => entry.incoming_row,
            _ => None,
        }
    };
    let data_cell = |sheet: Option<&ExcelSheetGrid>, col: Option<usize>, row: Option<usize>| -> String {
        match (sheet, col, row) {
            (Some(sheet), Some(col), Some(row)) => cell_at(Some(sheet), row, col),
            _ => String::new(),
        }
    };
    let header_cell = |sheet: Option<&ExcelSheetGrid>, col: Option<usize>, row: usize| -> String {
        match (sheet, col) {
            (Some(sheet), Some(col)) if row <= header_row(sheet) && row < sheet.rows.len() => cell_at(Some(sheet), row, col),
            _ => String::new(),
        }
    };

    let mut result_rows = Vec::with_capacity(header + 1 + row_entries.len());
    for row in 0..=header {
        let mut values = Vec::with_capacity(col_entries.len());
        for (col_index, col_entry) in col_entries.iter().enumerate() {
            if let Some(kept) = col_entry.status.kept_side() {
                let value = header_cell(side_sheet(kept), kept_col(col_entry, kept), row);
                if col_entry.status.is_conflict_delete() {
                    let base_value = header_cell(base, col_entry.base_col, row);
                    if value != base_value {
                        let current_value = header_cell(Some(current), col_entry.current_col, row);
                        let incoming_value = header_cell(Some(incoming), col_entry.incoming_col, row);
                        upsert_conflict(&mut conflicts, name, row as u32, col_index as u32, base_value, current_value, incoming_value, "column");
                    }
                }
                values.push(value);
            } else {
                let base_value = header_cell(base, col_entry.base_col, row);
                let current_value = header_cell(Some(current), col_entry.current_col, row);
                let incoming_value = header_cell(Some(incoming), col_entry.incoming_col, row);
                let (value, conflict) = merge_value(&base_value, &current_value, &incoming_value);
                if let Some((base_value, current_value, incoming_value)) = conflict {
                    upsert_conflict(&mut conflicts, name, row as u32, col_index as u32, base_value, current_value, incoming_value, "cell");
                }
                values.push(value);
            }
        }
        result_rows.push(values);
    }

    for (out_row, row_entry) in row_entries.iter().enumerate() {
        let result_row = header + 1 + out_row;
        let mut values = Vec::with_capacity(col_entries.len());
        for (col_index, col_entry) in col_entries.iter().enumerate() {
            if let Some(kept) = col_entry.status.kept_side() {
                let kept_sheet = side_sheet(kept);
                let kept_col_index = kept_col(col_entry, kept);
                let kept_row_index = kept_row(row_entry, kept);
                let value = data_cell(kept_sheet, kept_col_index, kept_row_index);
                if col_entry.status.is_conflict_delete() && !matches!(row_entry.status, LineStatus::AutoDeletedCurrent | LineStatus::AutoDeletedIncoming | LineStatus::DeletedBoth | LineStatus::ConflictDeletedCurrent | LineStatus::ConflictDeletedIncoming) {
                    let base_value = data_cell(base, col_entry.base_col, row_entry.base_row);
                    if value != base_value {
                        let current_value = data_cell(Some(current), col_entry.current_col, row_entry.current_row);
                        let incoming_value = data_cell(Some(incoming), col_entry.incoming_col, row_entry.incoming_row);
                        upsert_conflict(&mut conflicts, name, result_row as u32, col_index as u32, base_value, current_value, incoming_value, "column");
                    }
                }
                values.push(value);
                continue;
            }
            if let Some(kept) = row_entry.status.kept_side() {
                let kept_sheet = side_sheet(kept);
                let kept_row_index = kept_row(row_entry, kept);
                let kept_col_index = kept_col(col_entry, kept);
                let value = data_cell(kept_sheet, kept_col_index, kept_row_index);
                if row_entry.status.is_conflict_delete() {
                    let base_value = data_cell(base, col_entry.base_col, row_entry.base_row);
                    if value != base_value {
                        let current_value = data_cell(Some(current), col_entry.current_col, row_entry.current_row);
                        let incoming_value = data_cell(Some(incoming), col_entry.incoming_col, row_entry.incoming_row);
                        upsert_conflict(&mut conflicts, name, result_row as u32, col_index as u32, base_value, current_value, incoming_value, "row");
                    }
                }
                values.push(value);
                continue;
            }
            let base_value = data_cell(base, col_entry.base_col, row_entry.base_row);
            let current_value = data_cell(Some(current), col_entry.current_col, row_entry.current_row);
            let incoming_value = data_cell(Some(incoming), col_entry.incoming_col, row_entry.incoming_row);
            let (value, conflict) = merge_value(&base_value, &current_value, &incoming_value);
            if let Some((base_value, current_value, incoming_value)) = conflict {
                upsert_conflict(&mut conflicts, name, result_row as u32, col_index as u32, base_value, current_value, incoming_value, "cell");
            }
            values.push(value);
        }
        result_rows.push(values);
    }

    let mut row_conflict_rows = HashSet::new();
    for (out_row, row_entry) in row_entries.iter().enumerate() {
        if !matches!(row_entry.status, LineStatus::Normal | LineStatus::AddedBoth) {
            continue;
        }
        let (current_changed, incoming_changed, same_content) = match row_entry.status {
            LineStatus::Normal => {
                let (Some(base_row), Some(current_row), Some(incoming_row)) = (row_entry.base_row, row_entry.current_row, row_entry.incoming_row) else { continue };
                let Some(base_sheet) = base else { continue };
                (
                    !rows_equal_shared(current, current_row, base_sheet, base_row),
                    !rows_equal_shared(incoming, incoming_row, base_sheet, base_row),
                    rows_equal_shared(current, current_row, incoming, incoming_row),
                )
            }
            LineStatus::AddedBoth => {
                let (Some(current_row), Some(incoming_row)) = (row_entry.current_row, row_entry.incoming_row) else { continue };
                (true, true, rows_equal_shared(current, current_row, incoming, incoming_row))
            }
            _ => (false, false, true),
        };
        if current_changed && incoming_changed && !same_content {
            row_conflict_rows.insert(out_row);
        }
    }
    for (out_row, row_entry) in row_entries.iter().enumerate() {
        if !row_conflict_rows.contains(&out_row) {
            continue;
        }
        let result_row = header + 1 + out_row;
        for (col_index, col_entry) in col_entries.iter().enumerate() {
            if !matches!(col_entry.status, LineStatus::Normal | LineStatus::AddedBoth) {
                continue;
            }
            let base_value = data_cell(base, col_entry.base_col, row_entry.base_row);
            let current_value = data_cell(Some(current), col_entry.current_col, row_entry.current_row);
            let incoming_value = data_cell(Some(incoming), col_entry.incoming_col, row_entry.incoming_row);
            if current_value != incoming_value {
                upsert_conflict(&mut conflicts, name, result_row as u32, col_index as u32, base_value, current_value, incoming_value, "row");
            }
        }
    }

    for (col_index, col_entry) in col_entries.iter().enumerate() {
        if !matches!(col_entry.status, LineStatus::Normal | LineStatus::AddedBoth) {
            continue;
        }
        let mut current_rows = HashSet::new();
        let mut incoming_rows = HashSet::new();
        let mut entries = Vec::new();
        for (out_row, row_entry) in row_entries.iter().enumerate() {
            if row_entry.status != LineStatus::Normal || row_conflict_rows.contains(&out_row) {
                continue;
            }
            let base_value = data_cell(base, col_entry.base_col, row_entry.base_row);
            let current_value = data_cell(Some(current), col_entry.current_col, row_entry.current_row);
            let incoming_value = data_cell(Some(incoming), col_entry.incoming_col, row_entry.incoming_row);
            let current_changed = current_value != base_value;
            let incoming_changed = incoming_value != base_value;
            if current_changed {
                current_rows.insert(out_row);
            }
            if incoming_changed {
                incoming_rows.insert(out_row);
            }
            entries.push((out_row, base_value, current_value, incoming_value, current_changed || incoming_changed));
        }
        if current_rows.is_empty() || incoming_rows.is_empty() {
            continue;
        }
        for (out_row, base_value, current_value, incoming_value, changed) in entries {
            if !changed || current_value == incoming_value {
                continue;
            }
            let result_row = header + 1 + out_row;
            upsert_conflict(&mut conflicts, name, result_row as u32, col_index as u32, base_value, current_value, incoming_value, "column");
        }
    }

    for (out_row, row_entry) in row_entries.iter().enumerate() {
        let result_row = (header + 1 + out_row) as u32;
        match row_entry.status {
            LineStatus::AddedCurrent | LineStatus::AddedIncoming => {
                let is_current = row_entry.status == LineStatus::AddedCurrent;
                let side_sheet = if is_current { Some(current) } else { Some(incoming) };
                let side_row = if is_current { row_entry.current_row } else { row_entry.incoming_row };
                let has_new_column_value = col_entries.iter().any(|col_entry| {
                    col_entry.base_col.is_none() && {
                        let col = if is_current { col_entry.current_col } else { col_entry.incoming_col };
                        !data_cell(side_sheet, col, side_row).is_empty()
                    }
                });
                let kind = if has_new_column_value { "rowAddedDifferentColumns" } else { "rowAddedSameColumns" };
                let detail = if has_new_column_value { format!("新增行 {}（含新增列）", row_entry.key) } else { format!("新增行 {}（原有列）", row_entry.key) };
                operations.push(operation(kind, name, &detail, Some(result_row), None, Some(row_entry.key.clone())));
            }
            LineStatus::AutoDeletedCurrent | LineStatus::AutoDeletedIncoming => {
                operations.push(operation("rowDeleted", name, &format!("删除行 {}", row_entry.key), Some(result_row), None, Some(row_entry.key.clone())));
            }
            LineStatus::DeletedBoth => {
                operations.push(operation("rowDeleted", name, &format!("删除行 {}（两侧均删除）", row_entry.key), Some(result_row), None, Some(row_entry.key.clone())));
            }
            LineStatus::ConflictDeletedCurrent => {
                operations.push(operation("rowConflict", name, &format!("删除行 {}（当前版本删除，传入版本修改）", row_entry.key), Some(result_row), None, Some(row_entry.key.clone())));
            }
            LineStatus::ConflictDeletedIncoming => {
                operations.push(operation("rowConflict", name, &format!("删除行 {}（传入版本删除，当前版本修改）", row_entry.key), Some(result_row), None, Some(row_entry.key.clone())));
            }
            LineStatus::Normal | LineStatus::AddedBoth => {}
        }
    }

    for (col_index, col_entry) in col_entries.iter().enumerate() {
        match col_entry.status {
            LineStatus::AddedCurrent | LineStatus::AddedIncoming => {
                let is_current = col_entry.status == LineStatus::AddedCurrent;
                let side_sheet = if is_current { Some(current) } else { Some(incoming) };
                let side_col = if is_current { col_entry.current_col } else { col_entry.incoming_col };
                let has_new_row_value = row_entries.iter().any(|row_entry| {
                    row_entry.base_row.is_none() && {
                        let row = if is_current { row_entry.current_row } else { row_entry.incoming_row };
                        !data_cell(side_sheet, side_col, row).is_empty()
                    }
                });
                let kind = if has_new_row_value { "columnAddedDifferentRows" } else { "columnAddedSameRows" };
                let detail = if has_new_row_value { format!("新增列 {}（含新增行）", display_column(&col_entry.key, col_index)) } else { format!("新增列 {}（原有行）", display_column(&col_entry.key, col_index)) };
                operations.push(operation(kind, name, &detail, None, Some(col_index as u32), Some(col_entry.key.clone())));
            }
            LineStatus::AddedBoth => {
                let detail = format!("新增列 {}（两侧同时新增）", display_column(&col_entry.key, col_index));
                operations.push(operation("columnAddedBoth", name, &detail, None, Some(col_index as u32), Some(col_entry.key.clone())));
            }
            LineStatus::AutoDeletedCurrent | LineStatus::AutoDeletedIncoming => {
                let detail = format!("删除列 {}", display_column(&col_entry.key, col_index));
                operations.push(operation("columnDeleted", name, &detail, None, Some(col_index as u32), Some(col_entry.key.clone())));
            }
            LineStatus::DeletedBoth => {
                let detail = format!("删除列 {}（两侧均删除）", display_column(&col_entry.key, col_index));
                operations.push(operation("columnDeleted", name, &detail, None, Some(col_index as u32), Some(col_entry.key.clone())));
            }
            LineStatus::ConflictDeletedCurrent => {
                let detail = format!("删除列 {}（当前版本删除，传入版本修改）", display_column(&col_entry.key, col_index));
                operations.push(operation("columnConflict", name, &detail, None, Some(col_index as u32), Some(col_entry.key.clone())));
            }
            LineStatus::ConflictDeletedIncoming => {
                let detail = format!("删除列 {}（传入版本删除，当前版本修改）", display_column(&col_entry.key, col_index));
                operations.push(operation("columnConflict", name, &detail, None, Some(col_index as u32), Some(col_entry.key.clone())));
            }
            LineStatus::Normal => {}
        }
    }

    let cols = col_entries.len();
    for row in &mut result_rows {
        row.resize(cols, String::new());
    }
    (ExcelSheetGrid { name: name.into(), start_row: current.start_row, start_col: current.start_col, cols, rows: result_rows }, conflicts, operations)
}

fn header_row(sheet: &ExcelSheetGrid) -> usize {
    sheet.rows.iter().take(12).position(|row| {
        row.first().is_some_and(|value| value.trim().eq_ignore_ascii_case("id")) && row.iter().skip(1).any(|value| !value.trim().is_empty())
    }).unwrap_or(0)
}

fn union_columns(base: Option<&ExcelSheetGrid>, current: &ExcelSheetGrid, incoming: &ExcelSheetGrid, _header: usize) -> Vec<String> {
    let base_keys = base.map(column_keys).unwrap_or_default();
    let current_keys = column_keys(current);
    let incoming_keys = column_keys(incoming);
    ordered_union(&base_keys, &current_keys, &incoming_keys)
}

fn union_rows(base: Option<&ExcelSheetGrid>, current: &ExcelSheetGrid, incoming: &ExcelSheetGrid, _header: usize) -> Vec<String> {
    let base_keys = base.map(row_keys).unwrap_or_default();
    let current_keys = row_keys(current);
    let incoming_keys = row_keys(incoming);
    ordered_union(&base_keys, &current_keys, &incoming_keys)
}

fn column_key_at(sheet: &ExcelSheetGrid, header: usize, col: usize) -> String {
    let raw = sheet.rows.get(header).and_then(|row| row.get(col)).cloned().unwrap_or_default();
    let key = normalize_header(&raw);
    if key.is_empty() { format!("@col:{col}") } else { key }
}

fn column_keys(sheet: &ExcelSheetGrid) -> Vec<String> {
    let row = sheet.rows.get(header_row(sheet));
    (0..sheet.cols.max(row.map_or(0, Vec::len)))
        .map(|index| column_key_at(sheet, header_row(sheet), index))
        .collect()
}

fn row_keys(sheet: &ExcelSheetGrid) -> Vec<String> {
    let header = header_row(sheet);
    ((header + 1)..sheet.rows.len())
        .map(|row| {
            let raw = sheet.rows[row].first().cloned().unwrap_or_default();
            let key = normalize_key(&raw);
            if key.is_empty() {
                format!("@row:{}", row.saturating_sub(header + 1))
            } else {
                format!("{key}#{}", occurrence_before(sheet, header, row, &key))
            }
        })
        .collect()
}

/// Keep the base sequence stable and insert branch-only runs before the next
/// base key seen by that branch. Multiple keys in one run keep their original
/// order instead of being reversed by repeated insertion at the same anchor.
fn ordered_union(base: &[String], current: &[String], incoming: &[String]) -> Vec<String> {
    let base_set: HashSet<String> = base.iter().cloned().collect();
    let mut seen: HashSet<String> = base_set.clone();
    let mut attached: HashMap<String, Vec<String>> = HashMap::new();
    let mut tail: Vec<String> = Vec::new();

    for keys in [current, incoming] {
        for (index, key) in keys.iter().enumerate() {
            if seen.contains(key) {
                continue;
            }
            let anchor = keys[index + 1..]
                .iter()
                .find(|candidate| base_set.contains(*candidate))
                .cloned();
            match anchor {
                Some(anchor_key) => attached.entry(anchor_key).or_default().push(key.clone()),
                None => tail.push(key.clone()),
            }
            seen.insert(key.clone());
        }
    }

    let mut result = Vec::with_capacity(seen.len());
    for key in base {
        if let Some(items) = attached.remove(key) {
            result.extend(items);
        }
        result.push(key.clone());
    }
    result.extend(tail);
    result
}

fn occurrence_before(sheet: &ExcelSheetGrid, header: usize, row: usize, key: &str) -> usize {
    let mut count = 0;
    for index in (header + 1)..=row {
        if normalize_key(sheet.rows[index].first().map(String::as_str).unwrap_or_default()) == key {
            count += 1;
        }
    }
    count
}

fn row_index(sheet: &ExcelSheetGrid, header: usize, key: &str) -> Option<usize> {
    for row in (header + 1)..sheet.rows.len() {
        let raw = sheet.rows[row].first().cloned().unwrap_or_default();
        let normalized = normalize_key(&raw);
        let identity = if normalized.is_empty() {
            format!("@row:{}", row.saturating_sub(header + 1))
        } else {
            format!("{normalized}#{}", occurrence_before(sheet, header, row, &normalized))
        };
        if identity == key {
            return Some(row);
        }
    }
    None
}

fn column_index(sheet: &ExcelSheetGrid, header: usize, key: &str) -> Option<usize> {
    let row = sheet.rows.get(header).or_else(|| sheet.rows.get(header_row(sheet)))?;
    for index in 0..sheet.cols.max(row.len()) {
        let raw = row.get(index).cloned().unwrap_or_default();
        let normalized = normalize_header(&raw);
        let identity = if normalized.is_empty() { format!("@col:{index}") } else { normalized };
        if identity == key {
            return Some(index);
        }
    }
    None
}

fn cell_at(sheet: Option<&ExcelSheetGrid>, row: usize, col: usize) -> String {
    sheet.and_then(|sheet| sheet.rows.get(row)).and_then(|row| row.get(col)).cloned().unwrap_or_default()
}

fn set_cell(sheet: &mut ExcelSheetGrid, row: usize, col: usize, value: String) {
    if sheet.rows.len() <= row {
        sheet.rows.resize_with(row + 1, Vec::new);
    }
    if sheet.rows[row].len() <= col {
        sheet.rows[row].resize(col + 1, String::new());
    }
    sheet.rows[row][col] = value;
    sheet.cols = sheet.cols.max(col + 1);
}

fn merge_value(base: &str, current: &str, incoming: &str) -> (String, Option<(String, String, String)>) {
    if current == incoming {
        return (current.into(), None);
    }
    if current == base {
        return (incoming.into(), None);
    }
    if incoming == base {
        return (current.into(), None);
    }
    if base.is_empty() {
        if current.is_empty() {
            return (incoming.into(), None);
        }
        if incoming.is_empty() {
            return (current.into(), None);
        }
    }
    (current.into(), Some((base.into(), current.into(), incoming.into())))
}

/// Compare only headers that exist on both sides. Structural column additions
/// and deletions are handled by column operations and must not turn every data
/// row into a row conflict.
fn rows_equal_shared(left: &ExcelSheetGrid, left_row: usize, right: &ExcelSheetGrid, right_row: usize) -> bool {
    let left_header = header_row(left);
    let right_header = header_row(right);
    let left_headers = left.rows.get(left_header).cloned().unwrap_or_default();
    let right_headers = right.rows.get(right_header).cloned().unwrap_or_default();
    let mut compared = false;
    for (left_col, header) in left_headers.iter().enumerate() {
        let normalized = normalize_header(header);
        if normalized.is_empty() { continue; }
        let Some(right_col) = right_headers.iter().position(|value| normalize_header(value) == normalized) else { continue };
        compared = true;
        if cell_at(Some(left), left_row, left_col) != cell_at(Some(right), right_row, right_col) { return false; }
    }
    compared || left_headers.is_empty() && right_headers.is_empty()
}

fn sheet_equal(left: &ExcelSheetGrid, right: &ExcelSheetGrid) -> bool {
    left.cols == right.cols && left.rows.len() == right.rows.len() && left.rows == right.rows
}

fn normalize_key(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() { return String::new(); }
    if let Ok(number) = value.parse::<f64>() {
        if number.is_finite() && number.fract() == 0.0 {
            return format!("{number:.0}");
        }
        if number.is_finite() {
            return format!("{number:.15}").trim_end_matches('0').trim_end_matches('.').to_string();
        }
    }
    value.to_string()
}

fn normalize_header(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

fn display_column(key: &str, index: usize) -> String {
    if key.starts_with("@col:") { return format!("第{}列", index + 1); }
    key.to_string()
}

fn cell_ref(row: u32, col: u32) -> String {
    let mut name = String::new();
    let mut current = col + 1;
    while current > 0 {
        let rest = (current - 1) % 26;
        name.insert(0, (b'A' + rest as u8) as char);
        current = (current - 1) / 26;
    }
    format!("{}{}", name, row + 1)
}

fn write_workbook(book: &ExcelWorkbook, current: Option<&ExcelWorkbook>, extension: &str, repo: &Path, file: &str, template: Option<&[u8]>) -> Result<Vec<u8>, Error> {
    if let Some(template) = template {
        if let Ok(bytes) = write_preserved_workbook(book, current, extension, template, file) {
            return Ok(bytes);
        }
    }
    write_minimal_workbook(book, extension, repo, file)
}

fn write_minimal_workbook(book: &ExcelWorkbook, extension: &str, repo: &Path, file: &str) -> Result<Vec<u8>, Error> {
    let mut cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(&mut cursor);
    let options = SimpleFileOptions::default();
    let macro_enabled = extension == "xlsm";
    let mut content_types = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#);
    content_types.push_str(&format!(r#"<Override PartName="/xl/workbook.xml" ContentType="{}"/>"#, if macro_enabled { "application/vnd.ms-excel.sheet.macroEnabled.main+xml" } else { "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml" }));
    for index in 0..book.sheets.len() {
        content_types.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#, index + 1));
    }
    if macro_enabled {
        if let Some(vba) = copy_vba_part(repo, file)? {
            writer.start_file("xl/vbaProject.bin", options).map_err(zip_error)?;
            writer.write_all(&vba).map_err(|source| Error::Read { path: file.into(), source })?;
            content_types.push_str(r#"<Override PartName="/xl/vbaProject.bin" ContentType="application/vnd.ms-office.vbaProject"/>"#);
        }
    }
    content_types.push_str("</Types>");
    add_zip(&mut writer, "[Content_Types].xml", &content_types, options)?;
    add_zip(&mut writer, "_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#, options)?;
    let mut workbook = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#);
    let mut rels = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for (index, sheet) in book.sheets.iter().enumerate() {
        workbook.push_str(&format!(r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#, xml_escape(&sheet.name), index + 1, index + 1));
        rels.push_str(&format!(r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{}.xml"/>"#, index + 1, index + 1));
    }
    if macro_enabled && has_vba_part(repo, file)? {
        let relation_id = book.sheets.len() + 1;
        rels.push_str(&format!(r#"<Relationship Id="rId{}" Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin"/>"#, relation_id));
    }
    workbook.push_str("</sheets></workbook>");
    rels.push_str("</Relationships>");
    add_zip(&mut writer, "xl/workbook.xml", &workbook, options)?;
    add_zip(&mut writer, "xl/_rels/workbook.xml.rels", &rels, options)?;
    for (index, sheet) in book.sheets.iter().enumerate() {
        let xml = sheet_xml(sheet);
        add_zip(&mut writer, &format!("xl/worksheets/sheet{}.xml", index + 1), &xml, options)?;
    }
    writer.finish().map_err(zip_error)?;
    Ok(cursor.into_inner())
}

/// Keep the original OOXML package whenever possible.  Calamine is used for
/// the merge model, while the package copy retains styles, dimensions,
/// drawings, workbook properties and VBA parts that are outside the preview.
fn write_preserved_workbook(book: &ExcelWorkbook, current: Option<&ExcelWorkbook>, extension: &str, template: &[u8], file: &str) -> Result<Vec<u8>, Error> {
    let mut archive = ZipArchive::new(Cursor::new(template.to_vec())).map_err(|error| Error::Git(error.to_string()))?;
    let mut entries = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| Error::Git(error.to_string()))?;
        if entry.is_dir() { continue; }
        let name = entry.name().map_err(|error| Error::Git(error.to_string()))?.to_string();
        let mut body = Vec::new();
        entry.read_to_end(&mut body).map_err(|source| Error::Read { path: name.clone(), source })?;
        entries.push((name, body));
    }
    let workbook_xml = ensure_relationships_namespace(
        &entries.iter().find(|(name, _)| name == "xl/workbook.xml").map(|(_, body)| String::from_utf8_lossy(body).to_string())
            .ok_or_else(|| Error::Git("Excel 工作簿缺少 xl/workbook.xml".into()))?,
    );
    let rels_xml = entries.iter().find(|(name, _)| name == "xl/_rels/workbook.xml.rels").map(|(_, body)| String::from_utf8_lossy(body).to_string())
        .ok_or_else(|| Error::Git("Excel 工作簿缺少关系文件".into()))?;
    let content_xml = entries.iter().find(|(name, _)| name == "[Content_Types].xml").map(|(_, body)| String::from_utf8_lossy(body).to_string())
        .ok_or_else(|| Error::Git("Excel 工作簿缺少内容类型".into()))?;
    let original_sheets = xml_tags(&workbook_xml, "sheet");
    let relationships = xml_tags(&rels_xml, "Relationship");
    let mut by_name = HashMap::new();
    let mut tags_by_name = HashMap::new();
    let mut by_id = HashMap::new();
    for tag in original_sheets {
        let Some(name) = xml_attr(&tag, "name").map(|value| xml_unescape(&value)) else { continue };
        tags_by_name.insert(name.clone(), tag.clone());
        let Some(id) = xml_attr(&tag, "r:id") else { continue };
        let Some(rel) = relationships.iter().find(|rel| xml_attr(rel, "Id").as_deref() == Some(id.as_str())) else { continue };
        let Some(target) = xml_attr(rel, "Target") else { continue };
        let path = if target.starts_with('/') { target.trim_start_matches('/').to_string() } else { format!("xl/{target}") };
        by_id.insert(id.clone(), (target, path.clone()));
        by_name.insert(name, (id, path));
    }
    let mut next_sheet_number = entries.iter().filter_map(|(name, _)| {
        let prefix = "xl/worksheets/sheet";
        name.strip_prefix(prefix)?.strip_suffix(".xml")?.parse::<usize>().ok()
    }).max().unwrap_or(0) + 1;
    let mut used_ids = relationships.iter().filter_map(|tag| xml_attr(tag, "Id")).collect::<HashSet<_>>();
    let mut next_relation = 1usize;
    while used_ids.contains(&format!("rId{next_relation}")) { next_relation += 1; }
    let mut desired = Vec::new();
    for sheet in &book.sheets {
        if let Some((id, path)) = by_name.get(&sheet.name) {
            desired.push((sheet.clone(), id.clone(), path.clone(), false));
        } else {
            let id = loop {
                let candidate = format!("rId{next_relation}");
                next_relation += 1;
                if used_ids.insert(candidate.clone()) { break candidate; }
            };
            let path = format!("xl/worksheets/sheet{next_sheet_number}.xml");
            next_sheet_number += 1;
            desired.push((sheet.clone(), id, path, true));
        }
    }
    let mut next_sheet_id = original_sheets_max_id(&tags_by_name).unwrap_or(0) + 1;
    let mut sheet_tags = String::new();
    for (sheet, id, _, is_new) in &desired {
        if !*is_new {
            if let Some(tag) = tags_by_name.get(&sheet.name) {
                sheet_tags.push_str(tag);
                continue;
            }
        }
        sheet_tags.push_str(&format!(r#"<sheet name="{}" sheetId="{}" r:id="{}"/>"#, xml_escape(&sheet.name), next_sheet_id, xml_escape(id)));
        next_sheet_id += 1;
    }
    let new_workbook_xml = replace_xml_section(&workbook_xml, "<sheets>", "</sheets>", &format!("<sheets>{sheet_tags}</sheets>"))?;
    let mut new_rels_xml = rels_xml.clone();
    for (_, id, path, is_new) in &desired {
        if !*is_new { continue; }
        let target = path.strip_prefix("xl/").unwrap_or(path);
        new_rels_xml = new_rels_xml.replace("</Relationships>", &format!(r#"<Relationship Id="{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="{}"/></Relationships>"#, xml_escape(id), xml_escape(target)));
    }
    let mut new_content_xml = content_xml.clone();
    for (_, _, path, is_new) in &desired {
        if !*is_new { continue; }
        new_content_xml = new_content_xml.replace("</Types>", &format!(r#"<Override PartName="/{}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#, path));
    }
    let mut replacements = HashMap::<String, Vec<u8>>::new();
    replacements.insert("xl/workbook.xml".into(), new_workbook_xml.into_bytes());
    replacements.insert("xl/_rels/workbook.xml.rels".into(), new_rels_xml.into_bytes());
    replacements.insert("[Content_Types].xml".into(), new_content_xml.into_bytes());
    for (sheet, id, path, is_new) in desired {
        let old_xml = entries.iter().find(|(name, _)| name == &path).map(|(_, body)| String::from_utf8_lossy(body).to_string());
        let old_current = current.and_then(|book| book.sheets.iter().find(|candidate| candidate.name == sheet.name));
        let xml = if is_new || old_xml.is_none() {
            sheet_xml(&sheet)
        } else {
            preserved_sheet_xml(&old_xml.unwrap(), &sheet, old_current)
        };
        replacements.insert(path, xml.into_bytes());
        let _ = id;
    }
    let mut cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(&mut cursor);
    let options = SimpleFileOptions::default();
    let mut written: HashSet<String> = HashSet::new();
    for (name, body) in entries {
        if let Some(replacement) = replacements.get(&name) {
            add_zip_bytes(&mut writer, &name, replacement, options)?;
        } else {
            add_zip_bytes(&mut writer, &name, &body, options)?;
        }
        written.insert(name);
    }
    for (name, body) in replacements {
        if !written.contains(&name) { add_zip_bytes(&mut writer, &name, &body, options)?; }
    }
    writer.finish().map_err(zip_error)?;
    let _ = extension;
    let _ = file;
    Ok(cursor.into_inner())
}

fn add_zip_bytes(writer: &mut ZipWriter<&mut Cursor<Vec<u8>>>, name: &str, body: &[u8], options: SimpleFileOptions) -> Result<(), Error> {
    writer.start_file(name, options).map_err(zip_error)?;
    writer.write_all(body).map_err(|source| Error::Read { path: name.into(), source })
}

fn xml_tags(xml: &str, name: &str) -> Vec<String> {
    let needle = format!("<{name} ");
    let mut output = Vec::new();
    let mut offset = 0;
    while let Some(start) = xml[offset..].find(&needle) {
        let start = offset + start;
        let Some(end) = xml[start..].find('>') else { break };
        output.push(xml[start..start + end + 1].to_string());
        offset = start + end + 1;
    }
    output
}

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')?;
    Some(tag[start..start + end].to_string())
}

fn replace_xml_section(xml: &str, open: &str, close: &str, replacement: &str) -> Result<String, Error> {
    let start = xml.find(open).ok_or_else(|| Error::Git(format!("Excel XML 缺少 {open}")))?;
    let end = xml[start..].find(close).map(|end| start + end + close.len()).ok_or_else(|| Error::Git(format!("Excel XML 缺少 {close}")))?;
    let mut result = String::with_capacity(xml.len() + replacement.len());
    result.push_str(&xml[..start]);
    result.push_str(replacement);
    result.push_str(&xml[end..]);
    Ok(result)
}

fn original_sheets_max_id(tags: &HashMap<String, String>) -> Option<u32> {
    tags.values().filter_map(|tag| xml_attr(tag, "sheetId").and_then(|value| value.parse::<u32>().ok())).max()
}

fn ensure_relationships_namespace(xml: &str) -> String {
    let Some(workbook_start) = xml.find("<workbook") else { return xml.to_string() };
    let Some(open_end_rel) = xml[workbook_start..].find('>') else { return xml.to_string() };
    let open_end = workbook_start + open_end_rel;
    let open = &xml[workbook_start..open_end];
    if open.contains("xmlns:r=") {
        return xml.to_string();
    }
    let mut result = String::with_capacity(xml.len() + 96);
    result.push_str(xml[..open_end].trim_end());
    result.push_str(r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#);
    result.push_str(&xml[open_end..]);
    result
}

fn preserved_sheet_xml(old_xml: &str, sheet: &ExcelSheetGrid, current: Option<&ExcelSheetGrid>) -> String {
    let Some(data_start) = old_xml.find("<sheetData") else { return sheet_xml(sheet) };
    let Some(data_open_end) = old_xml[data_start..].find('>') else { return sheet_xml(sheet) };
    let data_open_end = data_start + data_open_end + 1;
    let Some(data_end_rel) = old_xml[data_open_end..].find("</sheetData>") else { return sheet_xml(sheet) };
    let data_end = data_open_end + data_end_rel;
    let cells = xml_cells(&old_xml[data_open_end..data_end]);
    let mut styles = HashMap::<usize, String>::new();
    let mut numeric_columns = HashSet::<usize>::new();
    for (reference, raw) in &cells {
        if let Some(col) = reference_column(reference) {
            if let Some(style) = xml_attr(raw, "s") { styles.entry(col).or_insert(style); }
            if raw_cell_is_numeric(raw) { numeric_columns.insert(col); }
        }
    }
    let output_header = header_row(sheet);
    let template_header = current.map(header_row).unwrap_or(0);
    let template_columns = (0..sheet.cols.max(sheet.rows.get(output_header).map_or(0, Vec::len)))
        .map(|col| {
            let key = column_key_at(sheet, output_header, col);
            let template_col = current.and_then(|grid| column_index(grid, template_header, &key));
            (key, template_col)
        })
        .collect::<Vec<_>>();
    let mut data = String::new();
    for (output_row, row) in sheet.rows.iter().enumerate() {
        let template_row = current.and_then(|grid| {
            if output_row <= output_header {
                (output_row <= template_header && output_row < grid.rows.len()).then_some(output_row)
            } else {
                let key = row_identity(sheet, output_header, output_row);
                row_index(grid, template_header, &key)
            }
        });
        let mut cells_xml = String::new();
        for col_index in 0..sheet.cols.max(row.len()) {
            let value = row.get(col_index).cloned().unwrap_or_default();
            let reference = cell_ref(sheet.start_row + output_row as u32, sheet.start_col + col_index as u32);
            let template_col = template_columns.get(col_index).and_then(|(_, col)| *col);
            let old_reference = match (current, template_row, template_col) {
                (Some(grid), Some(template_row), Some(template_col)) => Some(cell_ref(grid.start_row + template_row as u32, grid.start_col + template_col as u32)),
                _ => None,
            };
            let old_raw = old_reference.as_deref().and_then(|reference| cells.get(reference));
            let same_template_value = match (current, template_row, template_col) {
                (Some(grid), Some(template_row), Some(template_col)) => cell_at(Some(grid), template_row, template_col) == value,
                _ => false,
            };
            if same_template_value {
                if let Some(raw) = old_raw {
                    cells_xml.push_str(&rewrite_cell_reference(raw, &reference));
                    continue;
                }
            }
            if value.is_empty() {
                continue;
            }
            let style = old_raw.and_then(|raw| xml_attr(raw, "s")).or_else(|| template_col.and_then(|col| styles.get(&col).cloned()));
            let numeric = old_raw.is_some_and(|raw| raw_cell_is_numeric(raw))
                || (old_raw.is_none() && template_col.is_some_and(|col| numeric_columns.contains(&col)));
            if numeric && is_numeric_literal(&value) {
                cells_xml.push_str(&numeric_cell_xml(&reference, style.as_deref(), &value));
            } else {
                cells_xml.push_str(&inline_cell_xml(&reference, style.as_deref(), &value));
            }
        }
        if !cells_xml.is_empty() { data.push_str(&format!(r#"<row r="{}">{}</row>"#, sheet.start_row + output_row as u32 + 1, cells_xml)); }
    }
    let mut result = String::with_capacity(old_xml.len() + data.len());
    result.push_str(&old_xml[..data_open_end]);
    result.push_str(&data);
    result.push_str(&old_xml[data_end..]);
    result
}

fn rewrite_cell_reference(raw: &str, reference: &str) -> String {
    let Some(start) = raw.find("r=\"") else { return raw.to_string() };
    let value_start = start + 3;
    let Some(end) = raw[value_start..].find('"') else { return raw.to_string() };
    let mut result = String::with_capacity(raw.len());
    result.push_str(&raw[..value_start]);
    result.push_str(reference);
    result.push_str(&raw[value_start + end..]);
    result
}

fn raw_cell_is_numeric(raw: &str) -> bool {
    let open_end = raw.find('>').unwrap_or(raw.len());
    let open = &raw[..open_end];
    match xml_attr(open, "t").as_deref() {
        Some("n") => true,
        Some(_) => false,
        None => raw.contains("<v>") || raw.contains("<v "),
    }
}

fn is_numeric_literal(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.len() > 1 && trimmed.starts_with('0') && !trimmed.starts_with("0.") {
        return false;
    }
    if trimmed.len() > 2 && trimmed.starts_with("-0") && !trimmed.starts_with("-0.") {
        return false;
    }
    trimmed.parse::<f64>().is_ok_and(|number| number.is_finite())
}

fn numeric_cell_xml(reference: &str, style: Option<&str>, value: &str) -> String {
    let style = style.map(|style| format!(r#" s="{}""#, xml_escape(style))).unwrap_or_default();
    format!(r#"<c r="{}"{}><v>{}</v></c>"#, reference, style, xml_escape(value.trim()))
}

fn xml_cells(xml: &str) -> HashMap<String, String> {
    let mut output = HashMap::new();
    let mut offset = 0;
    while let Some(start_rel) = xml[offset..].find("<c ") {
        let start = offset + start_rel;
        let Some(open_end_rel) = xml[start..].find('>') else { break };
        let open_end = start + open_end_rel + 1;
        let Some(reference) = xml_attr(&xml[start..open_end], "r") else { offset = open_end; continue };
        let end = if xml[start..open_end].ends_with("/>") { open_end } else { xml[open_end..].find("</c>").map(|end| open_end + end + 4).unwrap_or(open_end) };
        output.insert(reference, xml[start..end].to_string());
        offset = end;
    }
    output
}

fn reference_column(reference: &str) -> Option<usize> {
    let letters = reference.chars().take_while(|ch| ch.is_ascii_alphabetic()).collect::<String>();
    if letters.is_empty() { return None; }
    let mut number = 0usize;
    for ch in letters.bytes() { number = number * 26 + (ch.to_ascii_uppercase() - b'A' + 1) as usize; }
    Some(number - 1)
}

fn inline_cell_xml(reference: &str, style: Option<&str>, value: &str) -> String {
    let style = style.map(|style| format!(r#" s="{}""#, xml_escape(style))).unwrap_or_default();
    format!(r#"<c r="{}"{} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, reference, style, xml_escape(value))
}

fn add_zip(writer: &mut ZipWriter<&mut Cursor<Vec<u8>>>, name: &str, body: &str, options: SimpleFileOptions) -> Result<(), Error> {
    writer.start_file(name, options).map_err(zip_error)?;
    writer.write_all(body.as_bytes()).map_err(|source| Error::Read { path: name.into(), source })
}

fn sheet_xml(sheet: &ExcelSheetGrid) -> String {
    let mut xml = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
    for (row_index, row) in sheet.rows.iter().enumerate() {
        let mut cells = String::new();
        for (col_index, value) in row.iter().enumerate() {
            if value.is_empty() { continue; }
            let reference = cell_ref(row_index as u32, col_index as u32);
            cells.push_str(&format!(r#"<c r="{}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, reference, xml_escape(value)));
        }
        if !cells.is_empty() {
            xml.push_str(&format!(r#"<row r="{}">{}</row>"#, row_index + 1, cells));
        }
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

fn xml_escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn xml_unescape(value: &str) -> String {
    value.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn zip_error(error: zip::result::ZipError) -> Error {
    Error::Git(format!("Excel 写入失败: {error}"))
}

fn has_vba_part(repo: &Path, file: &str) -> Result<bool, Error> {
    Ok(copy_vba_part(repo, file)?.is_some())
}

fn copy_vba_part(repo: &Path, file: &str) -> Result<Option<Vec<u8>>, Error> {
    let full = repo.join(file);
    let bytes = std::fs::read(&full).map_err(|source| Error::Read { path: file.into(), source })?;
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|error| Error::Git(error.to_string()))?;
    let Ok(mut entry) = archive.by_name("xl/vbaProject.bin") else { return Ok(None) };
    let mut output = Vec::new();
    entry.read_to_end(&mut output).map_err(|source| Error::Read { path: file.into(), source })?;
    Ok(Some(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_union_keeps_branch_insertions_next_to_base_rows() {
        let base = ["k1", "k2", "k3", "k4", "k5", "k6"];
        let current = ["k1", "k1-local", "k2", "k3", "k4", "k4-local", "k5", "k6"];
        let incoming = ["k1", "k2", "k3", "k3-remote", "k4", "k5", "k6", "k6-remote"];
        assert_eq!(
            ordered_union(&base.map(String::from), &current.map(String::from), &incoming.map(String::from)),
            ["k1", "k1-local", "k2", "k3", "k3-remote", "k4", "k4-local", "k5", "k6", "k6-remote"]
                .map(String::from),
        );
    }

    #[test]
    fn ordered_union_preserves_order_for_two_insertions_at_one_anchor() {
        let base = ["k1", "k2"];
        let current = ["k1", "local-a", "local-b", "k2"];
        let incoming = ["k1", "remote-a", "remote-b", "k2"];
        assert_eq!(
            ordered_union(&base.map(String::from), &current.map(String::from), &incoming.map(String::from)),
            ["k1", "local-a", "local-b", "remote-a", "remote-b", "k2"].map(String::from),
        );
    }

    #[test]
    fn merge_result_uses_the_same_inserted_row_order_as_diff() {
        let base = book(sheet(
            "Data",
            &[
                &["Key", "名称"],
                &["k1", "苹果"],
                &["k2", "香蕉"],
                &["k3", "橙子"],
                &["k4", "葡萄"],
                &["k5", "西瓜"],
                &["k6", "草莓"],
            ],
        ));
        let current = book(sheet(
            "Data",
            &[
                &["Key", "名称"],
                &["k1", "苹果"],
                &["k1-local", "本地新增1"],
                &["k2", "香蕉"],
                &["k3", "橙子"],
                &["k4", "葡萄"],
                &["k4-local", "本地新增2"],
                &["k5", "西瓜"],
                &["k6", "草莓"],
            ],
        ));
        let incoming = book(sheet(
            "Data",
            &[
                &["Key", "名称"],
                &["k1", "苹果"],
                &["k2", "香蕉"],
                &["k3", "橙子"],
                &["k3-remote", "线上新增1"],
                &["k4", "葡萄"],
                &["k5", "西瓜"],
                &["k6", "草莓"],
                &["k6-remote", "线上新增2"],
            ],
        ));
        let (merged, conflicts, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        let ids: Vec<_> = merged.sheets[0].rows.iter().skip(1).map(|row| row[0].as_str()).collect();
        assert_eq!(ids, ["k1", "k1-local", "k2", "k3", "k3-remote", "k4", "k4-local", "k5", "k6", "k6-remote"]);
    }

    fn sheet(name: &str, rows: &[&[&str]]) -> ExcelSheetGrid {
        let cols = rows.iter().map(|row| row.len()).max().unwrap_or(0);
        ExcelSheetGrid {
            name: name.into(),
            start_row: 0,
            start_col: 0,
            cols,
            rows: rows.iter().map(|row| {
                let mut values = row.iter().map(|value| (*value).to_string()).collect::<Vec<_>>();
                values.resize(cols, String::new());
                values
            }).collect(),
        }
    }

    fn book(sheet: ExcelSheetGrid) -> ExcelWorkbook {
        ExcelWorkbook { sheets: vec![sheet], truncated: false }
    }

    #[test]
    fn inserted_columns_are_aligned_by_header_identity() {
        let base = book(sheet("Data", &[&["id", "value"], &["a", "1"]]));
        let current = book(sheet("Data", &[&["id", "note", "value"], &["a", "from-current", "1"]]));
        let incoming = book(sheet("Data", &[&["id", "value"], &["a", "2"]]));
        let (merged, conflicts, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        assert_eq!(merged.sheets[0].rows[0], vec!["id", "note", "value"]);
        assert_eq!(merged.sheets[0].rows[1], vec!["a", "from-current", "2"]);
    }

    #[test]
    fn current_only_sheet_is_added_without_a_conflict() {
        let base = book(sheet("Data", &[&["id"], &["a"]]));
        let current = ExcelWorkbook { sheets: vec![sheet("Data", &[&["id"], &["a"]]), sheet("New", &[&["id"], &["n"]])], truncated: false };
        let incoming = base.clone();
        let (merged, conflicts, operations) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        assert!(merged.sheets.iter().any(|sheet| sheet.name == "New"));
        assert!(operations.iter().any(|operation| operation.kind == "sheetAdded" && operation.sheet == "New"));
    }

    #[test]
    fn operation_choice_rewrites_an_added_column_from_the_selected_side() {
        let base = book(sheet("Data", &[&["id", "value"], &["a", "1"]]));
        let current = book(sheet("Data", &[&["id", "value", "local"], &["a", "1", "L"]]));
        let incoming = book(sheet("Data", &[&["id", "value", "remote"], &["a", "1", "R"]]));
        let (result, conflicts, mut operations) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        for (index, operation) in operations.iter_mut().enumerate() { operation.id = format!("op-{index}"); }
        let operation = operations.iter().find(|operation| operation.key.as_deref() == Some("remote")).unwrap().clone();
        let session = CachedMerge {
            repo: PathBuf::new(),
            file: String::new(),
            extension: "xlsx".into(),
            fingerprint: String::new(),
            base: Some(base),
            current: Some(current),
            incoming: Some(incoming),
            result: result.clone(),
            conflicts: Vec::new(),
            operations,
        };
        let mut selected = result;
        apply_operation_decision(&mut selected, &session, &ExcelMergeCellEdit {
            sheet: "Data".into(),
            row: 0,
            col: operation.col.unwrap_or(0),
            value: String::new(),
            source: Some("incoming".into()),
            operation: Some(operation.id),
        }).unwrap();
        assert_eq!(selected.sheets[0].rows[1][operation.col.unwrap_or(0) as usize], "R");
    }

    #[test]
    fn classifies_two_sides_editing_different_cells_in_one_row_as_row_conflicts() {
        let base = book(sheet("Data", &[&["Key", "Name", "Note"], &["k1", "base", "base"]]));
        let current = book(sheet("Data", &[&["Key", "Name", "Note"], &["k1", "local", "base"]]));
        let incoming = book(sheet("Data", &[&["Key", "Name", "Note"], &["k1", "base", "remote"]]));
        let (_, conflicts, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts.iter().all(|conflict| conflict.kind == "row"));
    }

    #[test]
    fn classifies_two_sides_editing_different_rows_in_one_column_as_column_conflicts() {
        let base = book(sheet("Data", &[&["Key", "Value"], &["k1", "1"], &["k2", "2"]]));
        let current = book(sheet("Data", &[&["Key", "Value"], &["k1", "local",], &["k2", "2"]]));
        let incoming = book(sheet("Data", &[&["Key", "Value"], &["k1", "1"], &["k2", "remote"]]));
        let (_, conflicts, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts.iter().all(|conflict| conflict.kind == "column"));
    }
    #[test]
    fn ordered_union_preserves_order_for_multiple_trailing_insertions() {
        let base = ["key", "名称", "数值"];
        let branch = ["key", "名称", "数值", "活动加成", "备注"];
        assert_eq!(
            ordered_union(&base.map(String::from), &branch.map(String::from), &branch.map(String::from)),
            branch.map(String::from),
        );
    }

    #[test]
    fn identical_both_added_column_is_not_a_conflict_and_keeps_order() {
        let base = book(sheet("Data", &[
            &["Key", "名称", "数值"],
            &["k1", "苹果", "10"],
            &["k2", "香蕉", "20"],
        ]));
        let current = book(sheet("Data", &[
            &["Key", "名称", "数值", "活动加成", "备注"],
            &["k1", "苹果", "10", "本地A", "一致1"],
            &["k2", "香蕉", "20", "本地B", "一致2"],
        ]));
        let incoming = book(sheet("Data", &[
            &["Key", "名称", "数值", "活动加成", "备注"],
            &["k1", "苹果", "10", "线上A", "一致1"],
            &["k2", "香蕉", "20", "线上B", "一致2"],
        ]));
        let (merged, conflicts, operations) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert_eq!(merged.sheets[0].rows[0], vec!["Key", "名称", "数值", "活动加成", "备注"]);
        assert_eq!(merged.sheets[0].rows[1][4], "一致1");
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts.iter().all(|conflict| conflict.col == 3 && conflict.kind == "column"));
        assert_eq!(operations.iter().filter(|operation| operation.kind == "columnAddedBoth").count(), 2);
    }

    #[test]
    fn both_added_row_does_not_flag_its_identical_key_cell() {
        let base = book(sheet("Data", &[&["Key", "Name"], &["k1", "base"]]));
        let current = book(sheet("Data", &[&["Key", "Name"], &["k1", "base"], &["k2", "local"]]));
        let incoming = book(sheet("Data", &[&["Key", "Name"], &["k1", "base"], &["k2", "remote"]]));
        let (merged, conflicts, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert_eq!(conflicts.len(), 1);
        let conflict = &conflicts[0];
        assert_eq!((conflict.row, conflict.col, conflict.kind.as_str(), conflict.base.as_str(), conflict.current.as_str(), conflict.incoming.as_str()), (2, 1, "row", "", "local", "remote"));
        assert_eq!(merged.sheets[0].rows[2], vec!["k2", "local"]);
    }

    #[test]
    fn delete_vs_modify_row_marks_only_modified_cells_and_auto_deletes_unmodified_row() {
        let base = book(sheet("Data", &[
            &["Key", "Name", "Count"],
            &["k1", "a", "1"],
            &["k2", "b", "2"],
            &["k3", "c", "3"],
        ]));
        let current = book(sheet("Data", &[
            &["Key", "Name", "Count"],
            &["k1", "a", "1"],
            &["k3", "c", "3"],
        ]));
        let incoming = book(sheet("Data", &[
            &["Key", "Name", "Count"],
            &["k1", "a", "1"],
            &["k2", "b-mod", "2"],
        ]));
        let (merged, conflicts, operations) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0].row, conflicts[0].col, conflicts[0].kind.as_str()), (2, 1, "row"));
        assert_eq!(merged.sheets[0].rows[2], vec!["k2", "b-mod", "2"]);
        assert_eq!(merged.sheets[0].rows[3], vec!["k3", "c", "3"]);
        assert!(operations.iter().any(|operation| operation.kind == "rowConflict" && operation.key.as_deref() == Some("k2#1")));
        assert!(operations.iter().any(|operation| operation.kind == "rowDeleted" && operation.key.as_deref() == Some("k3#1")));
    }

}
