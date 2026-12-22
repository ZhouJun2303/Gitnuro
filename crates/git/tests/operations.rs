mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use awegit_git::{
    blob_view, commit, commit_log, commits_from, conflict_sides, conflict_view, discard_lines, file_diff,
    file_diff_with, file_preview, in_progress, index_lock_for_error, launch_merge_tool, merge_preview, perform,
    remove_index_lock_at, remove_stale_index_lock, repository_refs, search_commits, search_log, stage_all, stage_hunk,
    stage_line, stage_lines, stage_paths, stale_index_lock, stale_index_lock_for_error, status, stop_process_tree, unstage_paths, ChangeKind,
    CommitRequest, InProgress, LineEdit, Mutation, RebaseStep, ResetMode,
};

fn repo() -> common::TempRepo {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    // A global `core.hooksPath` (for example a commit-msg format check) must not decide these tests.
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    repo
}

fn bare() -> common::TempRepo {
    let repo = common::TempRepo::new();
    repo.git(&["init", "--bare", "-b", "main"]);
    repo
}

fn file_url(path: &Path) -> String {
    let text = path.display().to_string().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//") {
        format!("file://{rest}")
    } else {
        format!("file:///{text}")
    }
}

#[test]
fn submodule_head_change_can_be_staged_and_committed() {
    let module = repo();
    commit_file(&module, "module.txt", "one\n", "module base");

    let superproject = repo();
    superproject.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        &file_url(&module.path),
        "vendor",
    ]);
    superproject.git(&["commit", "-m", "add submodule"]);

    commit_file(&module, "module.txt", "two\n", "module update");
    superproject.git(&["-C", "vendor", "fetch", "--quiet"]);
    superproject.git(&["-C", "vendor", "checkout", "--quiet", "--detach", "FETCH_HEAD"]);

    let before = status(&superproject.path).unwrap();
    assert!(before.unstaged.iter().any(|change| change.path == "vendor"));
    let unstaged_diff = file_diff(&superproject.path, "vendor", false).unwrap();
    assert!(unstaged_diff.lines.iter().any(|line| line.text.starts_with("-Subproject commit ")), "{unstaged_diff:?}");
    assert!(unstaged_diff.lines.iter().any(|line| line.text.starts_with("+Subproject commit ")), "{unstaged_diff:?}");

    stage_paths(&superproject.path, &["vendor".into()]).unwrap();
    let path_staged = status(&superproject.path).unwrap();
    assert!(path_staged.staged.iter().any(|change| change.path == "vendor"));
    assert!(!path_staged.unstaged.iter().any(|change| change.path == "vendor"));
    let staged_diff = file_diff(&superproject.path, "vendor", true).unwrap();
    assert!(staged_diff.lines.iter().any(|line| line.text.starts_with("-Subproject commit ")), "{staged_diff:?}");
    assert!(staged_diff.lines.iter().any(|line| line.text.starts_with("+Subproject commit ")), "{staged_diff:?}");

    unstage_paths(&superproject.path, &["vendor".into()]).unwrap();

    stage_all(&superproject.path).unwrap();
    let staged = status(&superproject.path).unwrap();
    assert!(staged.staged.iter().any(|change| change.path == "vendor"));
    assert!(!staged.unstaged.iter().any(|change| change.path == "vendor"));
    let scoped = awegit_git::status_paths_with(&superproject.path, false, &["vendor".into()]).unwrap();
    assert!(scoped.staged.iter().any(|change| change.path == "vendor"));
    assert!(!scoped.unstaged.iter().any(|change| change.path == "vendor"));

    commit(
        &superproject.path,
        CommitRequest {
            summary: "test: update submodule".into(),
            description: String::new(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: true,
            convention: false,
            types: Vec::new(),
        },
    )
    .unwrap();
    let after = status(&superproject.path).unwrap();
    assert!(after.staged.is_empty(), "{after:?}");
    assert!(after.unstaged.is_empty(), "{after:?}");
}

