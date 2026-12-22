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

use crate::cli::{check_path, run, run_stdin};
use crate::excel::{parse_workbook_for_merge, xlsx_relationship_path, ExcelSheetGrid, ExcelWorkbook};
use crate::Error;

const MAX_MERGE_BYTES: u64 = crate::excel::MAX_EXCEL_BYTES;
const MAX_XML_BYTES: u64 = 64 * 1024 * 1024;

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
    pub required: bool,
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
    pub mappings: HashMap<String, SheetMapping>,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
struct CachedMerge {
    repo: PathBuf,
    file: String,
    mappings: HashMap<String, SheetMapping>,
    preferred: usize,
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
    let extension = file
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if extension != "xlsx" && extension != "xlsm" {
        return Err(Error::Git("Excel 合并目前支持 .xlsx 和 .xlsm".into()));
    }

    let stages = read_stages(repo, &file)?;
    let fingerprint = fingerprint(&stages[0], &stages[1], &stages[2]);
    let (base, current, incoming) = std::thread::scope(|scope| {
        let base = scope.spawn(|| parse_optional(&extension, stages[0].as_deref()));
        let current = scope.spawn(|| parse_optional(&extension, stages[1].as_deref()));
        let incoming = scope.spawn(|| parse_optional(&extension, stages[2].as_deref()));
        let join = |result: std::thread::Result<Result<Option<ExcelWorkbook>, Error>>| {
            result.map_err(|_| Error::Git("Excel 解析线程异常".into()))?
        };
        Ok::<_, Error>((join(base.join())?, join(current.join())?, join(incoming.join())?))
    })?;
    let base_side = match base_side.unwrap_or("ours").to_ascii_lowercase().as_str() {
        "theirs" | "incoming" | "remote" => "theirs".to_string(),
        _ => "ours".to_string(),
    };
    let (result, conflicts, mut operations, mappings) =
        build_merge(base.as_ref(), current.as_ref(), incoming.as_ref(), &base_side);
    for (index, operation) in operations.iter_mut().enumerate() {
        operation.id = format!("op-{index}");
    }
    let preferred = if base_side == "theirs" && incoming.is_some() || current.is_none() {
        2
    } else {
        1
    };
    // Identical blobs in different repositories or files must not share decisions.
    static NEXT_SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let session_id = format!(
        "excel-{}-{fingerprint}",
        NEXT_SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let cached = CachedMerge {
        repo: repo.to_path_buf(),
        file: file.to_string(),
        preferred,
        mappings: mappings.clone(),
        fingerprint,
        base: base.clone(),
        current: current.clone(),
        incoming: incoming.clone(),
        result: result.clone(),
        conflicts: conflicts.clone(),
        operations: operations.clone(),
    };
    let mut store = sessions()
        .lock()
        .map_err(|_| Error::Git("Excel 合并缓存不可用".into()))?;
    store.retain(|_, item| item.repo != repo || item.file != file);
    store.insert(session_id.clone(), cached);
    Ok(ExcelMergePreview {
        session_id,
        base_side,
        base,
        current,
        incoming,
        mappings,
        truncated: result.truncated,
        result: Some(result),
        conflicts,
        operations,
    })
}

/// Apply the edited preview and stage the resolved workbook.
pub fn resolve_excel(repo: &Path, file: &str, session_id: &str, edits: &[ExcelMergeCellEdit]) -> Result<(), Error> {
    let file = check_path(file)?;
    let session = {
        let store = sessions()
            .lock()
            .map_err(|_| Error::Git("Excel 合并缓存不可用".into()))?;
        let session = store
            .get(session_id)
            .cloned()
            .ok_or_else(|| Error::Git("Excel 合并预览已过期，请重新打开".into()))?;
        if session.repo != repo || session.file != file {
            return Err(Error::Git("Excel 合并预览与当前文件不匹配".into()));
        }
        session
    };
    let stages = read_stages(repo, &file)?;
    if fingerprint(&stages[0], &stages[1], &stages[2]) != session.fingerprint {
        return Err(Error::Git("Excel 冲突内容已变化，请重新生成预览".into()));
    }
    let resolved = resolve_sheets(&session, edits)?;
    if edits.iter().any(|e| has_invalid_xml_char(&e.value))
        || resolved.iter().any(|sheet| sheet.grid.rows.iter().flatten().any(|value| has_invalid_xml_char(value)))
    {
        return Err(Error::Git("单元格中包含 Excel XML 不支持的控制字符".into()));
    }
    // A delete/modify conflict can resolve to a file deletion after every
    // visible sheet is rejected. Git must stage that deletion instead of
    // trying to write an empty workbook.
    if resolved.is_empty() {
        if session.current.is_none() || session.incoming.is_none() {
            run(repo, &["--literal-pathspecs", "rm", "-f", "--", &file])?;
            if let Ok(mut store) = sessions().lock() {
                store.remove(session_id);
            }
            return Ok(());
        }
        return Err(Error::Git("至少保留一个工作表".into()));
    }
    let bytes = write_workbook(&resolved, &session, &stages)?;
    // Reject a broken package or unexpected worksheet set before replacing or staging the file.
    validate_written_package(&bytes, &resolved)?;
    let full = repo.join(&file);
    let mut temp = tempfile::NamedTempFile::new_in(full.parent().unwrap_or(repo)).map_err(|source| Error::Read {
        path: file.to_string(),
        source,
    })?;
    temp.write_all(&bytes).map_err(|source| Error::Read {
        path: file.to_string(),
        source,
    })?;
    temp.persist(&full).map_err(|err| Error::Read {
        path: file.to_string(),
        source: err.error,
    })?;
    run(repo, &["--literal-pathspecs", "add", "--", &file])?;
    if let Ok(mut store) = sessions().lock() {
        store.remove(session_id);
    }
    Ok(())
}

fn validate_written_package(bytes: &[u8], resolved: &[ResolvedSheet]) -> Result<(), Error> {
    let package = Package::open(bytes)?;
    let names = xml_tags(&package.workbook, "sheet")
        .into_iter()
        .filter_map(|tag| xml_attr(&tag, "name"))
        .map(|name| xml_unescape(&name))
        .filter(|name| !name.starts_with('#'));
    if names.ne(resolved.iter().map(|sheet| sheet.grid.name.clone())) {
        return Err(Error::Git("Excel 写入后工作表不匹配或超出预览范围".into()));
    }
    for sheet in resolved {
        let Some((_, path)) = package.sheets.get(&sheet.grid.name) else {
            return Err(Error::Git("Excel 写入后缺少工作表关系".into()));
        };
        if package.archive.index_for_name(path).is_none() {
            return Err(Error::Git("Excel 写入后缺少工作表内容".into()));
        }
    }
    Ok(())
}

fn has_invalid_xml_char(value: &str) -> bool {
    value
        .chars()
        .any(|c| matches!(c, '\x00'..='\x08' | '\x0b' | '\x0c' | '\x0e'..='\x1f' | '\u{fffe}' | '\u{ffff}'))
}

fn operation(
    kind: &str,
    sheet: &str,
    detail: &str,
    row: Option<u32>,
    col: Option<u32>,
    key: Option<String>,
) -> ExcelMergeOperation {
    ExcelMergeOperation {
        id: String::new(),
        kind: kind.into(),
        sheet: sheet.into(),
        detail: detail.into(),
        row,
        col,
        key,
        required: false,
    }
}

struct ResolvedSheet {
    grid: ExcelSheetGrid,
    mapping: SheetMapping,
    origins: Vec<Vec<Option<usize>>>,
}

fn source_index(source: Option<&str>) -> Option<usize> {
    match source? {
        "base" => Some(0),
        "current" | "ours" => Some(1),
        "incoming" | "theirs" => Some(2),
        _ => None,
    }
}

impl CachedMerge {
    fn sources(&self, name: &str) -> [Option<&ExcelSheetGrid>; 3] {
        [&self.base, &self.current, &self.incoming].map(|book| find_sheet(book.as_ref(), name))
    }
}

// Resolve all decisions in preview coordinates. Only compact when emitting the
// final grid, so even a previously edited key or header cannot redirect edits.
fn resolve_sheets(session: &CachedMerge, edits: &[ExcelMergeCellEdit]) -> Result<Vec<ResolvedSheet>, Error> {
    if session.result.truncated {
        return Err(Error::Git("预览数据已截断，无法安全保存".into()));
    }
    let mut operations = HashMap::new();
    let mut cells = HashMap::new();
    for edit in edits {
        let Some(mapping) = session.mappings.get(&edit.sheet) else {
            return Err(Error::Git("未知的工作表".into()));
        };
        if let Some(id) = edit.operation.as_deref() {
            if source_index(edit.source.as_deref()).is_none() && edit.source.as_deref() != Some("empty") {
                return Err(Error::Git("无效的结构变更选项".into()));
            }
            if operations.insert((edit.sheet.as_str(), id), edit).is_some() {
                return Err(Error::Git("重复的结构变更".into()));
            }
        } else {
            if edit.row as usize >= mapping.rows.len() || edit.col as usize >= mapping.cols.len() {
                return Err(Error::Git("单元格超出预览范围".into()));
            }
            cells.insert((edit.sheet.as_str(), edit.row, edit.col), edit);
        }
    }
    let mut output = Vec::new();
    for grid in &session.result.sheets {
        let name = grid.name.as_str();
        let sources = session.sources(name);
        let mapping = &session.mappings[name];
        let mut row_choices = HashMap::new();
        let mut col_choices = HashMap::new();
        let mut sheet_choice = None;
        let mut remove_sheet = false;
        for op in session.operations.iter().filter(|op| op.sheet == name) {
            let Some(edit) = operations.remove(&(name, op.id.as_str())) else {
                if op.required {
                    return Err(Error::Git(format!("仍有未处理的结构冲突 {name} {}", op.detail)));
                }
                continue;
            };
            let side = source_index(edit.source.as_deref());
            if let Some(row) = op.row {
                row_choices.insert(row as usize, side.filter(|&s| mapping.rows[row as usize][s].is_some()));
            } else if let Some(col) = op.col {
                col_choices.insert(col as usize, side.filter(|&s| mapping.cols[col as usize][s].is_some()));
            } else if let Some(side) = side.filter(|&s| sources[s].is_some()) {
                sheet_choice = Some(side);
            } else {
                remove_sheet = true;
            }
        }
        if remove_sheet {
            continue;
        }
        for conflict in session.conflicts.iter().filter(|c| c.sheet == name) {
            if !cells.contains_key(&(name, conflict.row, conflict.col))
                && !row_choices.contains_key(&(conflict.row as usize))
                && !col_choices.contains_key(&(conflict.col as usize))
            {
                return Err(Error::Git(format!(
                    "仍有未处理的单元格冲突 {name}!{}",
                    cell_ref(conflict.row, conflict.col)
                )));
            }
        }
        let preview_side = if sources[1].is_some() { 1 } else { 2 };
        if let Some(chosen) = sheet_choice.filter(|&side| side != preview_side) {
            let Some(source_grid) = sources[chosen] else { continue };
            let mut rows = source_grid.rows.clone();
            let col_count = source_grid.cols;
            let mut origins = vec![vec![Some(chosen); col_count]; rows.len()];
            for ((_, row, col), edit) in cells.iter().filter(|((sheet, _, _), _)| *sheet == name) {
                let (row, col) = (*row as usize, *col as usize);
                if row >= rows.len() || col >= col_count {
                    return Err(Error::Git("单元格超出所选工作表范围".into()));
                }
                rows[row][col] = edit.value.clone();
                origins[row][col] = source_index(edit.source.as_deref());
            }
            let mut axes = Vec::with_capacity(rows.len());
            for index in 0..rows.len() {
                let mut axis = [None; 3];
                axis[chosen] = Some(index);
                axes.push(axis);
            }
            let mut col_axes = Vec::with_capacity(col_count);
            for index in 0..col_count {
                let mut axis = [None; 3];
                axis[chosen] = Some(index);
                col_axes.push(axis);
            }
            output.push(ResolvedSheet {
                grid: ExcelSheetGrid {
                    rows,
                    cols: col_axes.len(),
                    name: source_grid.name.clone(),
                    start_row: source_grid.start_row,
                    start_col: source_grid.start_col,
                },
                mapping: SheetMapping {
                    rows: axes,
                    cols: col_axes,
                },
                origins,
            });
            continue;
        }
        let mut rows = Vec::new();
        let mut origins = Vec::new();
        let mut kept_rows = Vec::new();
        let cols: Vec<_> = mapping
            .cols
            .iter()
            .enumerate()
            .filter(|(i, _)| col_choices.get(i) != Some(&None))
            .collect();
        for (r, &row) in mapping.rows.iter().enumerate() {
            if row_choices.get(&r) == Some(&None) {
                continue;
            }
            kept_rows.push(row);
            let mut values = Vec::new();
            let mut sides = Vec::new();
            for &(c, col) in &cols {
                let source = |s: usize| value_at(sources[s], row[s], col[s]);
                let edit = cells.get(&(name, r as u32, c as u32));
                let choice = row_choices.get(&r).or_else(|| col_choices.get(&c)).copied().flatten();
                let value = edit
                    .map(|e| e.value.as_str())
                    .or_else(|| choice.and_then(source))
                    .unwrap_or(&grid.rows[r][c]);
                let explicit = edit.map_or(choice, |e| source_index(e.source.as_deref()));
                let origin = explicit
                    .into_iter()
                    .chain([session.preferred, 3 - session.preferred, 0])
                    .find(|&s| source(s) == Some(value));
                values.push(value.to_owned());
                sides.push(origin);
            }
            rows.push(values);
            origins.push(sides);
        }
        output.push(ResolvedSheet {
            grid: ExcelSheetGrid {
                rows,
                cols: cols.len(),
                name: grid.name.clone(),
                start_row: grid.start_row,
                start_col: grid.start_col,
            },
            mapping: SheetMapping {
                rows: kept_rows,
                cols: cols.into_iter().map(|(_, col)| *col).collect(),
            },
            origins,
        });
    }
    if !operations.is_empty() {
        return Err(Error::Git("未知的结构变更".into()));
    }
    Ok(output)
}

// Check all three blobs together, then fetch only the stages within the merge
// limit. This keeps large-file rejection cheap and avoids one Git process per stage.
fn read_stages(repo: &Path, file: &str) -> Result<[Option<Vec<u8>>; 3], Error> {
    let specs = [
        format!(":1:{file}"),
        format!(":2:{file}"),
        format!(":3:{file}"),
    ];
    let mut input = String::new();
    for spec in &specs {
        input.push_str(spec);
        input.push('\n');
    }
    let checked = run_stdin(repo, &["cat-file", "--batch-check"], input.as_bytes())?;
    let mut sizes = [None; 3];
    let mut lines = checked.stdout.split(|byte| *byte == b'\n');
    for (index, size) in sizes.iter_mut().enumerate() {
        let Some(line) = lines.next() else {
            return Err(Error::Git("无法读取 Excel 冲突阶段".into()));
        };
        let mut fields = line.split(|byte| *byte == b' ');
        let _object = fields.next();
        let kind = fields.next().unwrap_or_default();
        if kind == b"missing" {
            continue;
        }
        if kind != b"blob" {
            return Err(Error::Git(format!("Excel 冲突阶段 {} 不是文件", index + 1)));
        }
        let Some(raw_size) = fields.next() else {
            return Err(Error::Git("无法读取 Excel 文件大小".into()));
        };
        let size_bytes = raw_size.strip_suffix(b"\r").unwrap_or(raw_size);
        let size_value = std::str::from_utf8(size_bytes)
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or_else(|| Error::Git("无法读取 Excel 文件大小".into()))?;
        if size_value > MAX_MERGE_BYTES {
            return Err(Error::Git(format!(
                "Excel 文件超过 {} MB，无法合并",
                MAX_MERGE_BYTES / 1_000_000
            )));
        }
        *size = Some(size_value as usize);
    }
    let requested: Vec<_> = sizes
        .iter()
        .enumerate()
        .filter_map(|(index, size)| size.map(|_| index))
        .collect();
    if requested.is_empty() {
        return Ok([None, None, None]);
    }
    let mut input = String::new();
    for &index in &requested {
        input.push_str(&specs[index]);
        input.push('\n');
    }
    let output = run_stdin(repo, &["cat-file", "--batch"], input.as_bytes())?;
    let mut result = [None, None, None];
    let mut offset = 0usize;
    for index in requested {
        let header_end = output.stdout[offset..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|relative| offset + relative)
            .ok_or_else(|| Error::Git("无法读取 Excel 冲突阶段".into()))?;
        let header = &output.stdout[offset..header_end];
        let mut fields = header.split(|byte| *byte == b' ');
        let _object = fields.next();
        let kind = fields.next().unwrap_or_default();
        let size = fields
            .next()
            .and_then(|value| std::str::from_utf8(value).ok())
            .and_then(|value| value.parse::<usize>().ok())
            .ok_or_else(|| Error::Git("无法读取 Excel 文件大小".into()))?;
        let body_start = header_end + 1;
        let body_end = body_start
            .checked_add(size)
            .ok_or_else(|| Error::Git("Excel 文件大小无效".into()))?;
        if kind != b"blob" || body_end >= output.stdout.len() {
            return Err(Error::Git("无法读取 Excel 冲突阶段".into()));
        }
        result[index] = Some(output.stdout[body_start..body_end].to_vec());
        offset = body_end + 1;
    }
    Ok(result)
}

fn parse_optional(extension: &str, bytes: Option<&[u8]>) -> Result<Option<ExcelWorkbook>, Error> {
    bytes
        .map(|bytes| parse_workbook_for_merge(extension, bytes).map_err(Error::Git))
        .transpose()
        .map(|book| {
            book.map(|mut book| {
                book.sheets.retain(|s| !s.name.starts_with('#'));
                book
            })
        })
}

fn fingerprint(base: &Option<Vec<u8>>, ours: &Option<Vec<u8>>, theirs: &Option<Vec<u8>>) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for bytes in [base, ours, theirs] {
        bytes.hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

// A coordinate always refers to the immutable union, including while editing.
// Each triple maps to the original BASE, current and incoming grid respectively.
type Axis = [Option<usize>; 3];

#[derive(Debug, Clone, Serialize)]
pub struct SheetMapping {
    rows: Vec<Axis>,
    cols: Vec<Axis>,
}

fn find_sheet<'a>(book: Option<&'a ExcelWorkbook>, name: &str) -> Option<&'a ExcelSheetGrid> {
    book?.sheets.iter().find(|sheet| sheet.name == name)
}

