mod common;

use std::fs;

use awegit_git::{perform, Mutation};
use common::TempRepo;

fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    repo
}

fn pair() -> (TempRepo, TempRepo) {
    let upstream = repo();
    for name in ["deleted.txt", "keep.txt", "remote.txt"] {
        fs::write(upstream.path.join(name), "base\n").unwrap();
    }
    upstream.git(&["add", "."]);
    upstream.git(&["commit", "-m", "base"]);
    let local = repo();
    local.git(&["remote", "add", "origin", upstream.path.to_str().unwrap()]);
    local.git(&["fetch", "origin"]);
    local.git(&["reset", "--hard", "origin/main"]);
    local.git(&["branch", "--set-upstream-to", "origin/main", "main"]);
    (upstream, local)
}

fn pull(local: &TempRepo, rebase: bool, explicit: bool) -> Result<String, awegit_git::Error> {
    perform(
        &local.path,
        if explicit {
            Mutation::PullRef {
                remote: "origin".into(),
                branch: "main".into(),
                rebase,
                autostash: true,
            }
        } else {
            Mutation::Pull {
                rebase,
                autostash: true,
            }
        },
    )
}

#[test]
fn noop_pull_leaves_the_index_worktree_and_existing_stash_untouched() {
    for include in [false, true] {
        awegit_git::configure(awegit_git::Session { autostash_include_untracked: include, ..Default::default() });
        for rebase in [false, true] {
            for explicit in [false, true] {
                let (_upstream, local) = pair();
                fs::write(local.path.join("keep.txt"), "older stash\n").unwrap();
                local.git(&["stash", "push", "-m", "user backup"]);
                fs::write(local.path.join("keep.txt"), "staged\n").unwrap();
                local.git(&["add", "keep.txt"]);
                fs::write(local.path.join("keep.txt"), "working\n").unwrap();
                fs::remove_file(local.path.join("deleted.txt")).unwrap();
                fs::write(local.path.join("new.txt"), "staged addition\n").unwrap();
                local.git(&["add", "new.txt"]);
                fs::remove_file(local.path.join("new.txt")).unwrap();
                fs::write(local.path.join(".fakeignore"), "local-only\n").unwrap();
                fs::create_dir(local.path.join("loose")).unwrap();
                for index in 0..100 { fs::write(local.path.join(format!("loose/{index}.txt")), "untracked\n").unwrap(); }
                let status = local.output(&["status", "--porcelain", "-z"]);
                let index = fs::read(local.path.join(".git/index")).unwrap();
                let index_time = fs::metadata(local.path.join(".git/index")).unwrap().modified().unwrap();
                let file_time = fs::metadata(local.path.join("keep.txt")).unwrap().modified().unwrap();
                let stash = local.output(&["rev-parse", "refs/stash"]);
                let (result, log) = awegit_git::capture_output(|| pull(&local, rebase, explicit));
                result.unwrap();
                assert_eq!(fs::read(local.path.join(".git/index")).unwrap(), index);
                assert_eq!(fs::metadata(local.path.join(".git/index")).unwrap().modified().unwrap(), index_time);
                assert_eq!(fs::metadata(local.path.join("keep.txt")).unwrap().modified().unwrap(), file_time);
                assert_eq!(local.output(&["status", "--porcelain", "-z"]), status);
                assert_eq!(local.output(&["rev-parse", "refs/stash"]), stash);
                assert_eq!(log.lines().filter(|line| line.starts_with("$ git fetch ")).count(), 1, "{log}");
                assert!(!log.contains("$ git stash ") && !log.contains("$ git pull ") && !log.contains("$ git merge "), "{log}");
                assert!(!local.path.join(".git/awegit").exists());
            }
        }
    }
    awegit_git::configure(awegit_git::Session::default());
}

#[test]
fn fast_forward_pull_fetches_once_and_restores_local_changes() {
    for rebase in [false, true] {
        let (upstream, local) = pair();
        fs::write(upstream.path.join("remote.txt"), "incoming\n").unwrap();
        upstream.git(&["commit", "-am", "incoming"]);
        fs::write(local.path.join("keep.txt"), "staged\n").unwrap();
        local.git(&["add", "keep.txt"]);
        fs::write(local.path.join("keep.txt"), "working\n").unwrap();
        let (result, log) = awegit_git::capture_output(|| pull(&local, rebase, true));
        result.unwrap();
        assert_eq!(local.output(&["show", ":keep.txt"]), "staged\n");
        assert_eq!(fs::read_to_string(local.path.join("keep.txt")).unwrap(), "working\n");
        assert_eq!(local.output(&["rev-parse", "HEAD"]), upstream.output(&["rev-parse", "HEAD"]));
        assert_eq!(log.lines().filter(|line| line.starts_with("$ git fetch ")).count(), 1, "{log}");
        assert!(log.contains("$ git merge --ff-only --no-autostash"), "{log}");
        assert!(!log.contains("$ git pull "), "{log}");
    }
}