#[test]
fn clone_recursively_initializes_submodules() {
    let module = repo();
    commit_file(&module, "module.txt", "module\n", "test: module");

    let source = repo();
    source.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        &file_url(&module.path),
        "vendor",
    ]);
    source.git(&["commit", "-m", "test: add submodule"]);

    let destination = std::env::temp_dir().join(format!(
        "awegit-recursive-clone-{}",
        SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _cleanup = RemoveDir(destination.clone());

    // Git protects recursive clones from file:// submodule URLs by default. The
    // test opts into the local transport so it can use temporary repositories.
    let previous = std::env::var_os("GIT_ALLOW_PROTOCOL");
    std::env::set_var("GIT_ALLOW_PROTOCOL", "file");
    let result = perform(
        &source.path,
        Mutation::Clone {
            url: file_url(&source.path),
            destination: destination.display().to_string(),
            large_repo: false,
        },
    );
    match previous {
        Some(value) => std::env::set_var("GIT_ALLOW_PROTOCOL", value),
        None => std::env::remove_var("GIT_ALLOW_PROTOCOL"),
    }
    result.unwrap();

    assert_eq!(
        fs::read_to_string(destination.join("vendor/module.txt"))
            .unwrap()
            .trim(),
        "module"
    );
}

#[test]
fn large_clone_resumes_missing_blobs_without_losing_history_or_overwriting_files() {
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

    let source = repo();
    source.git(&["config", "uploadpack.allowFilter", "true"]);
    source.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
    commit_file(&source, "version.txt", "old", "first");
    source.git(&["branch", "previous"]);
    for i in 0..800 {
        fs::write(source.path.join(format!("file-{i}")), format!("data {i}")).unwrap();
    }
    source.git(&["add", "."]);
    commit_file(&source, "version.txt", "current", "second");
    let url = file_url(&source.path);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("custom folder");
    let clone = |url: &str| perform(root.path(), Mutation::Clone {
        url: url.to_string(), destination: path.display().to_string(), large_repo: true,
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let token = cancel.clone();
    let result = awegit_git::with_cancellation(cancel, || {
        awegit_git::with_transfer_details(move |_, meter| {
            if meter.total == 801 && meter.current == 768 && meter.stage == "receiving" {
                token.store(true, Ordering::Release);
            }
        }, || clone(&url))
    });
    assert!(result.unwrap_err().to_string().contains("cancelled"));
    let missing = |tree| git_at(&path, &["rev-list", "--objects", "--no-object-names", "--missing=print", tree])
        .lines().filter(|line| line.starts_with('?')).count();
    assert_eq!(missing("HEAD^{tree}"), 33);
    assert!(clone(&format!("{url}-wrong")).is_err());
    fs::write(path.join("version.txt"), "my file").unwrap();
    assert!(clone(&url).is_err());
    assert_eq!(fs::read_to_string(path.join("version.txt")).unwrap(), "my file");
    fs::remove_file(path.join("version.txt")).unwrap();
    let (result, log) = awegit_git::capture_output(|| clone(&url));
    result.unwrap();
    assert!(!log.contains("git clone"), "{log}");
    assert_eq!(missing("HEAD^{tree}"), 0);
    assert_eq!(missing("HEAD"), 1);
    assert_eq!(git_at(&path, &["rev-list", "--count", "HEAD"]).trim(), "2");
    assert_eq!(git_at(&path, &["rev-parse", "origin/previous"]), git_at(&path, &["rev-parse", "HEAD^"]));
    let refs = repository_refs(&path).unwrap();
    assert_eq!(refs.remotes.len(), 1, "{:?}", refs.remotes);
    let origin = &refs.remotes[0];
    assert_eq!(origin.name, "origin");
    assert_eq!(origin.url.as_deref(), Some(url.as_str()));
    assert_eq!(origin.head.as_deref(), Some("main"));
    assert_eq!(origin.branches, ["main", "previous"]);
    assert_eq!(fs::read_to_string(path.join("version.txt")).unwrap().trim(), "current");
    assert_eq!(git_at(&path, &["status", "--porcelain"]), "");
    assert!(!path.join(".git/awegit-clone-pending").exists());
}

fn commit_file(repo: &common::TempRepo, name: &str, body: &str, message: &str) {
    fs::write(repo.path.join(name), body).unwrap();
    repo.git(&["add", "--", name]);
    repo.git(&["commit", "-m", message]);
}

fn git_at(path: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(path)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap_or_else(|error| panic!("git is not on PATH: {error}"));
    assert!(
        output.status.success(),
        "git {args:?} failed\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

struct RemoveWorktree {
    repo: PathBuf,
    path: PathBuf,
}

impl Drop for RemoveWorktree {
    fn drop(&mut self) {
        let _ = Command::new("git")
            .current_dir(&self.repo)
            .args(["worktree", "remove", "--force"])
            .arg(&self.path)
            .env("GIT_TERMINAL_PROMPT", "0")
            .status();
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn stage_all_keeps_space_and_unicode_names() {
    let repo = repo();
    fs::write(repo.path.join("a b.txt"), "space\n").unwrap();
    fs::write(repo.path.join("中文.txt"), "zh\n").unwrap();
    stage_all(&repo.path).unwrap();
    awegit_git::commit(
        &repo.path,
        awegit_git::CommitRequest {
            summary: "names".into(),
            description: String::new(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: true,
            convention: false,
            types: Vec::new(),
        },
    )
    .unwrap();
    let listed = git_at(&repo.path, &["ls-files", "-z"]);
    assert!(listed.contains("a b.txt"), "{listed}");
    assert!(listed.contains("中文.txt"), "{listed}");
}

#[test]
fn fetch_push_and_fast_forward() {
    let origin = bare();
    let local = repo();
    commit_file(&local, "a.txt", "one\n", "first");
    let url = file_url(&origin.path);
    perform(
        &local.path,
        Mutation::AddRemote {
            name: "origin".into(),
            url: url.clone(),
        },
    )
    .unwrap();
    perform(
        &local.path,
        Mutation::Push {
            remote: Some("origin".into()),
            set_upstream: true,
            tags: false,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
        },
    )
    .unwrap();

    let other = std::env::temp_dir().join(format!(
        "awegit-clone-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    git_at(
        &std::env::temp_dir(),
        &["clone", &url, other.to_str().unwrap()],
    );
    let _cleanup = RemoveDir(other.clone());
    git_at(&other, &["config", "commit.gpgsign", "false"]);
    git_at(&other, &["config", "core.hooksPath", ".git/no-hooks"]);
    git_at(&other, &["config", "user.name", "Test"]);
    git_at(&other, &["config", "user.email", "test@example.com"]);

    commit_file(&local, "a.txt", "two\n", "second");
    let ahead = repository_refs(&local.path).unwrap();
    let main = ahead
        .branches
        .iter()
        .find(|branch| branch.name == "main")
        .unwrap();
    assert_eq!(main.ahead, 1, "{main:?}");
    assert_eq!(main.behind, 0, "{main:?}");

    perform(
        &local.path,
        Mutation::Push {
            remote: Some("origin".into()),
            set_upstream: false,
            tags: false,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
        },
    )
    .unwrap();

    perform(
        &other,
        Mutation::Pull {
            rebase: false,
            autostash: false,
        },
    )
    .unwrap();
    let log = git_at(&other, &["log", "--format=%s"]);
    assert!(log.contains("second"), "{log}");
    assert!(log.contains("first"), "{log}");
}

#[test]
fn push_with_no_new_commit_reports_an_unreachable_remote() {
    let origin = bare();
    let local = repo();
    commit_file(&local, "a.txt", "one\n", "first");
    perform(
        &local.path,
        Mutation::AddRemote {
            name: "origin".into(),
            url: file_url(&origin.path),
        },
    )
    .unwrap();
    perform(
        &local.path,
        Mutation::Push {
            remote: Some("origin".into()),
            set_upstream: true,
            tags: false,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
        },
    )
    .unwrap();

    let missing = origin.path.with_extension("missing.git");
    local.git(&["remote", "set-url", "origin", &file_url(&missing)]);
    let error = perform(
        &local.path,
        Mutation::Push {
            remote: Some("origin".into()),
            set_upstream: false,
            tags: false,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("Could not read from remote repository"), "{error}");
}

#[test]
fn push_ref_same_name_pushes_the_chosen_branch() {
    let origin = bare();
    let local = repo();
    commit_file(&local, "a.txt", "main\n", "main commit");
    let url = file_url(&origin.path);
    perform(
        &local.path,
        Mutation::AddRemote {
            name: "origin".into(),
            url,
        },
    )
    .unwrap();
    local.git(&["checkout", "-b", "work"]);
    commit_file(&local, "a.txt", "work\n", "work commit");
    local.git(&["checkout", "main"]);

    perform(
        &local.path,
        Mutation::PushRef {
            remote: "origin".into(),
            branch: "work".into(),
            source_commit: None,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
            remote_branch: String::new(),
            remote_ref: None,
            set_upstream: true,
            tags: false,
        },
    )
    .unwrap();

    let log = git_at(&origin.path, &["log", "--format=%s", "work"]);
    assert!(
        log.contains("work commit"),
        "pushed HEAD instead of the branch tip: {log}"
    );
}

#[test]
fn marks_commits_that_exist_only_on_a_remote() {
    let origin = bare();
    let local = repo();
    commit_file(&local, "a.txt", "one\n", "first");
    let url = file_url(&origin.path);
    perform(
        &local.path,
        Mutation::AddRemote {
            name: "origin".into(),
            url: url.clone(),
        },
    )
    .unwrap();
    perform(
        &local.path,
        Mutation::Push {
            remote: Some("origin".into()),
            set_upstream: true,
            tags: false,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
        },
    )
    .unwrap();

    let other = std::env::temp_dir().join(format!(
        "awegit-remote-only-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    git_at(
        &std::env::temp_dir(),
        &["clone", &url, other.to_str().unwrap()],
    );
    let _cleanup = RemoveDir(other.clone());
    git_at(&other, &["config", "commit.gpgsign", "false"]);
    git_at(&other, &["config", "core.hooksPath", ".git/no-hooks"]);
    git_at(&other, &["config", "user.name", "Test"]);
    git_at(&other, &["config", "user.email", "test@example.com"]);
    fs::write(other.join("a.txt"), "two\n").unwrap();
    git_at(&other, &["add", "--", "a.txt"]);
    git_at(&other, &["commit", "-m", "second"]);
    git_at(&other, &["push", "origin", "HEAD:main"]);
    perform(
        &local.path,
        Mutation::Fetch {
            remote: Some("origin".into()),
            prune: false,
            tags: false,
        },
    )
    .unwrap();

    let rows = commit_log(&local.path, 50).unwrap();
    let second = rows
        .iter()
        .find(|row| row.summary == "second")
        .expect("remote tip missing");
    assert!(
        second.remote_only,
        "remote tip should be remote-only: {second:?}"
    );
    assert!(
        !second.unpushed,
        "remote tip should not be unpushed: {second:?}"
    );
    let first = rows
        .iter()
        .find(|row| row.summary == "first")
        .expect("local tip missing");
    assert!(
        !first.remote_only && !first.unpushed,
        "shared base should be plain: {first:?}"
    );

    // Another local branch reaches the fetched commit: the whole-repository view keeps it
    // plain, but a view filtered to main and its upstream still fades it.
    local.git(&["branch", "keep", "origin/main"]);
    let rows = commit_log(&local.path, 50).unwrap();
    let second = rows
        .iter()
        .find(|row| row.summary == "second")
        .expect("remote tip missing");
    assert!(
        !second.remote_only,
        "a local branch reaches it: {second:?}"
    );
    let revs = ["main".to_string(), "origin/main".to_string()];
    let rows = commits_from(&local.path, 50, &revs, false).unwrap();
    let second = rows
        .iter()
        .find(|row| row.summary == "second")
        .expect("remote tip missing");
    assert!(
        second.remote_only,
        "main does not reach it: {second:?}"
    );
    let first = rows
        .iter()
        .find(|row| row.summary == "first")
        .expect("shared base missing");
    assert!(!first.remote_only, "main reaches the base: {first:?}");

    commit_file(&local, "b.txt", "local\n", "local work");
    let rows = commit_log(&local.path, 50).unwrap();
    let work = rows
        .iter()
        .find(|row| row.summary == "local work")
        .expect("local commit missing");
    assert!(work.unpushed, "local commit should be unpushed: {work:?}");
    assert!(
        !work.remote_only,
        "local commit should not be remote-only: {work:?}"
    );
}

#[test]
fn merge_conflict_rebase_abort_stash_and_tag() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    fs::write(repo.path.join("a.txt"), "dirty\n").unwrap();
    perform(
        &repo.path,
        Mutation::Stash {
            include_untracked: false,
            message: "wip".into(),
        },
    )
    .unwrap();
    let clean = status(&repo.path).unwrap();
    assert!(
        clean.staged.is_empty() && clean.unstaged.is_empty(),
        "{clean:?}"
    );
    let stashed = repository_refs(&repo.path).unwrap();
    assert!(
        stashed
            .stashes
            .iter()
            .any(|stash| stash.summary.contains("wip")),
        "{:?}",
        stashed.stashes
    );
    perform(
        &repo.path,
        Mutation::StashPop {
            name: String::new(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "dirty\n"
    );
    fs::write(repo.path.join("a.txt"), "one\n").unwrap();

    perform(
        &repo.path,
        Mutation::Tag {
            name: "v1".into(),
            rev: String::new(),
            message: String::new(),
        },
    )
    .unwrap();
    assert!(repository_refs(&repo.path)
        .unwrap()
        .tags
        .iter()
        .any(|tag| tag.name == "v1"));

    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "a.txt", "topic\n", "topic");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    let conflict = perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    );
    assert!(conflict.is_err(), "merge should conflict");
    assert_eq!(in_progress(&repo.path).unwrap(), Some(InProgress::Merge));
    perform(&repo.path, Mutation::Abort).unwrap();
    assert_eq!(in_progress(&repo.path).unwrap(), None);

    repo.git(&["checkout", "-b", "side", "HEAD~1"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    let rebase = perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: false,
        },
    );
    assert!(rebase.is_err(), "rebase should conflict");
    assert_eq!(in_progress(&repo.path).unwrap(), Some(InProgress::Rebase));
    perform(&repo.path, Mutation::Abort).unwrap();
    assert_eq!(in_progress(&repo.path).unwrap(), None);
}

#[test]
fn resets_cherry_pick_and_revert() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "first");
    fs::write(repo.path.join("a.txt"), "two\n").unwrap();
    fs::write(repo.path.join("b.txt"), "extra\n").unwrap();
    repo.git(&["add", "a.txt", "b.txt"]);
    repo.git(&["commit", "-m", "second"]);

    perform(
        &repo.path,
        Mutation::Reset {
            rev: "HEAD~1".into(),
            mode: ResetMode::Soft,
        },
    )
    .unwrap();
    assert!(repo.output(&["log", "-1", "--format=%s"]).contains("first"));
    let soft = status(&repo.path).unwrap();
    assert!(soft.unstaged.is_empty(), "{soft:?}");
    assert!(soft.staged.iter().any(|file| file.path == "a.txt"));
    assert!(soft.staged.iter().any(|file| file.path == "b.txt"));

    repo.git(&["commit", "-m", "second-again"]);
    perform(
        &repo.path,
        Mutation::Reset {
            rev: "HEAD~1".into(),
            mode: ResetMode::Mixed,
        },
    )
    .unwrap();
    let mixed = status(&repo.path).unwrap();
    assert!(mixed.staged.is_empty(), "{mixed:?}");
    assert!(
        mixed.unstaged.iter().any(|file| file.path == "b.txt"),
        "{mixed:?}"
    );

    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "second-3"]);
    perform(
        &repo.path,
        Mutation::Reset {
            rev: "HEAD~1".into(),
            mode: ResetMode::Hard,
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(!repo.path.join("b.txt").exists());
    let hard = status(&repo.path).unwrap();
    assert!(
        hard.staged.is_empty() && hard.unstaged.is_empty(),
        "{hard:?}"
    );

    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "c.txt", "c\n", "from-side");
    repo.git(&["checkout", "main"]);
    perform(
        &repo.path,
        Mutation::CherryPick {
            rev: "side".into(),
            revs: Vec::new(),
            record: false,
        },
    )
    .unwrap();
    assert!(repo.output(&["log", "--format=%s"]).contains("from-side"));
    assert!(repo.path.join("c.txt").exists());
    perform(&repo.path, Mutation::Revert { rev: "HEAD".into(), no_commit: false, message: String::new() }).unwrap();
    assert!(!repo.path.join("c.txt").exists());
    assert!(repo
        .output(&["log", "-1", "--format=%s"])
        .contains("revert: from-side"));
}

#[test]
fn revert_commits_the_displayed_message_once_and_preserves_local_changes() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "local.txt", "base\n", "local base");
    commit_file(&repo, "a.txt", "two\n", "feat: change a");
    let before = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    fs::write(repo.path.join("local.txt"), "staged\n").unwrap();
    repo.git(&["add", "local.txt"]);
    fs::write(repo.path.join("local.txt"), "unstaged\n").unwrap();
    fs::write(repo.path.join("untracked.txt"), "keep\n").unwrap();
    let staged = repo.output(&["diff", "--cached"]);
    let unstaged = repo.output(&["diff"]);
    let message = format!("revert: restore a\n\nReason for reverting.\n\nThis reverts commit {before}.");
    repo.git(&["config", "core.hooksPath", ".git/hooks"]);
    let hook = repo.path.join(".git/hooks/commit-msg");
    fs::write(&hook, "#!/bin/sh\ncase \"$(head -n 1 \"$1\")\" in\n  'revert: '*) ;;\n  *) exit 1 ;;\nesac\ncat \"$1\" >> .git/revert-hook-message\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    perform(&repo.path, Mutation::Revert { rev: before.clone(), no_commit: false, message: message.clone() }).unwrap();
    assert_eq!(repo.output(&["log", "-1", "--format=%B"]).trim(), message);
    assert_eq!(repo.output(&["rev-parse", "HEAD^1"]).trim(), before);
    assert_eq!(fs::read_to_string(repo.path.join(".git/revert-hook-message")).unwrap().trim(), message);
    assert_eq!(repo.output(&["diff", "--cached"]), staged);
    assert_eq!(repo.output(&["diff"]), unstaged);
    assert_eq!(fs::read_to_string(repo.path.join("untracked.txt")).unwrap(), "keep\n");
    assert_eq!(fs::read_to_string(repo.path.join("a.txt")).unwrap(), "one\n");
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    assert!(repo.output(&["stash", "list"]).trim().is_empty());
}

#[test]
fn revert_without_commit_keeps_head_and_preserves_staged_and_unstaged_changes() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "local.txt", "base\n", "local base");
    commit_file(&repo, "a.txt", "two\n", "feat: change a");
    let before = repo.output(&["rev-parse", "HEAD"]);
    fs::write(repo.path.join("local.txt"), "staged\n").unwrap();
    repo.git(&["add", "local.txt"]);
    fs::write(repo.path.join("local.txt"), "unstaged\n").unwrap();
    fs::write(repo.path.join("untracked.txt"), "keep\n").unwrap();
    let local_staged = repo.output(&["diff", "--cached", "--", "local.txt"]);
    let local_unstaged = repo.output(&["diff", "--", "local.txt"]);
    perform(&repo.path, Mutation::Revert { rev: "HEAD".into(), no_commit: true, message: String::new() }).unwrap();
    assert_eq!(repo.output(&["rev-parse", "HEAD"]), before);
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    let snap = status(&repo.path).unwrap();
    assert!(snap.staged.iter().any(|file| file.path == "a.txt"), "{snap:?}");
    assert_eq!(fs::read_to_string(repo.path.join("a.txt")).unwrap(), "one\n");
    assert_eq!(repo.output(&["diff", "--cached", "--", "local.txt"]), local_staged);
    assert_eq!(repo.output(&["diff", "--", "local.txt"]), local_unstaged);
    assert_eq!(fs::read_to_string(repo.path.join("untracked.txt")).unwrap(), "keep\n");
    assert!(repo.output(&["stash", "list"]).trim().is_empty());
}

#[test]
fn revert_conflict_continue_respects_the_commit_choice_and_message() {
    for no_commit in [false, true] {
        let repo = repo();
        commit_file(&repo, "a.txt", "one\n", "base");
        commit_file(&repo, "a.txt", "two\n", "feat: change a");
        let original = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
        commit_file(&repo, "a.txt", "three\n", "later");
        let before = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
        let message = format!("revert: restore a\n\nA detailed reason.\n\nThis reverts commit {original}.");
        assert!(perform(&repo.path, Mutation::Revert { rev: original, no_commit, message: message.clone() }).is_err());
        assert_eq!(in_progress(&repo.path).unwrap(), Some(InProgress::Revert));
        assert!(perform(&repo.path, Mutation::Continue { message: String::new() }).is_err());
        assert_eq!(repo.output(&["rev-parse", "HEAD"]).trim(), before);
        perform(&repo.path, Mutation::Resolve { file: "a.txt".into(), side: "text".into(), text: "one\n".into() }).unwrap();
        perform(&repo.path, Mutation::Continue { message: String::new() }).unwrap();
        assert_eq!(in_progress(&repo.path).unwrap(), None);
        if no_commit {
            assert_eq!(repo.output(&["rev-parse", "HEAD"]).trim(), before);
            assert!(status(&repo.path).unwrap().staged.iter().any(|file| file.path == "a.txt"));
            assert!(perform(&repo.path, Mutation::Continue { message: String::new() }).is_err());
        } else {
            assert_eq!(repo.output(&["rev-parse", "HEAD^1"]).trim(), before);
            assert_eq!(repo.output(&["log", "-1", "--format=%B"]).trim(), message);
            assert!(status(&repo.path).unwrap().staged.is_empty());
        }
        assert_eq!(fs::read_to_string(repo.path.join("a.txt")).unwrap(), "one\n");
    }
}

#[test]
fn revert_without_commit_abort_clears_the_choice_before_the_next_revert() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "a.txt", "two\n", "feat: change a");
    let original = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    commit_file(&repo, "a.txt", "three\n", "later");
    let before = repo.output(&["rev-parse", "HEAD"]);
    assert!(perform(&repo.path, Mutation::Revert { rev: original.clone(), no_commit: true, message: String::new() }).is_err());
    perform(&repo.path, Mutation::Abort).unwrap();
    assert_eq!(repo.output(&["rev-parse", "HEAD"]), before);
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    assert_eq!(fs::read_to_string(repo.path.join("a.txt")).unwrap(), "three\n");
    assert!(perform(&repo.path, Mutation::Revert { rev: original.clone(), no_commit: false, message: String::new() }).is_err());
    perform(&repo.path, Mutation::Resolve { file: "a.txt".into(), side: "text".into(), text: "one\n".into() }).unwrap();
    perform(&repo.path, Mutation::Continue { message: String::new() }).unwrap();
    assert_eq!(repo.output(&["log", "-1", "--format=%B"]).trim(), format!("revert: feat: change a\n\nThis reverts commit {original}."));
    assert_eq!(repo.output(&["rev-parse", "HEAD^1"]), before);
}

#[test]
fn line_stage_keeps_the_other_line() {
    let repo = repo();
    fs::write(repo.path.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "base"]);
    fs::write(repo.path.join("a.txt"), "1\nTWO\nTHREE\n4\n5\n").unwrap();

    let diff = file_diff(&repo.path, "a.txt", false).unwrap();
    let line = diff
        .lines
        .iter()
        .find(|line| line.text == "+TWO")
        .expect("added line");
    stage_line(
        &repo.path,
        "a.txt",
        "TWO",
        true,
        line.stage_at.expect("stage index"),
        false,
    )
    .unwrap();

    let cached = repo.output(&["diff", "--cached"]);
    assert!(cached.contains("TWO"), "{cached}");
    assert!(!cached.contains("THREE"), "{cached}");
    let pending = repo.output(&["diff"]);
    assert!(pending.contains("THREE"), "{pending}");
}

#[test]
fn line_stage_handles_a_comma_in_the_path() {
    let repo = repo();
    fs::write(repo.path.join("a,b.txt"), "1\n2\n").unwrap();
    repo.git(&["add", "-A", "--", "."]);
    repo.git(&["commit", "-m", "base"]);
    fs::write(repo.path.join("a,b.txt"), "1\nTWO\n2\n").unwrap();

    let diff = file_diff(&repo.path, "a,b.txt", false).unwrap();
    let line = diff
        .lines
        .iter()
        .find(|line| line.text == "+TWO")
        .expect("added line");
    stage_line(
        &repo.path,
        "a,b.txt",
        "TWO",
        true,
        line.stage_at.expect("stage index"),
        false,
    )
    .unwrap();

    let cached = repo.output(&["diff", "--cached"]);
    assert!(cached.contains("TWO"), "{cached}");
}

#[test]
fn preview_reads_a_png() {
    let repo = repo();
    let png = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52,
    ];
    fs::write(repo.path.join("dot.png"), png).unwrap();
    let preview = file_preview(&repo.path, "dot.png").unwrap().expect("png");
    assert_eq!(preview.mime, "image/png");
    assert!(preview.data_url.starts_with("data:image/png;base64,"));
    assert!(file_preview(&repo.path, "missing.png").unwrap().is_none());
}

