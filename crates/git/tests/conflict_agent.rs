mod common;

use std::fs;

use awegit_git::{conflict_agent_plan, status, write_conflict_brief};

fn repo() -> common::TempRepo {
    let repo = common::TempRepo::new();
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    // A global `core.hooksPath` must not decide this test.
    repo.git(&["config", "core.hooksPath", ".git/no-hooks"]);
    repo.git(&["config", "user.name", "Test"]);
    repo.git(&["config", "user.email", "test@example.com"]);
    repo
}

fn save(repo: &common::TempRepo, name: &str, bytes: &[u8]) {
    fs::write(repo.path.join(name), bytes).unwrap();
}

fn commit_all(repo: &common::TempRepo, message: &str) {
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-m", message]);
}

#[test]
fn conflict_agent_plan_sorts_content_delete_add_and_binary() {
    let repo = repo();
    save(&repo, "content.txt", b"base\n");
    save(&repo, "deleted-by-them.txt", b"base\n");
    save(&repo, "deleted-by-us.txt", b"base\n");
    save(&repo, "binary.bin", b"base\0");
    commit_all(&repo, "base");

    repo.git(&["checkout", "-b", "topic"]);
    save(&repo, "content.txt", b"topic\n");
    fs::remove_file(repo.path.join("deleted-by-them.txt")).unwrap();
    save(&repo, "deleted-by-us.txt", b"topic\n");
    save(&repo, "add.txt", b"topic\n");
    save(&repo, "binary.bin", b"topic\0");
    commit_all(&repo, "topic");

    repo.git(&["checkout", "main"]);
    save(&repo, "content.txt", b"main\n");
    save(&repo, "deleted-by-them.txt", b"main\n");
    fs::remove_file(repo.path.join("deleted-by-us.txt")).unwrap();
    save(&repo, "add.txt", b"main\n");
    save(&repo, "binary.bin", b"main\0");
    commit_all(&repo, "main");

    let merged = repo.raw(&["merge", "--no-edit", "topic"]);
    assert!(
        !merged.status.success(),
        "merge should conflict\n{}",
        String::from_utf8_lossy(&merged.stderr)
    );

    let plan = conflict_agent_plan(&repo.path, "zh", "", true).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(plan.operation, "merge");
    assert_eq!(plan.branch, "main");
    assert_eq!(
        plan.tasks
            .iter()
            .map(|task| task.path.as_str())
            .collect::<Vec<_>>(),
        [
            "add.txt",
            "binary.bin",
            "content.txt",
            "deleted-by-them.txt",
            "deleted-by-us.txt"
        ]
    );

    let add = &plan.tasks[0];
    assert_eq!(add.kind, "addAdd");
    assert!(!add.binary && !add.base && add.ours && add.theirs && add.previous_path.is_none());

    let binary = &plan.tasks[1];
    assert_eq!(binary.kind, "content");
    assert!(binary.binary && binary.base && binary.ours && binary.theirs);

    let content = &plan.tasks[2];
    assert_eq!(content.kind, "content");
    assert!(!content.binary && content.base && content.ours && content.theirs);

    let modified = &plan.tasks[3];
    assert_eq!(modified.kind, "modifyDelete");
    assert!(!modified.binary && modified.base && modified.ours && !modified.theirs);

    let deleted = &plan.tasks[4];
    assert_eq!(deleted.kind, "deleteModify");
    assert!(!deleted.binary && deleted.base && !deleted.ours && deleted.theirs);

    for phrase in [
        "不要提交",
        "不要推送",
        "不要中止",
        "阶段 2",
        "阶段 3",
        "不要编造字节",
    ] {
        assert!(
            plan.prompt.contains(phrase),
            "missing {phrase}\n{}",
            plan.prompt
        );
    }
    assert!(
        plan.prompt.contains("## 1. addAdd add.txt"),
        "{}",
        plan.prompt
    );
    assert!(
        plan.prompt.contains("## 2. content binary.bin"),
        "{}",
        plan.prompt
    );
    assert!(
        plan.prompt.contains("## 3. content content.txt"),
        "{}",
        plan.prompt
    );
    assert!(
        plan.prompt
            .contains("## 4. modifyDelete deleted-by-them.txt"),
        "{}",
        plan.prompt
    );
    assert!(
        plan.prompt.contains("## 5. deleteModify deleted-by-us.txt"),
        "{}",
        plan.prompt
    );

    let english = conflict_agent_plan(&repo.path, "en", "", true).unwrap();
    assert_eq!(english.operation, "merge");
    assert_eq!(english.tasks, plan.tasks);
    for phrase in [
        "Do not commit",
        "Do not push",
        "Do not abort",
        "stage 2",
        "stage 3",
    ] {
        assert!(
            english.prompt.contains(phrase),
            "missing {phrase}\n{}",
            english.prompt
        );
    }
}