#[test]
fn previously_fetched_fast_forward_keeps_disjoint_staged_and_unstaged_edits() {
    for rebase in [false, true] {
        let (upstream, local) = pair();
        fs::write(upstream.path.join("remote.txt"), "incoming\n").unwrap();
        upstream.git(&["commit", "-am", "incoming"]);
        local.git(&["fetch", "origin"]);
        fs::write(local.path.join("keep.txt"), "staged\n").unwrap();
        local.git(&["add", "keep.txt"]);
        fs::write(local.path.join("keep.txt"), "working\n").unwrap();
        let time = fs::metadata(local.path.join("keep.txt")).unwrap().modified().unwrap();
        let (result, log) = awegit_git::capture_output(|| pull(&local, rebase, true));
        result.unwrap();
        assert_eq!(local.output(&["rev-parse", "HEAD"]), upstream.output(&["rev-parse", "HEAD"]));
        assert_eq!(local.output(&["show", ":keep.txt"]), "staged\n");
        assert_eq!(fs::read_to_string(local.path.join("keep.txt")).unwrap(), "working\n");
        assert_eq!(fs::metadata(local.path.join("keep.txt")).unwrap().modified().unwrap(), time);
        assert_eq!(log.lines().filter(|line| line.starts_with("$ git fetch ")).count(), 1, "{log}");
        assert!(!log.contains("$ git stash ") && !log.contains("$ git pull "), "{log}");
    }
}

#[test]
fn fast_forward_pull_carries_many_disjoint_changes_without_rewriting_them() {
    for include in [false, true] {
        awegit_git::configure(awegit_git::Session { autostash_include_untracked: include, ..Default::default() });
        for rebase in [false, true] {
            let (upstream, local) = pair();
            for index in 0..256 { fs::write(upstream.path.join(format!("local-{index}.txt")), "base\n").unwrap(); }
            upstream.git(&["add", "."]); upstream.git(&["commit", "-m", "many tracked files"]);
            pull(&local, rebase, false).unwrap();
            fs::write(upstream.path.join("remote.txt"), "incoming\n").unwrap();
            upstream.git(&["commit", "-am", "incoming"]);
            for index in 0..256 { fs::write(local.path.join(format!("local-{index}.txt")), "working\n").unwrap(); }
            fs::write(local.path.join("keep.txt"), "staged\n").unwrap();
            fs::write(local.path.join("new.txt"), "staged addition\n").unwrap();
            local.git(&["add", "keep.txt", "new.txt"]);
            fs::remove_file(local.path.join("new.txt")).unwrap();
            fs::write(local.path.join("keep.txt"), "working\n").unwrap();
            fs::write(local.path.join("loose.txt"), "loose\n").unwrap();
            let before = local.output(&["status", "--porcelain", "-z"]);
            let time = fs::metadata(local.path.join("keep.txt")).unwrap().modified().unwrap();
            let (result, log) = awegit_git::capture_output(|| pull(&local, rebase, false));
            result.unwrap();
            assert!(!log.contains("$ git stash "), "{log}");
            assert_eq!(local.output(&["status", "--porcelain", "-z"]), before);
            assert_eq!(fs::metadata(local.path.join("keep.txt")).unwrap().modified().unwrap(), time);
            assert_eq!(local.output(&["show", ":keep.txt"]), "staged\n");
            assert!(!local.path.join("new.txt").exists());
            assert_eq!(local.output(&["show", ":new.txt"]), "staged addition\n");
            for index in 0..256 { assert_eq!(fs::read_to_string(local.path.join(format!("local-{index}.txt"))).unwrap(), "working\n"); }
            assert_eq!(fs::read_to_string(local.path.join("remote.txt")).unwrap(), "incoming\n");
            assert_eq!(fs::read_to_string(local.path.join("loose.txt")).unwrap(), "loose\n");
        }
    }
    awegit_git::configure(awegit_git::Session::default());
}