#[test]
fn ico_and_tga_previews_use_the_same_renderer_for_every_git_side() {
    let repo = repo();
    let mut ico = vec![0; 22];
    ico[..6].copy_from_slice(&[0, 0, 1, 0, 1, 0]);
    let mut tga = vec![0; 21];
    tga[2] = 2;
    tga[12] = 1;
    tga[14] = 1;
    tga[16] = 24;
    tga[18..].copy_from_slice(&[45, 70, 100]);

    for (file, bytes, mime) in [("dot.ICO", ico, "image/x-icon"), ("dot.TGA", tga, "image/bmp")] {
        fs::write(repo.path.join(file), bytes).unwrap();
        repo.git(&["add", "--", file]);
        repo.git(&["commit", "-m", "test: add image"]);
        let preview = file_preview(&repo.path, file).unwrap().unwrap();
        assert_eq!(preview.mime, mime);
        assert_eq!(awegit_git::index_preview(&repo.path, file).unwrap().as_ref(), Some(&preview));
        assert_eq!(awegit_git::blob_preview(&repo.path, "HEAD", file).unwrap().as_ref(), Some(&preview));
        assert_eq!(blob_view(&repo.path, "HEAD", file).unwrap().preview, Some(preview));
    }
}

#[test]
fn binary_diff_reads_the_requested_versions_and_reports_changed_offsets() {
    use awegit_git::{binary_diff, ExcelSource};

    let repo = repo();
    let file = "module.pyc";
    let mut bytes = [0; 17];
    fs::write(repo.path.join(file), bytes).unwrap();
    repo.git(&["add", "--", file]);
    repo.git(&["commit", "-m", "test: add bytecode"]);
    bytes[16] = 1;
    fs::write(repo.path.join(file), bytes).unwrap();
    repo.git(&["add", "--", file]);
    bytes[16] = 2;
    fs::write(repo.path.join(file), bytes).unwrap();

    let head = ExcelSource::Rev { rev: "HEAD".into() };
    for (old, new, expected) in [
        (&head, &ExcelSource::Index, (0, 1)),
        (&ExcelSource::Index, &ExcelSource::Worktree, (1, 2)),
    ] {
        let diff = binary_diff(&repo.path, file, None, Some(old), Some(new)).unwrap();
        assert_eq!(diff.rows.len(), 1);
        assert_eq!(diff.rows[0].offset, 16);
        assert_eq!(diff.rows[0].old, [expected.0]);
        assert_eq!(diff.rows[0].new, [expected.1]);
    }
}

#[test]
fn index_preview_reads_the_staged_image_and_bounds_missing_and_large_files() {
    let repo = repo();
    let image = repo.path.join("图片.png");
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDRstaged";
    fs::write(&image, png).unwrap();
    repo.git(&["add", "--", "图片.png"]);
    let staged = awegit_git::index_preview(&repo.path, "图片.png").unwrap().unwrap();
    assert_eq!(staged, file_preview(&repo.path, "图片.png").unwrap().unwrap());
    fs::write(&image, [png.as_slice(), b"work tree"].concat()).unwrap();
    assert_ne!(staged, file_preview(&repo.path, "图片.png").unwrap().unwrap());
    assert_eq!(Some(staged.clone()), awegit_git::index_preview(&repo.path, "图片.png").unwrap());
    fs::remove_file(&image).unwrap();
    assert_eq!(Some(staged), awegit_git::index_preview(&repo.path, "图片.png").unwrap());
    assert!(awegit_git::index_preview(&repo.path, "missing.png").unwrap().is_none());
    assert!(awegit_git::index_preview(&repo.path, "../outside.png").is_err());
    let large = repo.path.join("large.png");
    fs::write(&large, png).unwrap();
    fs::OpenOptions::new().write(true).open(&large).unwrap().set_len(8_000_001).unwrap();
    repo.git(&["add", "--", "large.png"]);
    assert!(awegit_git::index_preview(&repo.path, "large.png").unwrap().is_none());
    repo.git(&["rm", "--cached", "--", "图片.png"]);
    assert!(awegit_git::index_preview(&repo.path, "图片.png").unwrap().is_none());
}

#[test]
fn cancel_stops_a_child_process() {
    let mut command = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
    if cfg!(windows) {
        command.args(["-n", "30", "127.0.0.1"]);
    } else {
        command.arg("30");
    }
    command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = command.spawn().unwrap();
    let started = std::time::Instant::now();
    stop_process_tree(child.id());
    let status = child.wait().unwrap();
    assert!(!status.success(), "{status}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "cancel took {:?}",
        started.elapsed()
    );
}

#[test]
fn hunk_stage_keeps_only_that_hunk() {
    let repo = repo();
    fs::write(repo.path.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "base"]);
    fs::write(repo.path.join("a.txt"), "1\n2-changed\n3\n4\n5-changed\n").unwrap();

    stage_hunk(&repo.path, "a.txt", 0, false, false).unwrap();
    let cached = repo.output(&["diff", "--cached"]);
    assert!(cached.contains("2-changed"), "{cached}");
    assert!(!cached.contains("5-changed"), "{cached}");
    let unstaged = file_diff(&repo.path, "a.txt", false).unwrap();
    assert!(
        unstaged
            .lines
            .iter()
            .any(|line| line.text.contains("5-changed")),
        "{unstaged:?}"
    );
}

#[test]
fn interactive_rebase_drops_a_commit() {
    let repo = repo();
    commit_file(&repo, "base.txt", "base\n", "base");
    let onto = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    commit_file(&repo, "drop.txt", "gone\n", "drop-me");
    let drop = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    commit_file(&repo, "keep.txt", "stay\n", "keep-me");

    perform(
        &repo.path,
        Mutation::RebaseInteractive {
            onto: onto.clone(),
            drop: vec![drop],
            steps: Vec::new(),
            autostash: false,
            update_refs: false,
        },
    )
    .unwrap();
    let log = repo.output(&["log", "--format=%s"]);
    assert!(log.contains("keep-me"), "{log}");
    assert!(log.contains("base"), "{log}");
    assert!(!log.contains("drop-me"), "{log}");
    assert!(!repo.path.join("drop.txt").exists());
    assert!(repo.path.join("keep.txt").exists());
}

#[test]
fn squash_replays_commits_after_the_range() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    commit_file(&repo, "b.txt", "b\n", "second");
    let second = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    commit_file(&repo, "c.txt", "c\n", "third");
    let third = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    commit_file(&repo, "d.txt", "d\n", "fourth");
    fs::write(repo.path.join("dirty.txt"), "nope\n").unwrap();
    perform(
        &repo.path,
        Mutation::Squash {
            from: second.clone(),
            to: third.clone(),
            summary: "squashed".into(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("dirty.txt")).unwrap(),
        "nope\n"
    );
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
    let log = repo.output(&["log", "--format=%s"]);
    assert!(log.contains("base"), "{log}");
    assert!(log.contains("squashed"), "{log}");
    assert!(log.contains("fourth"), "{log}");
    assert!(!log.contains("second"), "{log}");
    assert!(!log.contains("third"), "{log}");
    assert_eq!(fs::read_to_string(repo.path.join("d.txt")).unwrap(), "d\n");
}

#[test]
fn squash_rejects_a_merge() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    let base = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "b.txt", "b\n", "topic");
    repo.git(&["checkout", "main"]);
    repo.git(&["merge", "--no-ff", "topic", "-m", "merge topic"]);

    let error = perform(
        &repo.path,
        Mutation::Squash {
            from: base,
            to: "HEAD".into(),
            summary: "squashed".into(),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("merge"), "{error}");
    assert!(repo
        .output(&["log", "-1", "--format=%s"])
        .contains("merge topic"));
}

#[test]
fn submodule_and_worktree() {
    let lib = repo();
    commit_file(&lib, "lib.txt", "lib\n", "lib");
    let app = repo();
    commit_file(&app, "app.txt", "app\n", "app");
    let url = file_url(&lib.path);
    app.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        &url,
        "vendor",
    ]);
    perform(&app.path, Mutation::SubmoduleUpdate).unwrap();
    let refs = repository_refs(&app.path).unwrap();
    assert!(
        refs.submodules
            .iter()
            .any(|row| row.path == "vendor" && row.ready),
        "{:?}",
        refs.submodules
    );

    let wt = app.path.with_file_name(format!(
        "{}-wt",
        app.path.file_name().unwrap().to_string_lossy()
    ));
    let _guard = RemoveWorktree {
        repo: app.path.clone(),
        path: wt.clone(),
    };
    perform(
        &app.path,
        Mutation::AddWorktree {
            path: wt.display().to_string(),
            branch: "extra".into(),
            mode: Default::default(),
            start: None,
        },
    )
    .unwrap();
    let refs = repository_refs(&app.path).unwrap();
    assert!(refs.worktrees.len() >= 2, "{:?}", refs.worktrees);
    assert!(
        refs.worktrees
            .iter()
            .any(|row| row.branch.as_deref() == Some("extra")),
        "{:?}",
        refs.worktrees
    );
}

#[test]
fn submodule_rows_report_configured_and_checked_out_branches() {
    let module = repo();
    commit_file(&module, "module.txt", "one\n", "module base");
    let superproject = repo();
    superproject.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-b",
        "main",
        &file_url(&module.path),
        "vendor",
    ]);
    superproject.git(&["commit", "-m", "add submodule"]);

    let refs = repository_refs(&superproject.path).unwrap();
    let row = refs.submodules.iter().find(|row| row.path == "vendor").expect("vendor");
    assert!(row.ready);
    assert_eq!(row.branch, "main");
    assert_eq!(row.configured_branch, "main");
    assert_eq!(row.recorded, row.id);

    superproject.git(&["config", "-f", ".gitmodules", "submodule.vendor.branch", "topic"]);
    let refs = repository_refs(&superproject.path).unwrap();
    let row = refs.submodules.iter().find(|row| row.path == "vendor").expect("vendor");
    assert_eq!(row.configured_branch, "topic");
    assert_eq!(row.branch, "main");

    superproject.git(&["-C", "vendor", "checkout", "--quiet", "--detach"]);
    let refs = repository_refs(&superproject.path).unwrap();
    let row = refs.submodules.iter().find(|row| row.path == "vendor").expect("vendor");
    assert_eq!(row.branch, "");
    assert!(!row.id.is_empty());
}

#[test]
fn discard_submodule_restores_checkout_without_touching_other_submodules() {
    let lib = repo();
    commit_file(&lib, "lib.txt", "first\n", "first");
    let app = repo();
    commit_file(&app, "app.txt", "original\n", "app");
    let url = file_url(&lib.path);
    for name in ["vendor", "other"] {
        app.git(&["-c", "protocol.file.allow=always", "submodule", "add", &url, name]);
    }
    app.git(&["commit", "-m", "add submodules"]);
    let original = app.output(&["rev-parse", "HEAD:vendor"]);
    let vendor = app.path.join("vendor");
    let other = app.path.join("other");
    fs::write(vendor.join("lib.txt"), "second\n").unwrap();
    git_at(&vendor, &["add", "lib.txt"]);
    git_at(&vendor, &["-c", "core.hooksPath=.git/no-hooks", "commit", "-m", "second"]);
    fs::write(vendor.join("local-only.txt"), "keep\n").unwrap();
    fs::write(other.join("lib.txt"), "keep this edit\n").unwrap();

    perform(&app.path, Mutation::Discard { file: "vendor".into() }).unwrap();
    assert_eq!(git_at(&vendor, &["rev-parse", "HEAD"]).trim(), original.trim());
    assert_eq!(fs::read_to_string(vendor.join("lib.txt")).unwrap().replace("\r\n", "\n"), "first\n");
    assert_eq!(fs::read_to_string(vendor.join("local-only.txt")).unwrap(), "keep\n");
    assert_eq!(fs::read_to_string(other.join("lib.txt")).unwrap(), "keep this edit\n");
    let action = git_at(&vendor, &["reflog", "-1", "--format=%gs"]);
    assert!(action.trim().starts_with("checkout:"), "{action}");
}

#[test]
fn discard_dirty_submodule_keeps_its_branch() {
    let lib = repo();
    commit_file(&lib, "lib.txt", "first\n", "first");
    let app = repo();
    commit_file(&app, "app.txt", "app\n", "app");
    app.git(&["-c", "protocol.file.allow=always", "submodule", "add", &file_url(&lib.path), "vendor"]);
    app.git(&["commit", "-m", "add submodule"]);
    let vendor = app.path.join("vendor");
    let branch = git_at(&vendor, &["symbolic-ref", "--short", "-q", "HEAD"]).trim().to_string();
    let recorded = app.output(&["rev-parse", "HEAD:vendor"]).trim().to_string();
    assert!(!branch.is_empty());

    fs::write(vendor.join("lib.txt"), "edited\n").unwrap();
    perform(&app.path, Mutation::Discard { file: "vendor".into() }).unwrap();

    assert_eq!(fs::read_to_string(vendor.join("lib.txt")).unwrap().replace("\r\n", "\n"), "first\n");
    assert_eq!(git_at(&vendor, &["rev-parse", "HEAD"]).trim(), recorded);
    assert_eq!(git_at(&vendor, &["symbolic-ref", "--short", "-q", "HEAD"]).trim(), branch);
}

#[test]
fn discard_paths_restores_submodule_and_regular_file_together() {
    let lib = repo();
    commit_file(&lib, "lib.txt", "first\n", "first");
    let app = repo();
    commit_file(&app, "app.txt", "original\n", "app");
    app.git(&["-c", "protocol.file.allow=always", "submodule", "add", &file_url(&lib.path), "vendor"]);
    app.git(&["commit", "-m", "add submodule"]);
    let vendor = app.path.join("vendor");
    let branch = git_at(&vendor, &["symbolic-ref", "--short", "-q", "HEAD"]).trim().to_string();
    let recorded = app.output(&["rev-parse", "HEAD:vendor"]).trim().to_string();
    fs::write(vendor.join("lib.txt"), "edited\n").unwrap();
    fs::write(app.path.join("app.txt"), "edited\n").unwrap();

    perform(&app.path, Mutation::DiscardPaths { files: vec!["vendor".into(), "app.txt".into()] }).unwrap();
    assert_eq!(fs::read_to_string(vendor.join("lib.txt")).unwrap().replace("\r\n", "\n"), "first\n");
    assert_eq!(fs::read_to_string(app.path.join("app.txt")).unwrap(), "original\n");
    assert_eq!(git_at(&vendor, &["rev-parse", "HEAD"]).trim(), recorded);
    assert_eq!(git_at(&vendor, &["symbolic-ref", "--short", "-q", "HEAD"]).trim(), branch);
    let after = status(&app.path).unwrap();
    assert!(after.unstaged.is_empty(), "{after:?}");
}