fn build_merge(
    base: Option<&ExcelWorkbook>,
    current: Option<&ExcelWorkbook>,
    incoming: Option<&ExcelWorkbook>,
    base_side: &str,
) -> (
    ExcelWorkbook,
    Vec<ExcelMergeConflict>,
    Vec<ExcelMergeOperation>,
    HashMap<String, SheetMapping>,
) {
    // Changing the baseline must never swap the meaning of current and incoming.
    let preferred = if base_side == "theirs" { 2 } else { 1 };
    let books = [base, current, incoming];
    let mut sheets = Vec::new();
    let mut conflicts = Vec::new();
    let mut operations = Vec::new();
    let mut mappings = HashMap::new();
    for book in [books[preferred], books[3 - preferred]].into_iter().flatten() {
        for sheet in &book.sheets {
            let name = &sheet.name;
            if mappings.contains_key(name) || name.starts_with('#') {
                continue;
            }
            let sources = books.map(|b| find_sheet(b, name));
            let (result, mapping) = if sources[1].is_some() && sources[2].is_some() {
                merge_sheet(sheet, sources, preferred, &mut conflicts, &mut operations)
            } else {
                let existing = sources[0].is_some();
                let kind = if existing { "sheetDeleted" } else { "sheetAdded" };
                let mut op = operation(kind, name, name, None, None, None);
                op.required = existing;
                operations.push(op);
                let map = |i| sources.map(|source| source.map(|_| i));
                (
                    sheet.clone(),
                    SheetMapping {
                        rows: (0..sheet.rows.len()).map(map).collect(),
                        cols: (0..sheet.cols).map(map).collect(),
                    },
                )
            };
            mappings.insert(name.clone(), mapping);
            sheets.push(result);
        }
    }
    let truncated = books.into_iter().flatten().any(|b| b.truncated);
    (ExcelWorkbook { sheets, truncated }, conflicts, operations, mappings)
}

