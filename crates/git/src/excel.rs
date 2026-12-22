//! Spreadsheet previews: parse workbooks and compare them cell by cell.
//!
//! Parsing uses calamine; the row and column alignment is a histogram diff over
//! cell values, so inserted columns do not mark every later cell as changed.

use std::io::{Cursor, Read};
use std::ops::Range;
use std::path::Path;

use calamine::{Data, Ods, Reader, Xls, Xlsb, Xlsx};
use imara_diff::intern::{InternedInput, Interner};
use imara_diff::{diff, Algorithm};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::cli::{check_path, check_rev, run};
use crate::Error;

/// Per-side byte cap. The same limit as image and text previews.
pub const MAX_EXCEL_BYTES: u64 = 8_000_000;
const MAX_SHEETS: usize = 64;
const MAX_ROWS: usize = 5_000;
const MAX_COLS: usize = 256;
const MAX_CELLS: usize = 200_000;
const MAX_MERGE_ROWS: usize = 200_000;
const MAX_MERGE_CELLS: usize = 2_000_000;
const MAX_INLINE_XML_BYTES: u64 = 64 * 1024 * 1024;

pub const CELL_ADDED: u8 = 1;
pub const CELL_REMOVED: u8 = 2;
pub const CELL_MODIFIED: u8 = 3;

