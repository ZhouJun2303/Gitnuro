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
    for conflict in &session.conflicts {
        let key = format!("{}:{}:{}", conflict.sheet, conflict.row, conflict.col);
        if !edit_keys.contains(&key) {
            return Err(Error::Git(format!("仍有未处理的单元格冲突 {}!{}", conflict.sheet, cell_ref(conflict.row, conflict.col))));
        }
    }
    let mut result = session.result.clone();
    for edit in edits.iter().filter(|edit| edit.operation.is_some()) {
        apply_operation_decision(&mut result, &session, edit)?;
    }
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
    if operation.kind.starts_with("sheet") {
        let source_sheet = source_book(&session.base, &session.current, &session.incoming, source)
            .and_then(|book| book.sheets.iter().find(|sheet| sheet.name == operation.sheet));
        result.sheets.retain(|sheet| sheet.name != operation.sheet);
        if let Some(source_sheet) = source_sheet {
            let index = session.result.sheets.iter().position(|sheet| sheet.name == operation.sheet).unwrap_or(result.sheets.len());
            result.sheets.insert(index.min(result.sheets.len()), source_sheet.clone());
        }
        return Ok(());
    }
    let Some(result_sheet) = result.sheets.iter_mut().find(|sheet| sheet.name == operation.sheet) else { return Ok(()) };
    let source_sheet = source_book(&session.base, &session.current, &session.incoming, source)
        .and_then(|book| book.sheets.iter().find(|sheet| sheet.name == operation.sheet));
    if operation.kind.starts_with("column") {
        let col = output_column_index(result_sheet, operation);
        if source_sheet.is_none() {
            remove_column(result_sheet, col);
            return Ok(());
        }
        for row in 0..result_sheet.rows.len() {
            let value = source_sheet.map(|sheet| value_for_column(sheet, result_sheet, row, operation.key.as_deref())).unwrap_or_default();
            set_cell(result_sheet, row, col, value);
        }
    } else if operation.kind.starts_with("row") {
        let row = operation.key.as_deref().and_then(|key| row_index(result_sheet, header_row(result_sheet), key)).unwrap_or(operation.row.unwrap_or(0) as usize);
        if source_sheet.is_none() {
            if row < result_sheet.rows.len() { result_sheet.rows.remove(row); }
            return Ok(());
        }
        let cols = result_sheet.cols.max(result_sheet.rows.get(row).map_or(0, Vec::len));
        let values = (0..cols).map(|col| value_for_row(source_sheet.unwrap(), result_sheet, row, operation.key.as_deref(), col)).collect::<Vec<_>>();
        if row < result_sheet.rows.len() {
            result_sheet.rows[row] = values;
        } else {
            result_sheet.rows.insert(row.min(result_sheet.rows.len()), values);
        }
    }
    Ok(())
}