#[test]
fn pull_fetch_failure_does_not_stash_or_rewrite_local_files() {
    let (_upstream, local) = pair();
    fs::write(local.path.join("keep.txt"), "local\n").unwrap();
    local.git(&["remote", "set-url", "origin", "missing-remote"]);
    let (result, log) = awegit_git::capture_output(|| pull(&local, true, false));
    assert!(result.is_err());
    assert!(!log.contains("$ git stash "), "{log}");
    assert_eq!(fs::read_to_string(local.path.join("keep.txt")).unwrap(), "local\n");
    assert!(local.output(&["stash", "list"]).is_empty());
}

#[test]
fn pull_preserves_no_ff_configuration_and_rewritten_upstream_semantics() {
    let (upstream, local) = pair();
    local.git(&["config", "pull.ff", "false"]);
    fs::write(upstream.path.join("remote.txt"), "incoming\n").unwrap();
    upstream.git(&["commit", "-am", "incoming"]);
    pull(&local, false, false).unwrap();
    assert_eq!(local.output(&["show", "-s", "--format=%P", "HEAD"]).split_whitespace().count(), 2);

    let (upstream, local) = pair();
    upstream.git(&["checkout", "--orphan", "rewritten"]);
    upstream.git(&["commit", "-am", "rewritten root"]);
    upstream.git(&["branch", "-f", "main", "HEAD"]);
    fs::write(local.path.join("keep.txt"), "local\n").unwrap();
    pull(&local, true, false).unwrap();
    assert_eq!(local.output(&["rev-parse", "HEAD"]), upstream.output(&["rev-parse", "main"]));
    assert_eq!(fs::read_to_string(local.path.join("keep.txt")).unwrap(), "local\n");
}

#[test]
fn pull_preserves_worktree_when_fetch_all_can_update_the_current_branch() {
    let (upstream, local) = pair();
    fs::write(upstream.path.join("remote.txt"), "incoming\n").unwrap();
    upstream.git(&["commit", "-am", "incoming"]);
    local.git(&["remote", "add", "extra", upstream.path.to_str().unwrap()]);
    local.git(&["config", "remote.extra.fetch", "+refs/heads/main:refs/heads/main"]);
    local.git(&["config", "fetch.all", "true"]);
    fs::write(local.path.join("keep.txt"), "staged\n").unwrap();
    local.git(&["add", "keep.txt"]);
    fs::write(local.path.join("keep.txt"), "working\n").unwrap();

    let (result, log) = awegit_git::capture_output(|| pull(&local, true, false));
    result.unwrap();

    assert_eq!(fs::read_to_string(local.path.join("remote.txt")).unwrap(), "incoming\n");
    assert_eq!(fs::read_to_string(local.path.join("keep.txt")).unwrap(), "working\n");
    assert_eq!(local.output(&["show", ":keep.txt"]), "staged\n");
    assert_eq!(local.output(&["rev-parse", "HEAD"]), upstream.output(&["rev-parse", "HEAD"]));
    assert!(local.output(&["stash", "list"]).is_empty());
    assert!(log.contains("$ git pull "), "{log}");
}

#[test]
fn pull_refresh_state_detects_tags_configuration_and_worktrees() {
    let (_upstream, local) = pair();
    let state = awegit_git::pull_refresh_state(&local.path);
    assert!(state.is_some());
    assert!(state == awegit_git::pull_refresh_state(&local.path));
    local.git(&["tag", "new-tag"]);
    assert!(state != awegit_git::pull_refresh_state(&local.path));
    let state = awegit_git::pull_refresh_state(&local.path);
    local.git(&["config", "signoff.enabled", "true"]);
    assert!(state != awegit_git::pull_refresh_state(&local.path));
    let state = awegit_git::pull_refresh_state(&local.path);
    let worktree = local.path.join("another-worktree");
    local.git(&["worktree", "add", "--detach", worktree.to_str().unwrap()]);
    assert!(state != awegit_git::pull_refresh_state(&local.path));
    fs::write(local.path.join(".gitmodules"), "[submodule \"module\"]\npath = module\n").unwrap();
    assert!(awegit_git::pull_refresh_state(&local.path).is_none());
}

