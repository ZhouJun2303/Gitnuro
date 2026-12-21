mod common;

use std::fs;
use std::io::{Cursor, Read, Write};

use awegit_git::excel::{
    diff_workbooks, parse_workbook, ExcelSource, ExcelSheetGrid, ExcelSheetStatus, ExcelWorkbook,
};
use awegit_git::{excel_diff, excel_merge_preview, resolve_excel, ExcelDiff, ExcelMergeCellEdit};

const CELL_MODIFIED: u8 = 3;

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn column_name(mut column: usize) -> String {
    let mut name = String::new();
    column += 1;
    while column > 0 {
        let rest = (column - 1) % 26;
        name.insert(0, (b'A' + rest as u8) as char);
        column = (column - 1) / 26;
    }
    name
}

/// `#n:` marks a numeric cell; everything else is an inline string.
fn cell_xml(row: usize, column: usize, value: &str) -> String {
    let reference = format!("{}{}", column_name(column), row + 1);
    if let Some(number) = value.strip_prefix("#n:") {
        format!(r#"<c r="{reference}"><v>{number}</v></c>"#)
    } else {
        format!(
            r#"<c r="{reference}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
            escape(value)
        )
    }
}

fn xlsx(sheets: &[(&str, &[&[&str]])]) -> Vec<u8> {
    xlsx_impl(sheets, true)
}

fn xlsx_per_sheet_namespace(sheets: &[(&str, &[&[&str]])]) -> Vec<u8> {
    xlsx_impl(sheets, false)
}

fn xlsx_impl(sheets: &[(&str, &[&[&str]])], root_namespace: bool) -> Vec<u8> {
    let mut content_types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
    );
    let mut workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"{}><sheets>"#,
        if root_namespace { r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""# } else { "" },
    );
    let mut relationships = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    let mut files = Vec::new();
    for (index, (name, rows)) in sheets.iter().enumerate() {
        let sheet_number = index + 1;
        content_types.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{sheet_number}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
        if root_namespace {
            workbook.push_str(&format!(
                r#"<sheet name="{}" sheetId="{sheet_number}" r:id="rId{sheet_number}"/>"#,
                escape(name)
            ));
        } else {
            workbook.push_str(&format!(
                r#"<sheet xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" state="visible" name="{}" sheetId="{sheet_number}" r:id="rId{sheet_number}"/>"#,
                escape(name)
            ));
        }
        relationships.push_str(&format!(
            r#"<Relationship Id="rId{sheet_number}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{sheet_number}.xml"/>"#
        ));
        let mut data = String::new();
        for (row_index, row) in rows.iter().enumerate() {
            data.push_str(&format!(r#"<row r="{}">"#, row_index + 1));
            for (column_index, value) in row.iter().enumerate() {
                if value.is_empty() {
                    continue;
                }
                data.push_str(&cell_xml(row_index, column_index, value));
            }
            data.push_str("</row>");
        }
        files.push((
            format!("xl/worksheets/sheet{sheet_number}.xml"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{data}</sheetData></worksheet>"#
            ),
        ));
    }
    content_types.push_str("</Types>");
    workbook.push_str("</sheets></workbook>");
    relationships.push_str("</Relationships>");

    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, body: String| {
        writer.start_file(name, options).unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    };
    add("[Content_Types].xml", content_types);
    add(
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.into(),
    );
    add("xl/workbook.xml", workbook);
    add("xl/_rels/workbook.xml.rels", relationships);
    for (name, body) in files {
        add(&name, body);
    }
    writer.finish().unwrap().into_inner()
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
                let mut values: Vec<String> = row.iter().map(|value| value.to_string()).collect();
                values.resize(cols, String::new());
                values
            })
            .collect(),
    }
}

fn workbook(sheets: Vec<ExcelSheetGrid>) -> ExcelWorkbook {
    ExcelWorkbook { sheets, truncated: false }
}

fn repo() -> common::TempRepo {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    repo
}

fn merge_repo(base: &[u8], current: &[u8], incoming: &[u8]) -> common::TempRepo {
    let repo = repo();
    write_book(&repo, "book.xlsx", base);
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "base"]);
    repo.git(&["checkout", "-b", "topic"]);
    write_book(&repo, "book.xlsx", incoming);
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "topic"]);
    repo.git(&["checkout", "main"]);
    write_book(&repo, "book.xlsx", current);
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "main"]);
    assert_eq!(repo.code(&["merge", "topic"]), 1);
    repo
}

