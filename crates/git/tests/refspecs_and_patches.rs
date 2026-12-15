mod common;

use std::fs;
use std::path::Path;

use awegit_git::patch::{FileSource, Source};
use awegit_git::remote::{refspecs, Refspecs};
use awegit_git::{in_progress, patch, perform, InProgress, Mutation, PushRefsKind};
use common::TempRepo;

fn repo() -> TempRepo {
    let repo = TempRepo::new();
    repo.git(&["init", "--template=", "-b", "main"]);
    repo.git(&["config", "user.name", "Patch Test"]);
    repo.git(&["config", "user.email", "patch@example.invalid"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo
}

fn commit_file(repo: &TempRepo, path: &str, content: &[u8], message: &str) -> String {
    fs::write(repo.path.join(path), content).unwrap();
    repo.git(&["add", "--", path]);
    repo.git(&["commit", "-m", message]);
    repo.output(&["rev-parse", "HEAD"]).trim().into()
}

fn import_patch(
    repo: &Path,
    source: Source,
    create_commits: bool,
) -> Result<String, awegit_git::Error> {
    perform(
        repo,
        Mutation::ImportPatch {
            source,
            create_commits,
        },
    )
}

fn file_source(path: &Path) -> Source {
    Source::File(path.to_str().unwrap().to_owned())
}

#[test]
fn remote_refspecs_validate_and_update_shared_config_as_one_write() {
    let repo = repo();
    commit_file(&repo, "base.txt", b"base\n", "base");
    let upstream = TempRepo::new();
    upstream.git(&["init", "--bare", "-b", "main"]);
    repo.git(&["remote", "add", "origin", upstream.path.to_str().unwrap()]);
    repo.git(&["config", "remote.origin.tagOpt", "--no-tags"]);
    repo.git(&[
        "config",
        "--add",
        "remote.origin.push",
        "refs/heads/main:refs/heads/main",
    ]);
    let old = refspecs(&repo.path, "origin").unwrap();
    let next = Refspecs {
        fetch: vec![
            "+refs/heads/*:refs/remotes/archive/*".into(),
            "^refs/heads/private/*".into(),
        ],
        push: vec!["refs/heads/main:refs/heads/review".into()],
    };
    let update = |expected, refspecs| Mutation::SetRemoteRefspecs {
        name: "origin".into(),
        expected,
        refspecs,
    };
    let config = repo.path.join(".git/config");
    let original = fs::read(&config).unwrap();
    let invalid = Refspecs {
        push: vec!["refs/heads/*:refs/heads/single".into()],
        ..next.clone()
    };
    assert!(perform(&repo.path, update(old.clone(), invalid)).is_err());
    assert_eq!(fs::read(&config).unwrap(), original);

    let worktree = repo.path.join("linked");
    repo.git(&[
        "worktree",
        "add",
        "-b",
        "linked",
        worktree.to_str().unwrap(),
    ]);
    perform(&worktree, update(old.clone(), next.clone())).unwrap();
    assert_eq!(refspecs(&repo.path, "origin").unwrap(), next);
    assert_eq!(
        repo.output(&["config", "remote.origin.tagOpt"]).trim(),
        "--no-tags"
    );
    assert_eq!(
        repo.output(&["remote", "get-url", "origin"]).trim(),
        upstream.path.to_str().unwrap()
    );
    assert!(perform(&repo.path, update(old, next.clone())).is_err());

    repo.git(&["push", "origin"]);
    repo.git(&["fetch", "origin"]);
    assert_eq!(
        repo.code(&["show-ref", "--verify", "refs/remotes/archive/review"]),
        0
    );
    let empty = Refspecs {
        fetch: vec![],
        push: vec![],
    };
    perform(&repo.path, update(next, empty.clone())).unwrap();
    assert_eq!(refspecs(&repo.path, "origin").unwrap(), empty);
}

#[test]
fn file_patches_keep_index_and_worktree_changes_separate_and_round_trip_untracked_bytes() {
    let repo = repo();
    let file = "literal [1].txt";
    commit_file(&repo, file, b"base\n", "base");
    commit_file(&repo, "literal 1.txt", b"other\n", "other");
    fs::write(repo.path.join(file), "staged\n").unwrap();
    repo.git(&["--literal-pathspecs", "add", "--", file]);
    fs::write(repo.path.join(file), "unstaged\n").unwrap();
    fs::write(repo.path.join("literal 1.txt"), "unrelated\n").unwrap();
    fs::write(repo.path.join("new.bin"), b"\0\xff\x01").unwrap();
    let index = fs::read(repo.path.join(".git/index")).unwrap();
    let staged = repo.path.join("staged.patch");
    let work = repo.path.join("work.patch");
    patch::export_files(&repo.path, FileSource::Staged, &[file.into()], &staged).unwrap();
    patch::export_files(
        &repo.path,
        FileSource::Unstaged,
        &[file.into(), "new.bin".into()],
        &work,
    )
    .unwrap();
    assert_eq!(fs::read(repo.path.join(".git/index")).unwrap(), index);
    let first = fs::read_to_string(&staged).unwrap();
    assert!(first.contains("-base\n+staged\n"));
    assert!(!first.contains("unstaged"));
    let second = fs::read_to_string(&work).unwrap();
    assert!(second.contains("-staged\n+unstaged\n"));
    assert!(second.contains("GIT binary patch"));
    assert!(!second.contains("unrelated"));
    for paths in [vec![], vec!["../bad".into()], vec!["absent".into()]] {
        assert!(patch::export_files(&repo.path, FileSource::Unstaged, &paths, &work).is_err());
        assert_eq!(fs::read_to_string(&work).unwrap(), second);
    }
    repo.git(&["reset", "--hard", "HEAD"]);
    fs::remove_file(repo.path.join("new.bin")).unwrap();
    import_patch(&repo.path, file_source(&staged), false).unwrap();
    import_patch(&repo.path, file_source(&work), false).unwrap();
    assert_eq!(fs::read(repo.path.join(file)).unwrap(), b"unstaged\n");
    assert_eq!(fs::read(repo.path.join("new.bin")).unwrap(), b"\0\xff\x01");
    assert_eq!(repo.output(&["show", ":literal 1.txt"]), "other\n");
}

#[test]
fn file_patch_handles_root_commits_and_the_two_sides_of_a_rename() {
    let repo = repo();
    let base = commit_file(&repo, "before.txt", b"original\n", "base");
    let patch = repo.path.join("file.patch");
    patch::export_files(
        &repo.path,
        FileSource::Commit(base.clone()),
        &["before.txt".into()],
        &patch,
    )
    .unwrap();
    assert!(fs::read_to_string(&patch).unwrap().contains("+original\n"));
    repo.git(&["mv", "before.txt", "after.txt"]);
    commit_file(&repo, "other.txt", b"unrelated\n", "rename");
    patch::export_files(
        &repo.path,
        FileSource::Commit("HEAD".into()),
        &["after.txt".into()],
        &patch,
    )
    .unwrap();
    repo.git(&["checkout", "-b", "apply", &base]);
    import_patch(&repo.path, file_source(&patch), false).unwrap();
    assert!(!repo.path.join("before.txt").exists());
    assert!(!repo.path.join("other.txt").exists());
    assert_eq!(
        fs::read(repo.path.join("after.txt")).unwrap(),
        b"original\n"
    );
}

#[test]
fn exported_patch_range_includes_both_commits_and_preserves_binary_and_authors() {
    let repo = repo();
    let base = commit_file(&repo, "base.txt", b"base\n", "base");
    let first = commit_file(&repo, "binary.bin", b"\0\xff\x01", "first patch");
    repo.git(&["config", "user.name", "Second Author"]);
    repo.git(&["config", "user.email", "second@example.invalid"]);
    fs::write(repo.path.join("note.txt"), "patch notes\n").unwrap();
    repo.git(&["add", "note.txt"]);
    repo.git(&[
        "commit",
        "--author=Second Author <second@example.invalid>",
        "-m",
        "second patch",
        "-m",
        "message body",
    ]);
    let file = repo.path.join("邮件 patch.mbox");
    patch::export(&repo.path, &first, "HEAD", &file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("GIT binary patch"));
    assert!(text.contains("Subject: [PATCH 1/2] first patch"));
    assert!(text.contains("Subject: [PATCH 2/2] second patch"));
    assert!(patch::export(&repo.path, "HEAD", &first, &file).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    let expected_tree = repo.output(&["rev-parse", "HEAD^{tree}"]);
    repo.git(&["checkout", "-b", "apply", &base]);
    import_patch(&repo.path, file_source(&file), true).unwrap();
    assert_eq!(repo.output(&["rev-parse", "HEAD^{tree}"]), expected_tree);
    assert_eq!(
        repo.output(&["log", "-2", "--format=%an <%ae> | %s"])
            .lines()
            .collect::<Vec<_>>(),
        [
            "Second Author <second@example.invalid> | second patch",
            "Test <test@example.com> | first patch"
        ]
    );
    assert!(repo
        .output(&["log", "-1", "--format=%B"])
        .contains("message body"));

    patch::export(&repo.path, &base, &base, &file).unwrap();
    assert!(fs::read_to_string(&file)
        .unwrap()
        .contains("Subject: [PATCH] base"));
    patch::export(&repo.path, &base, "HEAD", &file).unwrap();
    assert!(fs::read_to_string(&file)
        .unwrap()
        .contains("Subject: [PATCH 1/3] base"));
}

#[test]
fn patch_import_conflict_can_continue_skip_and_abort() {
    let repo = repo();
    let base = commit_file(&repo, "note.txt", b"base\n", "base");
    repo.git(&["checkout", "-b", "incoming"]);
    let first = commit_file(&repo, "note.txt", b"incoming\n", "incoming patch");
    commit_file(&repo, "second.txt", b"second\n", "second patch");
    let file = repo.path.join("series.patch");
    patch::export(&repo.path, &first, "HEAD", &file).unwrap();
    repo.git(&["checkout", "main"]);
    let old_head = commit_file(&repo, "note.txt", b"local\n", "diverged");

    let apply = || {
        assert!(import_patch(
            &repo.path,
            Source::Text(fs::read_to_string(&file).unwrap()),
            true
        )
        .is_err());
        assert_eq!(in_progress(&repo.path).unwrap(), Some(InProgress::Am));
    };
    apply();
    assert!(perform(
        &repo.path,
        Mutation::Checkout {
            name: "incoming".into()
        }
    )
    .is_err());
    perform(&repo.path, Mutation::Abort).unwrap();
    assert_eq!(repo.output(&["rev-parse", "HEAD"]).trim(), old_head);
    assert_eq!(fs::read(repo.path.join("note.txt")).unwrap(), b"local\n");

    apply();
    perform(&repo.path, Mutation::Skip).unwrap();
    assert_eq!(
        repo.output(&["log", "-1", "--format=%s"]).trim(),
        "second patch"
    );
    assert_eq!(fs::read(repo.path.join("note.txt")).unwrap(), b"local\n");

    repo.git(&["reset", "--hard", &old_head]);
    apply();
    fs::write(repo.path.join("note.txt"), "resolved\n").unwrap();
    repo.git(&["add", "note.txt"]);
    perform(
        &repo.path,
        Mutation::Continue {
            message: String::new(),
        },
    )
    .unwrap();
    assert_eq!(in_progress(&repo.path).unwrap(), None);
    assert_eq!(
        repo.output(&["log", "-2", "--format=%s"])
            .lines()
            .collect::<Vec<_>>(),
        ["second patch", "incoming patch"]
    );
    assert_eq!(repo.output(&["rev-parse", "HEAD~2"]).trim(), old_head);
    assert_ne!(base, old_head);
}

#[test]
fn import_plain_patch_file_stages_without_creating_a_commit() {
    let repo = repo();
    let base = commit_file(&repo, "note.txt", b"base\n", "base");
    fs::write(repo.path.join("note.txt"), "changed\n").unwrap();
    let file = repo.path.join("changes.diff");
    fs::write(&file, repo.output(&["diff", "--binary"])).unwrap();
    repo.git(&["restore", "note.txt"]);
    import_patch(&repo.path, file_source(&file), false).unwrap();
    assert_eq!(repo.output(&["rev-parse", "HEAD"]).trim(), base);
    assert_eq!(
        repo.output(&["diff", "--cached", "--name-only"]).trim(),
        "note.txt"
    );
    assert_eq!(fs::read(repo.path.join("note.txt")).unwrap(), b"changed\n");
}

#[test]
fn pushes_only_the_requested_refs_even_when_names_overlap() {
    let repo = repo();
    commit_file(&repo, "base.txt", b"base\n", "base");
    repo.git(&["branch", "release/same"]);
    repo.git(&["branch", "other"]);
    repo.git(&["tag", "-a", "release/same", "-m", "same as branch"]);
    repo.git(&["tag", "another"]);
    repo.git(&["tag", "-a", "keep-local", "-m", "local only"]);
    repo.git(&["config", "push.followTags", "true"]);
    let upstream = TempRepo::new();
    upstream.git(&["init", "--bare", "-b", "main"]);
    repo.git(&["remote", "add", "origin", upstream.path.to_str().unwrap()]);
    let push = |kind, names: &[&str], set_upstream| {
        perform(
            &repo.path,
            Mutation::PushRefs {
                remote: "origin".into(),
                kind,
                names: names.iter().map(|name| (*name).into()).collect(),
                force_with_lease: false,
                set_upstream,
            },
        )
    };
    push(
        PushRefsKind::Branches,
        &["release/same", "other", "other"],
        true,
    )
    .unwrap();
    assert_eq!(
        upstream
            .output(&["for-each-ref", "--format=%(refname)"])
            .lines()
            .collect::<Vec<_>>(),
        ["refs/heads/other", "refs/heads/release/same"]
    );
    assert_eq!(
        repo.output(&["config", "branch.release/same.remote"])
            .trim(),
        "origin"
    );
    assert_eq!(
        repo.output(&["config", "branch.other.merge"]).trim(),
        "refs/heads/other"
    );

    push(PushRefsKind::Tags, &["release/same", "another"], false).unwrap();
    assert_eq!(
        upstream
            .output(&["for-each-ref", "--format=%(refname)", "refs/tags"])
            .lines()
            .collect::<Vec<_>>(),
        ["refs/tags/another", "refs/tags/release/same"]
    );
    assert_eq!(
        upstream.output(&["rev-parse", "refs/tags/release/same"]),
        repo.output(&["rev-parse", "refs/tags/release/same"])
    );
    assert!(push(PushRefsKind::Tags, &["*"], false).is_err());
}