#[test]
fn update_one_submodule_leaves_the_other_at_its_current_commit() {
    let lib = repo();
    commit_file(&lib, "lib.txt", "first\n", "first");
    let app = repo();
    commit_file(&app, "app.txt", "app\n", "app");
    let url = file_url(&lib.path);
    for name in ["vendor", "other"] {
        app.git(&["-c", "protocol.file.allow=always", "submodule", "add", &url, name]);
    }
    app.git(&["commit", "-m", "add submodules"]);
    let original = app.output(&["rev-parse", "HEAD:vendor"]);
    for name in ["vendor", "other"] {
        let checkout = app.path.join(name);
        fs::write(checkout.join("lib.txt"), "second\n").unwrap();
        git_at(&checkout, &["add", "lib.txt"]);
        git_at(&checkout, &["-c", "core.hooksPath=.git/no-hooks", "commit", "-m", "second"]);
    }
    let other = git_at(&app.path.join("other"), &["rev-parse", "HEAD"]);

    perform(&app.path, Mutation::SubmoduleUpdatePath { path: "vendor".into() }).unwrap();
    assert_eq!(git_at(&app.path.join("vendor"), &["rev-parse", "HEAD"]).trim(), original.trim());
    assert_eq!(git_at(&app.path.join("other"), &["rev-parse", "HEAD"]), other);
}

#[test]
fn discard_paths_in_unborn_repository_still_removes_untracked_files() {
    let app = repo();
    fs::write(app.path.join("new.txt"), "untracked\n").unwrap();
    perform(&app.path, Mutation::DiscardPaths { files: vec!["new.txt".into()] }).unwrap();
    assert!(!app.path.join("new.txt").exists());
}

#[test]
fn discard_unstaged_uses_index_gitlink() {
    let lib = repo();
    commit_file(&lib, "lib.txt", "first\n", "first");
    let app = repo();
    app.git(&["-c", "protocol.file.allow=always", "submodule", "add", &file_url(&lib.path), "vendor"]);
    app.git(&["commit", "-m", "add submodule"]);
    let vendor = app.path.join("vendor");
    fs::write(vendor.join("lib.txt"), "staged commit\n").unwrap();
    git_at(&vendor, &["add", "lib.txt"]);
    git_at(&vendor, &["-c", "core.hooksPath=.git/no-hooks", "commit", "-m", "second"]);
    app.git(&["add", "vendor"]);
    let staged = app.output(&["rev-parse", ":vendor"]);

    fs::write(vendor.join("lib.txt"), "later commit\n").unwrap();
    git_at(&vendor, &["add", "lib.txt"]);
    git_at(&vendor, &["-c", "core.hooksPath=.git/no-hooks", "commit", "-m", "third"]);
    fs::write(vendor.join("untracked.txt"), "keep\n").unwrap();

    perform(&app.path, Mutation::DiscardUnstaged { files: vec!["vendor".into()] }).unwrap();
    assert_eq!(git_at(&vendor, &["rev-parse", "HEAD"]), staged);
    assert_eq!(app.output(&["rev-parse", ":vendor"]), staged);
    assert_eq!(fs::read_to_string(vendor.join("untracked.txt")).unwrap(), "keep\n");
}

#[test]
fn git_flow_start_and_finish() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    perform(
        &repo.path,
        Mutation::GitFlowStart {
            name: "demo".into(),
            kind: String::new(),
        },
    )
    .unwrap();
    assert!(repo
        .output(&["rev-parse", "--abbrev-ref", "HEAD"])
        .contains("feature/demo"));
    commit_file(&repo, "b.txt", "b\n", "feature work");
    perform(
        &repo.path,
        Mutation::GitFlowFinish {
            name: "demo".into(),
            kind: String::new(),
        },
    )
    .unwrap();
    assert!(repo
        .output(&["rev-parse", "--abbrev-ref", "HEAD"])
        .contains("develop"));
    let log = repo.output(&["log", "--format=%s"]);
    assert!(log.contains("feature work"), "{log}");
    assert!(!repo.output(&["branch"]).contains("feature/demo"));
}

#[test]
fn discard_hunk_keeps_the_other_change() {
    let repo = repo();
    fs::write(repo.path.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "base"]);
    fs::write(repo.path.join("a.txt"), "1\n2-changed\n3\n4\n5-changed\n").unwrap();
    perform(
        &repo.path,
        Mutation::DiscardHunk {
            file: "a.txt".into(),
            index: 0,
            ignore_space: false,
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    assert!(text.contains("\n2\n"), "{text}");
    assert!(text.contains("5-changed"), "{text}");
}

#[test]
fn resolve_conflict_keeps_ours() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main");
    let merge = perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    );
    assert!(merge.is_err(), "expected a conflict");
    perform(
        &repo.path,
        Mutation::Resolve {
            file: "a.txt".into(),
            side: "ours".into(),
            text: String::new(),
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    assert!(text.contains("main"), "{text}");
    assert!(!text.contains("<<<<<<<"), "{text}");
}

#[test]
fn conflict_sides_include_the_base_and_keep_both_uses_incoming_first() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main");
    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    )
    .is_err());

    let sides = conflict_sides(&repo.path, "a.txt").unwrap();
    assert_eq!(sides.base, "base\n");
    assert_eq!(sides.ours, "main\n");
    assert_eq!(sides.theirs, "side\n");
    assert!(sides.working.contains("<<<<<<<"));

    perform(
        &repo.path,
        Mutation::Resolve {
            file: "a.txt".into(),
            side: "both".into(),
            text: String::new(),
        },
    )
    .unwrap();
    assert_eq!(fs::read_to_string(repo.path.join("a.txt")).unwrap(), "side\nmain\n");
}

#[test]
fn resolve_paths_keeps_the_chosen_side_for_every_file() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base a\n", "base a");
    commit_file(&repo, "b.txt", "base b\n", "base b");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side a\n", "side a");
    commit_file(&repo, "b.txt", "side b\n", "side b");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main a\n", "main a");
    commit_file(&repo, "b.txt", "main b\n", "main b");
    let merge = perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    );
    assert!(merge.is_err(), "expected a conflict");
    perform(
        &repo.path,
        Mutation::ResolvePaths {
            files: vec!["a.txt".into(), "b.txt".into()],
            side: "theirs".into(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "side a\n"
    );
    assert_eq!(
        fs::read_to_string(repo.path.join("b.txt")).unwrap(),
        "side b\n"
    );
    assert!(repo.output(&["ls-files", "-u"]).trim().is_empty());
}

#[test]
fn resolve_paths_can_take_a_side_that_deleted_the_file() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    repo.git(&["rm", "a.txt"]);
    repo.git(&["commit", "-m", "side removes"]);
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main edits");
    let merge = perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    );
    assert!(merge.is_err(), "expected a modify/delete conflict");
    perform(
        &repo.path,
        Mutation::ResolvePaths {
            files: vec!["a.txt".into()],
            side: "theirs".into(),
        },
    )
    .unwrap();
    assert!(!repo.path.join("a.txt").exists());
    assert!(repo.output(&["ls-files", "-u"]).trim().is_empty());
}

#[test]
fn merge_state_names_the_branches_and_files() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "a.txt", "topic\n", "topic");
    commit_file(&repo, "b.txt", "topic adds\n", "topic adds");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main");
    let merge = perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    );
    assert!(merge.is_err(), "expected a conflict");
    let state = awegit_git::merge_state(&repo.path)
        .unwrap()
        .expect("merge in progress");
    assert_eq!(state.source, "topic");
    assert_eq!(state.into, "main");
    assert!(
        state.files.iter().any(|file| file.path == "a.txt"),
        "{:?}",
        state.files
    );
    assert!(
        state.files.iter().any(|file| file.path == "b.txt"),
        "{:?}",
        state.files
    );
}

#[test]
fn rename_and_reword_during_rebase() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    let onto = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    commit_file(&repo, "b.txt", "b\n", "old-subject");
    let rev = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    repo.git(&["branch", "side"]);
    perform(
        &repo.path,
        Mutation::RenameBranch {
            name: "side".into(),
            to: "renamed".into(),
        },
    )
    .unwrap();
    assert!(repo.output(&["branch"]).contains("renamed"));
    perform(
        &repo.path,
        Mutation::RebaseInteractive {
            onto,
            drop: Vec::new(),
            steps: vec![RebaseStep {
                verb: "reword".into(),
                rev,
                message: "new-subject".into(),
            }],
            autostash: false,
            update_refs: false,
        },
    )
    .unwrap();
    let log = repo.output(&["log", "--format=%s"]);
    assert!(log.contains("new-subject"), "{log}");
    assert!(!log.contains("old-subject"), "{log}");
}

#[test]
fn deletes_a_remote_branch() {
    let origin = bare();
    let local = repo();
    commit_file(&local, "a.txt", "one\n", "first");
    perform(
        &local.path,
        Mutation::AddRemote {
            name: "origin".into(),
            url: file_url(&origin.path),
        },
    )
    .unwrap();
    local.git(&["checkout", "-b", "topic"]);
    perform(
        &local.path,
        Mutation::Push {
            remote: Some("origin".into()),
            set_upstream: true,
            tags: false,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
        },
    )
    .unwrap();
    perform(
        &local.path,
        Mutation::DeleteRemoteBranch {
            remote: "origin".into(),
            branch: "topic".into(),
        },
    )
    .unwrap();
    let remote = local.output(&["ls-remote", "--heads", "origin"]);
    assert!(!remote.contains("topic"), "{remote}");
}

#[test]
fn git_flow_init_writes_local_config() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    perform(
        &repo.path,
        Mutation::GitFlowInit {
            master: "main".into(),
            develop: "develop".into(),
            feature: "feature/".into(),
            release: "release/".into(),
            hotfix: "hotfix/".into(),
            support: "support/".into(),
        },
    )
    .unwrap();
    let prefix = repo.output(&["config", "--local", "--get", "gitflow.prefix.feature"]);
    assert!(prefix.contains("feature/"), "{prefix}");
    assert!(repo.output(&["branch"]).contains("develop"));
}

#[test]
fn hidden_refs_stay_in_the_repository_file() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    fs::write(
        repo.path.join(".git").join("awegit"),
        "[signoff]\n\tenabled = false\n[awegit]\n\thiddenRef = old\n",
    )
    .unwrap();
    assert_eq!(
        repository_refs(&repo.path).unwrap().hidden_refs,
        vec!["old".to_string()]
    );
    perform(
        &repo.path,
        Mutation::SetHidden {
            names: vec!["feature/a".into(), "wip".into()],
        },
    )
    .unwrap();
    let refs = repository_refs(&repo.path).unwrap();
    assert_eq!(
        refs.hidden_refs,
        vec!["feature/a".to_string(), "wip".to_string()]
    );
    let text = fs::read_to_string(repo.path.join(".git").join("awegit")).unwrap();
    assert!(text.contains("enabled = false"), "{text}");
    assert!(text.contains("hiddenRef = feature/a"), "{text}");
    assert!(!text.contains("hiddenRef = old"), "{text}");
}

#[test]
fn unreadable_awegit_file_is_not_replaced() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    let path = repo.path.join(".git").join("awegit");
    let original = [0xff, 0xfe, b'\n'];
    fs::write(&path, original).unwrap();
    let error = perform(
        &repo.path,
        Mutation::SetHidden {
            names: vec!["wip".into()],
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("awegit"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn custom_command_refuses_cmd_metacharacters() {
    let repo = repo();
    let error = perform(
        &repo.path,
        Mutation::Custom {
            command: "echo ${repo}".into(),
            repo: "C:\\a&b".into(),
            sha: String::new(),
            branch: String::new(),
            file: String::new(),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("refusing"), "{error}");
}

#[test]
fn custom_command_expands_placeholders() {
    let repo = repo();
    let output = perform(
        &repo.path,
        Mutation::Custom {
            command: "echo ${sha}".into(),
            repo: String::new(),
            sha: "abc123".into(),
            branch: String::new(),
            file: String::new(),
        },
    )
    .unwrap();
    assert!(output.contains("abc123"), "{output}");
    let error = perform(
        &repo.path,
        Mutation::Custom {
            command: "echo ${repo}".into(),
            repo: "bad\"name".into(),
            sha: String::new(),
            branch: String::new(),
            file: String::new(),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("refusing"), "{error}");
}

#[test]
fn repository_file_keeps_hidden_refs_signoff_and_groups() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    fs::write(
        repo.path.join(".git").join("awegit"),
        "[signoff]\n\tenabled = false\n[awegit]\n\thiddenRef = old\n",
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::SetHidden {
            names: vec!["feature/a".into()],
        },
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::SetSignOff {
            enabled: true,
            format: "Reviewed-by: %user <%email>".into(),
        },
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::SetExpanded {
            names: vec!["feature".into()],
        },
    )
    .unwrap();
    let refs = repository_refs(&repo.path).unwrap();
    assert_eq!(refs.hidden_refs, vec!["feature/a".to_string()]);
    assert!(refs.sign_off_set);
    assert!(refs.sign_off);
    assert_eq!(refs.sign_off_format, "Reviewed-by: %user <%email>");
    assert_eq!(refs.expanded_groups, vec!["feature".to_string()]);
    let text = fs::read_to_string(repo.path.join(".git").join("awegit")).unwrap();
    assert!(text.contains("hiddenRef = feature/a"), "{text}");
    assert!(!text.contains("hiddenRef = old"), "{text}");
    assert!(text.contains("enabled = true"), "{text}");
    assert!(text.contains("expandedGroup = feature"), "{text}");
}

#[test]
fn stash_pop_conflict_keeps_the_original_stash() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "b.txt", "keep\n", "second file");
    fs::write(repo.path.join("a.txt"), "stashed\n").unwrap();
    perform(
        &repo.path,
        Mutation::Stash {
            include_untracked: false,
            message: "wip".into(),
        },
    )
    .unwrap();
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    fs::write(repo.path.join("b.txt"), "local work\n").unwrap();

    let popped = perform(
        &repo.path,
        Mutation::StashPop {
            name: String::new(),
        },
    );
    assert!(popped.is_err(), "stash pop should conflict");
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    // The stash that failed to pop is its own backup.
    assert_eq!(stashes.len(), 1, "{stashes:?}");
    assert!(stashes[0].summary.contains("wip"), "{stashes:?}");
    assert_eq!(
        fs::read_to_string(repo.path.join("b.txt")).unwrap(),
        "local work\n"
    );
}

#[test]
fn clean_merge_leaves_no_backup() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "b.txt", "topic\n", "topic");
    repo.git(&["checkout", "main"]);
    fs::write(repo.path.join("a.txt"), "dirty\n").unwrap();
    perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    )
    .unwrap();
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
}