#[test]
fn noop_pull_records_completion_without_local_save_or_preview_events() {
    let (_upstream, local) = pair();
    fs::write(local.path.join("keep.txt"), "working\n").unwrap();
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let observed = events.clone();
    awegit_git::flow::observe(std::sync::Arc::new(move |event| observed.lock().unwrap().push(event)), || pull(&local, true, false).unwrap());
    let events = events.lock().unwrap();
    assert!(events.iter().any(|event| event.kind == "fetch" && event.state == "completed"));
    assert!(events.iter().any(|event| event.detail == "already-up-to-date" && event.state == "completed"));
    assert!(!events.iter().any(|event| matches!(event.kind.as_str(), "local-saved" | "local-restore" | "preview" | "merge" | "rebase")));
}

#[test]
fn pull_preserves_local_deletions_and_the_index_with_fakeignore() {
    for rebase in [false, true] {
        for staged in [false, true] {
            let (upstream, local) = pair();
            fs::write(upstream.path.join("remote.txt"), "remote\n").unwrap();
            upstream.git(&["commit", "-am", "remote change"]);
            fs::remove_file(local.path.join("deleted.txt")).unwrap();
            if staged {
                local.git(&["add", "-u"]);
            }
            fs::write(local.path.join("keep.txt"), "staged\n").unwrap();
            local.git(&["add", "keep.txt"]);
            fs::write(local.path.join("keep.txt"), "unstaged\n").unwrap();
            fs::write(local.path.join(".fakeignore"), "local-only\n").unwrap();
            let before = local.output(&["status", "--porcelain"]);

            pull(&local, rebase, staged).unwrap();

            assert_eq!(local.output(&["status", "--porcelain"]), before);
            assert!(!local.path.join("deleted.txt").exists());
            assert_eq!(
                fs::read_to_string(local.path.join("remote.txt")).unwrap(),
                "remote\n"
            );
            assert_eq!(
                fs::read_to_string(local.path.join("keep.txt")).unwrap(),
                "unstaged\n"
            );
            assert_eq!(local.output(&["show", ":keep.txt"]), "staged\n");
            assert_eq!(
                fs::read_to_string(local.path.join(".fakeignore")).unwrap(),
                "local-only\n"
            );
            assert!(local.output(&["stash", "list"]).is_empty());
        }
    }
}

#[test]
fn pull_accepts_a_file_deleted_both_locally_and_upstream() {
    for rebase in [false, true] {
        for staged in [false, true] {
            let (upstream, local) = pair();
            upstream.git(&["rm", "deleted.txt"]);
            upstream.git(&["commit", "-m", "remote deletion"]);
            fs::remove_file(local.path.join("deleted.txt")).unwrap();
            if staged {
                local.git(&["add", "-u"]);
            }
            fs::write(local.path.join(".fakeignore"), "local-only\n").unwrap();

            pull(&local, rebase, staged).unwrap();

            assert!(!local.path.join("deleted.txt").exists());
            assert!(local.output(&["diff", "HEAD"]).is_empty());
            assert!(local.output(&["stash", "list"]).is_empty());
        }
    }
}

#[test]
fn pull_preserves_a_staged_addition_deleted_from_the_worktree() {
    let (upstream, local) = pair();
    fs::write(upstream.path.join("remote.txt"), "remote\n").unwrap();
    upstream.git(&["commit", "-am", "remote change"]);
    fs::write(local.path.join("new.txt"), "staged new file\n").unwrap();
    local.git(&["add", "new.txt"]);
    fs::remove_file(local.path.join("new.txt")).unwrap();
    fs::write(local.path.join(".fakeignore"), "local-only\n").unwrap();
    let before = local.output(&["status", "--porcelain"]);

    pull(&local, false, false).unwrap();

    assert_eq!(local.output(&["status", "--porcelain"]), before);
    assert!(!local.path.join("new.txt").exists());
    assert_eq!(local.output(&["show", ":new.txt"]), "staged new file\n");
    assert!(local.output(&["stash", "list"]).is_empty());
}

#[test]
fn pull_keeps_a_real_modify_delete_conflict_and_its_backup() {
    let (upstream, local) = pair();
    fs::write(upstream.path.join("deleted.txt"), "remote edit\n").unwrap();
    upstream.git(&["commit", "-am", "remote change"]);
    fs::remove_file(local.path.join("deleted.txt")).unwrap();

    pull(&local, false, false).unwrap();

    assert!(!local.output(&["ls-files", "--unmerged"]).is_empty());
    assert!(!local.output(&["stash", "list"]).is_empty());
    assert_eq!(
        fs::read_to_string(local.path.join("deleted.txt")).unwrap(),
        "remote edit\n"
    );
}