fn zip_text(bytes: &[u8], name: &str) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    let mut entry = archive.by_name(name).unwrap();
    let mut body = String::new();
    entry.read_to_string(&mut body).unwrap();
    body
}

fn write_book(repo: &common::TempRepo, path: &str, bytes: &[u8]) {
    let full = repo.path.join(path);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(full, bytes).unwrap();
}

fn status_of(diff: &ExcelDiff, name: &str) -> ExcelSheetStatus {
    diff.sheets
        .iter()
        .find(|sheet| sheet.name == name)
        .unwrap_or_else(|| panic!("sheet {name} missing"))
        .status
}

#[test]
fn parsed_workbook_keeps_displayed_numbers_and_text() {
    let bytes = xlsx(&[(
        "Data",
        &[
            &["name", "count", "price", "done"],
            &["alpha", "#n:42", "#n:3.5", "TRUE"],
        ],
    )]);
    let book = parse_workbook("xlsx", &bytes).unwrap();
    assert_eq!(book.sheets.len(), 1);
    let sheet = &book.sheets[0];
    assert_eq!(sheet.name, "Data");
    assert_eq!(sheet.cols, 4);
    assert_eq!(sheet.rows[0], vec!["name", "count", "price", "done"]);
    assert_eq!(sheet.rows[1], vec!["alpha", "42", "3.5", "TRUE"]);
}

#[test]
fn excel_diff_pairs_rows_around_an_inserted_column() {
    let old = workbook(vec![sheet(
        "Data",
        &[
            &["name", "value"],
            &["a", "1"],
            &["b", "2"],
        ],
    )]);
    let new = workbook(vec![sheet(
        "Data",
        &[
            &["name", "value", "note"],
            &["a", "1", "kept"],
            &["b", "changed", "kept"],
            &["c", "3", "new"],
        ],
    )]);
    let diff = diff_workbooks(Some(old), Some(new), false);
    assert_eq!(diff.changed_sheets, 1);
    let sheet = diff.sheets.iter().find(|sheet| sheet.name == "Data").unwrap();
    assert_eq!(sheet.status, ExcelSheetStatus::Modified);
    assert_eq!(sheet.modified_rows, 1);
    assert_eq!(sheet.added_rows, 1);
    assert_eq!(sheet.removed_rows, 0);
    // Every value in the inserted note column is new, and only the value cell in row b changed.
    assert_eq!(sheet.changes.len(), 7);
    let modified = sheet
        .changes
        .iter()
        .find(|change| change.status == CELL_MODIFIED)
        .expect("modified cell");
    assert_eq!(modified.old_row, Some(2));
    assert_eq!(modified.old_col, Some(1));
    assert_eq!(modified.new_row, Some(2));
    assert_eq!(modified.new_col, Some(1));
    assert_eq!(
        sheet
            .changes
            .iter()
            .filter(|change| change.new_col == Some(2))
            .count(),
        4
    );
    assert!(sheet.changes.iter().any(|change| change.new_row == Some(3)));
}

#[test]
fn excel_diff_reports_inserted_and_deleted_sheets() {
    let old = workbook(vec![
        sheet("Removed", &[&["a"]]),
        sheet("Shared", &[&["same"]]),
    ]);
    let new = workbook(vec![
        sheet("Shared", &[&["same"]]),
        sheet("Added", &[&["b"]]),
    ]);
    let diff = diff_workbooks(Some(old), Some(new), false);
    assert_eq!(status_of(&diff, "Removed"), ExcelSheetStatus::Deleted);
    assert_eq!(status_of(&diff, "Shared"), ExcelSheetStatus::Equal);
    assert_eq!(status_of(&diff, "Added"), ExcelSheetStatus::Inserted);
    assert_eq!(diff.changed_sheets, 2);
}

#[test]
fn excel_diff_reads_index_and_worktree_sides() {
    let repo = repo();
    write_book(
        &repo,
        "data/book.xlsx",
        &xlsx(&[("Data", &[&["name", "value"], &["a", "1"]])]),
    );
    repo.git(&["add", "--", "data/book.xlsx"]);
    repo.git(&["commit", "-m", "book"]);
    write_book(
        &repo,
        "data/book.xlsx",
        &xlsx(&[("Data", &[&["name", "value"], &["a", "2"], &["b", "3"]])]),
    );

    let diff = excel_diff(
        &repo.path,
        "data/book.xlsx",
        None,
        Some(&ExcelSource::Index),
        Some(&ExcelSource::Worktree),
    )
    .unwrap();
    assert!(diff.old.is_some());
    assert!(diff.new.is_some());
    assert!(!diff.truncated);
    assert_eq!(status_of(&diff, "Data"), ExcelSheetStatus::Modified);
    let sheet = &diff.sheets[0];
    assert_eq!(sheet.changes.len(), 3);
    assert_eq!(sheet.changes[0].status, CELL_MODIFIED);
    assert_eq!(sheet.changes[0].old_row, Some(1));
    assert_eq!(sheet.changes[1].old_row, None);
    assert_eq!(sheet.changes[1].new_row, Some(2));
}