#[test]
fn named_stash_pop_restores_that_stash() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    fs::write(repo.path.join("a.txt"), "first\n").unwrap();
    perform(
        &repo.path,
        Mutation::Stash {
            include_untracked: false,
            message: "first".into(),
        },
    )
    .unwrap();
    fs::write(repo.path.join("a.txt"), "second\n").unwrap();
    perform(
        &repo.path,
        Mutation::Stash {
            include_untracked: false,
            message: "second".into(),
        },
    )
    .unwrap();
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    let older = stashes
        .iter()
        .find(|stash| stash.summary.contains("first"))
        .expect("older stash");
    perform(
        &repo.path,
        Mutation::StashPop {
            name: older.name.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "first\n"
    );
    let left = repository_refs(&repo.path).unwrap().stashes;
    assert!(
        left.iter().any(|stash| stash.summary.contains("second")),
        "{left:?}"
    );
    assert!(
        !left.iter().any(|stash| stash.summary.contains("first")),
        "{left:?}"
    );
}

#[test]
fn reflog_and_tree_list_the_commit() {
    let repo = repo();
    commit_file(&repo, "note.txt", "hello\n", "note");
    let rows = awegit_git::reflog(&repo.path, 20).unwrap();
    assert!(
        rows.iter().any(|row| row.summary.contains("note")),
        "{rows:?}"
    );
    let tree = awegit_git::commit_tree(&repo.path, "HEAD").unwrap();
    assert_eq!(tree, vec!["note.txt".to_string()]);
}

#[test]
fn merge_tree_names_the_conflict() {
    let repo = repo();
    commit_file(&repo, "same.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "other"]);
    fs::write(repo.path.join("same.txt"), "other\n").unwrap();
    repo.git(&["commit", "-am", "other"]);
    repo.git(&["checkout", "main"]);
    fs::write(repo.path.join("same.txt"), "main\n").unwrap();
    repo.git(&["commit", "-am", "main"]);
    let files = awegit_git::rebase_conflicts(&repo.path, "other").unwrap();
    assert!(
        files.iter().any(|file| file.contains("same.txt")),
        "{files:?}"
    );
}

#[test]
fn skip_hooks_commits_past_a_failing_hook() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    repo.git(&["config", "core.hooksPath", ".git/hooks"]);
    let hook = repo.path.join(".git").join("hooks").join("pre-commit");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&hook).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&hook, permissions).unwrap();
    }
    fs::write(repo.path.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "--", "a.txt"]);
    let blocked = awegit_git::commit(
        &repo.path,
        awegit_git::CommitRequest {
            summary: "blocked".into(),
            description: String::new(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: false,
            convention: false,
            types: Vec::new(),
        },
    );
    assert!(blocked.is_err(), "hook should reject the commit");
    awegit_git::commit(
        &repo.path,
        awegit_git::CommitRequest {
            summary: "skipped".into(),
            description: String::new(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: true,
            convention: false,
            types: Vec::new(),
        },
    )
    .unwrap();
    assert!(repo
        .output(&["log", "-1", "--format=%s"])
        .contains("skipped"));
}

#[test]
fn commits_a_description_longer_than_the_windows_command_line() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    fs::write(repo.path.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "--", "a.txt"]);
    let description: String = (0..2000)
        .map(|index| format!("M\tAssets/Editor/File{index}.asset\n"))
        .collect();
    assert!(
        description.len() > 32_767,
        "the test needs a body Windows cannot pass as one argument"
    );
    awegit_git::commit(
        &repo.path,
        awegit_git::CommitRequest {
            summary: "Merge develop into main".into(),
            description: description.clone(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: false,
            convention: false,
            types: Vec::new(),
        },
    )
    .unwrap();
    let message = repo.output(&["log", "-1", "--format=%B"]);
    assert!(message.contains("Merge develop into main"));
    assert!(message.contains("Assets/Editor/File1999.asset"));
}

#[test]
fn stash_records_its_parent() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    let parent = repo.output(&["rev-parse", "HEAD"]).trim().to_string();
    fs::write(repo.path.join("a.txt"), "dirty\n").unwrap();
    perform(
        &repo.path,
        Mutation::Stash {
            include_untracked: false,
            message: "keep".into(),
        },
    )
    .unwrap();
    let stash = repository_refs(&repo.path)
        .unwrap()
        .stashes
        .into_iter()
        .next()
        .expect("stash");
    assert!(stash.summary.contains("keep"), "{}", stash.summary);
    assert_eq!(stash.parent, parent);
}

#[test]
fn rejects_an_option_shaped_revision() {
    let repo = repo();
    let error = perform(
        &repo.path,
        Mutation::Checkout {
            name: "--force".into(),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("--force"), "{error}");
}

#[test]
fn restore_file_checks_out_one_path() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    commit_file(&repo, "a.txt", "next\n", "next");
    perform(
        &repo.path,
        Mutation::RestoreFile {
            rev: "HEAD~1".into(),
            file: "a.txt".into(),
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    assert!(text.contains("base"), "{text}");
}

#[test]
fn write_mailmap_replaces_the_root_file() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    perform(
        &repo.path,
        Mutation::WriteMailmap {
            text: "Alice <a@ex> <b@ex>\n".into(),
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join(".mailmap")).unwrap();
    assert_eq!(text, "Alice <a@ex> <b@ex>\n");
}

#[test]
fn stash_paths_keeps_the_other_file() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    commit_file(&repo, "b.txt", "b\n", "base b");
    fs::write(repo.path.join("a.txt"), "changed\n").unwrap();
    fs::write(repo.path.join("b.txt"), "changed b\n").unwrap();
    perform(
        &repo.path,
        Mutation::StashPaths {
            files: vec!["a.txt".into()],
            message: "only a".into(),
            include_untracked: false,
        },
    )
    .unwrap();
    let a = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    let b = fs::read_to_string(repo.path.join("b.txt")).unwrap();
    assert!(a.contains("a\n") || a == "a\n", "{a}");
    assert!(b.contains("changed"), "{b}");
}

#[test]
fn stash_paths_takes_untracked_files_without_the_flag() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    fs::write(repo.path.join("new.txt"), "new\n").unwrap();
    fs::write(repo.path.join("a.txt"), "changed\n").unwrap();
    perform(
        &repo.path,
        Mutation::StashPaths {
            files: vec!["new.txt".into(), "a.txt".into()],
            message: "mixed".into(),
            include_untracked: false,
        },
    )
    .unwrap();
    assert!(!repo.path.join("new.txt").exists());
    assert_eq!(fs::read_to_string(repo.path.join("a.txt")).unwrap(), "a\n");
    assert_eq!(repository_refs(&repo.path).unwrap().stashes.len(), 1);
}

#[test]
fn checkout_stashes_local_changes_and_puts_them_back() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "b.txt", "b\n", "topic");
    repo.git(&["checkout", "main"]);
    fs::write(repo.path.join("a.txt"), "dirty\n").unwrap();
    perform(
        &repo.path,
        Mutation::Checkout {
            name: "topic".into(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "dirty\n"
    );
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
}

#[test]
fn checkout_keeps_the_autostash_when_restoring_conflicts() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "a.txt", "topic\n", "topic");
    repo.git(&["checkout", "main"]);
    fs::write(repo.path.join("a.txt"), "local\n").unwrap();
    // The checkout itself succeeds; putting the local edit back conflicts.
    perform(
        &repo.path,
        Mutation::Checkout {
            name: "topic".into(),
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    assert!(text.contains("<<<<<<<"), "{text}");
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    let stash = stashes
        .iter()
        .find(|stash| stash.summary.contains("autostash"))
        .expect("autostash");
    assert!(
        stash.summary.contains("checkout topic"),
        "{}",
        stash.summary
    );
    assert!(stash.summary.contains("a.txt"), "{}", stash.summary);
    assert_eq!(
        stashes.len(),
        1,
        "one operation keeps one stash: {stashes:?}"
    );
}

#[test]
fn conflicting_merge_keeps_the_autostash() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "a.txt", "topic\n", "topic");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main");
    fs::write(repo.path.join("a.txt"), "local\n").unwrap();
    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: false,
            autostash: true,
            summary: String::new(),
            description: String::new(),
        },
    )
    .is_err());
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    assert_eq!(
        stashes.len(),
        1,
        "one operation keeps one stash: {stashes:?}"
    );
    let stash = &stashes[0];
    assert!(
        stash.summary.contains("AweGit autostash"),
        "{}",
        stash.summary
    );
    assert!(stash.summary.contains("merge topic"), "{}", stash.summary);
    assert!(stash.summary.contains("a.txt"), "{}", stash.summary);
    assert_eq!(
        repo.output(&["show", &format!("{}:a.txt", stash.name)])
            .replace("\r\n", "\n"),
        "local\n"
    );
}

#[test]
fn autostash_restore_conflict_keeps_one_entry() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "a.txt", "topic\n", "topic");
    repo.git(&["checkout", "main"]);
    fs::write(repo.path.join("a.txt"), "local\n").unwrap();

    // A checkout does not conflict; restoring the edit on top of the new branch does.
    perform(
        &repo.path,
        Mutation::Checkout {
            name: "topic".into(),
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    assert!(text.contains("<<<<<<<"), "{text}");
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    assert_eq!(stashes.len(), 1, "{stashes:?}");
    assert!(stashes[0].summary.contains("checkout topic"), "{stashes:?}");
    assert!(
        !stashes
            .iter()
            .any(|stash| stash.summary.contains("conflict backup")),
        "{stashes:?}"
    );
}

#[test]
fn native_autostash_says_what_and_why() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    fs::write(repo.path.join("a.txt"), "local\n").unwrap();
    perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: true,
            summary: String::new(),
            description: String::new(),
        },
    )
    .unwrap();
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    let stash = stashes
        .iter()
        .find(|stash| stash.summary.contains("AweGit autostash"))
        .unwrap_or_else(|| panic!("no described autostash in {stashes:?}"));
    assert!(stash.summary.contains("merge side"), "{}", stash.summary);
    assert!(stash.summary.contains("a.txt"), "{}", stash.summary);
}

#[test]
fn branch_and_tag_names_may_use_any_language() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    perform(
        &repo.path,
        Mutation::CreateBranch {
            name: "测试分支".into(),
            start: None,
        },
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::Checkout {
            name: "测试分支".into(),
        },
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::Tag {
            name: "v1.0+build5".into(),
            rev: String::new(),
            message: "说明".into(),
        },
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::DeleteTag {
            name: "v1.0+build5".into(),
        },
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::Checkout {
            name: "main".into(),
        },
    )
    .unwrap();
    perform(
        &repo.path,
        Mutation::DeleteBranch {
            name: "测试分支".into(),
            force: false,
        },
    )
    .unwrap();
    assert!(perform(
        &repo.path,
        Mutation::CreateBranch {
            name: "--force".into(),
            start: None
        }
    )
    .is_err());
    assert!(perform(
        &repo.path,
        Mutation::CreateBranch {
            name: "a b".into(),
            start: None
        }
    )
    .is_err());
}

#[test]
fn delete_branch_accepts_a_stale_upstream() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "b.txt", "two\n", "topic work");
    // The tracking branch stayed at the fork point, so `git branch -d` refuses
    // even though HEAD ends up with every commit.
    repo.git(&["update-ref", "refs/remotes/origin/topic", "main"]);
    repo.git(&["config", "branch.topic.remote", "origin"]);
    repo.git(&["config", "branch.topic.merge", "refs/heads/topic"]);
    repo.git(&["checkout", "main"]);
    repo.git(&["merge", "--ff-only", "topic"]);
    perform(
        &repo.path,
        Mutation::DeleteBranch {
            name: "topic".into(),
            force: false,
        },
    )
    .unwrap();
    assert!(git_at(&repo.path, &["branch", "--list", "topic"]).trim().is_empty());
}

#[test]
fn delete_branch_reports_unmerged_work() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "b.txt", "two\n", "topic work");
    repo.git(&["checkout", "main"]);
    let error = perform(
        &repo.path,
        Mutation::DeleteBranch {
            name: "topic".into(),
            force: false,
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("branch is not fully merged"), "{error}");
    assert!(!git_at(&repo.path, &["branch", "--list", "topic"]).trim().is_empty());
    perform(
        &repo.path,
        Mutation::DeleteBranch {
            name: "topic".into(),
            force: true,
        },
    )
    .unwrap();
}

#[test]
fn search_commits_finds_added_text() {
    let repo = repo();
    commit_file(&repo, "a.txt", "needle-token\n", "base");
    let hits = search_commits(&repo.path, "S", "needle-token").unwrap();
    assert!(hits.iter().any(|hit| hit.summary == "base"), "{hits:?}");
}

#[test]
fn search_log_finds_message_and_diff() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "a.txt", "needle-token\n", "feat: add the needle\n\nID: 1002778");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "b.txt", "side\n", "only-on-side");
    repo.git(&["checkout", "main"]);
    let messages = search_log(&repo.path, "message", "repository", "needle", 20, false).unwrap();
    assert!(
        messages.iter().any(|row| row.summary.contains("needle")),
        "{messages:?}"
    );
    let diffs = search_log(&repo.path, "diff", "repository", "needle-token", 20, false).unwrap();
    assert!(
        diffs.iter().any(|row| row.summary.contains("needle")),
        "{diffs:?}"
    );
    let body = search_log(&repo.path, "message", "repository", "ID: 1002778", 20, false).unwrap();
    assert!(
        body.iter().any(|row| row.summary.contains("needle")),
        "{body:?}"
    );
    let here = search_log(&repo.path, "message", "branch", "only-on-side", 20, false).unwrap();
    assert!(here.is_empty(), "{here:?}");
    let everywhere = search_log(
        &repo.path,
        "message",
        "repository",
        "only-on-side",
        20,
        false,
    )
    .unwrap();
    assert!(
        everywhere.iter().any(|row| row.summary == "only-on-side"),
        "{everywhere:?}"
    );
    assert!(search_log(&repo.path, "message", "repository", "-needle", 20, false).is_err());
}

