mod common;

use std::fs;

use awegit_git::{
    commit, file_diff, stage_all, stage_paths, staged_sizes, status, unstage_paths, ChangeKind, CommitRequest, DiffLineKind,
};

#[test]
fn staged_sizes_report_index_blobs_and_skip_staged_deletions() {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    fs::write(repo.path.join("keep.txt"), "old\n").unwrap();
    fs::write(repo.path.join("gone.txt"), "remove me\n").unwrap();
    repo.git(&["add", "."]);
    repo.git(&["commit", "-m", "initial"]);

    fs::write(repo.path.join("keep.txt"), "0123456789").unwrap();
    fs::write(repo.path.join("new.bin"), [0u8; 4096]).unwrap();
    fs::remove_file(repo.path.join("gone.txt")).unwrap();
    let paths = vec!["keep.txt".to_string(), "new.bin".to_string(), "gone.txt".to_string()];
    stage_paths(&repo.path, &paths).unwrap();
    fs::write(repo.path.join("outside.bin"), b"x").unwrap();
    repo.git(&["add", "outside.bin"]);

    let sizes = staged_sizes(&repo.path, &paths).unwrap();
    let size = |path: &str| sizes.iter().find(|entry| entry.path == path).map(|entry| entry.bytes);
    assert_eq!(size("keep.txt"), Some(10));
    assert_eq!(size("new.bin"), Some(4096));
    assert_eq!(size("gone.txt"), None);
}

#[test]
fn staged_sizes_cover_selections_past_the_command_line_batch() {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    let mut paths = Vec::new();
    for index in 0..220 {
        let name = format!("asset-{index:02}.bin");
        fs::write(repo.path.join(&name), vec![b'x'; index + 1]).unwrap();
        paths.push(name);
    }
    stage_paths(&repo.path, &paths).unwrap();

    let sizes = staged_sizes(&repo.path, &paths).unwrap();
    assert_eq!(sizes.len(), paths.len());
    let size = |path: &str| sizes.iter().find(|entry| entry.path == path).map(|entry| entry.bytes);
    assert_eq!(size("asset-00.bin"), Some(1));
    assert_eq!(size("asset-49.bin"), Some(50));
}

#[test]
fn stage_commit_and_diff_round_trip() {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    // A global `core.hooksPath` (for example a commit-msg format check) must not decide this test.
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    fs::write(repo.path.join("a.txt"), "one\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "initial"]);

    fs::write(repo.path.join("a.txt"), "two\n").unwrap();
    fs::write(repo.path.join("b.txt"), "new\n").unwrap();

    let untracked_diff = file_diff(&repo.path, "b.txt", false).unwrap();
    assert!(untracked_diff.lines.iter().any(|line| line.text == "+new"), "{untracked_diff:?}");

    stage_paths(&repo.path, &["b.txt".to_string()]).unwrap();
    let staged = status(&repo.path).unwrap();
    assert_has(&staged, "b.txt", ChangeKind::Added, true);
    assert_has(&staged, "a.txt", ChangeKind::Modified, false);

    let unstaged_diff = file_diff(&repo.path, "a.txt", false).unwrap();
    assert!(unstaged_diff.lines.iter().any(|line| line.kind == DiffLineKind::Delete && line.text == "-one"));
    assert!(unstaged_diff.lines.iter().any(|line| line.kind == DiffLineKind::Add && line.text == "+two"));

    unstage_paths(&repo.path, &["b.txt".to_string()]).unwrap();
    let unstaged = status(&repo.path).unwrap();
    assert_has(&unstaged, "b.txt", ChangeKind::Untracked, false);

    stage_all(&repo.path).unwrap();
    let ready = status(&repo.path).unwrap();
    assert!(ready.unstaged.is_empty(), "{:?}", ready.unstaged);
    assert_has(&ready, "a.txt", ChangeKind::Modified, true);
    assert_has(&ready, "b.txt", ChangeKind::Added, true);

    let error = commit(
        &repo.path,
        CommitRequest {
            summary: "   ".to_string(),
            description: String::new(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: false,
            convention: false,
            types: Vec::new(),
        },
    );
    assert!(error.is_err());
    assert!(repo.output(&["log", "-1", "--format=%s"]).contains("initial"));

    commit(
        &repo.path,
        CommitRequest {
            summary: "stage both".to_string(),
            description: "body".to_string(),
            amend: false,
            sign_off: true,
            sign_off_format: String::new(),
            skip_hooks: false,
            convention: false,
            types: Vec::new(),
        },
    )
    .unwrap();
    let message = repo.output(&["log", "-1", "--format=%B"]);
    assert!(message.contains("stage both"), "{message}");
    assert!(message.contains("body"), "{message}");
    assert!(message.contains("Signed-off-by:"), "{message}");
    let clean = status(&repo.path).unwrap();
    assert!(clean.staged.is_empty() && clean.unstaged.is_empty(), "{clean:?}");
}

#[test]
fn stage_rejects_a_path_outside_the_work_tree() {
    let repo = common::TempRepo::new();
    let error = stage_paths(&repo.path, &["../outside.txt".to_string()]).unwrap_err();
    assert!(error.to_string().contains("outside.txt"), "{error}");
}

#[test]
fn editor_commit_requires_the_builtin_subject_and_drops_the_type_guide() {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    fs::write(repo.path.join("a.txt"), "one\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "initial"]);
    fs::write(repo.path.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "a.txt"]);

    let rejected = commit(
        &repo.path,
        CommitRequest {
            summary: "stage both".into(),
            description: String::new(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: false,
            convention: true,
            types: Vec::new(),
        },
    );
    assert!(rejected.unwrap_err().to_string().contains("不符合规范"));
    assert!(repo.output(&["log", "-1", "--format=%s"]).contains("initial"));

    commit(
        &repo.path,
        CommitRequest {
            summary: "fix:keep the subject".into(),
            description: "# 可用类型：\n# feat     新增功能\n\n说明为什么\n".into(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: false,
            convention: true,
            types: Vec::new(),
        },
    )
    .unwrap();
    let message = repo.output(&["log", "-1", "--format=%B"]);
    assert!(message.contains("fix:keep the subject"), "{message}");
    assert!(message.contains("说明为什么"), "{message}");
    assert!(!message.contains("可用类型"), "{message}");
    assert!(!message.contains("新增功能"), "{message}");
}

fn assert_has(snapshot: &awegit_git::StatusSnapshot, path: &str, kind: ChangeKind, staged: bool) {
    let list = if staged { &snapshot.staged } else { &snapshot.unstaged };
    assert!(
        list.iter().any(|change| change.path == path && change.kind == kind),
        "missing staged={staged} {path} {kind:?} in {snapshot:?}"
    );
}

#[test]
fn diff_hides_the_file_header_and_keeps_content_that_resembles_one() {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    fs::write(repo.path.join("note.lua"), "keep\n-- old comment\n").unwrap();
    repo.git(&["add", "note.lua"]);
    repo.git(&["commit", "-m", "initial"]);
    fs::write(repo.path.join("note.lua"), "keep\n++ new comment\n").unwrap();

    let diff = file_diff(&repo.path, "note.lua", false).unwrap();
    assert!(
        !diff.lines.iter().any(|line| line.text.starts_with("--- a/") || line.text.starts_with("+++ b/")),
        "{diff:?}"
    );
    assert!(
        diff.lines.iter().any(|line| line.kind == DiffLineKind::Delete && line.text == "--- old comment"),
        "{diff:?}"
    );
    assert!(
        diff.lines.iter().any(|line| line.kind == DiffLineKind::Add && line.text == "+++ new comment"),
        "{diff:?}"
    );
}