#[test]
fn excel_diff_reads_two_revisions_and_a_missing_side() {
    let repo = repo();
    write_book(
        &repo,
        "book.xlsx",
        &xlsx(&[("Data", &[&["name"], &["one"]])]),
    );
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "one"]);
    write_book(
        &repo,
        "book.xlsx",
        &xlsx(&[("Data", &[&["name"], &["two"]])]),
    );
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "two"]);

    let diff = excel_diff(
        &repo.path,
        "book.xlsx",
        None,
        Some(&ExcelSource::Rev { rev: "HEAD^".into() }),
        Some(&ExcelSource::Rev { rev: "HEAD".into() }),
    )
    .unwrap();
    assert_eq!(status_of(&diff, "Data"), ExcelSheetStatus::Modified);

    let added = excel_diff(
        &repo.path,
        "book.xlsx",
        None,
        None,
        Some(&ExcelSource::Rev { rev: "HEAD".into() }),
    )
    .unwrap();
    assert!(added.old.is_none());
    assert_eq!(status_of(&added, "Data"), ExcelSheetStatus::Inserted);
}

#[test]
fn excel_diff_reads_unmerged_conflict_stages() {
    let repo = repo();
    write_book(
        &repo,
        "book.xlsx",
        &xlsx(&[("Data", &[&["name", "value"], &["a", "1"]])]),
    );
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "base"]);
    repo.git(&["checkout", "-b", "topic"]);
    write_book(
        &repo,
        "book.xlsx",
        &xlsx(&[("Data", &[&["name", "value"], &["a", "2"]])]),
    );
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "topic"]);
    repo.git(&["checkout", "main"]);
    write_book(
        &repo,
        "book.xlsx",
        &xlsx(&[("Data", &[&["name", "value"], &["a", "3"]])]),
    );
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "main"]);
    assert_eq!(repo.code(&["merge", "topic"]), 1);

    // Stage 3 is the incoming side and stage 2 the current one.
    let diff = excel_diff(
        &repo.path,
        "book.xlsx",
        None,
        Some(&ExcelSource::Stage { stage: 3 }),
        Some(&ExcelSource::Stage { stage: 2 }),
    )
    .unwrap();
    assert_eq!(status_of(&diff, "Data"), ExcelSheetStatus::Modified);
    let sheet = &diff.sheets[0];
    assert_eq!(sheet.changes.len(), 1);
    assert_eq!(sheet.changes[0].status, CELL_MODIFIED);
    assert_eq!(sheet.changes[0].old_row, Some(1));
    assert_eq!(sheet.changes[0].new_row, Some(1));

    let with_base = excel_diff(
        &repo.path,
        "book.xlsx",
        None,
        Some(&ExcelSource::Stage { stage: 1 }),
        Some(&ExcelSource::Stage { stage: 2 }),
    )
    .unwrap();
    assert!(with_base.old.is_some());
    assert_eq!(status_of(&with_base, "Data"), ExcelSheetStatus::Modified);
}

#[test]
fn excel_merge_preview_resolves_a_cell_and_stages_the_result() {
    let repo = repo();
    write_book(&repo, "book.xlsx", &xlsx(&[("Data", &[&["id", "value"], &["a", "1"]]) ]));
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "base"]);
    repo.git(&["checkout", "-b", "topic"]);
    write_book(&repo, "book.xlsx", &xlsx(&[("Data", &[&["id", "value"], &["a", "2"]]) ]));
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "topic"]);
    repo.git(&["checkout", "main"]);
    write_book(&repo, "book.xlsx", &xlsx(&[("Data", &[&["id", "value"], &["a", "3"]]) ]));
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "main"]);
    assert_eq!(repo.code(&["merge", "topic"]), 1);

    let preview = excel_merge_preview(&repo.path, "book.xlsx", Some("ours")).unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    let conflict = &preview.conflicts[0];
    resolve_excel(
        &repo.path,
        "book.xlsx",
        &preview.session_id,
        &[ExcelMergeCellEdit {
            sheet: conflict.sheet.clone(),
            row: conflict.row,
            col: conflict.col,
            value: "9".into(),
            source: None,
            operation: None,
        }],
    )
    .unwrap();
    assert_eq!(repo.code(&["status", "--porcelain"]), 0);
    let bytes = fs::read(repo.path.join("book.xlsx")).unwrap();
    let parsed = parse_workbook("xlsx", &bytes).unwrap();
    assert_eq!(parsed.sheets[0].rows[1][1], "9");
}