fn header_row(sheet: &ExcelSheetGrid) -> usize {
    // Luban's fourth row contains field names (e.g. Id or DropId).
    sheet
        .rows
        .iter()
        .take(12)
        .position(|row| {
            row.first().is_some_and(|v| v.trim().eq_ignore_ascii_case("id"))
                && row.iter().skip(1).any(|v| !v.trim().is_empty())
        })
        .or_else(|| {
            let constraint = sheet.rows.get(2)?.first()?.trim();
            (sheet.rows.len() >= 4 && (constraint == "primary" || constraint.starts_with("num="))).then_some(3)
        })
        .unwrap_or(0)
}

fn keys(sheet: &ExcelSheetGrid, rows: bool) -> Vec<String> {
    let header = header_row(sheet);
    let mut occurrences = HashMap::<String, usize>::new();
    let count = if rows {
        sheet.rows.len().saturating_sub(header + 1)
    } else {
        sheet.cols
    };
    (0..count)
        .map(|index| {
            let key = if rows {
                normalize_key(sheet.rows[index + header + 1].first().map(String::as_str).unwrap_or(""))
            } else {
                sheet.rows[header][index].trim().to_ascii_lowercase()
            };
            if key.is_empty() {
                return format!("@{index}");
            }
            let n = occurrences.entry(key.clone()).or_default();
            *n += 1;
            format!("{key}#{n}")
        })
        .collect()
}

// Merge insertions in linear time. Each run is emitted before its next shared
// anchor. The trailing run is appended in source order, including for empty BASE.
fn ordered_union(base: &[String], current: &[String], incoming: &[String]) -> Vec<String> {
    let mut result = base.to_vec();
    for side in [current, incoming] {
        let known: HashSet<_> = result.iter().map(String::as_str).collect();
        let mut before = HashMap::new();
        let mut pending = Vec::new();
        for key in side {
            if !known.contains(key.as_str()) {
                pending.push(key.clone());
            } else if !pending.is_empty() {
                before.insert(key, std::mem::take(&mut pending));
            }
        }
        let mut next = Vec::new();
        for key in result {
            if let Some(run) = before.remove(&key) {
                next.extend(run);
            }
            next.push(key);
        }
        next.extend(pending);
        result = next;
    }
    result
}

fn align(sources: [Option<&ExcelSheetGrid>; 3], rows: bool, preferred: usize) -> Vec<Axis> {
    let lists = sources.map(|s| s.map(|sheet| keys(sheet, rows)).unwrap_or_default());
    let order = ordered_union(&lists[0], &lists[preferred], &lists[3 - preferred]);
    let mut axis = Vec::new();
    let offsets = sources.map(|s| {
        if rows {
            s.filter(|s| !s.rows.is_empty()).map_or(0, |s| header_row(s) + 1)
        } else {
            0
        }
    });
    for i in 0..offsets.into_iter().max().unwrap_or(0) {
        axis.push(offsets.map(|n| (i < n).then_some(i)));
    }
    let indices: [_; 3] = std::array::from_fn(|side| {
        lists[side]
            .iter()
            .enumerate()
            .map(|(i, k)| (k, i + offsets[side]))
            .collect::<HashMap<_, _>>()
    });
    for key in &order {
        let triple: Axis = std::array::from_fn(|side| indices[side].get(key).copied());
        if triple[1].is_some() || triple[2].is_some() {
            axis.push(triple);
        }
    }
    axis
}