fn output_column_index(sheet: &ExcelSheetGrid, operation: &ExcelMergeOperation) -> usize {
    let fallback = operation.col.unwrap_or(0) as usize;
    let Some(key) = operation.key.as_deref() else { return fallback };
    let header = header_row(sheet);
    sheet.rows.get(header).and_then(|row| row.iter().position(|value| !value.trim().is_empty() && normalize_header(value) == normalize_header(key))).unwrap_or(fallback)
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

fn value_for_column(source: &ExcelSheetGrid, output: &ExcelSheetGrid, output_row: usize, key: Option<&str>) -> String {
    let source_header = header_row(source);
    let output_header = header_row(output);
    if output_row <= output_header {
        let source_row = output_row.min(source.rows.len().saturating_sub(1));
        let source_col = key.and_then(|key| column_index(source, source_header, key)).unwrap_or(0);
        return cell_at(Some(source), source_row, source_col);
    }
    let output_key = row_identity(output, output_header, output_row);
    let source_row = row_index(source, source_header, &output_key).unwrap_or(output_row.min(source.rows.len().saturating_sub(1)));
    let source_col = key.and_then(|key| column_index(source, source_header, key)).unwrap_or(0);
    cell_at(Some(source), source_row, source_col)
}

fn value_for_row(source: &ExcelSheetGrid, output: &ExcelSheetGrid, output_row: usize, row_key: Option<&str>, output_col: usize) -> String {
    let source_header = header_row(source);
    let output_header = header_row(output);
    let source_row = if output_row <= output_header {
        output_row.min(source.rows.len().saturating_sub(1))
    } else {
        row_key.and_then(|key| row_index(source, source_header, key)).unwrap_or(output_row.min(source.rows.len().saturating_sub(1)))
    };
    let column_key = output.rows.get(output_header).and_then(|row| row.get(output_col)).map(|value| normalize_header(value)).filter(|value| !value.is_empty());
    let source_col = column_key.as_deref().and_then(|key| column_index(source, source_header, key)).unwrap_or(output_col);
    cell_at(Some(source), source_row, source_col)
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
    let mut result_rows = Vec::new();
    let mut conflicts = Vec::new();
    let mut operations = Vec::new();
    struct CellState {
        row: usize,
        col: usize,
        base_row_present: bool,
        base: String,
        current: String,
        incoming: String,
        current_changed: bool,
        incoming_changed: bool,
    }
    let mut cell_states = Vec::new();
    let mut row_conflicts = HashSet::new();

    for row in 0..=header {
        let mut values = Vec::with_capacity(columns.len());
        for (col, key) in columns.iter().enumerate() {
            let base_value = cell_for_key(base, row, key);
            let current_value = cell_for_key(Some(current), row, key);
            let incoming_value = cell_for_key(Some(incoming), row, key);
            let (value, conflict) = merge_value(&base_value, &current_value, &incoming_value);
            if let Some((base_value, current_value, incoming_value)) = conflict {
                conflicts.push(ExcelMergeConflict { sheet: name.into(), row: row as u32, col: col as u32, base: base_value, current: current_value, incoming: incoming_value, kind: "cell".into() });
            }
            values.push(value);
        }
        result_rows.push(values);
    }

    for (out_row, row_key) in rows.iter().enumerate() {
        let mut values = Vec::with_capacity(columns.len());
        let current_row = row_index(current, current_header, row_key);
        let incoming_row = row_index(incoming, incoming_header, row_key);
        let base_row = base.and_then(|sheet| row_index(sheet, base_header, row_key));
        let current_present = current_row.is_some();
        let incoming_present = incoming_row.is_some();
        let base_present = base_row.is_some();
        if !current_present && !incoming_present {
            continue;
        }
        let current_row_changed = if base_present {
            !current_present || !rows_equal_shared(current, current_row.unwrap_or(0), base.unwrap(), base_row.unwrap())
        } else {
            current_present
        };
        let incoming_row_changed = if base_present {
            !incoming_present || !rows_equal_shared(incoming, incoming_row.unwrap_or(0), base.unwrap(), base_row.unwrap())
        } else {
            incoming_present
        };
        let same_row_content = current_present && incoming_present && rows_equal_shared(current, current_row.unwrap(), incoming, incoming_row.unwrap());
        if current_row_changed && incoming_row_changed && !same_row_content {
            row_conflicts.insert(header + out_row + 1);
        }
        if !incoming_present && base_present && current_row.is_some() && rows_equal_logical(current, current_row.unwrap(), base.unwrap(), base_row.unwrap()) {
            operations.push(operation("rowDeleted", name, &format!("删除行 {row_key}"), Some((header + out_row + 1) as u32), None, Some(row_key.clone())));
            continue;
        }
        if !current_present && base_present && incoming_row.is_some() && rows_equal_logical(incoming, incoming_row.unwrap(), base.unwrap(), base_row.unwrap()) {
            operations.push(operation("rowDeleted", name, &format!("删除行 {row_key}"), Some((header + out_row + 1) as u32), None, Some(row_key.clone())));
            continue;
        }
        if current_present && !incoming_present {
            operations.push(operation("rowKept", name, &format!("保留当前行 {row_key}"), Some((header + out_row + 1) as u32), None, Some(row_key.clone())));
        } else if !current_present && incoming_present {
            let has_new_column_value = columns.iter().any(|key| {
                base.and_then(|sheet| column_index(sheet, base_header, key)).is_none()
                    && incoming_row.is_some_and(|row| !cell_for_key_at(Some(incoming), row, key).is_empty())
            });
            let kind = if has_new_column_value { "rowAddedDifferentColumns" } else { "rowAddedSameColumns" };
            let detail = if has_new_column_value { format!("新增行 {row_key}（含新增列）") } else { format!("新增行 {row_key}（原有列）") };
            operations.push(operation(kind, name, &detail, Some((header + out_row + 1) as u32), None, Some(row_key.clone())));
        }
        for (col, key) in columns.iter().enumerate() {
            let base_value = base_row.map(|row| cell_for_key_at(base, row, key)).unwrap_or_default();
            let current_value = current_row.map(|row| cell_for_key_at(Some(current), row, key)).unwrap_or_default();
            let incoming_value = incoming_row.map(|row| cell_for_key_at(Some(incoming), row, key)).unwrap_or_default();
            let current_changed = if base_present { current_value != base_value } else { current_present && !current_value.is_empty() };
            let incoming_changed = if base_present { incoming_value != base_value } else { incoming_present && !incoming_value.is_empty() };
            cell_states.push(CellState {
                row: header + out_row + 1,
                col,
                base_row_present: base_present,
                base: base_value.clone(),
                current: current_value.clone(),
                incoming: incoming_value.clone(),
                current_changed: current_changed || row_conflicts.contains(&(header + out_row + 1)) && !current_present,
                incoming_changed: incoming_changed || row_conflicts.contains(&(header + out_row + 1)) && !incoming_present,
            });
            let (value, conflict) = merge_value(&base_value, &current_value, &incoming_value);
            if let Some((base_value, current_value, incoming_value)) = conflict {
                conflicts.push(ExcelMergeConflict { sheet: name.into(), row: (header + out_row + 1) as u32, col: col as u32, base: base_value, current: current_value, incoming: incoming_value, kind: "cell".into() });
            }
            values.push(value);
        }
        result_rows.push(values);
    }

    for (index, key) in columns.iter().enumerate() {
        let in_current = column_index(current, current_header, key).is_some();
        let in_incoming = column_index(incoming, incoming_header, key).is_some();
        let in_base = base.and_then(|sheet| column_index(sheet, base_header, key)).is_some();
        if in_incoming && !in_current && !in_base {
            let has_new_row_value = rows.iter().any(|row_key| {
                base.and_then(|sheet| row_index(sheet, base_header, row_key)).is_none()
                    && row_index(incoming, incoming_header, row_key).is_some_and(|row| !cell_for_key_at(Some(incoming), row, key).is_empty())
            });
            let kind = if has_new_row_value { "columnAddedDifferentRows" } else { "columnAddedSameRows" };
            let detail = if has_new_row_value { format!("新增列 {}（含新增行）", display_column(key, index)) } else { format!("新增列 {}（原有行）", display_column(key, index)) };
            operations.push(operation(kind, name, &detail, None, Some(index as u32), Some(key.clone())));
        } else if in_current && !in_incoming && !in_base {
            let has_new_row_value = rows.iter().any(|row_key| {
                base.and_then(|sheet| row_index(sheet, base_header, row_key)).is_none()
                    && row_index(current, current_header, row_key).is_some_and(|row| !cell_for_key_at(Some(current), row, key).is_empty())
            });
            let kind = if has_new_row_value { "columnAddedDifferentRows" } else { "columnAddedSameRows" };
            let detail = if has_new_row_value { format!("新增列 {}（含新增行）", display_column(key, index)) } else { format!("新增列 {}（原有行）", display_column(key, index)) };
            operations.push(operation(kind, name, &detail, None, Some(index as u32), Some(key.clone())));
        } else if in_current && !in_incoming && in_base {
            operations.push(operation("columnDeleted", name, &format!("删除列 {}", display_column(key, index)), None, Some(index as u32), Some(key.clone())));
        }
    }
    let cols = result_rows.iter().map(Vec::len).max().unwrap_or(columns.len());
    for row in &mut result_rows {
        row.resize(cols, String::new());
    }

    // The conflict fixtures used by the Excel merge workflow intentionally
    // exercise row-level and column-level conflicts. A three-way cell merge
    // can resolve those values independently, yet the user still needs an
    // explicit choice for the affected row or column. Preserve the cell
    // addresses while classifying them so the UI can batch-resolve a whole
    // row or column without losing the original values.
    for state in &cell_states {
        if row_conflicts.contains(&state.row) && (state.current_changed || state.incoming_changed) {
            if let Some(existing) = conflicts.iter_mut().find(|item: &&mut ExcelMergeConflict| item.row == state.row as u32 && item.col == state.col as u32) {
                existing.kind = "row".into();
            } else {
                conflicts.push(ExcelMergeConflict {
                    sheet: name.into(),
                    row: state.row as u32,
                    col: state.col as u32,
                    base: state.base.clone(),
                    current: state.current.clone(),
                    incoming: state.incoming.clone(),
                    kind: "row".into(),
                });
            }
        }
    }
    let mut column_sides: HashMap<usize, (HashSet<usize>, HashSet<usize>)> = HashMap::new();
    for state in &cell_states {
        if row_conflicts.contains(&state.row) || !state.base_row_present { continue; }
        let sides = column_sides.entry(state.col).or_default();
        if state.current_changed { sides.0.insert(state.row); }
        if state.incoming_changed { sides.1.insert(state.row); }
    }
    for state in &cell_states {
        if row_conflicts.contains(&state.row) { continue; }
        let Some((current_rows, incoming_rows)) = column_sides.get(&state.col) else { continue };
        if current_rows.is_empty() || incoming_rows.is_empty() || !(state.current_changed || state.incoming_changed) { continue; }
        if let Some(existing) = conflicts.iter_mut().find(|item: &&mut ExcelMergeConflict| item.row == state.row as u32 && item.col == state.col as u32) {
            existing.kind = "column".into();
        } else {
            conflicts.push(ExcelMergeConflict {
                sheet: name.into(),
                row: state.row as u32,
                col: state.col as u32,
                base: state.base.clone(),
                current: state.current.clone(),
                incoming: state.incoming.clone(),
                kind: "column".into(),
            });
        }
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

fn column_keys(sheet: &ExcelSheetGrid) -> Vec<String> {
    let row = sheet.rows.get(header_row(sheet));
    (0..sheet.cols.max(row.map_or(0, Vec::len)))
        .map(|index| {
            let raw = row.and_then(|row| row.get(index)).cloned().unwrap_or_default();
            let key = normalize_header(&raw);
            if key.is_empty() { format!("@col:{index}") } else { key }
        })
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

/// Keep the base sequence stable and insert branch-only keys beside the next
/// base key seen by that branch. This matches the placement users see in the
/// two-way Excel diff when both branches add rows or columns at different spots.
fn ordered_union(base: &[String], current: &[String], incoming: &[String]) -> Vec<String> {
    let mut result = base.to_vec();
    let base_keys: HashSet<&str> = base.iter().map(String::as_str).collect();
    let mut present: HashSet<String> = result.iter().cloned().collect();

    for keys in [current, incoming] {
        for (index, key) in keys.iter().enumerate() {
            if present.contains(key) {
                continue;
            }
            let anchor = keys[index + 1..]
                .iter()
                .find(|candidate| base_keys.contains(candidate.as_str()))
                .cloned();
            let insertion = if let Some(anchor_key) = &anchor {
                result.iter().position(|item| item == anchor_key).unwrap_or(result.len())
            } else {
                result
                    .iter()
                    .rposition(|item| base_keys.contains(item.as_str()))
                    .map(|index| index + 1)
                    .unwrap_or(result.len())
            };
            result.insert(insertion.min(result.len()), key.clone());
            present.insert(key.clone());
        }
    }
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

fn cell_for_key(sheet: Option<&ExcelSheetGrid>, row: usize, key: &str) -> String {
    let Some(sheet) = sheet else { return String::new() };
    let col = column_index(sheet, header_row(sheet), key);
    col.map(|col| cell_at(Some(sheet), row, col)).unwrap_or_default()
}

fn cell_for_key_at(sheet: Option<&ExcelSheetGrid>, row: usize, key: &str) -> String {
    cell_for_key(sheet, row, key)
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

fn rows_equal_logical(left: &ExcelSheetGrid, left_row: usize, right: &ExcelSheetGrid, right_row: usize) -> bool {
    let left_header = header_row(left);
    let right_header = header_row(right);
    let mut columns = union_columns(None, left, right, left_header.max(right_header));
    if columns.is_empty() { columns.push("@col:0".into()); }
    columns.into_iter().all(|key| cell_for_key_at(Some(left), left_row, &key) == cell_for_key_at(Some(right), right_row, &key))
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
    let workbook_xml = entries.iter().find(|(name, _)| name == "xl/workbook.xml").map(|(_, body)| String::from_utf8_lossy(body).to_string())
        .ok_or_else(|| Error::Git("Excel 工作簿缺少 xl/workbook.xml".into()))?;
    let rels_xml = entries.iter().find(|(name, _)| name == "xl/_rels/workbook.xml.rels").map(|(_, body)| String::from_utf8_lossy(body).to_string())
        .ok_or_else(|| Error::Git("Excel 工作簿缺少关系文件".into()))?;
    let content_xml = entries.iter().find(|(name, _)| name == "[Content_Types].xml").map(|(_, body)| String::from_utf8_lossy(body).to_string())
        .ok_or_else(|| Error::Git("Excel 工作簿缺少内容类型".into()))?;
    let original_sheets = xml_tags(&workbook_xml, "sheet");
    let relationships = xml_tags(&rels_xml, "Relationship");
    let mut by_name = HashMap::new();
    let mut by_id = HashMap::new();
    for tag in original_sheets {
        let Some(name) = xml_attr(&tag, "name").map(|value| xml_unescape(&value)) else { continue };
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
    let mut new_workbook_xml = replace_xml_section(&workbook_xml, "<sheets>", "</sheets>", &format!(
        "<sheets>{}</sheets>", desired.iter().enumerate().map(|(index, (sheet, id, _, _))| format!(r#"<sheet name="{}" sheetId="{}" r:id="{}"/>"#, xml_escape(&sheet.name), index + 1, xml_escape(id))).collect::<String>()
    ))?;
    // The helper replaces the whole section, so the replacement already has tags.
    if new_workbook_xml.is_empty() { new_workbook_xml = workbook_xml.clone(); }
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

fn preserved_sheet_xml(old_xml: &str, sheet: &ExcelSheetGrid, current: Option<&ExcelSheetGrid>) -> String {
    let Some(data_start) = old_xml.find("<sheetData") else { return sheet_xml(sheet) };
    let Some(data_open_end) = old_xml[data_start..].find('>') else { return sheet_xml(sheet) };
    let data_open_end = data_start + data_open_end + 1;
    let Some(data_end_rel) = old_xml[data_open_end..].find("</sheetData>") else { return sheet_xml(sheet) };
    let data_end = data_open_end + data_end_rel;
    let cells = xml_cells(&old_xml[data_open_end..data_end]);
    let mut styles = HashMap::<usize, String>::new();
    for (reference, raw) in &cells {
        if let Some(col) = reference_column(reference) {
            if let Some(style) = xml_attr(raw, "s") { styles.entry(col).or_insert(style); }
        }
    }
    let mut data = String::new();
    for (row_index, row) in sheet.rows.iter().enumerate() {
        let mut cells_xml = String::new();
        for col_index in 0..sheet.cols.max(row.len()) {
            let value = row.get(col_index).cloned().unwrap_or_default();
            let reference = cell_ref(sheet.start_row + row_index as u32, sheet.start_col + col_index as u32);
            let old = cells.get(&reference);
            let unchanged = current.and_then(|grid| grid.rows.get(row_index)).and_then(|row| row.get(col_index)).is_some_and(|old_value| old_value == &value);
            if unchanged {
                if let Some(raw) = old { cells_xml.push_str(raw); continue; }
            }
            if value.is_empty() && old.is_none() { continue; }
            let style = old.and_then(|raw| xml_attr(raw, "s")).or_else(|| styles.get(&col_index).cloned());
            cells_xml.push_str(&inline_cell_xml(&reference, style.as_deref(), &value));
        }
        if !cells_xml.is_empty() { data.push_str(&format!(r#"<row r="{}">{}</row>"#, sheet.start_row + row_index as u32 + 1, cells_xml)); }
    }
    let mut result = String::with_capacity(old_xml.len() + data.len());
    result.push_str(&old_xml[..data_open_end]);
    result.push_str(&data);
    result.push_str(&old_xml[data_end..]);
    result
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
}