/// Where one side of the preview comes from.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ExcelSource {
    Rev { rev: String },
    Index,
    Worktree,
    /// An unmerged index stage: 1 = base, 2 = ours, 3 = theirs.
    Stage { stage: u8 },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelWorkbook {
    pub sheets: Vec<ExcelSheetGrid>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelSheetGrid {
    pub name: String,
    /// Zero-based offset of the first shown row and column in the real sheet.
    pub start_row: u32,
    pub start_col: u32,
    pub cols: usize,
    /// Row-major display text. Every row is padded to `cols`.
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExcelSheetStatus {
    Equal,
    Inserted,
    Deleted,
    Modified,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelCellChange {
    pub status: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_row: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_col: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_row: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_col: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelSheetDiff {
    pub name: String,
    pub status: ExcelSheetStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_index: Option<usize>,
    pub changes: Vec<ExcelCellChange>,
    pub added_rows: usize,
    pub removed_rows: usize,
    pub modified_rows: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelDiff {
    pub old: Option<ExcelWorkbook>,
    pub new: Option<ExcelWorkbook>,
    pub sheets: Vec<ExcelSheetDiff>,
    pub changed_sheets: usize,
    pub changed_cells: usize,
    pub truncated: bool,
    pub too_large: bool,
}

/// Read both sides and compare them. A missing side means the file was added or deleted.
pub fn excel_diff(
    repo: &Path,
    file: &str,
    old_file: Option<&str>,
    old: Option<&ExcelSource>,
    new: Option<&ExcelSource>,
) -> Result<ExcelDiff, Error> {
    let file = check_path(file)?;
    let old_file = match old_file {
        Some(name) => check_path(name)?,
        None => file,
    };
    let old_side = read_side(repo, old_file, old)?;
    let new_side = read_side(repo, file, new)?;
    let old_book = match &old_side.bytes {
        Some(bytes) => Some(
            parse_workbook(extension(old_file), bytes).map_err(Error::Git)?,
        ),
        None => None,
    };
    let new_book = match &new_side.bytes {
        Some(bytes) => Some(
            parse_workbook(extension(file), bytes).map_err(Error::Git)?,
        ),
        None => None,
    };
    let too_large = old_side.too_large || new_side.too_large;
    Ok(diff_workbooks(old_book, new_book, too_large))
}

fn extension(path: &str) -> &str {
    path.rsplit_once('.')
        .map(|(_, extension)| extension)
        .unwrap_or("")
}

pub(crate) struct SideBytes {
    pub(crate) bytes: Option<Vec<u8>>,
    pub(crate) too_large: bool,
}

pub(crate) fn read_side(repo: &Path, file: &str, source: Option<&ExcelSource>) -> Result<SideBytes, Error> {
    let Some(source) = source else {
        return Ok(SideBytes { bytes: None, too_large: false });
    };
    match source {
        ExcelSource::Worktree => {
            let full = repo.join(file);
            let metadata = match std::fs::metadata(&full) {
                Ok(metadata) => metadata,
                Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(SideBytes { bytes: None, too_large: false })
                }
                Err(source) => {
                    return Err(Error::Read { path: file.to_string(), source })
                }
            };
            if !metadata.is_file() {
                return Ok(SideBytes { bytes: None, too_large: false });
            }
            if metadata.len() > MAX_EXCEL_BYTES {
                return Ok(SideBytes { bytes: None, too_large: true });
            }
            let mut bytes = Vec::new();
            std::fs::File::open(&full).and_then(|file| file.take(MAX_EXCEL_BYTES + 1).read_to_end(&mut bytes)).map_err(|source| Error::Read {
                path: file.to_string(),
                source,
            })?;
            if bytes.len() as u64 > MAX_EXCEL_BYTES {
                return Ok(SideBytes { bytes: None, too_large: true });
            }
            Ok(SideBytes { bytes: Some(bytes), too_large: false })
        }
        ExcelSource::Index => read_spec(repo, &format!(":{file}")),
        ExcelSource::Stage { stage } => {
            if !(1..=3).contains(stage) {
                return Err(Error::Git(format!("invalid conflict stage {stage}")));
            }
            read_spec(repo, &format!(":{stage}:{file}"))
        }
        ExcelSource::Rev { rev } => {
            let rev = check_rev(rev)?;
            read_spec(repo, &format!("{rev}:{file}"))
        }
    }
}

fn read_spec(repo: &Path, spec: &str) -> Result<SideBytes, Error> {
    let Some(size) = crate::change::spec_size(repo, spec) else {
        return Ok(SideBytes { bytes: None, too_large: false });
    };
    if size > MAX_EXCEL_BYTES {
        return Ok(SideBytes { bytes: None, too_large: true });
    }
    let output = run(repo, &["cat-file", "-p", spec])?;
    Ok(SideBytes { bytes: Some(output.stdout), too_large: false })
}

/// Parse one workbook. The extension decides which calamine reader to use.
pub fn parse_workbook(extension: &str, bytes: &[u8]) -> Result<ExcelWorkbook, String> {
    parse_workbook_with_limits(extension, bytes, MAX_ROWS, MAX_CELLS)
}

pub(crate) fn parse_workbook_for_merge(extension: &str, bytes: &[u8]) -> Result<ExcelWorkbook, String> {
    parse_workbook_with_limits(extension, bytes, MAX_MERGE_ROWS, MAX_MERGE_CELLS)
}

fn parse_workbook_with_limits(
    extension: &str,
    bytes: &[u8],
    max_rows: usize,
    max_cells: usize,
) -> Result<ExcelWorkbook, String> {
    match extension.to_ascii_lowercase().as_str() {
        "xlsx" | "xlsm" | "xlam" => {
            if let Some(book) = read_inline_xlsx(bytes, max_rows, max_cells) {
                book
            } else {
                read_book::<Xlsx<Cursor<Vec<u8>>>>(bytes.to_vec(), max_rows, max_cells)
            }
        }
        "xls" | "xla" => read_book::<Xls<Cursor<Vec<u8>>>>(bytes.to_vec(), max_rows, max_cells),
        "xlsb" => read_book::<Xlsb<Cursor<Vec<u8>>>>(bytes.to_vec(), max_rows, max_cells),
        "ods" => read_book::<Ods<Cursor<Vec<u8>>>>(bytes.to_vec(), max_rows, max_cells),
        other => Err(format!("不支持预览 .{other} 表格")),
    }
}

/// Large generated workbooks commonly store every value as an inline string.
/// Parsing that narrow OOXML shape directly avoids calamine's full range model
/// and keeps the general calamine path for shared strings, dates and formulas.
fn read_inline_xlsx(bytes: &[u8], max_rows: usize, max_cells: usize) -> Option<Result<ExcelWorkbook, String>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let workbook = read_zip_text(&mut archive, "xl/workbook.xml").ok()??;
    let rels = read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels").ok()??;
    let relationships = xlsx_xml_tags(&rels, "Relationship");
    let mut sheets = Vec::new();
    let mut truncated = false;
    let mut cells = 0usize;
    for sheet_tag in xlsx_xml_tags(&workbook, "sheet").into_iter().take(MAX_SHEETS) {
        let Some(name) = xlsx_xml_attr(sheet_tag, "name").map(xlsx_xml_unescape) else {
            return Some(Err("无效的 Excel 工作表名称".into()));
        };
        let Some(id) = xlsx_xml_attr(sheet_tag, "r:id") else {
            return Some(Err(format!("{name}: 无效的 Excel 工作表关系")));
        };
        let Some(target) = relationships.iter().find_map(|tag| {
            (xlsx_xml_attr(tag, "Id") == Some(id)).then(|| xlsx_xml_attr(tag, "Target"))
        }).flatten() else {
            return Some(Err(format!("{name}: 无效的 Excel 工作表关系")));
        };
        let Some(path) = xlsx_relationship_path(target) else {
            return Some(Err(format!("{name}: 无效的 Excel 工作表路径")));
        };
        let Some(xml) = read_zip_text(&mut archive, &path).ok()? else {
            return None;
        };
        let Some((grid, sheet_cells, sheet_truncated)) = parse_inline_sheet(&name, &xml, cells, max_rows, max_cells) else {
            return None;
        };
        cells = cells.saturating_add(sheet_cells);
        truncated |= sheet_truncated;
        sheets.push(grid);
    }
    if xlsx_xml_tags(&workbook, "sheet").len() > MAX_SHEETS {
        truncated = true;
    }
    Some(Ok(ExcelWorkbook { sheets, truncated }))
}

fn read_zip_text(archive: &mut ZipArchive<Cursor<&[u8]>>, path: &str) -> Result<Option<String>, String> {
    let Ok(entry) = archive.by_name(path) else {
        return Ok(None);
    };
    if entry.size() > MAX_INLINE_XML_BYTES {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    entry
        .take(MAX_INLINE_XML_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_INLINE_XML_BYTES {
        return Ok(None);
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| format!("Excel XML 不是有效的 UTF-8: {path}"))
}

fn parse_inline_sheet(
    name: &str,
    xml: &str,
    cells_before: usize,
    max_rows: usize,
    max_cells: usize,
) -> Option<(ExcelSheetGrid, usize, bool)> {
    let (mut start_row, mut start_col) = (0u32, 0u32);
    if let Some(dimension) = xlsx_xml_tags(xml, "dimension").first() {
        if let Some(reference) = xlsx_xml_attr(dimension, "ref") {
            if let Some((start, _)) = reference.split_once(':').or(Some((reference, reference))) {
                (start_row, start_col) = xlsx_cell_ref(start)?;
            }
        }
    }
    let mut rows = Vec::new();
    let mut cells = 0usize;
    let mut truncated = false;
    let mut cursor = 0usize;
    while let Some((row_start, row_open_end)) = xlsx_xml_open_tag(xml, "row", cursor) {
        let row_tag = &xml[row_start..row_open_end];
        let row_self_closing = xlsx_xml_self_closing(row_tag);
        let row_end = if row_self_closing {
            row_open_end
        } else {
            let Some(row_close_rel) = xml[row_open_end..].find("</row>") else {
                return None;
            };
            row_open_end + row_close_rel
        };
        let row_number = xlsx_xml_attr(&xml[row_start..row_open_end], "r")
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(start_row + rows.len() as u32 + 1)
            .saturating_sub(1);
        if row_number < start_row {
            cursor = if row_self_closing { row_end } else { row_end + 6 };
            continue;
        }
        let row_index = row_number.saturating_sub(start_row) as usize;
        if row_index >= max_rows {
            truncated = true;
            break;
        }
        if rows.len() <= row_index {
            rows.resize_with(row_index + 1, Vec::new);
        }
        let mut values = Vec::new();
        let mut cell_cursor = row_open_end;
        while let Some((cell_start, cell_open_end)) = xlsx_xml_open_tag_in(xml, "c", cell_cursor, row_end) {
            let cell_tag = &xml[cell_start..cell_open_end];
            let cell_self_closing = xlsx_xml_self_closing(cell_tag);
            let cell_end = if cell_self_closing {
                cell_open_end
            } else {
                let Some(cell_close_rel) = xml[cell_open_end..row_end].find("</c>") else {
                    return None;
                };
                cell_open_end + cell_close_rel
            };
            let cell_body = &xml[cell_open_end..cell_end];
            if xlsx_xml_attr(cell_tag, "t") != Some("inlineStr") {
                return None;
            }
            let Some(reference) = xlsx_xml_attr(cell_tag, "r").and_then(xlsx_cell_ref) else {
                return None;
            };
            if reference.0 < start_row || reference.1 < start_col {
                cell_cursor = if cell_self_closing { cell_end } else { cell_end + 4 };
                continue;
            }
            let col = reference.1.saturating_sub(start_col) as usize;
            if col >= MAX_COLS {
                truncated = true;
                cell_cursor = if cell_self_closing { cell_end } else { cell_end + 4 };
                continue;
            }
            if values.len() <= col {
                values.resize(col + 1, String::new());
            }
            values[col] = xlsx_inline_text(cell_body);
            cell_cursor = if cell_self_closing { cell_end } else { cell_end + 4 };
        }
        while matches!(values.last(), Some(value) if value.is_empty()) {
            values.pop();
        }
        if cells_before.saturating_add(cells).saturating_add(values.len()) > max_cells {
            truncated = true;
            break;
        }
        cells += values.len();
        rows[row_index] = values;
        cursor = if row_self_closing { row_end } else { row_end + 6 };
    }
    while matches!(rows.last(), Some(row) if row.is_empty()) {
        rows.pop();
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    for row in &mut rows {
        row.resize(cols, String::new());
    }
    Some((ExcelSheetGrid { name: name.to_string(), start_row, start_col, cols, rows }, cells, truncated))
}

fn xlsx_xml_self_closing(tag: &str) -> bool {
    tag.trim_end().ends_with("/>")
}

pub(crate) fn xlsx_relationship_path(target: &str) -> Option<String> {
    let target = if target.starts_with('/') {
        target.trim_start_matches('/').to_string()
    } else {
        format!("xl/{target}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn xlsx_xml_open_tag(xml: &str, name: &str, from: usize) -> Option<(usize, usize)> {
    xlsx_xml_open_tag_in(xml, name, from, xml.len())
}

fn xlsx_xml_open_tag_in(xml: &str, name: &str, from: usize, end: usize) -> Option<(usize, usize)> {
    let needle = format!("<{name} ");
    let start = from + xml[from..end].find(&needle)?;
    let open_end = start + xml[start..end].find('>')? + 1;
    Some((start, open_end))
}

fn xlsx_xml_tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let needle = format!("<{name} ");
    let mut tags = Vec::new();
    let mut offset = 0;
    while let Some(relative) = xml[offset..].find(&needle) {
        let start = offset + relative;
        let Some(end) = xml[start..].find('>') else { break };
        tags.push(&xml[start..start + end + 1]);
        offset = start + end + 1;
    }
    tags
}

fn xlsx_xml_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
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

fn xlsx_xml_unescape(value: &str) -> String {
    xlsx_decode_entities(value)
}

fn xlsx_inline_text(cell: &str) -> String {
    let mut result = String::new();
    let mut cursor = 0;
    while let Some(relative) = cell[cursor..].find("<t") {
        let start = cursor + relative;
        let Some(open_end_rel) = cell[start..].find('>') else { break };
        let open_end = start + open_end_rel + 1;
        let Some(close_rel) = cell[open_end..].find("</t>") else { break };
        let close = open_end + close_rel;
        result.push_str(&xlsx_decode_entities(&cell[open_end..close]));
        cursor = close + 4;
    }
    result
}

fn xlsx_decode_entities(value: &str) -> String {
    if !value.contains('&') {
        return value.to_string();
    }
    let mut result = String::with_capacity(value.len());
    let mut cursor = 0;
    while let Some(relative) = value[cursor..].find('&') {
        let start = cursor + relative;
        result.push_str(&value[cursor..start]);
        let Some(end_rel) = value[start..].find(';') else {
            result.push_str(&value[start..]);
            return result;
        };
        let end = start + end_rel;
        let entity = &value[start + 1..end];
        let decoded = if entity == "amp" { Some('&') }
            else if entity == "lt" { Some('<') }
            else if entity == "gt" { Some('>') }
            else if entity == "quot" { Some('"') }
            else if entity == "apos" { Some('\'') }
            else if let Some(number) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                u32::from_str_radix(number, 16).ok().and_then(char::from_u32)
            } else if let Some(number) = entity.strip_prefix('#') {
                number.parse::<u32>().ok().and_then(char::from_u32)
            } else { None };
        if let Some(decoded) = decoded { result.push(decoded); } else { result.push_str(&value[start..=end]); }
        cursor = end + 1;
    }
    result.push_str(&value[cursor..]);
    result
}

fn xlsx_cell_ref(reference: &str) -> Option<(u32, u32)> {
    let bytes = reference.as_bytes();
    let mut index = 0;
    let mut column = 0u32;
    while let Some(&byte) = bytes.get(index) {
        let upper = byte.to_ascii_uppercase();
        if !upper.is_ascii_uppercase() { break; }
        column = column.checked_mul(26)?.checked_add((upper - b'A' + 1) as u32)?;
        index += 1;
    }
    let start = index;
    let mut row = 0u32;
    while let Some(&byte) = bytes.get(index) {
        if !byte.is_ascii_digit() { return None; }
        row = row.checked_mul(10)?.checked_add((byte - b'0') as u32)?;
        index += 1;
    }
    if start == 0 || index == start || row == 0 || column == 0 { return None; }
    Some((row - 1, column - 1))
}

fn read_book<R>(bytes: Vec<u8>, max_rows: usize, max_cells: usize) -> Result<ExcelWorkbook, String>
where
    R: Reader<Cursor<Vec<u8>>>,
    R::Error: std::fmt::Display,
{
    let mut book: R = calamine::open_workbook_from_rs::<R, _>(Cursor::new(bytes))
        .map_err(|error| error.to_string())?;
    let names = book.sheet_names();
    let mut truncated = names.len() > MAX_SHEETS;
    let mut sheets = Vec::new();
    let mut cells = 0usize;
    for name in names.iter().take(MAX_SHEETS) {
        let range = book
            .worksheet_range(name)
            .map_err(|error| format!("{name}: {error}"))?;
        let (start_row, start_col) = range.start().unwrap_or((0, 0));
        let mut rows: Vec<Vec<String>> = Vec::new();
        for row in range.rows() {
            if rows.len() >= max_rows {
                truncated = true;
                break;
            }
            let mut values = Vec::with_capacity(row.len().min(MAX_COLS));
            values.extend(row.iter().take(MAX_COLS).map(cell_text));
            if row.len() > MAX_COLS {
                truncated = true;
            }
            while matches!(values.last(), Some(value) if value.is_empty()) {
                values.pop();
            }
            if cells + values.len() > max_cells {
                truncated = true;
                break;
            }
            cells += values.len();
            rows.push(values);
        }
        while matches!(rows.last(), Some(row) if row.is_empty()) {
            rows.pop();
        }
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        for row in &mut rows {
            row.resize(cols, String::new());
        }
        sheets.push(ExcelSheetGrid {
            name: name.clone(),
            start_row,
            start_col,
            cols,
            rows,
        });
    }
    Ok(ExcelWorkbook { sheets, truncated })
}

fn cell_text(value: &Data) -> String {
    match value {
        Data::Empty => String::new(),
        Data::String(text) => text.clone(),
        Data::Int(number) => number.to_string(),
        Data::Float(number) => format_number(*number),
        Data::Bool(flag) => if *flag { "TRUE".into() } else { "FALSE".into() },
        Data::DateTime(date) => format_datetime(date),
        Data::DateTimeIso(text) | Data::DurationIso(text) => text.clone(),
        Data::Error(_) => value.to_string(),
    }
}

fn format_number(number: f64) -> String {
    if !number.is_finite() {
        return number.to_string();
    }
    if number.fract() == 0.0 && number.abs() < 1e15 {
        return format!("{}", number as i64);
    }
    // Excel keeps 15 significant digits; trimming the binary remainder keeps
    // cached results such as 0.1 + 0.2 readable.
    let text = format!("{number:.15}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn format_datetime(date: &calamine::ExcelDateTime) -> String {
    if date.is_duration() {
        let seconds = (date.as_f64() * 86_400.0).round().max(0.0) as i64;
        return format!(
            "{:02}:{:02}:{:02}",
            seconds / 3_600,
            (seconds % 3_600) / 60,
            seconds % 60
        );
    }
    let (year, month, day, hour, minute, second, milli) = date.to_ymd_hms_milli();
    if hour == 0 && minute == 0 && second == 0 && milli == 0 {
        return format!("{year:04}-{month:02}-{day:02}");
    }
    if milli == 0 {
        return format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}");
    }
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{milli:03}")
}

pub fn diff_workbooks(
    old: Option<ExcelWorkbook>,
    new: Option<ExcelWorkbook>,
    too_large: bool,
) -> ExcelDiff {
    let mut sheets = Vec::new();
    let mut truncated = too_large;
    if let Some(book) = &old {
        truncated |= book.truncated;
    }
    if let Some(book) = &new {
        truncated |= book.truncated;
    }
    match (&old, &new) {
        (Some(old_book), Some(new_book)) => {
            for (old_index, old_sheet) in old_book.sheets.iter().enumerate() {
                match new_book
                    .sheets
                    .iter()
                    .enumerate()
                    .find(|(_, sheet)| sheet.name == old_sheet.name)
                {
                    Some((new_index, new_sheet)) => {
                        sheets.push(compare_sheets(old_index, new_index, old_sheet, new_sheet));
                    }
                    None => sheets.push(ExcelSheetDiff {
                        name: old_sheet.name.clone(),
                        status: ExcelSheetStatus::Deleted,
                        old_index: Some(old_index),
                        new_index: None,
                        changes: Vec::new(),
                        added_rows: 0,
                        removed_rows: old_sheet.rows.len(),
                        modified_rows: 0,
                    }),
                }
            }
            for (new_index, new_sheet) in new_book.sheets.iter().enumerate() {
                if !old_book.sheets.iter().any(|sheet| sheet.name == new_sheet.name) {
                    sheets.push(ExcelSheetDiff {
                        name: new_sheet.name.clone(),
                        status: ExcelSheetStatus::Inserted,
                        old_index: None,
                        new_index: Some(new_index),
                        changes: Vec::new(),
                        added_rows: new_sheet.rows.len(),
                        removed_rows: 0,
                        modified_rows: 0,
                    });
                }
            }
        }
        (Some(old_book), None) => {
            for (old_index, old_sheet) in old_book.sheets.iter().enumerate() {
                sheets.push(ExcelSheetDiff {
                    name: old_sheet.name.clone(),
                    status: ExcelSheetStatus::Deleted,
                    old_index: Some(old_index),
                    new_index: None,
                    changes: Vec::new(),
                    added_rows: 0,
                    removed_rows: old_sheet.rows.len(),
                    modified_rows: 0,
                });
            }
        }
        (None, Some(new_book)) => {
            for (new_index, new_sheet) in new_book.sheets.iter().enumerate() {
                sheets.push(ExcelSheetDiff {
                    name: new_sheet.name.clone(),
                    status: ExcelSheetStatus::Inserted,
                    old_index: None,
                    new_index: Some(new_index),
                    changes: Vec::new(),
                    added_rows: new_sheet.rows.len(),
                    removed_rows: 0,
                    modified_rows: 0,
                });
            }
        }
        (None, None) => {}
    }
    let changed_sheets = sheets
        .iter()
        .filter(|sheet| sheet.status != ExcelSheetStatus::Equal)
        .count();
    let changed_cells = sheets.iter().map(|sheet| sheet.changes.len()).sum();
    ExcelDiff {
        old,
        new,
        sheets,
        changed_sheets,
        changed_cells,
        truncated,
        too_large,
    }
}

fn compare_sheets(
    old_index: usize,
    new_index: usize,
    old: &ExcelSheetGrid,
    new: &ExcelSheetGrid,
) -> ExcelSheetDiff {
    let pairs = align_columns(old, new);
    let old_keys: Vec<String> = old
        .rows
        .iter()
        .map(|row| row_key(row, &pairs, true))
        .collect();
    let new_keys: Vec<String> = new
        .rows
        .iter()
        .map(|row| row_key(row, &pairs, false))
        .collect();
    let ops = align_rows(&old_keys, &new_keys);
    let mut changes = Vec::new();
    let mut added_rows = 0;
    let mut removed_rows = 0;
    let mut modified_rows = 0;
    let mut status = ExcelSheetStatus::Equal;
    for op in ops {
        match op {
            RowOp::Equal(old_row, new_row) => {
                for pair in &pairs {
                    match (pair.old, pair.new) {
                        (Some(old_col), None) => {
                            if !cell(old, old_row, old_col).is_empty() {
                                changes.push(removed_cell(old_row, old_col));
                                status = ExcelSheetStatus::Modified;
                            }
                        }
                        (None, Some(new_col)) => {
                            if !cell(new, new_row, new_col).is_empty() {
                                changes.push(added_cell(new_row, new_col));
                                status = ExcelSheetStatus::Modified;
                            }
                        }
                        _ => {}
                    }
                }
            }
            RowOp::Modified(old_row, new_row) => {
                let mut changed_row = false;
                for pair in &pairs {
                    match (pair.old, pair.new) {
                        (Some(old_col), Some(new_col)) => {
                            let before = cell(old, old_row, old_col);
                            let after = cell(new, new_row, new_col);
                            if before != after && !(before.is_empty() && after.is_empty()) {
                                changes.push(ExcelCellChange {
                                    status: CELL_MODIFIED,
                                    old_row: Some(old_row as u32),
                                    old_col: Some(old_col as u32),
                                    new_row: Some(new_row as u32),
                                    new_col: Some(new_col as u32),
                                });
                                changed_row = true;
                            }
                        }
                        (Some(old_col), None) => {
                            if !cell(old, old_row, old_col).is_empty() {
                                changes.push(removed_cell(old_row, old_col));
                                changed_row = true;
                            }
                        }
                        (None, Some(new_col)) => {
                            if !cell(new, new_row, new_col).is_empty() {
                                changes.push(added_cell(new_row, new_col));
                                changed_row = true;
                            }
                        }
                        _ => {}
                    }
                }
                if changed_row {
                    modified_rows += 1;
                    status = ExcelSheetStatus::Modified;
                }
            }
            RowOp::Deleted(old_row) => {
                removed_rows += 1;
                status = ExcelSheetStatus::Modified;
                for old_col in 0..old.cols {
                    if !cell(old, old_row, old_col).is_empty() {
                        changes.push(removed_cell(old_row, old_col));
                    }
                }
            }
            RowOp::Inserted(new_row) => {
                added_rows += 1;
                status = ExcelSheetStatus::Modified;
                for new_col in 0..new.cols {
                    if !cell(new, new_row, new_col).is_empty() {
                        changes.push(added_cell(new_row, new_col));
                    }
                }
            }
        }
    }
    ExcelSheetDiff {
        name: new.name.clone(),
        status,
        old_index: Some(old_index),
        new_index: Some(new_index),
        changes,
        added_rows,
        removed_rows,
        modified_rows,
    }
}

fn cell(sheet: &ExcelSheetGrid, row: usize, column: usize) -> &str {
    sheet
        .rows
        .get(row)
        .and_then(|cells| cells.get(column))
        .map(String::as_str)
        .unwrap_or("")
}

fn added_cell(row: usize, column: usize) -> ExcelCellChange {
    ExcelCellChange {
        status: CELL_ADDED,
        old_row: None,
        old_col: None,
        new_row: Some(row as u32),
        new_col: Some(column as u32),
    }
}

fn removed_cell(row: usize, column: usize) -> ExcelCellChange {
    ExcelCellChange {
        status: CELL_REMOVED,
        old_row: Some(row as u32),
        old_col: Some(column as u32),
        new_row: None,
        new_col: None,
    }
}

#[derive(Debug, Clone, Copy)]
struct ColumnPair {
    old: Option<usize>,
    new: Option<usize>,
}

/// Pair columns by their header (or by their whole content when there is no header).
/// Unmatched columns become pure inserts or deletes, so one inserted column does not
/// shift every value after it.
fn align_columns(old: &ExcelSheetGrid, new: &ExcelSheetGrid) -> Vec<ColumnPair> {
    if old.cols == 0 && new.cols == 0 {
        return Vec::new();
    }
    let old_keys = column_keys(old);
    let new_keys = column_keys(new);
    let hunks = diff_keys(&old_keys, &new_keys);
    let mut pairs = Vec::new();
    let mut old_index = 0usize;
    let mut new_index = 0usize;
    for (before, after) in hunks {
        while old_index < before.start as usize && new_index < after.start as usize {
            pairs.push(ColumnPair { old: Some(old_index), new: Some(new_index) });
            old_index += 1;
            new_index += 1;
        }
        let deleted = before.end as usize - before.start as usize;
        let inserted = after.end as usize - after.start as usize;
        let paired = deleted.min(inserted);
        for offset in 0..paired {
            pairs.push(ColumnPair {
                old: Some(before.start as usize + offset),
                new: Some(after.start as usize + offset),
            });
        }
        for offset in paired..deleted {
            pairs.push(ColumnPair {
                old: Some(before.start as usize + offset),
                new: None,
            });
        }
        for offset in paired..inserted {
            pairs.push(ColumnPair {
                old: None,
                new: Some(after.start as usize + offset),
            });
        }
        old_index = before.end as usize;
        new_index = after.end as usize;
    }
    while old_index < old.cols && new_index < new.cols {
        pairs.push(ColumnPair { old: Some(old_index), new: Some(new_index) });
        old_index += 1;
        new_index += 1;
    }
    while old_index < old.cols {
        pairs.push(ColumnPair { old: Some(old_index), new: None });
        old_index += 1;
    }
    while new_index < new.cols {
        pairs.push(ColumnPair { old: None, new: Some(new_index) });
        new_index += 1;
    }
    pairs
}

fn column_keys(sheet: &ExcelSheetGrid) -> Vec<String> {
    (0..sheet.cols)
        .map(|column| {
            let header = sheet
                .rows
                .first()
                .and_then(|row| row.get(column))
                .map(String::as_str)
                .unwrap_or("");
            if !header.is_empty() {
                format!("H\u{1f}{header}")
            } else {
                let mut key = String::from("C");
                for row in &sheet.rows {
                    key.push('\u{1f}');
                    key.push_str(row.get(column).map(String::as_str).unwrap_or(""));
                }
                key
            }
        })
        .collect()
}

fn row_key(row: &[String], pairs: &[ColumnPair], old_side: bool) -> String {
    let mut key = String::new();
    for pair in pairs {
        let (Some(old), Some(new)) = (pair.old, pair.new) else {
            continue;
        };
        let column = if old_side { old } else { new };
        let value = row.get(column).map(String::as_str).unwrap_or("");
        key.push_str(&value.len().to_string());
        key.push(':');
        key.push_str(value);
        key.push('\u{1f}');
    }
    key
}

#[derive(Debug, Clone, Copy)]
enum RowOp {
    Equal(usize, usize),
    Modified(usize, usize),
    Deleted(usize),
    Inserted(usize),
}

fn align_rows(old_keys: &[String], new_keys: &[String]) -> Vec<RowOp> {
    let hunks = diff_keys(old_keys, new_keys);
    let mut ops = Vec::new();
    let mut old_index = 0usize;
    let mut new_index = 0usize;
    for (before, after) in hunks {
        while old_index < before.start as usize && new_index < after.start as usize {
            ops.push(RowOp::Equal(old_index, new_index));
            old_index += 1;
            new_index += 1;
        }
        let deleted = before.end as usize - before.start as usize;
        let inserted = after.end as usize - after.start as usize;
        let paired = deleted.min(inserted);
        for offset in 0..paired {
            ops.push(RowOp::Modified(
                before.start as usize + offset,
                after.start as usize + offset,
            ));
        }
        for offset in paired..deleted {
            ops.push(RowOp::Deleted(before.start as usize + offset));
        }
        for offset in paired..inserted {
            ops.push(RowOp::Inserted(after.start as usize + offset));
        }
        old_index = before.end as usize;
        new_index = after.end as usize;
    }
    while old_index < old_keys.len() && new_index < new_keys.len() {
        ops.push(RowOp::Equal(old_index, new_index));
        old_index += 1;
        new_index += 1;
    }
    while old_index < old_keys.len() {
        ops.push(RowOp::Deleted(old_index));
        old_index += 1;
    }
    while new_index < new_keys.len() {
        ops.push(RowOp::Inserted(new_index));
        new_index += 1;
    }
    ops
}

fn diff_keys(before: &[String], after: &[String]) -> Vec<(Range<u32>, Range<u32>)> {
    if before.is_empty() && after.is_empty() {
        return Vec::new();
    }
    let mut interner: Interner<&str> = Interner::new(before.len() + after.len());
    let before_tokens = before
        .iter()
        .map(|key| interner.intern(key.as_str()))
        .collect::<Vec<_>>();
    let after_tokens = after
        .iter()
        .map(|key| interner.intern(key.as_str()))
        .collect::<Vec<_>>();
    let input = InternedInput {
        before: before_tokens,
        after: after_tokens,
        interner,
    };
    let mut hunks = Vec::new();
    diff(
        Algorithm::Histogram,
        &input,
        |before: Range<u32>, after: Range<u32>| hunks.push((before, after)),
    );
    hunks
}