fn axis_operation(name: &str, label: &str, index: usize, row: bool, positions: Axis) -> Option<ExcelMergeOperation> {
    let deleted = positions[0].is_some();
    if deleted && positions[1].is_some() && positions[2].is_some() {
        return None;
    }
    let (kind, action) = match (row, deleted) {
        (true, true) => ("rowDeleted", "删除行"),
        (true, false) => ("rowAdded", "新增行"),
        (false, true) => ("columnDeleted", "删除列"),
        (false, false) => ("columnAdded", "新增列"),
    };
    let mut op = operation(
        kind,
        name,
        &format!("{action} {label}"),
        row.then_some(index as u32),
        (!row).then_some(index as u32),
        Some(label.into()),
    );
    op.required = deleted;
    Some(op)
}

fn value_at<'a>(source: Option<&'a ExcelSheetGrid>, row: Option<usize>, col: Option<usize>) -> Option<&'a str> {
    source?.rows.get(row?)?.get(col?).map(String::as_str)
}

fn merge_sheet(
    template: &ExcelSheetGrid,
    sources: [Option<&ExcelSheetGrid>; 3],
    preferred: usize,
    conflicts: &mut Vec<ExcelMergeConflict>,
    operations: &mut Vec<ExcelMergeOperation>,
) -> (ExcelSheetGrid, SheetMapping) {
    let name = &template.name;
    let rows = align(sources, true, preferred);
    let cols = align(sources, false, preferred);
    let header_len = sources
        .into_iter()
        .flatten()
        .filter(|s| !s.rows.is_empty())
        .map(|s| header_row(s) + 1)
        .max()
        .unwrap_or(0);
    for (i, axis) in rows.iter().enumerate().skip(header_len) {
        let label = (0..3)
            .find_map(|s| value_at(sources[s], axis[s], Some(0)))
            .unwrap_or("");
        if let Some(op) = axis_operation(name, label, i, true, *axis) {
            operations.push(op);
        }
    }
    for (i, axis) in cols.iter().enumerate() {
        let label = (0..3)
            .find_map(|s| value_at(sources[s], Some(0), axis[s]))
            .unwrap_or("");
        if let Some(op) = axis_operation(name, label, i, false, *axis) {
            operations.push(op);
        }
    }

    let values =
        |row: Axis, col: Axis| -> [Option<&str>; 3] { std::array::from_fn(|s| value_at(sources[s], row[s], col[s])) };
    let mut output = Vec::with_capacity(rows.len());
    let mut column_changes = vec![[false; 2]; cols.len()];
    let mut row_conflicts = vec![false; rows.len()];
    for (r, &row) in rows.iter().enumerate() {
        let mut changed = [false; 2];
        let mut result = Vec::with_capacity(cols.len());
        for &col in &cols {
            let v = values(row, col);
            // Absence is a structural choice, never a request to clear a cell.
            let value = match (v[preferred], v[3 - preferred]) {
                (Some(a), Some(b)) if a == v[0].unwrap_or("") => b,
                (Some(a), _) => a,
                (None, Some(b)) => b,
                (None, None) => v[0].unwrap_or(""),
            };
            result.push(value.to_owned());
            if let [Some(base), Some(a), Some(b)] = v {
                if a != b {
                    changed[0] |= a != base;
                    changed[1] |= b != base;
                }
            }
        }
        output.push(result);
        if r < header_len || row[1].is_none() || row[2].is_none() {
            continue;
        }
        row_conflicts[r] = row[0].is_none() || changed == [true, true];
        if row_conflicts[r] {
            continue;
        }
        for (c, &col) in cols.iter().enumerate() {
            if let [base, Some(a), Some(b)] = values(row, col) {
                if a == b {
                    continue;
                }
                column_changes[c][0] |= a != base.unwrap_or("");
                column_changes[c][1] |= b != base.unwrap_or("");
            }
        }
    }
    for (r, &row) in rows.iter().enumerate() {
        for (c, &col) in cols.iter().enumerate() {
            let [base, Some(a), Some(b)] = values(row, col) else {
                continue;
            };
            if a == b {
                continue;
            }
            let old = base.unwrap_or("");
            let kind = if row_conflicts[r] && (col[0].is_some() || row[0].is_none()) {
                "row"
            } else if r >= header_len && (col[0].is_none() || column_changes[c] == [true, true]) {
                "column"
            } else if a != old && b != old {
                "cell"
            } else {
                continue;
            };
            conflicts.push(ExcelMergeConflict {
                sheet: name.clone(),
                row: r as u32,
                col: c as u32,
                base: old.into(),
                current: a.into(),
                incoming: b.into(),
                kind: kind.into(),
            });
        }
    }
    let grid = ExcelSheetGrid {
        name: name.clone(),
        start_row: template.start_row,
        start_col: template.start_col,
        cols: cols.len(),
        rows: output,
    };
    (grid, SheetMapping { rows, cols })
}

fn normalize_key(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        return String::new();
    }
    if let Ok(number) = value.parse::<f64>() {
        if number.is_finite() && number.fract() == 0.0 {
            return format!("{number:.0}");
        }
        if number.is_finite() {
            return format!("{number:.15}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string();
        }
    }
    value.to_string()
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

// Preserve the selected OOXML package (including macros). Never fall back to
// silently rebuilding a text-only workbook when a package cannot be edited.
struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    workbook: String,
    rels: String,
    // sheet name -> original sheet tag and package path
    sheets: HashMap<String, (String, String)>,
}

fn read_xml(archive: &mut ZipArchive<Cursor<&[u8]>>, path: &str) -> Result<String, Error> {
    let entry = archive.by_name(path).map_err(zip_error)?;
    if entry.size() > MAX_XML_BYTES {
        return Err(Error::Git("Excel XML 解压后过大".into()));
    }
    let mut bytes = Vec::new();
    entry
        .take(MAX_XML_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| Error::Read {
            path: path.into(),
            source,
        })?;
    if bytes.len() as u64 > MAX_XML_BYTES {
        return Err(Error::Git("Excel XML 解压后过大".into()));
    }
    String::from_utf8(bytes).map_err(|_| Error::Git("Excel XML 不是有效的 UTF-8".into()))
}

impl<'a> Package<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self, Error> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
        let workbook = read_xml(&mut archive, "xl/workbook.xml")?;
        let rels = read_xml(&mut archive, "xl/_rels/workbook.xml.rels")?;
        let relationships = xml_tags(&rels, "Relationship");
        let mut sheets = HashMap::new();
        for tag in xml_tags(&workbook, "sheet") {
            let invalid = || Error::Git("无效的 Excel 工作表关系".into());
            let name = xml_unescape(&xml_attr(&tag, "name").ok_or_else(invalid)?);
            let id = xml_attr(&tag, "r:id").ok_or_else(invalid)?;
            let target = relationships
                .iter()
                .find(|rel| xml_attr(rel, "Id").as_ref() == Some(&id))
                .and_then(|rel| xml_attr(rel, "Target"))
                .ok_or_else(invalid)?;
            let path = xlsx_relationship_path(&target)
                .ok_or_else(|| Error::Git("无效的 Excel 工作表路径".into()))?;
            sheets.insert(name, (tag, path));
        }
        Ok(Self {
            archive,
            workbook,
            rels,
            sheets,
        })
    }
}