#[test]
fn excel_merge_writes_valid_workbook_namespace_and_preserves_sheet_attributes() {
    let base = xlsx_per_sheet_namespace(&[
        ("Data", &[&["id", "value"], &["a", "1"]]),
        ("Notes", &[&["id", "note"], &["n", "keep"]]),
    ]);
    let current = xlsx_per_sheet_namespace(&[
        ("Data", &[&["id", "value"], &["a", "3"]]),
        ("Notes", &[&["id", "note"], &["n", "keep"]]),
    ]);
    let incoming = xlsx_per_sheet_namespace(&[
        ("Data", &[&["id", "value"], &["a", "2"]]),
        ("Notes", &[&["id", "note"], &["n", "keep"]]),
    ]);
    let repo = merge_repo(&base, &current, &incoming);
    let preview = excel_merge_preview(&repo.path, "book.xlsx", None).unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    let conflict = &preview.conflicts[0];
    resolve_excel(
        &repo.path,
        "book.xlsx",
        &preview.session_id,
        &[ExcelMergeCellEdit {
            sheet: conflict.sheet.clone(),
            row: conflict.row,
            col: conflict.col,
            value: "9".into(),
            source: None,
            operation: None,
        }],
    )
    .unwrap();
    let bytes = fs::read(repo.path.join("book.xlsx")).unwrap();
    let workbook_xml = zip_text(&bytes, "xl/workbook.xml");
    let start = workbook_xml.find("<workbook").unwrap();
    let end = start + workbook_xml[start..].find('>').unwrap();
    let root_open = &workbook_xml[start..end];
    assert!(root_open.contains("xmlns:r="), "workbook root must declare the relationship namespace: {root_open}");
    let mut sheet_tags = 0;
    for chunk in workbook_xml.split("<sheet ").skip(1) {
        let tag = &chunk[..chunk.find('>').unwrap()];
        sheet_tags += 1;
        assert!(tag.contains("state=\"visible\""), "sheet attributes were dropped: {tag}");
    }
    assert_eq!(sheet_tags, 2);
    assert!(workbook_xml.contains("sheetId=\"1\""));
    assert!(workbook_xml.contains("sheetId=\"2\""));
    let parsed = parse_workbook("xlsx", &bytes).unwrap();
    assert_eq!(parsed.sheets.iter().map(|sheet| sheet.name.as_str()).collect::<Vec<_>>(), vec!["Data", "Notes"]);
    assert_eq!(parsed.sheets[0].rows[1][1], "9");
}

