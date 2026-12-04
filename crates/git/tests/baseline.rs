mod common;

use std::fs;

use awegit_git::{
    baseline_file, baseline_file_history, baseline_file_with, baseline_files, baseline_files_with, commit_on_branch,
    compare_file, show_commit_file_with, ChangeKind, DiffLineKind,
};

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

fn commit_file(repo: &common::TempRepo, name: &str, body: &str, message: &str) -> String {
    fs::write(repo.path.join(name), body).unwrap();
    repo.git(&["add", "--", name]);
    repo.git(&["commit", "-m", message]);
    repo.output(&["rev-parse", "HEAD"]).trim().to_string()
}

#[test]
fn baseline_shows_the_net_diff_not_the_commit_sequence() {
    let repo = repo();
    let base = commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "a.txt", "one\ntwo\n", "add two");
    commit_file(&repo, "a.txt", "one\n", "remove two");
    fs::write(repo.path.join("a.txt"), "one\nlocal\n").unwrap();

    assert!(commit_on_branch(&repo.path, &base).unwrap());
    let files = baseline_files(&repo.path, &base).unwrap();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].path, "a.txt");
    assert_eq!(files[0].kind, ChangeKind::Modified);

    let diff = baseline_file(&repo.path, &base, "a.txt", 3).unwrap();
    let text = diff.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n");
    assert!(text.contains("local"), "{text}");
    assert!(!text.contains("two"), "{text}");
}

#[test]
fn baseline_includes_staged_unstaged_and_untracked_changes() {
    let repo = repo();
    let base = commit_file(&repo, "a.txt", "base\n", "base");
    fs::write(repo.path.join("a.txt"), "staged\n").unwrap();
    repo.git(&["add", "--", "a.txt"]);
    fs::write(repo.path.join("a.txt"), "worktree\n").unwrap();
    fs::write(repo.path.join("new.txt"), "untracked\n").unwrap();

    let files = baseline_files(&repo.path, &base).unwrap();
    let modified = files.iter().find(|file| file.path == "a.txt").expect("a.txt");
    assert_eq!(modified.kind, ChangeKind::Modified);
    let untracked = files.iter().find(|file| file.path == "new.txt").expect("new.txt");
    assert_eq!(untracked.kind, ChangeKind::Untracked);

    let text = |diff: awegit_git::FileDiff| {
        diff.lines.into_iter().map(|line| line.text).collect::<Vec<_>>().join("\n")
    };
    let diff = text(baseline_file(&repo.path, &base, "a.txt", 3).unwrap());
    assert!(diff.contains("-base"), "{diff}");
    assert!(diff.contains("+worktree"), "{diff}");
    let added = text(baseline_file(&repo.path, &base, "new.txt", 3).unwrap());
    assert!(added.contains("+untracked"), "{added}");
}

#[test]
fn baseline_can_hide_fakeignored_files() {
    let repo = repo();
    let base = commit_file(&repo, "a.txt", "base\n", "base");
    fs::write(repo.path.join("a.txt"), "worktree\n").unwrap();
    fs::write(repo.path.join("scratch.txt"), "local only\n").unwrap();
    fs::write(repo.path.join(".fakeignore"), "scratch.txt\n").unwrap();

    let plain = baseline_files(&repo.path, &base).unwrap();
    assert!(plain.iter().any(|file| file.path == "scratch.txt"), "{plain:?}");
    let hidden = baseline_files_with(&repo.path, &base, true).unwrap();
    assert!(!hidden.iter().any(|file| file.path == "scratch.txt"), "{hidden:?}");
    assert!(hidden.iter().any(|file| file.path == "a.txt"), "{hidden:?}");
}

#[test]
fn baseline_rejects_commits_off_the_current_branch() {
    let repo = repo();
    let base = commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    let side = commit_file(&repo, "side.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);

    assert!(commit_on_branch(&repo.path, &base).unwrap());
    assert!(!commit_on_branch(&repo.path, &side).unwrap());
    assert!(!commit_on_branch(&repo.path, &"0".repeat(40)).unwrap());
    assert!(baseline_files(&repo.path, &side).is_err());
    assert!(baseline_file(&repo.path, &side, "side.txt", 3).is_err());
    assert!(baseline_file_history(&repo.path, &side, "side.txt").is_err());
}

#[test]
fn commit_on_branch_survives_cancelled_reads() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let repo = repo();
    let base = commit_file(&repo, "a.txt", "base\n", "base");
    // Staging cancels the repository's reads. The baseline check runs beside them
    // and must not answer "not on branch" when a read cancellation passes by.
    let stop = Arc::new(AtomicBool::new(false));
    let cancelling = {
        let path = repo.path.clone();
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                awegit_git::cancel_reads(&path);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        })
    };
    for _ in 0..20 {
        assert!(commit_on_branch(&repo.path, &base).unwrap());
    }
    stop.store(true, Ordering::Relaxed);
    cancelling.join().unwrap();
}