#[test]
fn pull_abort_restores_index_only_deletions_after_a_paused_rebase() {
    let (upstream, local) = pair();
    fs::write(upstream.path.join("remote.txt"), "remote\n").unwrap();
    upstream.git(&["commit", "-am", "remote change"]);
    fs::write(local.path.join("remote.txt"), "local commit\n").unwrap();
    local.git(&["commit", "-am", "local change"]);
    let name = "新文件 [draft].txt";
    fs::write(local.path.join(name), "staged\n").unwrap();
    local.git(&["add", "--", name]);
    fs::remove_file(local.path.join(name)).unwrap();
    fs::write(local.path.join(".fakeignore"), "local-only\n").unwrap();
    let before = local.output(&["status", "--porcelain"]);

    assert!(pull(&local, true, true).is_err());
    assert_eq!(
        awegit_git::in_progress(&local.path).unwrap(),
        Some(awegit_git::InProgress::Rebase)
    );
    assert_eq!(local.output(&["stash", "list"]).lines().count(), 1);
    assert!(fs::read_to_string(local.path.join(".git/awegit"))
        .unwrap()
        .contains("indexOnly"));
    perform(&local.path, Mutation::Abort).unwrap();

    assert_eq!(local.output(&["status", "--porcelain"]), before);
    assert!(!local.path.join(name).exists());
    assert_eq!(local.output(&["show", &format!(":{name}")]), "staged\n");
    assert!(local.output(&["stash", "list"]).is_empty());
    assert!(!fs::read_to_string(local.path.join(".git/awegit"))
        .unwrap()
        .contains("indexOnly"));
}

#[cfg(windows)]
fn lock_file(local: &TempRepo, name: &str) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    // Allow Git to read, but deny writes and deletion like an editor does.
    fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(local.path.join(name))
        .unwrap()
}

#[cfg(windows)]
#[test]
fn pull_retries_transient_windows_file_locks() {
    for during_stash in [false, true] {
        let (upstream, local) = pair();
        fs::write(upstream.path.join("remote.txt"), "remote\n").unwrap();
        upstream.git(&["commit", "-am", "remote change"]);
        if during_stash {
            fs::write(local.path.join("keep.txt"), "local\n").unwrap();
        }
        let file = lock_file(
            &local,
            if during_stash {
                "keep.txt"
            } else {
                "remote.txt"
            },
        );
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            drop(file);
        });

        let result = pull(&local, false, during_stash);
        release.join().unwrap();
        result.unwrap();

        assert_eq!(
            fs::read_to_string(local.path.join("remote.txt")).unwrap(),
            "remote\n"
        );
        assert_eq!(
            fs::read_to_string(local.path.join("keep.txt")).unwrap(),
            if during_stash { "local\n" } else { "base\n" }
        );
        assert!(local.output(&["stash", "list"]).is_empty());
        assert!(awegit_git::in_progress(&local.path).unwrap().is_none());
    }
}

#[cfg(windows)]
#[test]
fn pull_bounds_persistent_windows_locks_and_preserves_local_work() {
    let (upstream, local) = pair();
    fs::write(upstream.path.join("remote.txt"), "remote\n").unwrap();
    upstream.git(&["commit", "-am", "remote change"]);
    fs::write(local.path.join("keep.txt"), "staged\n").unwrap();
    local.git(&["add", "keep.txt"]);
    fs::write(local.path.join("keep.txt"), "unstaged\n").unwrap();
    let before = local.output(&["rev-parse", "HEAD"]);
    let file = lock_file(&local, "remote.txt");
    let started = std::time::Instant::now();

    let error = pull(&local, false, false).unwrap_err().to_string();

    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    assert!(error.contains("File: remote.txt"), "{error}");
    assert!(error.contains("unable to unlink"), "{error}");
    assert_eq!(local.output(&["rev-parse", "HEAD"]), before);
    assert_eq!(
        fs::read_to_string(local.path.join("keep.txt")).unwrap(),
        "unstaged\n"
    );
    assert_eq!(local.output(&["show", ":keep.txt"]), "staged\n");
    assert!(local.output(&["stash", "list"]).is_empty());

    drop(file);
    pull(&local, false, false).unwrap();
    assert_eq!(
        fs::read_to_string(local.path.join("remote.txt")).unwrap(),
        "remote\n"
    );
    assert_eq!(
        fs::read_to_string(local.path.join("keep.txt")).unwrap(),
        "unstaged\n"
    );
    assert_eq!(local.output(&["show", ":keep.txt"]), "staged\n");
}