#[test]
fn excel_merge_keeps_numeric_cell_types_when_resolving() {
    let base = xlsx(&[("Data", &[&["id", "value"], &["a", "#n:1"]])]);
    let current = xlsx(&[("Data", &[&["id", "value"], &["a", "#n:3"]])]);
    let incoming = xlsx(&[("Data", &[&["id", "value"], &["a", "#n:2"]])]);
    let repo = merge_repo(&base, &current, &incoming);
    let preview = excel_merge_preview(&repo.path, "book.xlsx", None).unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    let conflict = &preview.conflicts[0];
    resolve_excel(
        &repo.path,
        "book.xlsx",
        &preview.session_id,
        &[ExcelMergeCellEdit {
            sheet: conflict.sheet.clone(),
            row: conflict.row,
            col: conflict.col,
            value: "150".into(),
            source: None,
            operation: None,
        }],
    )
    .unwrap();
    let bytes = fs::read(repo.path.join("book.xlsx")).unwrap();
    let sheet_xml = zip_text(&bytes, "xl/worksheets/sheet1.xml");
    let start = sheet_xml.find(r#"r="B2""#).expect("B2 cell");
    let end = start + sheet_xml[start..].find("</c>").unwrap() + 4;
    let cell = &sheet_xml[start - 3..end];
    assert!(!cell.contains("inlineStr"), "resolved numeric cell became text: {cell}");
    assert!(cell.contains("<v>150</v>"), "resolved numeric cell lost its value: {cell}");
    let parsed = parse_workbook("xlsx", &bytes).unwrap();
    assert_eq!(parsed.sheets[0].rows[1][1], "150");
}

#[test]
fn excel_merge_keeps_modified_row_on_delete_conflict_and_drops_unmodified_deleted_row() {
    let base = xlsx(&[("Data", &[&["Key", "Name"], &["k1", "a"], &["k2", "b"], &["k3", "c"]])]);
    let current = xlsx(&[("Data", &[&["Key", "Name"], &["k1", "a"], &["k3", "c"]])]);
    let incoming = xlsx(&[("Data", &[&["Key", "Name"], &["k1", "a"], &["k2", "b-mod"]])]);
    let repo = merge_repo(&base, &current, &incoming);
    let preview = excel_merge_preview(&repo.path, "book.xlsx", None).unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    let conflict = &preview.conflicts[0];
    assert_eq!((conflict.kind.as_str(), conflict.row, conflict.col, conflict.base.as_str(), conflict.current.as_str(), conflict.incoming.as_str()), ("row", 2, 1, "b", "", "b-mod"));
    assert!(preview.operations.iter().any(|operation| operation.kind == "rowConflict" && operation.key.as_deref() == Some("k2#1")));
    assert!(preview.operations.iter().any(|operation| operation.kind == "rowDeleted" && operation.key.as_deref() == Some("k3#1")));
    let result = preview.result.as_ref().unwrap();
    assert_eq!(result.sheets[0].rows.len(), 4);
    assert_eq!(result.sheets[0].rows[2], vec!["k2", "b-mod"]);
    assert_eq!(result.sheets[0].rows[3], vec!["k3", "c"]);
    resolve_excel(
        &repo.path,
        "book.xlsx",
        &preview.session_id,
        &[ExcelMergeCellEdit { sheet: conflict.sheet.clone(), row: conflict.row, col: conflict.col, value: "b-mod".into(), source: None, operation: None }],
    )
    .unwrap();
    let parsed = parse_workbook("xlsx", &fs::read(repo.path.join("book.xlsx")).unwrap()).unwrap();
    assert_eq!(parsed.sheets[0].rows, vec![vec!["Key", "Name"], vec!["k1", "a"], vec!["k2", "b-mod"]]);
}

#[test]
fn excel_merge_keeps_modified_column_on_delete_conflict_and_drops_unmodified_deleted_column() {
    let base = xlsx(&[("Data", &[&["Key", "Keep", "Drop"], &["k1", "1", "10"], &["k2", "2", "20"]])]);
    let current = xlsx(&[("Data", &[&["Key", "Drop"], &["k1", "10"], &["k2", "20"]])]);
    let incoming = xlsx(&[("Data", &[&["Key", "Keep"], &["k1", "1-m"], &["k2", "2"]])]);
    let repo = merge_repo(&base, &current, &incoming);
    let preview = excel_merge_preview(&repo.path, "book.xlsx", None).unwrap();
    assert_eq!(preview.conflicts.len(), 1);
    let conflict = &preview.conflicts[0];
    assert_eq!((conflict.kind.as_str(), conflict.row, conflict.col, conflict.base.as_str(), conflict.current.as_str(), conflict.incoming.as_str()), ("column", 1, 1, "1", "", "1-m"));
    assert!(preview.operations.iter().any(|operation| operation.kind == "columnConflict" && operation.key.as_deref() == Some("keep")));
    assert!(preview.operations.iter().any(|operation| operation.kind == "columnDeleted" && operation.key.as_deref() == Some("drop")));
    let result = preview.result.as_ref().unwrap();
    assert_eq!(result.sheets[0].rows[0], vec!["Key", "Keep", "Drop"]);
    assert_eq!(result.sheets[0].rows[1], vec!["k1", "1-m", "10"]);
    resolve_excel(
        &repo.path,
        "book.xlsx",
        &preview.session_id,
        &[ExcelMergeCellEdit { sheet: conflict.sheet.clone(), row: conflict.row, col: conflict.col, value: "1-m".into(), source: None, operation: None }],
    )
    .unwrap();
    let parsed = parse_workbook("xlsx", &fs::read(repo.path.join("book.xlsx")).unwrap()).unwrap();
    assert_eq!(parsed.sheets[0].rows, vec![vec!["Key", "Keep"], vec!["k1", "1-m"], vec!["k2", "2"]]);
}