#[test]
fn baseline_file_history_lists_only_commits_that_touched_the_file() {
    let repo = repo();
    let base = commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "a.txt", "one\ntwo\n", "second a");
    commit_file(&repo, "b.txt", "b\n", "only b");
    commit_file(&repo, "a.txt", "one\ntwo\nthree\n", "third a");

    let commits = baseline_file_history(&repo.path, &base, "a.txt").unwrap();
    let summaries = commits.iter().map(|commit| commit.summary.as_str()).collect::<Vec<_>>();
    assert_eq!(summaries, ["third a", "second a"], "{commits:?}");
}

#[test]
fn baseline_handles_deleted_and_binary_files() {
    let repo = repo();
    fs::write(repo.path.join("gone.txt"), "gone\n").unwrap();
    fs::write(repo.path.join("bin.dat"), [0_u8, 1, 2]).unwrap();
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "base"]);
    let base = repo.output(&["rev-parse", "HEAD"]).trim().to_string();

    fs::remove_file(repo.path.join("gone.txt")).unwrap();
    fs::write(repo.path.join("bin.dat"), [0_u8, 1, 2, 3]).unwrap();

    let files = baseline_files(&repo.path, &base).unwrap();
    assert!(files.iter().any(|file| file.path == "gone.txt" && file.kind == ChangeKind::Deleted), "{files:?}");
    assert!(files.iter().any(|file| file.path == "bin.dat" && file.kind == ChangeKind::Modified), "{files:?}");

    let binary = baseline_file(&repo.path, &base, "bin.dat", 3).unwrap();
    assert!(binary.binary, "{binary:?}");
    assert_eq!(binary.old_bytes, Some(3));
    assert_eq!(binary.new_bytes, Some(4));

    let deleted = baseline_file(&repo.path, &base, "gone.txt", 3).unwrap();
    assert!(deleted.lines.iter().any(|line| line.kind == awegit_git::DiffLineKind::Delete), "{deleted:?}");
}

fn changed_lines(diff: &awegit_git::FileDiff) -> usize {
    diff.lines.iter().filter(|line| matches!(line.kind, DiffLineKind::Add | DiffLineKind::Delete)).count()
}

#[test]
fn baseline_can_ignore_whitespace() {
    let repo = repo();
    let base = commit_file(&repo, "a.txt", "one  \n", "base");
    fs::write(repo.path.join("a.txt"), "one\n").unwrap();

    let plain = baseline_file(&repo.path, &base, "a.txt", 3).unwrap();
    assert!(changed_lines(&plain) > 0, "{plain:?}");
    let ignored = baseline_file_with(&repo.path, &base, "a.txt", 3, true).unwrap();
    assert_eq!(changed_lines(&ignored), 0, "{ignored:?}");
}

#[test]
fn commit_and_compare_diffs_can_ignore_whitespace() {
    let repo = repo();
    let first = commit_file(&repo, "a.txt", "one  \n", "first");
    let second = commit_file(&repo, "a.txt", "one\n", "second");

    let plain = show_commit_file_with(&repo.path, &second, "a.txt", 3, false).unwrap();
    assert!(changed_lines(&plain) > 0, "{plain:?}");
    let ignored = show_commit_file_with(&repo.path, &second, "a.txt", 3, true).unwrap();
    assert_eq!(changed_lines(&ignored), 0, "{ignored:?}");

    let plain = compare_file(&repo.path, &first, &second, "a.txt", 3, false).unwrap();
    assert!(changed_lines(&plain) > 0, "{plain:?}");
    let ignored = compare_file(&repo.path, &first, &second, "a.txt", 3, true).unwrap();
    assert_eq!(changed_lines(&ignored), 0, "{ignored:?}");
}