#[test]
fn append_ignore_adds_one_pattern_without_replacing_the_file() {
    let repo = repo();
    fs::write(repo.path.join(".gitignore"), "target/\n").unwrap();
    let add = Mutation::AppendIgnore {
        file: String::new(),
        files: vec!["src/A.kt".into(), "src/B.kt".into(), "src/A.kt".into()],
        fake: false,
        directory: false,
    };
    perform(&repo.path, add.clone()).unwrap();
    perform(&repo.path, add).unwrap();
    let text = fs::read_to_string(repo.path.join(".gitignore")).unwrap();
    assert_eq!(text, "target/\n/src/A.kt\n/src/B.kt\n");

    perform(
        &repo.path,
        Mutation::AppendIgnore {
            file: String::new(),
            files: vec!["notes".into()],
            fake: true,
            directory: true,
        },
    )
    .unwrap();
    let fake = fs::read_to_string(repo.path.join(".fakeignore")).unwrap();
    assert_eq!(fake, "/notes/\n");
    assert!(perform(
        &repo.path,
        Mutation::AppendIgnore {
            file: "../outside".into(),
            files: Vec::new(),
            fake: true,
            directory: false,
        },
    )
    .is_err());
}

#[test]
fn write_gitignore_replaces_the_root_file() {
    let repo = repo();
    commit_file(&repo, "a.txt", "a\n", "base");
    perform(
        &repo.path,
        Mutation::WriteGitignore {
            text: "target/\n".into(),
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join(".gitignore")).unwrap();
    assert_eq!(text, "target/\n");
}

#[test]
fn resolve_text_writes_the_editor_result() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main");
    let _ = perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    );
    perform(
        &repo.path,
        Mutation::Resolve {
            file: "a.txt".into(),
            side: "text".into(),
            text: "merged\n".into(),
        },
    )
    .unwrap();
    let text = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    assert_eq!(text, "merged\n");
}

#[test]
fn stash_conflict_names_the_patch_and_abort_clears_it() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    fs::write(repo.path.join("a.txt"), "stashed\n").unwrap();
    perform(
        &repo.path,
        Mutation::Stash {
            message: "wip".into(),
            include_untracked: false,
        },
    )
    .unwrap();
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    assert!(perform(
        &repo.path,
        Mutation::StashApply {
            name: "stash@{0}".into()
        }
    )
    .is_err());
    assert!(in_progress(&repo.path).unwrap().is_none());
    let snap = status(&repo.path).unwrap();
    assert!(
        snap.unstaged
            .iter()
            .any(|file| file.path == "a.txt" && file.kind == ChangeKind::Conflict),
        "{snap:?}"
    );
    let view = conflict_view(&repo.path, "a.txt").unwrap();
    assert_eq!(view.ours.label, "main");
    assert_eq!(view.ours.state, "modified");
    assert_eq!(view.theirs.label, "stash/patch");
    assert_eq!(view.theirs.state, "modified");
    assert!(!view.binary);
    let ours = view.ours.commit.as_ref().expect("ours commit");
    assert_eq!(ours.subject, "main-edit");
    assert_eq!(ours.author, "Test");
    assert!(ours.at > 0 && !ours.short.is_empty());
    let theirs = view.theirs.commit.as_ref().expect("stash commit");
    assert!(theirs.subject.contains("wip"), "{}", theirs.subject);
    assert!(view.ours.revisions.is_empty());
    assert!(view.theirs.revisions.is_empty());
    perform(&repo.path, Mutation::Abort).unwrap();
    let after = status(&repo.path).unwrap();
    assert!(
        after.unstaged.is_empty() && after.staged.is_empty(),
        "{after:?}"
    );
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "main\n"
    );
    assert!(repository_refs(&repo.path)
        .unwrap()
        .stashes
        .iter()
        .any(|stash| stash.summary.contains("wip")));
}

#[test]
fn merge_conflict_names_both_branches() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    commit_file(&repo, "gone.txt", "keep\n", "keep");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "a.txt", "topic\n", "topic");
    repo.git(&["rm", "gone.txt"]);
    repo.git(&["commit", "-m", "drop"]);
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    commit_file(&repo, "gone.txt", "edited\n", "edit-gone");
    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new()
        },
    )
    .is_err());
    let edited = conflict_view(&repo.path, "a.txt").unwrap();
    assert_eq!(edited.ours.label, "main");
    assert_eq!(edited.ours.state, "modified");
    assert_eq!(edited.theirs.label, "topic");
    assert_eq!(edited.theirs.state, "modified");
    assert_eq!(edited.kind, "content");
    assert!(edited.ours.bytes > 0 && edited.theirs.bytes > 0);
    assert_eq!(edited.ours.commit.as_ref().unwrap().subject, "edit-gone");
    assert_eq!(edited.theirs.commit.as_ref().unwrap().subject, "drop");
    assert_eq!(edited.ours.commit.as_ref().unwrap().author, "Test");
    assert_eq!(edited.ours.revisions.len(), 1);
    assert_eq!(edited.ours.revisions[0].subject, "main-edit");
    assert_eq!(edited.theirs.revisions.len(), 1);
    assert_eq!(edited.theirs.revisions[0].subject, "topic");
    let removed = conflict_view(&repo.path, "gone.txt").unwrap();
    assert_eq!(removed.ours.label, "main");
    assert_eq!(removed.ours.state, "modified");
    assert_eq!(removed.theirs.label, "topic");
    assert_eq!(removed.theirs.state, "deleted");
    assert_eq!(removed.theirs.bytes, 0);
    assert!(removed.ours.bytes > 0);
    assert_eq!(removed.kind, "deleteModify");
    assert_eq!(removed.ours.revisions[0].subject, "edit-gone");
    assert_eq!(removed.theirs.revisions[0].subject, "drop");
}

#[test]
fn conflict_view_lists_every_commit_that_touched_the_file_since_the_merge_base() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "a.txt", "topic one\n", "topic-1");
    commit_file(&repo, "a.txt", "topic two\n", "topic-2");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main one\n", "main-1");
    commit_file(&repo, "other.txt", "other\n", "other");
    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    )
    .is_err());
    let view = conflict_view(&repo.path, "a.txt").unwrap();
    assert_eq!(view.ours.commit.as_ref().unwrap().subject, "other");
    assert_eq!(view.ours.revisions.len(), 1);
    assert_eq!(view.ours.revisions[0].subject, "main-1");
    let mut theirs: Vec<_> = view.theirs.revisions.iter().map(|commit| commit.subject.as_str()).collect();
    assert_eq!(theirs.len(), 2, "{theirs:?}");
    theirs.sort();
    assert_eq!(theirs, ["topic-1", "topic-2"]);
    assert_eq!(view.theirs.revisions[0].author, "Test");
}

#[test]
fn conflict_blob_probe_keeps_the_prefix_boundary_and_large_object_policy() {
    use std::io::Write;
    use std::process::Stdio;
    let repo = repo();
    commit_file(&repo, "note", "base\n", "base");
    for (size, nul, binary) in [
        (32, None, false), (8193, Some(8191), true),
        (8193, Some(8192), false), (7_999_999, None, false),
        (8_000_001, None, true),
    ] {
        let mut blob = vec![b'x'; size];
        if let Some(index) = nul { blob[index] = 0; }
        fs::write(repo.path.join("probe"), &blob).unwrap();
        let oid = repo.output(&["hash-object", "-w", "probe"]).trim().to_string();
        let mut child = Command::new("git").current_dir(&repo.path)
            .args(["update-index", "--index-info"]).stdin(Stdio::piped())
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        writeln!(input, "0 {}\tprobe", "0".repeat(40)).unwrap();
        for stage in 1..=3 { writeln!(input, "100644 {oid} {stage}\tprobe").unwrap(); }
        drop(input);
        assert!(child.wait_with_output().unwrap().status.success());
        // Ensure detection comes from the staged objects, not the working file.
        fs::write(repo.path.join("probe"), "resolved text\n").unwrap();
        for _ in 0..3 {
            let view = conflict_view(&repo.path, "probe").unwrap();
            assert_eq!(view.binary, binary, "size={size}, nul={nul:?}");
            assert_eq!(view.kind, if binary { "binary" } else { "content" });
            assert_eq!(view.ours.bytes, size as u64);
            assert_eq!(view.theirs.bytes, size as u64);
        }
        repo.git(&["update-index", "--force-remove", "probe"]);
    }
}

#[test]
fn linked_worktree_rebase_reads_its_own_conflict_metadata() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["branch", "topic"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    let linked = repo.path.join("linked");
    repo.git(&["worktree", "add", linked.to_str().unwrap(), "topic"]);
    fs::write(linked.join("a.txt"), "topic\n").unwrap();
    git_at(&linked, &["add", "--", "a.txt"]);
    git_at(&linked, &["commit", "-m", "topic-edit"]);
    assert!(perform(
        &linked,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: false,
        },
    )
    .is_err());
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    assert_eq!(in_progress(&linked).unwrap(), Some(InProgress::Rebase));
    let view = conflict_view(&linked, "a.txt").unwrap();
    assert_eq!(view.ours.label, "main");
    assert_eq!(view.theirs.label, "topic");
    assert_eq!(view.ours.commit.unwrap().subject, "main-edit");
    assert_eq!(view.theirs.commit.unwrap().subject, "topic-edit");
    assert_eq!(view.ours.revisions.len(), 1);
    assert_eq!(view.ours.revisions[0].subject, "main-edit");
    assert_eq!(view.theirs.revisions.len(), 1);
    assert_eq!(view.theirs.revisions[0].subject, "topic-edit");
    let point = awegit_git::flow::checkpoint(&linked).unwrap();
    assert_eq!(point.replay.unwrap().summary, "topic-edit");
    assert_eq!(point.base.unwrap().summary, "base");
    perform(&linked, Mutation::Abort).unwrap();
}

fn binary_merge_conflict() -> common::TempRepo {
    let repo = repo();
    fs::write(repo.path.join("sheet.xlsx"), b"PK\x03\x04base").unwrap();
    repo.git(&["add", "--", "sheet.xlsx"]);
    repo.git(&["commit", "-m", "base"]);
    repo.git(&["checkout", "-b", "topic"]);
    fs::write(repo.path.join("sheet.xlsx"), b"PK\x03\x04topic").unwrap();
    repo.git(&["commit", "-am", "topic"]);
    repo.git(&["checkout", "main"]);
    fs::write(repo.path.join("sheet.xlsx"), b"PK\x03\x04main").unwrap();
    repo.git(&["commit", "-am", "main"]);
    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new()
        },
    )
    .is_err());
    repo
}

#[test]
fn merge_tool_without_program_explains_bad_exe() {
    let repo = binary_merge_conflict();
    let error = launch_merge_tool(&repo.path, "{ours} {theirs} {working} {file}", "sheet.xlsx")
        .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("os error 193"), "{text}");
    assert!(text.contains("sheet.xlsx"), "{text}");
    assert!(text.contains("not a Win32 application"), "{text}");
    let program = text
        .lines()
        .find_map(|line| line.strip_prefix("program: "))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(program.ends_with("sheet.xlsx"), "{program}");
    assert_eq!(fs::read(program).unwrap(), b"PK\x03\x04main");
    let command = text
        .lines()
        .find_map(|line| line.strip_prefix("command: "))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        command.contains(&repo.path.join("sheet.xlsx").display().to_string()),
        "{command}"
    );
}

#[cfg(windows)]
#[test]
fn merge_tool_starts_cmd_without_bad_exe() {
    let repo = binary_merge_conflict();
    let tool_dir = repo.path.join("tool dir");
    fs::create_dir(&tool_dir).unwrap();
    let script = tool_dir.join("merge.cmd");
    fs::write(&script, "@echo off\r\n> \"%~dp0out.txt\" echo(%~1\r\n").unwrap();
    let template = format!("\"{}\" {{ours}}", script.display());
    launch_merge_tool(&repo.path, &template, "sheet.xlsx").unwrap();
    let out = tool_dir.join("out.txt");
    let started = (0..50).any(|_| {
        if out.is_file() {
            true
        } else {
            std::thread::sleep(std::time::Duration::from_millis(50));
            false
        }
    });
    assert!(started, "cmd.exe did not run {}", script.display());
    let launched = fs::read_to_string(&out).unwrap();
    let launched = launched.trim().trim_matches('"');
    assert!(launched.ends_with("sheet.xlsx"), "{launched}");
    assert_eq!(fs::read(launched).unwrap(), b"PK\x03\x04main");
}

#[test]
fn literal_pathspecs_only_stage_the_named_file() {
    let repo = repo();
    fs::write(repo.path.join("foo1.txt"), "one\n").unwrap();
    fs::write(repo.path.join("foo[1].txt"), "one\n").unwrap();
    repo.git(&["add", "-A", "--", "."]);
    repo.git(&["commit", "-m", "base"]);
    fs::write(repo.path.join("foo1.txt"), "one\nother\n").unwrap();
    fs::write(repo.path.join("foo[1].txt"), "one\nglob\n").unwrap();

    stage_paths(&repo.path, &["foo[1].txt".into()]).unwrap();
    let cached = repo.output(&["diff", "--cached", "--name-only"]);
    assert!(cached.contains("foo[1].txt"), "{cached}");
    assert!(!cached.contains("foo1.txt"), "{cached}");
}

#[test]
fn stage_lines_applies_every_selected_line_in_one_pass() {
    let repo = repo();
    fs::write(repo.path.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "base"]);
    fs::write(repo.path.join("a.txt"), "1\nTWO\nTHREE\nFOUR\n5\n").unwrap();

    let diff = file_diff(&repo.path, "a.txt", false).unwrap();
    let mut lines = Vec::new();
    for (text, addition) in [("+TWO", true), ("+FOUR", true)] {
        let line = diff
            .lines
            .iter()
            .find(|line| line.text == text)
            .expect(text);
        lines.push(LineEdit {
            text: text[1..].to_string(),
            addition,
            at: line.stage_at.expect("stage index"),
        });
    }
    stage_lines(&repo.path, "a.txt", &lines, false).unwrap();

    let cached = repo.output(&["diff", "--cached"]);
    assert!(cached.contains("TWO"), "{cached}");
    assert!(cached.contains("FOUR"), "{cached}");
    assert!(!cached.contains("THREE"), "{cached}");
}