#[test]
fn write_conflict_brief_stays_out_of_the_worktree() {
    let repo = repo();
    save(&repo, "note.txt", b"one\n");
    commit_all(&repo, "base");

    assert!(write_conflict_brief(&repo.path, "").is_err());
    assert!(write_conflict_brief(&repo.path, "has\0nul").is_err());
    let directory = repo.path.join(".git").join("awegit");
    assert!(!directory.exists());

    let prompt = "保留这段说明\n不要提交\n";
    let path = write_conflict_brief(&repo.path, prompt).unwrap_or_else(|error| panic!("{error}"));
    assert!(path.is_absolute());
    assert_eq!(path.parent(), Some(directory.as_path()));
    assert_eq!(fs::read_to_string(&path).unwrap(), prompt);
    let other = write_conflict_brief(&repo.path, "second launch\n").unwrap();
    assert_ne!(other, path);
    assert_eq!(fs::read_to_string(&path).unwrap(), prompt);
    assert!(!repo.path.join("conflict-agent.md").exists());
    assert!(!repo.path.join("awegit").join("conflict-agent.md").exists());

    let snapshot = status(&repo.path).unwrap();
    assert!(snapshot
        .staged
        .iter()
        .chain(&snapshot.unstaged)
        .all(|change| change.path != "conflict-agent.md"));
    let porcelain = repo.output(&["status", "--porcelain", "-uall"]);
    assert!(!porcelain.contains("conflict-agent"), "{porcelain}");
}

#[test]
fn write_conflict_brief_works_when_awegit_is_a_file() {
    let repo = repo();
    let git_dir = repo.path.join(".git");
    let existing = git_dir.join("awegit");
    fs::write(&existing, b"existing data").unwrap();
    let prompt = "合并 fixbug\r\n\r\n最后一行\n".repeat(70_000);
    assert!(prompt.len() > 1_500_000);
    let path = write_conflict_brief(&repo.path, &prompt).unwrap();
    assert_eq!(path.parent(), Some(git_dir.as_path()));
    assert_eq!(fs::read(path).unwrap(), prompt.as_bytes());
    assert_eq!(fs::read(existing).unwrap(), b"existing data");
    assert!(repo.output(&["status", "--porcelain", "-uall"]).is_empty());
}

#[test]
fn bulk_conflicts_respect_diff_attributes_and_deduplicated_binary_blobs() {
    let repo = repo();
    save(&repo, ".gitattributes", b"forced.bin diff\nforced.txt -diff\n");
    let write = |text: &[u8], binary: &[u8]| {
        for i in 0..64 { save(&repo, &format!("file-{i}.txt"), text); }
        save(&repo, "forced.txt", text);
        save(&repo, "forced.bin", binary);
        save(&repo, "auto.bin", binary);
    };
    write(b"base\n", b"base\0");
    commit_all(&repo, "base");
    repo.git(&["checkout", "-b", "other"]);
    write(b"other\n", b"other\0");
    commit_all(&repo, "other");
    repo.git(&["checkout", "main"]);
    write(b"main\n", b"main\0");
    commit_all(&repo, "main");
    assert!(!repo.raw(&["merge", "other"]).status.success());
    let plan = conflict_agent_plan(&repo.path, "en", "", false).unwrap();
    assert_eq!(plan.tasks.len(), 67);
    for task in plan.tasks {
        assert_eq!(task.binary, matches!(task.path.as_str(), "forced.txt" | "auto.bin"), "{}", task.path);
    }
}
