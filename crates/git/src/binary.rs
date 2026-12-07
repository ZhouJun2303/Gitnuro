use std::path::Path;

use serde::Serialize;

use crate::{cli::check_path, excel::read_side, Error, ExcelSource};

const ROW_BYTES: usize = 16;
const MAX_ROWS: usize = 128;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryDiff {
    pub rows: Vec<BinaryRow>,
    pub truncated: bool,
    pub too_large: bool,
}

#[derive(Debug, Serialize)]
pub struct BinaryRow {
    pub offset: usize,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

/// Compare raw bytes at the same offset. Only rows containing changes are sent to the UI.
pub fn binary_diff(
    repo: &Path,
    file: &str,
    old_file: Option<&str>,
    old: Option<&ExcelSource>,
    new: Option<&ExcelSource>,
) -> Result<BinaryDiff, Error> {
    let file = check_path(file)?;
    let old_file = check_path(old_file.unwrap_or(file))?;
    let old = read_side(repo, old_file, old)?;
    let new = read_side(repo, file, new)?;
    let mut result = BinaryDiff {
        rows: Vec::new(),
        truncated: false,
        too_large: old.too_large || new.too_large,
    };
    if result.too_large {
        return Ok(result);
    }
    let old = old.bytes.as_deref().unwrap_or_default();
    let new = new.bytes.as_deref().unwrap_or_default();
    for offset in (0..old.len().max(new.len())).step_by(ROW_BYTES) {
        let end = offset + ROW_BYTES;
        let old_row = old.get(offset..end.min(old.len())).unwrap_or_default();
        let new_row = new.get(offset..end.min(new.len())).unwrap_or_default();
        if old_row == new_row {
            continue;
        }
        if result.rows.len() == MAX_ROWS {
            result.truncated = true;
            break;
        }
        result.rows.push(BinaryRow { offset, old: old_row.to_vec(), new: new_row.to_vec() });
    }
    Ok(result)
}
