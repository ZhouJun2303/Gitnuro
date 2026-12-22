mod common;

use std::fs;
use std::io::{Cursor, Write};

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

/// `#n:` marks a numeric cell, `#f:formula=cached` a formula, everything else an inline string.
fn cell_xml(row: usize, column: usize, value: &str) -> String {
    let reference = format!("{}{}", column_name(column), row + 1);
    if let Some(number) = value.strip_prefix("#n:") {
        format!(r#"<c r="{reference}"><v>{number}</v></c>"#)
    } else if let Some(formula) = value.strip_prefix("#f:") {
        let (expression, cached) = formula.split_once('=').unwrap_or((formula, "0"));
        format!(r#"<c r="{reference}"><f>{expression}</f><v>{cached}</v></c>"#)
    } else {
        format!(
            r#"<c r="{reference}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
            escape(value)
        )
    }
}

fn xlsx(sheets: &[(&str, &[&[&str]])]) -> Vec<u8> {
    let mut content_types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#,
    );
    let mut workbook = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheets>"#,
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
        workbook.push_str(&format!(
            r#"<sheet xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" state="visible" name="{}" sheetId="{sheet_number}" r:id="rId{sheet_number}"/>"#,
            escape(name)
        ));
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

fn merge_repo(file: &str, base: &[u8], current: &[u8], incoming: &[u8]) -> common::TempRepo {
    let repo = repo();
    write_book(&repo, file, base);
    repo.git(&["add", "--", file]);
    repo.git(&["commit", "-m", "base"]);
    repo.git(&["checkout", "-b", "topic"]);
    write_book(&repo, file, incoming);
    repo.git(&["add", "--", file]);
    repo.git(&["commit", "-m", "incoming"]);
    repo.git(&["checkout", "main"]);
    write_book(&repo, file, current);
    repo.git(&["add", "--", file]);
    repo.git(&["commit", "-m", "current"]);
    assert_eq!(repo.code(&["merge", "topic"]), 1);
    repo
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
    assert!(resolve_excel(
        &repo.path,
        "book.xlsx",
        &preview.session_id,
        &[ExcelMergeCellEdit {
            sheet: conflict.sheet.clone(),
            row: conflict.row,
            col: conflict.col,
            value: "bad\u{1}value".into(),
            source: None,
            operation: None,
        }],
    )
    .is_err());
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
fn excel_merge_keeps_typed_cells_and_sheet_namespaces_after_structural_edits() {
    use std::io::Read;
    let repo = repo();
    let file = "rows.xlsx";
    let version = |rows: &[&[&str]], msg: &str| {
        write_book(&repo, file, &xlsx(&[("Data", rows), ("#notes", &[&["ignored"]])]));
        repo.git(&["add", "--", file]);
        repo.git(&["commit", "-m", msg]);
    };
    version(&[
        &["Key", "Name", "Value", "Note"],
        &["#n:1", "a", "#n:10", "one"],
        &["#n:2", "b", "#n:20", "two"],
        &["#n:3", "c", "#n:30", "three"],
        &["#n:4", "d", "#n:40", "four"],
    ], "base");
    repo.git(&["checkout", "-b", "topic"]);
    version(&[
        &["Key", "Value", "Note"],
        &["#n:1", "#n:10", "one"],
        &["#n:2", "#n:222", "two"],
        &["#n:4", "#n:40", "four"],
    ], "incoming");
    repo.git(&["checkout", "main"]);
    version(&[
        &["Key", "Name", "Value"],
        &["#n:3", "local", "#n:330"],
        &["#n:4", "d", "#n:40"],
    ], "current");
    assert_eq!(repo.code(&["merge", "topic"]), 1);
    let preview = excel_merge_preview(&repo.path, file, None).unwrap();
    assert!(preview.conflicts.is_empty());
    assert_eq!(preview.operations.len(), 5);
    assert!(preview.operations.iter().all(|op| op.required));
    let result = &preview.result.as_ref().unwrap().sheets;
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].rows[2], ["2", "b", "222", "two"]);
    assert_eq!(result[0].rows[3], ["3", "local", "330", "three"]);
    let mut edits = vec![ExcelMergeCellEdit {
        sheet: "Data".into(), row: 3, col: 2, value: "777".into(), source: None, operation: None,
    }];
    assert!(resolve_excel(&repo.path, file, &preview.session_id, &edits).is_err());
    for op in preview.operations.iter().rev() {
        let side = match op.key.as_deref().unwrap() {
            "1" => "current", // absent here
            "Name" => "empty",
            "2" | "Note" => "incoming",
            "3" => "current",
            other => panic!("unexpected key {other}"),
        };
        edits.push(ExcelMergeCellEdit {
            sheet: op.sheet.clone(), row: op.row.unwrap_or(0), col: op.col.unwrap_or(0),
            value: String::new(), source: Some(side.into()), operation: Some(op.id.clone()),
        });
    }
    resolve_excel(&repo.path, file, &preview.session_id, &edits).unwrap();
    let bytes = fs::read(repo.path.join(file)).unwrap();
    let book = parse_workbook("xlsx", &bytes).unwrap();
    assert!(book.sheets.iter().any(|sheet| sheet.name == "Data"));
    assert!(book.sheets.iter().any(|sheet| sheet.name == "#notes"));
    let data = book.sheets.iter().find(|sheet| sheet.name == "Data").unwrap();
    assert_eq!(data.rows, [
        ["Key", "Value", "Note"], ["2", "222", "two"], ["3", "777", "three"], ["4", "40", "four"]
    ]);
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut manifest = String::new();
    archive.by_name("xl/workbook.xml").unwrap().read_to_string(&mut manifest).unwrap();
    assert!(manifest.contains(r#"<sheet xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" state="visible""#));
    assert!(manifest.contains("#notes"));
    let mut private = String::new();
    archive.by_name("xl/worksheets/sheet2.xml").unwrap().read_to_string(&mut private).unwrap();
    assert!(private.contains("ignored"));
    let mut xml = String::new();
    archive.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut xml).unwrap();
    for (cell, number) in [("A2", 2), ("B2", 222), ("B3", 777)] {
        assert!(xml.contains(&format!(r#"<c r="{cell}" t="n"><v>{number}</v></c>"#)));
    }
}

#[test]
fn excel_merge_sheet_base_choice_restores_base_sheet() {
    let data = |rows: &[&[&str]]| xlsx(&[("Data", rows), ("Extra", &[&["id", "value"], &["1", "base"]])]);
    let base = data(&[&["id", "value"], &["a", "1"]]);
    let current = xlsx(&[("Data", &[&["id", "value"], &["a", "1"]])]);
    let incoming = xlsx(&[
        ("Data", &[&["id", "value"], &["a", "1"]]),
        ("Extra", &[&["id", "value"], &["1", "modified"]]),
    ]);
    let repo = merge_repo("sheet.xlsx", &base, &current, &incoming);
    let preview = excel_merge_preview(&repo.path, "sheet.xlsx", Some("ours")).unwrap();
    let operation = preview
        .operations
        .iter()
        .find(|op| op.sheet == "Extra" && op.kind == "sheetDeleted" && op.required)
        .unwrap();
    assert!(preview
        .result
        .as_ref()
        .unwrap()
        .sheets
        .iter()
        .find(|sheet| sheet.name == "Extra")
        .unwrap()
        .rows[1][1]
        == "modified");
    resolve_excel(
        &repo.path,
        "sheet.xlsx",
        &preview.session_id,
        &[ExcelMergeCellEdit {
            sheet: operation.sheet.clone(),
            row: 0,
            col: 0,
            value: String::new(),
            source: Some("base".into()),
            operation: Some(operation.id.clone()),
        }],
    )
    .unwrap();
    let bytes = fs::read(repo.path.join("sheet.xlsx")).unwrap();
    let book = parse_workbook("xlsx", &bytes).unwrap();
    let extra = book.sheets.iter().find(|sheet| sheet.name == "Extra").unwrap();
    assert_eq!(extra.rows, [["id", "value"], ["1", "base"]]);
}

#[test]
fn excel_merge_resolves_duplicate_header_columns() {
    let book = |second: &str, third: &str| {
        xlsx(&[("Data", &[
            &["id", "Note", "Note"],
            &["a", second, third],
        ])])
    };
    let repo = merge_repo("dups.xlsx", &book("base", "base"), &book("L", "base"), &book("base", "R"));
    let preview = excel_merge_preview(&repo.path, "dups.xlsx", Some("ours")).unwrap();
    assert_eq!(preview.conflicts.len(), 2);
    let result = preview.result.as_ref().unwrap();
    let edits: Vec<_> = preview
        .conflicts
        .iter()
        .map(|conflict| ExcelMergeCellEdit {
            sheet: conflict.sheet.clone(),
            row: conflict.row,
            col: conflict.col,
            value: result.sheets[0].rows[conflict.row as usize][conflict.col as usize].clone(),
            source: Some("merged".into()),
            operation: None,
        })
        .collect();
    resolve_excel(&repo.path, "dups.xlsx", &preview.session_id, &edits).unwrap();
    let bytes = fs::read(repo.path.join("dups.xlsx")).unwrap();
    let parsed = parse_workbook("xlsx", &bytes).unwrap();
    assert_eq!(parsed.sheets[0].cols, 3);
    assert_eq!(parsed.sheets[0].rows, [["id", "Note", "Note"], ["a", "L", "R"]]);
}

#[test]
fn excel_merge_drops_formula_when_layout_moves() {
    let repo = merge_repo(
        "formula.xlsx",
        &xlsx(&[("Data", &[&["id", "value"], &["a", "1"], &["b", "2"]])]),
        &xlsx(&[("Data", &[&["id", "value"], &["a", "#f:1+2=3"], &["b", "2"]])]),
        &xlsx(&[("Data", &[&["id", "value"], &["z", "9"], &["a", "1"], &["b", "2"]])]),
    );
    let preview = excel_merge_preview(&repo.path, "formula.xlsx", Some("ours")).unwrap();
    assert!(preview.conflicts.is_empty());
    resolve_excel(&repo.path, "formula.xlsx", &preview.session_id, &[]).unwrap();
    let bytes = fs::read(repo.path.join("formula.xlsx")).unwrap();
    let parsed = parse_workbook("xlsx", &bytes).unwrap();
    assert_eq!(parsed.sheets[0].rows, [
        ["id", "value"], ["z", "9"], ["a", "3"], ["b", "2"]
    ]);
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    use std::io::Read;
    archive.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut xml).unwrap();
    assert!(!xml.contains("<f"));
    assert!(xml.contains(r#"<c r="B3" t="n"><v>3</v></c>"#));
}

#[test]
fn excel_merge_can_resolve_delete_modify_by_deleting_the_file() {
    let repo = repo();
    write_book(&repo, "book.xlsx", &xlsx(&[("Data", &[&["id", "value"], &["a", "1"]])]));
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "base"]);
    repo.git(&["checkout", "-b", "topic"]);
    repo.git(&["rm", "book.xlsx"]);
    repo.git(&["commit", "-m", "delete"]);
    repo.git(&["checkout", "main"]);
    write_book(&repo, "book.xlsx", &xlsx(&[("Data", &[&["id", "value"], &["a", "2"]])]));
    repo.git(&["add", "--", "book.xlsx"]);
    repo.git(&["commit", "-m", "modify"]);
    assert_eq!(repo.code(&["merge", "topic"]), 1);
    let preview = excel_merge_preview(&repo.path, "book.xlsx", Some("ours")).unwrap();
    let edits = preview
        .operations
        .iter()
        .map(|operation| ExcelMergeCellEdit {
            sheet: operation.sheet.clone(),
            row: 0,
            col: 0,
            value: String::new(),
            source: Some("empty".into()),
            operation: Some(operation.id.clone()),
        })
        .collect::<Vec<_>>();
    resolve_excel(&repo.path, "book.xlsx", &preview.session_id, &edits).unwrap();
    assert!(!repo.path.join("book.xlsx").exists());
    assert!(repo.output(&["ls-files", "-u"]).is_empty());
    assert!(repo.output(&["diff", "--cached", "--name-status"]).contains("D\tbook.xlsx"));
}