#[test]
fn discard_lines_removes_only_the_selected_lines() {
    let repo = repo();
    fs::write(repo.path.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-m", "base"]);
    fs::write(repo.path.join("a.txt"), "1\nTWO\nTHREE\nFOUR\n5\n").unwrap();

    let diff = file_diff(&repo.path, "a.txt", false).unwrap();
    let mut lines = Vec::new();
    for text in ["+TWO", "+FOUR"] {
        let line = diff
            .lines
            .iter()
            .find(|line| line.text == text)
            .expect(text);
        lines.push(LineEdit {
            text: text[1..].to_string(),
            addition: true,
            at: line.work_at.expect("work index"),
        });
    }
    discard_lines(&repo.path, "a.txt", &lines).unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "1\nTHREE\n5\n"
    );
}

#[test]
fn blob_view_reports_a_truncated_large_text() {
    let repo = repo();
    fs::write(repo.path.join("big.txt"), "x".repeat(300_000)).unwrap();
    repo.git(&["add", "big.txt"]);
    repo.git(&["commit", "-m", "base"]);

    let view = blob_view(&repo.path, "HEAD", "big.txt").unwrap();
    assert!(!view.binary);
    assert!(view.truncated);
    assert_eq!(view.text.len(), 200_000);
}

#[test]
fn discard_paths_restores_tracked_and_deletes_the_rest() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    commit_file(&repo, "b.txt", "two\n", "base-b");
    fs::write(repo.path.join("a.txt"), "changed\n").unwrap();
    fs::write(repo.path.join("b.txt"), "changed\n").unwrap();
    fs::write(repo.path.join("c.txt"), "new\n").unwrap();
    fs::write(repo.path.join("e.txt"), "added\n").unwrap();
    repo.git(&["add", "--", "e.txt"]);
    perform(
        &repo.path,
        Mutation::DiscardPaths {
            files: vec![
                "a.txt".into(),
                "b.txt".into(),
                "c.txt".into(),
                "e.txt".into(),
                "missing.txt".into(),
            ],
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "one\n"
    );
    assert_eq!(
        fs::read_to_string(repo.path.join("b.txt")).unwrap(),
        "two\n"
    );
    assert!(!repo.path.join("c.txt").exists());
    assert!(!repo.path.join("e.txt").exists());
    let after = status(&repo.path).unwrap();
    assert!(
        after.staged.is_empty() && after.unstaged.is_empty(),
        "{after:?}"
    );
}

#[test]
fn discard_unstaged_restores_only_the_worktree() {
    let repo = repo();
    commit_file(&repo, "mixed.txt", "committed\n", "base");
    commit_file(&repo, "deleted.txt", "committed\n", "base delete");
    for file in ["mixed.txt", "[new].txt"] {
        fs::write(repo.path.join(file), "staged version\n").unwrap();
    }
    repo.git(&["--literal-pathspecs", "add", "--", "mixed.txt", "[new].txt"]);
    repo.git(&["rm", "--", "deleted.txt"]);
    fs::write(repo.path.join("mixed.txt"), "later edit\n").unwrap();
    fs::remove_file(repo.path.join("[new].txt")).unwrap();
    fs::write(repo.path.join("deleted.txt"), "recreated after staged deletion\n").unwrap();
    fs::write(repo.path.join("untracked.txt"), "remove\n").unwrap();
    fs::write(repo.path.join("unselected.txt"), "keep\n").unwrap();
    let index = repo.output(&["ls-files", "--stage", "-z"]);

    let files = ["mixed.txt", "[new].txt", "deleted.txt", "untracked.txt", "missing.txt"];
    for _ in 0..2 {
        perform(&repo.path, Mutation::DiscardUnstaged { files: files.map(String::from).to_vec() }).unwrap();
        assert_eq!(repo.output(&["ls-files", "--stage", "-z"]), index);
        for file in ["mixed.txt", "[new].txt"] {
            assert_eq!(fs::read_to_string(repo.path.join(file)).unwrap(), "staged version\n");
        }
        for file in ["deleted.txt", "untracked.txt"] {
            assert!(!repo.path.join(file).exists());
        }
        assert_eq!(repo.output(&["status", "--porcelain"]), "A  [new].txt\nD  deleted.txt\nM  mixed.txt\n?? unselected.txt\n");
    }
}

#[test]
fn delete_paths_removes_tracked_and_untracked_files() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    fs::write(repo.path.join("added.txt"), "new\n").unwrap();
    repo.git(&["add", "--", "added.txt"]);
    fs::write(repo.path.join("loose.txt"), "loose\n").unwrap();

    perform(
        &repo.path,
        Mutation::DeletePaths {
            files: vec!["a.txt".into(), "added.txt".into(), "loose.txt".into()],
        },
    )
    .unwrap();
    assert!(!repo.path.join("a.txt").exists());
    assert!(!repo.path.join("added.txt").exists());
    assert!(!repo.path.join("loose.txt").exists());
    let after = status(&repo.path).unwrap();
    assert!(after.unstaged.is_empty(), "{after:?}");
    assert_eq!(after.staged.len(), 1, "{after:?}");
    assert_eq!(after.staged[0].path, "a.txt");
    assert_eq!(after.staged[0].kind, ChangeKind::Deleted);
}

#[test]
fn merge_preview_fills_message() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    commit_file(&repo, "b.txt", "topic\n", "topic");
    repo.git(&["checkout", "main"]);
    let preview = merge_preview(&repo.path, "topic").unwrap();
    assert_eq!(preview.into, "main");
    assert!(
        preview.files.iter().any(|file| file.path == "b.txt"),
        "{:?}",
        preview.files
    );
    perform(
        &repo.path,
        Mutation::Merge {
            name: "topic".into(),
            squash: false,
            no_ff: true,
            autostash: false,
            summary: "Merge topic into main".into(),
            description: "A\tb.txt".into(),
        },
    )
    .unwrap();
    let log = repo.output(&["log", "-1", "--format=%B"]);
    assert!(log.contains("Merge topic into main"), "{log}");
    assert!(log.contains("b.txt"), "{log}");
}

#[test]
fn merge_preview_keeps_rename_paths_with_spaces() {
    let repo = repo();
    commit_file(&repo, "old name.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "topic"]);
    repo.git(&["mv", "old name.txt", "new name.txt"]);
    repo.git(&["commit", "-am", "chore: rename"]);
    repo.git(&["checkout", "main"]);

    let preview = merge_preview(&repo.path, "topic").unwrap();
    let renamed = preview.files.iter().find(|file| file.path == "new name.txt").expect("renamed path");
    assert_eq!(renamed.previous_path.as_deref(), Some("old name.txt"));
}

#[test]
fn rename_delete_conflict_reports_the_three_paths() {
    let repo = repo();
    commit_file(&repo, "old.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "delete"]);
    repo.git(&["rm", "old.txt"]);
    repo.git(&["commit", "-m", "chore: delete"]);
    repo.git(&["checkout", "main"]);
    repo.git(&["checkout", "-b", "rename"]);
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.git(&["commit", "-m", "chore: rename"]);
    repo.git(&["checkout", "delete"]);

    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "rename".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    )
    .is_err());

    let view = conflict_view(&repo.path, "new.txt").unwrap();
    assert_eq!(view.kind, "deleteModify");
    assert_eq!(view.base_path.as_deref(), Some("old.txt"));
    assert_eq!(view.ours_path.as_deref(), Some("old.txt"));
    assert_eq!(view.theirs_path.as_deref(), Some("new.txt"));
}

#[test]
fn rename_rename_conflict_reports_the_source_path() {
    let repo = repo();
    commit_file(&repo, "old.txt", "base\n", "feat: base");
    repo.git(&["checkout", "-b", "ours"]);
    repo.git(&["mv", "old.txt", "new.txt"]);
    fs::write(repo.path.join("new.txt"), "ours\n").unwrap();
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "feat: ours rename"]);
    repo.git(&["checkout", "main"]);
    repo.git(&["checkout", "-b", "theirs"]);
    repo.git(&["mv", "old.txt", "new.txt"]);
    fs::write(repo.path.join("new.txt"), "theirs\n").unwrap();
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", "feat: theirs rename"]);
    repo.git(&["checkout", "main"]);
    repo.git(&["merge", "--no-ff", "ours", "-m", "merge: ours"]);

    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "theirs".into(),
            squash: false,
            no_ff: false,
            autostash: false,
            summary: String::new(),
            description: String::new(),
        },
    )
    .is_err());

    let view = conflict_view(&repo.path, "new.txt").unwrap();
    assert_eq!(view.kind, "rename");
    assert_eq!(view.base_path.as_deref(), Some("old.txt"));
    assert_eq!(view.ours_path.as_deref(), Some("new.txt"));
    assert_eq!(view.theirs_path.as_deref(), Some("new.txt"));
}

fn large_asset(name: &str) -> String {
    let mut text = format!("%YAML 1.1\n--- !u!114 &11400000\nMonoBehaviour:\n  m_Name: {name}\n");
    let row = "0123456789abcdef".repeat(58);
    for index in 0..2_400 {
        text.push_str(&format!("  m_Entry_{index}: {row}\n"));
    }
    text
}

#[test]
fn large_text_asset_loads_its_diff_on_demand() {
    let repo = repo();
    let path = "big.asset";
    commit_file(&repo, path, &large_asset("base"), "base asset");
    fs::write(repo.path.join(path), large_asset("working")).unwrap();

    let pending = file_diff(&repo.path, path, false).unwrap();
    assert!(pending.loadable, "{pending:?}");
    assert!(!pending.binary && pending.lines.is_empty(), "{pending:?}");
    assert_eq!(
        pending.old_bytes,
        Some(large_asset("base").len() as u64),
        "{pending:?}"
    );
    assert_eq!(
        pending.new_bytes,
        Some(large_asset("working").len() as u64),
        "{pending:?}"
    );

    let diff = file_diff_with(&repo.path, path, false, 3, false, true).unwrap();
    assert!(!diff.binary, "{diff:?}");
    assert!(
        diff.lines
            .iter()
            .any(|line| line.text == "+  m_Name: working"),
        "{diff:?}"
    );
    assert!(
        diff.lines
            .iter()
            .all(|line| line.text != "large file skipped"),
        "{diff:?}"
    );
}

#[test]
fn large_binary_file_reports_both_sizes() {
    let repo = repo();
    let mut bytes = vec![b'x'; 2_200_000];
    bytes[1024] = 0;
    fs::write(repo.path.join("big.bin"), &bytes).unwrap();
    repo.git(&["add", "big.bin"]);
    repo.git(&["commit", "-m", "base"]);
    bytes[2048] = b'y';
    fs::write(repo.path.join("big.bin"), &bytes).unwrap();

    let diff = file_diff(&repo.path, "big.bin", false).unwrap();
    assert!(diff.binary && diff.truncated && !diff.loadable, "{diff:?}");
    assert!(diff.lines.is_empty(), "{diff:?}");
    assert_eq!(diff.old_bytes, Some(2_200_000), "{diff:?}");
    assert_eq!(diff.new_bytes, Some(2_200_000), "{diff:?}");
}

#[test]
fn binary_change_reports_each_side_size() {
    let repo = repo();
    let base = [0u8, 1, 2, 3, 4];
    fs::write(repo.path.join("data.pak"), base).unwrap();
    repo.git(&["add", "data.pak"]);
    repo.git(&["commit", "-m", "base"]);
    let next = [0u8, 1, 2, 3, 4, 5, 6, 7, 8];
    fs::write(repo.path.join("data.pak"), next).unwrap();

    let diff = file_diff(&repo.path, "data.pak", false).unwrap();
    assert!(diff.binary, "{diff:?}");
    assert_eq!(diff.old_bytes, Some(base.len() as u64), "{diff:?}");
    assert_eq!(diff.new_bytes, Some(next.len() as u64), "{diff:?}");

    fs::remove_file(repo.path.join("data.pak")).unwrap();
    let deleted = file_diff(&repo.path, "data.pak", false).unwrap();
    assert!(deleted.binary, "{deleted:?}");
    assert_eq!(deleted.old_bytes, Some(base.len() as u64), "{deleted:?}");
    assert_eq!(deleted.new_bytes, None, "{deleted:?}");
}

#[test]
fn large_untracked_text_loads_on_demand() {
    let repo = repo();
    fs::write(repo.path.join("big.asset"), large_asset("untracked")).unwrap();

    let pending = file_diff(&repo.path, "big.asset", false).unwrap();
    assert!(pending.loadable && !pending.binary, "{pending:?}");

    let diff = file_diff_with(&repo.path, "big.asset", false, 3, false, true).unwrap();
    assert!(!diff.binary, "{diff:?}");
    assert!(
        diff.lines
            .iter()
            .any(|line| line.text == "+  m_Name: untracked"),
        "{diff:?}"
    );
}

#[test]
fn rebase_abort_restores_the_autostash_and_removes_it() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    repo.git(&["checkout", "side"]);
    fs::write(repo.path.join("a.txt"), "local\n").unwrap();

    let rebase = perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: true,
        },
    );
    assert!(rebase.is_err(), "rebase should conflict");
    assert_eq!(in_progress(&repo.path).unwrap(), Some(InProgress::Rebase));
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    assert_eq!(stashes.len(), 1, "{stashes:?}");
    assert!(
        stashes[0].summary.contains("AweGit autostash"),
        "{stashes:?}"
    );
    assert!(stashes[0].summary.contains("rebase onto"), "{stashes:?}");

    perform(&repo.path, Mutation::Abort).unwrap();
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "local\n"
    );
}

#[test]
fn rebase_continue_puts_the_autostash_back() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    commit_file(&repo, "b.txt", "keep\n", "second");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    repo.git(&["checkout", "side"]);
    fs::write(repo.path.join("b.txt"), "local\n").unwrap();

    assert!(perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: true
        }
    )
    .is_err());
    fs::write(repo.path.join("a.txt"), "resolved\n").unwrap();
    repo.git(&["add", "a.txt"]);
    perform(
        &repo.path,
        Mutation::Continue {
            message: String::new(),
        },
    )
    .unwrap();
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
    assert_eq!(
        fs::read_to_string(repo.path.join("b.txt")).unwrap(),
        "local\n"
    );
}