fn write_workbook(
    output: &[ResolvedSheet],
    session: &CachedMerge,
    stages: &[Option<Vec<u8>>; 3],
) -> Result<Vec<u8>, Error> {
    let mut packages = Vec::new();
    for stage in stages {
        packages.push(stage.as_deref().map(Package::open).transpose()?);
    }
    let preferred = session.preferred;
    let template = packages[preferred]
        .as_mut()
        .ok_or_else(|| Error::Git("缺少 Excel 模板".into()))?;
    let mut content = read_xml(&mut template.archive, "[Content_Types].xml")?;
    let mut rels = template.rels.clone();
    let relationships = xml_tags(&rels, "Relationship");
    let mut used_ids: HashSet<_> = relationships.iter().filter_map(|tag| xml_attr(tag, "Id")).collect();
    let mut number = template
        .sheets
        .values()
        .filter_map(|(tag, _)| xml_attr(tag, "sheetId")?.parse::<usize>().ok())
        .max()
        .unwrap_or(0);
    let mut removed = HashSet::new();
    for (name, (tag, path)) in &template.sheets {
        // Sheets prefixed with # are not merged, but they remain part of the
        // workbook verbatim so comments and helper sheets are never lost.
        if name.starts_with('#') || output.iter().any(|s| s.grid.name == *name) {
            continue;
        }
        let id = xml_attr(tag, "r:id");
        for rel in &relationships {
            if xml_attr(rel, "Id") == id {
                rels = rels.replace(rel, "");
            }
        }
        for part in xml_tags(&content, "Override") {
            if xml_attr(&part, "PartName") == Some(format!("/{path}")) {
                content = content.replace(&part, "");
            }
        }
        removed.insert(path.clone());
        if let Some((dir, file)) = path.rsplit_once('/') {
            removed.insert(format!("{dir}/_rels/{file}.rels"));
        }
    }

    let mut paths = Vec::new();
    let mut tags = String::new();
    let mut visible = false;
    for sheet in output {
        let name = &sheet.grid.name;
        if let Some((tag, path)) = template.sheets.get(name) {
            // The relationship namespace may be declared on this individual
            // tag. Keep it, its original sheetId, visibility and extensions.
            tags.push_str(tag);
            if !tag.ends_with("/>") {
                tags.push_str("</sheet>");
            }
            visible |= !matches!(xml_attr(tag, "state").as_deref(), Some("hidden" | "veryHidden"));
            paths.push(path.clone());
        } else {
            number += 1;
            while template
                .archive
                .index_for_name(&format!("xl/worksheets/sheet{number}.xml"))
                .is_some()
            {
                number += 1;
            }
            let mut index = number;
            while !used_ids.insert(format!("rId{index}")) {
                index += 1;
            }
            let id = format!("rId{index}");
            let target = format!("worksheets/sheet{number}.xml");
            tags.push_str(&format!(r#"<sheet xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" name="{}" sheetId="{number}" r:id="{id}"/>"#, xml_escape(name)));
            rels = rels.replace("</Relationships>", &format!(r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="{target}"/></Relationships>"#));
            content = content.replace("</Types>", &format!(r#"<Override PartName="/xl/{target}" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#));
            paths.push(format!("xl/{target}"));
            visible = true;
        }
    }
    for tag in xml_tags(&template.workbook, "sheet") {
        let Some(name) = xml_attr(&tag, "name").map(|value| xml_unescape(&value)) else { continue };
        if !name.starts_with('#') || output.iter().any(|sheet| sheet.grid.name == name) {
            continue;
        }
        let Some((original_tag, _)) = template.sheets.get(&name) else { continue };
        tags.push_str(original_tag);
        if !original_tag.ends_with("/>") {
            tags.push_str("</sheet>");
        }
        visible |= !matches!(
            xml_attr(original_tag, "state").as_deref(),
            Some("hidden" | "veryHidden")
        );
    }
    if !visible {
        return Err(Error::Git("至少保留一个可见工作表".into()));
    }
    let workbook = replace_xml_section(&template.workbook, "<sheets", "</sheets>", &tags)?;
    let mut cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(&mut cursor);
    let options = SimpleFileOptions::default();
    let mut replaced = removed;
    for (path, xml) in [
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", rels),
        ("[Content_Types].xml", content),
    ] {
        add_zip_bytes(&mut writer, path, xml.as_bytes(), options)?;
        replaced.insert(path.to_owned());
    }
    for (sheet, path) in output.iter().zip(paths) {
        let mut xml = [String::new(), String::new(), String::new()];
        for (s, package) in packages.iter_mut().enumerate() {
            if let Some(package) = package {
                if let Some((_, original)) = package.sheets.get(&sheet.grid.name) {
                    xml[s] = read_xml(&mut package.archive, original)?;
                }
            }
        }
        let updated = preserved_sheet_xml(&xml, sheet, session)?;
        add_zip_bytes(&mut writer, &path, updated.as_bytes(), options)?;
        replaced.insert(path);
    }
    let archive = &mut packages[preferred].as_mut().unwrap().archive;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(zip_error)?;
        if !entry.is_dir() && !replaced.contains(entry.name().map_err(zip_error)?.as_ref()) {
            writer.raw_copy_file(entry).map_err(zip_error)?;
        }
    }
    writer.finish().map_err(zip_error)?;
    Ok(cursor.into_inner())
}

fn add_zip_bytes(
    writer: &mut ZipWriter<&mut Cursor<Vec<u8>>>,
    name: &str,
    body: &[u8],
    options: SimpleFileOptions,
) -> Result<(), Error> {
    writer.start_file(name, options).map_err(zip_error)?;
    writer.write_all(body).map_err(|source| Error::Read {
        path: name.into(),
        source,
    })
}

fn xml_tags(xml: &str, name: &str) -> Vec<String> {
    xml_tags_ref(xml, name)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn xml_tags_ref<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let needle = format!("<{name} ");
    let mut output = Vec::new();
    let mut offset = 0;
    while let Some(start) = xml[offset..].find(&needle) {
        let start = offset + start;
        let Some(end) = xml[start..].find('>') else { break };
        output.push(&xml[start..start + end + 1]);
        offset = start + end + 1;
    }
    output
}

fn xml_attr_ref<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let tag = tag.split_once('>')?.0;
    let mut offset = 0;
    while let Some(relative) = tag[offset..].find(name) {
        let start = offset + relative;
        let before = start.checked_sub(1).and_then(|index| tag.as_bytes().get(index));
        let value_start = start + name.len();
        if before.is_some_and(|byte| byte.is_ascii_whitespace())
            && tag[value_start..].starts_with("=\"")
        {
            let value_start = value_start + 2;
            let end = tag[value_start..].find('"')?;
            return Some(&tag[value_start..value_start + end]);
        }
        offset = value_start;
    }
    None
}

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    xml_attr_ref(tag, name).map(str::to_owned)
}

fn replace_xml_section(xml: &str, open: &str, close: &str, replacement: &str) -> Result<String, Error> {
    let start = xml
        .find(open)
        .ok_or_else(|| Error::Git(format!("Excel XML 缺少 {open}")))?;
    let after = start
        + xml[start..]
            .find('>')
            .ok_or_else(|| Error::Git("无效的 Excel XML".into()))?
        + 1;
    if xml[start..after].ends_with("/>") {
        return Ok(format!("{}>{replacement}{close}{}", &xml[..after - 2], &xml[after..]));
    }
    let end = xml[after..]
        .find(close)
        .map(|i| after + i)
        .ok_or_else(|| Error::Git(format!("Excel XML 缺少 {close}")))?;
    Ok(format!("{}{replacement}{}", &xml[..after], &xml[end..]))
}

fn preserved_sheet_xml(xml: &[String; 3], resolved: &ResolvedSheet, session: &CachedMerge) -> Result<String, Error> {
    let sheet = &resolved.grid;
    let preferred = session.preferred;
    let sources = session.sources(&sheet.name);
    const BLANK_TEMPLATE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let foreign = xml[preferred]
        .is_empty()
        .then(|| (0..3).find(|&s| !xml[s].is_empty()))
        .flatten();
    let template_owned = foreign.map(|side| sanitize_foreign_sheet_xml(&xml[side]));
    let template_side = if xml[preferred].is_empty() { foreign } else { Some(preferred) };
    let template = if xml[preferred].is_empty() {
        template_owned.as_deref().unwrap_or(BLANK_TEMPLATE)
    } else {
        &xml[preferred]
    };
    let foreign_template = template_side.is_some_and(|side| side != preferred);
    let layout_stable = resolved
        .mapping
        .rows
        .iter()
        .enumerate()
        .all(|(index, axis)| axis[preferred] == Some(index))
        && resolved
            .mapping
            .cols
            .iter()
            .enumerate()
            .all(|(index, axis)| axis[preferred] == Some(index));
    let row_tags: HashMap<_, _> = xml_tags_ref(template, "row")
        .into_iter()
        .filter_map(|tag| Some((xml_attr_ref(tag, "r")?, tag)))
        .collect();
    let row_xml = (layout_stable
        && template_side == Some(preferred)
        && sources[preferred].is_some_and(|source| {
            source.start_row == sheet.start_row && source.start_col == sheet.start_col
        }))
        .then(|| xml_rows(template));
    let mut copied_rows = vec![false; sheet.rows.len()];
    if let Some(rows) = &row_xml {
        for (index, origins) in resolved.origins.iter().enumerate() {
            if origins.iter().all(|origin| *origin == Some(preferred))
                && rows.contains_key(&(sheet.start_row + index as u32))
            {
                copied_rows[index] = true;
            }
        }
    }
    let needed: [_; 3] = std::array::from_fn(|_| HashSet::new());
    let mut needed = needed;
    for (r, mapping) in resolved.mapping.rows.iter().enumerate() {
        if copied_rows[r] {
            continue;
        }
        for column in &resolved.mapping.cols {
            for side in 0..3 {
                if let (Some(source), Some(row), Some(col)) = (sources[side], mapping[side], column[side]) {
                    needed[side].insert(cell_key_at(
                        source.start_row + row as u32,
                        source.start_col + col as u32,
                    ));
                }
            }
        }
    }
    let cells: [_; 3] = std::array::from_fn(|s| xml_cells_for_keys(&xml[s], &needed[s]));
    let mut data = String::new();
    for (r, row) in sheet.rows.iter().enumerate() {
        if copied_rows[r] {
            if let Some(raw) = row_xml.as_ref().and_then(|rows| rows.get(&(sheet.start_row + r as u32))) {
                data.push_str(raw);
                continue;
            }
        }
        let mut body = String::new();
        let mapped_row = resolved.mapping.rows[r];
        for (c, value) in row.iter().enumerate() {
            let reference = cell_ref(sheet.start_row + r as u32, sheet.start_col + c as u32);
            let original = |side: usize| -> Option<&str> {
                let src = sources[side]?;
                let old = cell_key_at(
                    src.start_row + mapped_row[side]? as u32,
                    src.start_col + resolved.mapping.cols[c][side]? as u32,
                );
                cells[side].get(&old).copied()
            };
            let old = original(preferred);
            let origin = resolved.origins[r][c];
            let origin_raw = origin.and_then(original);
            if origin == Some(preferred) {
                if let Some(raw) = old {
                    let addr = xml_attr_ref(raw, "r").unwrap_or_default();
                    let has_formula = raw_cell_has_formula(raw);
                    if !has_formula || (layout_stable && addr == reference) {
                        if addr == reference {
                            body.push_str(raw);
                        } else {
                            body.push_str(&raw.replacen(&format!("r=\"{addr}\""), &format!("r=\"{reference}\""), 1));
                        }
                        continue;
                    }
                }
            }
            let formula_dropped = origin_raw.is_some_and(raw_cell_has_formula);
            let style = old.and_then(|raw| xml_attr(raw, "s"));
            let style_attr = style.as_ref().map_or(String::new(), |s| format!(r#" s="{s}""#));
            if value.is_empty() {
                if style.is_some() {
                    body.push_str(&format!(r#"<c r="{reference}"{style_attr}/>"#));
                }
                continue;
            }
            // Styles, shared strings, and shared formulas belong to one
            // package. Transfer only self-contained typed payloads.
            if let Some(raw) = origin_raw {
                let kind = xml_attr(raw, "t").unwrap_or_else(|| "n".into());
                if kind != "s" && !raw_cell_has_formula(raw) && !raw.ends_with("/>") {
                    if let Some((_, payload)) = raw.split_once('>') {
                        body.push_str(&format!(r#"<c r="{reference}"{style_attr} t="{kind}">{payload}"#));
                        continue;
                    }
                }
            }
            let numeric = if formula_dropped {
                origin_raw.is_some_and(|raw| raw.contains("<v>") && xml_attr(raw, "t").is_none_or(|t| t == "n"))
            } else {
                old.is_some_and(|raw| raw.contains("<v>") && xml_attr(raw, "t").is_none_or(|t| t == "n"))
            };
            if (origin.is_none() || formula_dropped)
                && numeric
                && value.parse::<f64>().is_ok_and(f64::is_finite)
                && !value
                    .trim_start_matches('-')
                    .as_bytes()
                    .get(0..2)
                    .is_some_and(|v| v[0] == b'0' && v[1].is_ascii_digit())
            {
                body.push_str(&format!(r#"<c r="{reference}"{style_attr} t="n"><v>{value}</v></c>"#));
            } else {
                body.push_str(&inline_cell_xml(&reference, style.as_deref(), value));
            }
        }
        let number = sheet.start_row + r as u32 + 1;
        let old_row = template_side.and_then(|side| {
            let index = mapped_row[side]?;
            let key = (sources[side]?.start_row + index as u32 + 1).to_string();
            Some((row_tags.get(key.as_str())?, key))
        });
        if let Some((tag, key)) = old_row {
            let mut row_tag = tag
                .replacen(&format!("r=\"{key}\""), &format!("r=\"{number}\""), 1)
                .replace("/>", ">");
            if foreign_template {
                row_tag = strip_xml_attribute(&row_tag, "s");
                row_tag = strip_xml_attribute(&row_tag, "customFormat");
            }
            data.push_str(&row_tag);
        } else if !body.is_empty() {
            data.push_str(&format!(r#"<row r="{number}">"#));
        } else {
            continue;
        }
        data.push_str(&body);
        data.push_str("</row>");
    }
    let mut result = replace_xml_section(template, "<sheetData", "</sheetData>", &data)?;
    if let Some(tag) = xml_tags(template, "dimension").first() {
        let start = cell_ref(sheet.start_row, sheet.start_col);
        let end = cell_ref(
            sheet.start_row + sheet.rows.len().saturating_sub(1) as u32,
            sheet.start_col + sheet.cols.saturating_sub(1) as u32,
        );
        result = result.replacen(tag, &format!(r#"<dimension ref="{start}:{end}"/>"#), 1);
    }
    Ok(result)
}

fn raw_cell_has_formula(raw: &str) -> bool {
    raw.contains("<f")
}

fn strip_xml_attribute(tag: &str, attr: &str) -> String {
    let needle = format!(" {attr}=\"");
    let Some(start) = tag.find(&needle) else {
        return tag.to_string();
    };
    let value_start = start + needle.len();
    let Some(end_rel) = tag[value_start..].find('"') else {
        return tag.to_string();
    };
    let end = value_start + end_rel + 1;
    let mut result = String::with_capacity(tag.len());
    result.push_str(&tag[..start]);
    result.push_str(&tag[end..]);
    result
}

fn find_xml_element(xml: &str, name: &str, from: usize) -> Option<usize> {
    let needle = format!("<{name}");
    let mut offset = from;
    while let Some(relative) = xml[offset..].find(&needle) {
        let start = offset + relative;
        let after = start + needle.len();
        match xml[after..].chars().next() {
            Some(next) if next.is_whitespace() || next == '>' || next == '/' => return Some(start),
            Some(_) => offset = after,
            None => return None,
        }
    }
    None
}

fn remove_xml_element(xml: &str, name: &str) -> String {
    let mut output = String::with_capacity(xml.len());
    let mut cursor = 0;
    while let Some(start) = find_xml_element(xml, name, cursor) {
        let Some(open_rel) = xml[start..].find('>') else {
            break;
        };
        let open_end = start + open_rel + 1;
        output.push_str(&xml[cursor..start]);
        if xml[start..open_end].ends_with("/>") {
            cursor = open_end;
            continue;
        }
        let close = format!("</{name}>");
        if let Some(close_rel) = xml[open_end..].find(&close) {
            cursor = open_end + close_rel + close.len();
        } else {
            cursor = open_end;
        }
    }
    output.push_str(&xml[cursor..]);
    output
}

fn map_xml_open_tags(xml: &str, name: &str, mut map: impl FnMut(&str) -> String) -> String {
    let mut output = String::with_capacity(xml.len());
    let mut cursor = 0;
    let mut search = 0;
    while let Some(start) = find_xml_element(xml, name, search) {
        let Some(open_rel) = xml[start..].find('>') else {
            break;
        };
        let open_end = start + open_rel + 1;
        output.push_str(&xml[cursor..start]);
        output.push_str(&map(&xml[start..open_end]));
        cursor = open_end;
        search = open_end;
    }
    output.push_str(&xml[cursor..]);
    output
}

fn sanitize_foreign_sheet_xml(xml: &str) -> String {
    let mut result = xml.to_string();
    for element in [
        "drawing",
        "drawingHF",
        "legacyDrawing",
        "legacyDrawingHF",
        "picture",
        "oleObjects",
        "controls",
        "tableParts",
        "hyperlinks",
        "conditionalFormatting",
        "extLst",
        "altChunk",
    ] {
        result = remove_xml_element(&result, element);
    }
    result = map_xml_open_tags(&result, "col", |tag| strip_xml_attribute(tag, "style"));
    map_xml_open_tags(&result, "pageSetup", |tag| strip_xml_attribute(tag, "r:id"))
}

// Keep cell XML borrowed from the package so a large sheet is not duplicated
// in a second String for every cell during a merge write.
fn xml_cells_for_keys<'a>(xml: &'a str, wanted: &HashSet<u64>) -> HashMap<u64, &'a str> {
    let mut output = HashMap::new();
    let mut offset = 0;
    while let Some(start_rel) = xml[offset..].find("<c ") {
        let start = offset + start_rel;
        let Some(open_end_rel) = xml[start..].find('>') else {
            break;
        };
        let open_end = start + open_end_rel + 1;
        let Some(reference) = xml_attr_ref(&xml[start..open_end], "r") else {
            offset = open_end;
            continue;
        };
        let Some(reference) = cell_key(reference) else {
            offset = open_end;
            continue;
        };
        if !wanted.contains(&reference) {
            offset = if xml[start..open_end].ends_with("/>") {
                open_end
            } else {
                xml[open_end..]
                    .find("</c>")
                    .map(|end| open_end + end + 4)
                    .unwrap_or(open_end)
            };
            continue;
        }
        let end = if xml[start..open_end].ends_with("/>") {
            open_end
        } else {
            xml[open_end..]
                .find("</c>")
                .map(|end| open_end + end + 4)
                .unwrap_or(open_end)
        };
        output.insert(reference, &xml[start..end]);
        offset = end;
    }
    output
}

fn xml_rows(xml: &str) -> HashMap<u32, &str> {
    let mut output = HashMap::new();
    let mut offset = 0;
    while let Some(start_rel) = xml[offset..].find("<row ") {
        let start = offset + start_rel;
        let Some(open_end_rel) = xml[start..].find('>') else {
            break;
        };
        let open_end = start + open_end_rel + 1;
        let Some(number) = xml_attr_ref(&xml[start..open_end], "r")
            .and_then(|value| value.parse::<u32>().ok())
            .map(|value| value.saturating_sub(1))
        else {
            offset = open_end;
            continue;
        };
        let end = if xml[start..open_end].ends_with("/>") {
            open_end
        } else {
            xml[open_end..]
                .find("</row>")
                .map(|end| open_end + end + 6)
                .unwrap_or(open_end)
        };
        output.insert(number, &xml[start..end]);
        offset = end;
    }
    output
}

fn cell_key(reference: &str) -> Option<u64> {
    let bytes = reference.as_bytes();
    let mut index = 0;
    if bytes.first() == Some(&b'$') {
        index += 1;
    }
    let mut column = 0u32;
    let mut letters = 0;
    while let Some(&byte) = bytes.get(index) {
        let upper = byte.to_ascii_uppercase();
        if !upper.is_ascii_uppercase() {
            break;
        }
        column = column.checked_mul(26)?.checked_add((upper - b'A' + 1) as u32)?;
        index += 1;
        letters += 1;
    }
    if letters == 0 {
        return None;
    }
    if bytes.get(index) == Some(&b'$') {
        index += 1;
    }
    let mut row = 0u32;
    let mut digits = 0;
    while let Some(&byte) = bytes.get(index) {
        if !byte.is_ascii_digit() {
            return None;
        }
        row = row.checked_mul(10)?.checked_add((byte - b'0') as u32)?;
        index += 1;
        digits += 1;
    }
    if digits == 0 || row == 0 || column == 0 {
        return None;
    }
    Some(((row - 1) as u64) << 32 | (column - 1) as u64)
}

fn cell_key_at(row: u32, column: u32) -> u64 {
    (row as u64) << 32 | column as u64
}

fn inline_cell_xml(reference: &str, style: Option<&str>, value: &str) -> String {
    let style = style
        .map(|style| format!(r#" s="{}""#, xml_escape(style)))
        .unwrap_or_default();
    format!(
        r#"<c r="{}"{} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
        reference,
        style,
        xml_escape(value)
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn zip_error(error: zip::result::ZipError) -> Error {
    Error::Git(format!("Excel 写入失败: {error}"))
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
            ordered_union(
                &base.map(String::from),
                &current.map(String::from),
                &incoming.map(String::from)
            ),
            [
                "k1",
                "k1-local",
                "k2",
                "k3",
                "k3-remote",
                "k4",
                "k4-local",
                "k5",
                "k6",
                "k6-remote"
            ]
            .map(String::from),
        );
    }

    #[test]
    fn ordered_union_preserves_order_for_two_insertions_at_one_anchor() {
        let base = ["k1", "k2"];
        let current = ["k1", "local-a", "local-b", "k2"];
        let incoming = ["k1", "remote-a", "remote-b", "k2"];
        assert_eq!(
            ordered_union(
                &base.map(String::from),
                &current.map(String::from),
                &incoming.map(String::from)
            ),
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
        let (merged, conflicts, _, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        let ids: Vec<_> = merged.sheets[0]
            .rows
            .iter()
            .skip(1)
            .map(|row| row[0].as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "k1",
                "k1-local",
                "k2",
                "k3",
                "k3-remote",
                "k4",
                "k4-local",
                "k5",
                "k6",
                "k6-remote"
            ]
        );
    }

    fn sheet(name: &str, rows: &[&[&str]]) -> ExcelSheetGrid {
        let cols = rows.iter().map(|row| row.len()).max().unwrap_or(0);
        ExcelSheetGrid {
            name: name.into(),
            start_row: 0,
            start_col: 0,
            cols,
            rows: rows
                .iter()
                .map(|row| {
                    let mut values = row.iter().map(|value| (*value).to_string()).collect::<Vec<_>>();
                    values.resize(cols, String::new());
                    values
                })
                .collect(),
        }
    }

    fn book(sheet: ExcelSheetGrid) -> ExcelWorkbook {
        ExcelWorkbook {
            sheets: vec![sheet],
            truncated: false,
        }
    }

    #[test]
    fn inserted_columns_are_aligned_by_header_identity() {
        let base = book(sheet("Data", &[&["id", "value"], &["a", "1"]]));
        let current = book(sheet("Data", &[&["id", "note", "value"], &["a", "from-current", "1"]]));
        let incoming = book(sheet("Data", &[&["id", "value"], &["a", "2"]]));
        let (merged, conflicts, _, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        assert_eq!(merged.sheets[0].rows[0], vec!["id", "note", "value"]);
        assert_eq!(merged.sheets[0].rows[1], vec!["a", "from-current", "2"]);
    }

    #[test]
    fn current_only_sheet_is_added_without_a_conflict() {
        let base = book(sheet("Data", &[&["id"], &["a"]]));
        let current = ExcelWorkbook {
            sheets: vec![sheet("Data", &[&["id"], &["a"]]), sheet("New", &[&["id"], &["n"]])],
            truncated: false,
        };
        let incoming = base.clone();
        let (merged, conflicts, operations, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        assert!(merged.sheets.iter().any(|sheet| sheet.name == "New"));
        assert!(operations
            .iter()
            .any(|operation| operation.kind == "sheetAdded" && operation.sheet == "New"));
    }

    #[test]
    fn operation_choice_rewrites_an_added_column_from_the_selected_side() {
        let base = book(sheet("Data", &[&["id", "value"], &["a", "1"]]));
        let current = book(sheet("Data", &[&["id", "value", "local"], &["a", "1", "L"]]));
        let incoming = book(sheet("Data", &[&["id", "value", "remote"], &["a", "1", "R"]]));
        let (result, conflicts, mut operations, mappings) =
            build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        for (index, operation) in operations.iter_mut().enumerate() {
            operation.id = format!("op-{index}");
        }
        let operation = operations
            .iter()
            .find(|operation| operation.key.as_deref() == Some("remote"))
            .unwrap()
            .clone();
        let session = CachedMerge {
            repo: PathBuf::new(),
            file: String::new(),
            preferred: 1,
            mappings,
            fingerprint: String::new(),
            base: Some(base),
            current: Some(current),
            incoming: Some(incoming),
            result: result.clone(),
            conflicts: Vec::new(),
            operations,
        };
        let selected = resolve_sheets(
            &session,
            &[ExcelMergeCellEdit {
                sheet: "Data".into(),
                row: 0,
                col: operation.col.unwrap_or(0),
                value: String::new(),
                source: Some("incoming".into()),
                operation: Some(operation.id),
            }],
        )
        .unwrap();
        assert_eq!(selected[0].grid.rows[1][operation.col.unwrap_or(0) as usize], "R");
    }

    #[test]
    fn classifies_two_sides_editing_different_cells_in_one_row_as_row_conflicts() {
        let base = book(sheet("Data", &[&["Key", "Name", "Note"], &["k1", "base", "base"]]));
        let current = book(sheet("Data", &[&["Key", "Name", "Note"], &["k1", "local", "base"]]));
        let incoming = book(sheet("Data", &[&["Key", "Name", "Note"], &["k1", "base", "remote"]]));
        let (_, conflicts, _, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts.iter().all(|conflict| conflict.kind == "row"));
    }

    #[test]
    fn classifies_two_sides_editing_different_rows_in_one_column_as_column_conflicts() {
        let base = book(sheet("Data", &[&["Key", "Value"], &["k1", "1"], &["k2", "2"]]));
        let current = book(sheet("Data", &[&["Key", "Value"], &["k1", "local"], &["k2", "2"]]));
        let incoming = book(sheet("Data", &[&["Key", "Value"], &["k1", "1"], &["k2", "remote"]]));
        let (_, conflicts, _, _) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts.iter().all(|conflict| conflict.kind == "column"));
    }

    #[test]
    fn identical_insertions_do_not_generate_cell_conflicts_or_reverse_tail_columns() {
        let base = book(sheet("Data", &[&["Key", "Name"], &["1", "A"]]));
        let current = book(sheet(
            "Data",
            &[
                &["Key", "Name", "Bonus", "Note"],
                &["1", "A", "10", "equal"],
                &["2", "new", "20", "left"],
                &["3", "same", "30", "same"],
            ],
        ));
        let incoming = book(sheet(
            "Data",
            &[
                &["Key", "Name", "Bonus", "Note"],
                &["1", "A", "11", "equal"],
                &["2", "new", "20", "right"],
                &["3", "same", "30", "same"],
            ],
        ));
        for side in ["ours", "theirs"] {
            let (result, conflicts, ops, _) = build_merge(Some(&base), Some(&current), Some(&incoming), side);
            assert_eq!(result.sheets[0].rows[0], ["Key", "Name", "Bonus", "Note"]);
            assert_eq!(ops.len(), 4);
            assert!(ops.iter().all(|op| !op.required));
            assert_eq!(
                conflicts
                    .iter()
                    .map(|c| (c.row, c.col, c.kind.as_str()))
                    .collect::<Vec<_>>(),
                [(1, 2, "column"), (2, 3, "row")]
            );
            assert_eq!(conflicts[0].current, "10");
            assert_eq!(conflicts[0].incoming, "11");
            assert_eq!(result.sheets[0].rows[1][2], if side == "ours" { "10" } else { "11" });
        }
    }

    #[test]
    fn luban_mapping_preserves_all_four_header_rows_and_missing_axes() {
        let base = book(sheet(
            "Drop",
            &[
                &["编号", "数量", "备注"],
                &["int", "int", "string"],
                &["primary", "", ""],
                &["DropId", "Count", "Note"],
                &["2002", "1", "a"],
                &["2003", "2", "b"],
            ],
        ));
        let current = book(sheet(
            "Drop",
            &[
                &["编号", "数量"],
                &["int", "int"],
                &["primary", ""],
                &["DropId", "Count"],
                &["2003", "22"],
            ],
        ));
        let incoming = book(sheet(
            "Drop",
            &[
                &["编号", "数量", "备注"],
                &["int", "int", "string"],
                &["primary", "", ""],
                &["DropId", "Count", "Note"],
                &["2002", "11", "a"],
            ],
        ));
        let (result, conflicts, ops, maps) = build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        assert!(conflicts.is_empty());
        assert_eq!(ops.len(), 3);
        assert!(ops.iter().all(|op| op.required));
        assert_eq!(maps["Drop"].rows[4], [Some(4), None, Some(4)]);
        assert_eq!(maps["Drop"].rows[5], [Some(5), Some(4), None]);
        assert_eq!(maps["Drop"].cols[2], [Some(2), None, Some(2)]);
        let rows = &result.sheets[0].rows;
        assert_eq!(rows[..4], base.sheets[0].rows[..4]);
        assert_eq!(rows[4], ["2002", "11", "a"]);
        assert_eq!(rows[5], ["2003", "22", "b"]);
    }

    #[test]
    fn resolve_sheets_rejects_truncated_sessions_and_out_of_range_edits() {
        let base = book(sheet("Data", &[&["id", "value"], &["a", "1"]]));
        let current = book(sheet("Data", &[&["id", "value"], &["a", "2"]]));
        let incoming = book(sheet("Data", &[&["id", "value"], &["a", "3"]]));
        let (result, conflicts, operations, mappings) =
            build_merge(Some(&base), Some(&current), Some(&incoming), "ours");
        let mut session = CachedMerge {
            repo: PathBuf::new(),
            file: String::new(),
            preferred: 1,
            mappings,
            fingerprint: String::new(),
            base: Some(base),
            current: Some(current),
            incoming: Some(incoming),
            result,
            conflicts,
            operations,
        };
        session.result.truncated = true;
        assert!(resolve_sheets(&session, &[]).is_err());
        session.result.truncated = false;
        let edit = ExcelMergeCellEdit {
            sheet: "Data".into(),
            row: 99,
            col: 0,
            value: "x".into(),
            source: None,
            operation: None,
        };
        assert!(resolve_sheets(&session, &[edit]).is_err());
    }

    #[test]
    fn foreign_sheet_template_keeps_layout_without_foreign_parts_or_styles() {
        let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetViews><sheetView workbookViewId="0"/></sheetViews><cols><col min="1" max="1" width="20" style="7"/></cols><sheetData/><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells><conditionalFormatting sqref="A1"><cfRule dxfId="2" type="cellIs"/></conditionalFormatting><drawing r:id="rId1"/></worksheet>"#;
        let clean = sanitize_foreign_sheet_xml(xml);
        assert!(clean.contains("width=\"20\""));
        assert!(!clean.contains("style=\"7\""));
        assert!(clean.contains("mergeCells"));
        assert!(!clean.contains("drawing"));
        assert!(!clean.contains("conditionalFormatting"));
        assert!(!clean.contains("dxfId"));
    }
}