#[test]
fn rebase_restore_conflict_keeps_one_stash() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    repo.git(&["checkout", "side"]);
    fs::write(repo.path.join("a.txt"), "local\n").unwrap();

    assert!(perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: true
        }
    )
    .is_err());
    fs::write(repo.path.join("a.txt"), "resolved\n").unwrap();
    repo.git(&["add", "a.txt"]);
    perform(
        &repo.path,
        Mutation::Continue {
            message: String::new(),
        },
    )
    .unwrap();
    // The rebase is over, but putting the local edit back conflicts again.
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    let text = fs::read_to_string(repo.path.join("a.txt")).unwrap();
    assert!(text.contains("<<<<<<<"), "{text}");
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    assert_eq!(stashes.len(), 1, "{stashes:?}");
    assert!(
        stashes[0].summary.contains("AweGit autostash"),
        "{}",
        stashes[0].summary
    );
}

#[test]
fn autostash_restores_the_index() {
    let repo = repo();
    commit_file(&repo, "keep.txt", "one\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "b.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "c.txt", "main\n", "main-edit");
    fs::write(repo.path.join("keep.txt"), "staged\n").unwrap();
    repo.git(&["add", "keep.txt"]);

    perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: true,
            summary: String::new(),
            description: String::new(),
        },
    )
    .unwrap();
    let next = status(&repo.path).unwrap();
    assert!(
        next.staged.iter().any(|file| file.path == "keep.txt"),
        "{next:?}"
    );
    assert!(next.unstaged.is_empty(), "{next:?}");
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
}

#[test]
fn autostash_leaves_untracked_fakeignore_alone() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    fs::write(repo.path.join("a.txt"), "local\n").unwrap();
    fs::write(repo.path.join(".fakeignore"), "ignored.txt\n").unwrap();

    assert!(perform(
        &repo.path,
        Mutation::Merge {
            name: "side".into(),
            squash: false,
            no_ff: false,
            autostash: true,
            summary: String::new(),
            description: String::new(),
        },
    )
    .is_err());
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    assert_eq!(stashes.len(), 1, "{stashes:?}");
    assert!(
        !stashes[0].summary.contains(".fakeignore"),
        "{}",
        stashes[0].summary
    );
    assert!(
        repo.path.join(".fakeignore").is_file(),
        ".fakeignore must stay out of the stash"
    );

    perform(&repo.path, Mutation::Abort).unwrap();
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
    assert!(repo.path.join(".fakeignore").is_file());
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "local\n"
    );
}

#[test]
fn pull_rebase_uses_one_visible_autostash() {
    let origin = bare();
    let local = repo();
    let url = file_url(&origin.path);
    perform(
        &local.path,
        Mutation::AddRemote {
            name: "origin".into(),
            url: url.clone(),
        },
    )
    .unwrap();
    commit_file(&local, "a.txt", "base\n", "first");
    perform(
        &local.path,
        Mutation::Push {
            remote: Some("origin".into()),
            set_upstream: true,
            tags: false,
            force_with_lease: false,
            force: false,
            killer_push: false,
            rebase: false,
        },
    )
    .unwrap();

    let other = std::env::temp_dir().join(format!(
        "awegit-pull-clone-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    git_at(
        &std::env::temp_dir(),
        &["clone", &url, other.to_str().unwrap()],
    );
    let _cleanup = RemoveDir(other.clone());
    git_at(&other, &["config", "commit.gpgsign", "false"]);
    git_at(&other, &["config", "core.hooksPath", ".git/no-hooks"]);
    fs::write(other.join("a.txt"), "remote\n").unwrap();
    git_at(&other, &["add", "a.txt"]);
    git_at(&other, &["commit", "-m", "remote"]);
    git_at(&other, &["push", "origin", "main"]);

    local.git(&["checkout", "-b", "work"]);
    commit_file(&local, "a.txt", "work\n", "work commit");
    fs::write(local.path.join("a.txt"), "local\n").unwrap();

    let pull = perform(
        &local.path,
        Mutation::PullRef {
            remote: "origin".into(),
            branch: "main".into(),
            rebase: true,
            autostash: true,
        },
    );
    assert!(pull.is_err(), "pull should conflict");
    assert_eq!(in_progress(&local.path).unwrap(), Some(InProgress::Rebase));
    let stashes = repository_refs(&local.path).unwrap().stashes;
    assert_eq!(stashes.len(), 1, "one pull keeps one stash: {stashes:?}");
    assert!(
        stashes[0]
            .summary
            .contains("AweGit autostash: pull origin/main"),
        "{}",
        stashes[0].summary
    );
    assert!(
        stashes[0].summary.contains("a.txt"),
        "{}",
        stashes[0].summary
    );

    perform(&local.path, Mutation::Abort).unwrap();
    assert!(repository_refs(&local.path).unwrap().stashes.is_empty());
    assert_eq!(
        fs::read_to_string(local.path.join("a.txt")).unwrap(),
        "local\n"
    );
}

#[test]
fn stash_pop_accepts_a_pinned_commit_id() {
    let repo = repo();
    commit_file(&repo, "a.txt", "one\n", "base");
    fs::write(repo.path.join("a.txt"), "pinned\n").unwrap();
    perform(
        &repo.path,
        Mutation::Stash {
            include_untracked: false,
            message: "wip".into(),
        },
    )
    .unwrap();
    let stashes = repository_refs(&repo.path).unwrap().stashes;
    let id = stashes[0].id.clone();
    perform(&repo.path, Mutation::StashPop { name: id }).unwrap();
    assert_eq!(
        fs::read_to_string(repo.path.join("a.txt")).unwrap(),
        "pinned\n"
    );
    assert!(repository_refs(&repo.path).unwrap().stashes.is_empty());
}

struct SessionGuard;

impl SessionGuard {
    fn new(name: &str, email: &str) -> Self {
        awegit_git::configure(awegit_git::Session {
            author_name: name.to_string(),
            author_email: email.to_string(),
            ..Default::default()
        });
        Self
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        awegit_git::configure(awegit_git::Session::default());
    }
}

fn conflict_repo() -> common::TempRepo {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    repo.git(&["checkout", "-b", "side"]);
    commit_file(&repo, "a.txt", "side\n", "side");
    repo.git(&["checkout", "main"]);
    commit_file(&repo, "a.txt", "main\n", "main-edit");
    repo.git(&["checkout", "side"]);
    repo
}

#[test]
fn rebase_continue_keeps_the_original_author() {
    let _session = SessionGuard::new("Bob", "bob@example.com");
    let repo = conflict_repo();
    let rebase = perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: false,
        },
    );
    assert!(rebase.is_err(), "rebase should conflict");
    fs::write(repo.path.join("a.txt"), "resolved\n").unwrap();
    repo.git(&["add", "a.txt"]);
    perform(
        &repo.path,
        Mutation::Continue {
            message: String::new(),
        },
    )
    .unwrap();
    let line = git_at(&repo.path, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"]);
    assert_eq!(
        line.trim(),
        "Test <test@example.com>|Bob <bob@example.com>",
        "a rebase must keep the author and only change the committer: {line}"
    );
}

#[test]
fn continue_restores_a_missing_rebase_message() {
    let repo = conflict_repo();
    let rebase = perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: false,
        },
    );
    assert!(rebase.is_err(), "rebase should conflict");
    let message = repo.path.join(".git/rebase-merge/message");
    assert!(message.is_file(), "a paused pick writes its message");
    fs::remove_file(&message).unwrap();
    fs::write(repo.path.join("a.txt"), "resolved\n").unwrap();
    repo.git(&["add", "a.txt"]);
    perform(
        &repo.path,
        Mutation::Continue {
            message: String::new(),
        },
    )
    .unwrap();
    let subject = git_at(&repo.path, &["log", "-1", "--format=%s"]);
    assert_eq!(subject.trim(), "side");
}

#[test]
fn stale_index_lock_is_offered_only_after_it_ages() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    let lock = repo.path.join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    assert!(
        stale_index_lock(&repo.path).is_none(),
        "a fresh lock can belong to a live Git command"
    );
    let old = SystemTime::now() - Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let stale = stale_index_lock(&repo.path).expect("an old lock is stale");
    assert!(stale.age_secs >= 60, "age: {}", stale.age_secs);
    remove_stale_index_lock(&repo.path, &stale.path).unwrap();
    assert!(!lock.exists());
    assert!(remove_stale_index_lock(&repo.path, &stale.path).is_err());
    assert!(remove_stale_index_lock(&repo.path, "elsewhere.lock").is_err());
}

#[test]
fn stale_submodule_index_lock_is_offered_from_git_error() {
    let repo = repo();
    let lock = repo
        .path
        .join(".git/modules/Packages/HlwdFramework/index.lock");
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, "").unwrap();
    let old = SystemTime::now() - Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();

    let error = format!(
        "fatal: Unable to create '{}': File exists\nAnother git process seems to be running in this repository, or the lock file may be stale",
        lock.display().to_string().replace('\\', "/")
    );
    let stale = stale_index_lock_for_error(&repo.path, &error).expect("the submodule lock is stale");
    assert!(stale.path.ends_with(".git/modules/Packages/HlwdFramework/index.lock"), "{}", stale.path);
    remove_stale_index_lock(&repo.path, &stale.path).unwrap();
    assert!(!lock.exists());
}

#[test]
fn fresh_index_lock_is_removed_only_on_request() {
    let repo = repo();
    commit_file(&repo, "a.txt", "base\n", "base");
    let lock = repo.path.join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    let error = format!(
        "fatal: Unable to create '{}': File exists\nAnother git process seems to be running in this repository, or the lock file may be stale",
        lock.display().to_string().replace('\\', "/")
    );
    assert!(
        stale_index_lock_for_error(&repo.path, &error).is_none(),
        "the automatic prompt waits for a stale lock"
    );
    let found = index_lock_for_error(&repo.path, &error).expect("the named lock is available for manual removal");
    assert!(found.age_secs < 10, "age: {}", found.age_secs);
    assert!(remove_stale_index_lock(&repo.path, &found.path).is_err());
    assert!(lock.exists(), "the automatic path must not remove a fresh lock");
    remove_index_lock_at(&repo.path, &found.path).unwrap();
    assert!(!lock.exists());
    assert!(remove_index_lock_at(&repo.path, &found.path).is_err());
}

#[test]
fn fresh_submodule_lock_is_named_from_the_git_error() {
    let repo = repo();
    let lock = repo
        .path
        .join(".git/modules/Packages/Hlwd-Framework/index.lock");
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, "").unwrap();
    let error = format!(
        "fatal: Unable to create '{}': File exists\nAnother git process seems to be running in this repository, or the lock file may be stale",
        lock.display().to_string().replace('\\', "/")
    );

    assert!(stale_index_lock_for_error(&repo.path, &error).is_none());
    let found = index_lock_for_error(&repo.path, &error).expect("the submodule lock is named");
    assert!(found.path.ends_with(".git/modules/Packages/Hlwd-Framework/index.lock"), "{}", found.path);
    remove_index_lock_at(&repo.path, &found.path).unwrap();
    assert!(!lock.exists());
}

#[test]
fn commit_is_refused_while_a_rebase_is_paused() {
    let repo = conflict_repo();
    assert!(perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: false
        }
    )
    .is_err());
    fs::write(repo.path.join("a.txt"), "resolved\n").unwrap();
    repo.git(&["add", "a.txt"]);
    let error = commit(
        &repo.path,
        CommitRequest {
            summary: "feat: resolved".into(),
            description: String::new(),
            amend: false,
            sign_off: false,
            sign_off_format: String::new(),
            skip_hooks: false,
            convention: false,
            types: Vec::new(),
        },
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("rebase is in progress"),
        "{error}"
    );
}

#[test]
fn another_flow_is_refused_while_a_rebase_is_paused() {
    let repo = conflict_repo();
    assert!(perform(
        &repo.path,
        Mutation::Rebase {
            onto: "main".into(),
            autostash: false
        }
    )
    .is_err());
    fs::write(repo.path.join("a.txt"), "resolved\n").unwrap();
    repo.git(&["add", "a.txt"]);
    let head = git_at(&repo.path, &["rev-parse", "HEAD"]);

    let merge = perform(
        &repo.path,
        Mutation::Merge {
            name: "main".into(),
            squash: false,
            no_ff: false,
            autostash: true,
            summary: String::new(),
            description: String::new(),
        },
    )
    .unwrap_err();
    assert!(
        merge.to_string().contains("rebase is in progress"),
        "{merge}"
    );
    let checkout = perform(
        &repo.path,
        Mutation::Checkout {
            name: "main".into(),
        },
    )
    .unwrap_err();
    assert!(
        checkout.to_string().contains("rebase is in progress"),
        "{checkout}"
    );
    let pick = perform(
        &repo.path,
        Mutation::CherryPick {
            rev: "main".into(),
            revs: Vec::new(),
            record: false,
        },
    )
    .unwrap_err();
    assert!(pick.to_string().contains("rebase is in progress"), "{pick}");

    assert_eq!(in_progress(&repo.path).unwrap(), Some(InProgress::Rebase));
    assert_eq!(
        git_at(&repo.path, &["rev-parse", "HEAD"]).trim(),
        head.trim()
    );
    // The paused flow still finishes normally after the refused writes.
    perform(
        &repo.path,
        Mutation::Continue {
            message: String::new(),
        },
    )
    .unwrap();
    assert_eq!(in_progress(&repo.path).unwrap(), None);
}

#[test]
fn init_creates_main_branch_with_an_initial_commit() {
    let _session = SessionGuard::new("Test", "test@example.com");
    let root = common::TempRepo::new();
    let target = root.path.join("fresh-repo");
    let destination = target.display().to_string();

    perform(&root.path, Mutation::Init { destination: destination.clone() }).unwrap();
    let refs = repository_refs(&target).unwrap();
    assert_eq!(refs.branches.len(), 1, "{:?}", refs.branches);
    assert_eq!(refs.branches[0].name, "main");
    assert!(refs.branches[0].current);
    assert!(refs.head.is_some());
    let log = commit_log(&target, 10).unwrap();
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].summary, "chore: 初始化仓库");
    let snapshot = status(&target).unwrap();
    assert_eq!(snapshot.branch.as_deref(), Some("main"));
    assert!(snapshot.staged.is_empty() && snapshot.unstaged.is_empty());

    perform(&root.path, Mutation::Init { destination }).unwrap();
    assert_eq!(commit_log(&target, 10).unwrap().len(), 1);
}

struct RemoveDir(PathBuf);

impl Drop for RemoveDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
