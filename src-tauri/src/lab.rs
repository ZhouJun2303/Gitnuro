//! HTTP entry for the browser lab. Git commands call the same functions as the desktop.
//! Repository paths have to stay inside the lab directory.

use std::cell::Cell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

thread_local! {
    static GUARD: Cell<bool> = const { Cell::new(false) };
}

struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        GUARD.with(|flag| flag.set(false));
    }
}

pub(crate) fn lab_guarded() -> bool {
    GUARD.with(|flag| flag.get())
}

fn enter() -> Guard {
    GUARD.with(|flag| flag.set(true));
    Guard
}

fn isolate_lab_secrets() {
    if std::env::var_os("AWEGIT_SECRET_DIR").is_some() {
        return;
    }
    let Ok(root) = lab_root() else { return };
    let dir = root.join("secrets");
    let _ = std::fs::create_dir_all(&dir);
    unsafe { std::env::set_var("AWEGIT_SECRET_DIR", &dir) };
}

fn lab_root() -> Result<PathBuf, String> {
    if let Ok(root) = std::env::var("AWEGIT_LAB") {
        let root = root.trim();
        if !root.is_empty() {
            return Ok(PathBuf::from(root));
        }
    }
    let settings = std::env::var("AWEGIT_SETTINGS").map_err(|_| "AWEGIT_SETTINGS is not set".to_string())?;
    Path::new(settings.trim())
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "AWEGIT_SETTINGS has no parent".to_string())
}

fn normalize(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(crate) fn ensure_lab_path(path: &Path) -> Result<(), String> {
    if !lab_guarded() {
        return Ok(());
    }
    let root = normalize(&lab_root()?);
    let candidate = normalize(path);
    let contains = |root: &Path, candidate: &Path| {
        if !cfg!(windows) { return candidate.starts_with(root); }
        let root = folder_key(root);
        let candidate = folder_key(candidate);
        candidate == root || candidate.starts_with(&(root + "\\"))
    };
    if contains(&root, &candidate) {
        let physical_root = root.canonicalize().map_err(|error| error.to_string())?;
        // New paths may have missing parents. Check the closest existing ancestor,
        // retaining the original path so directory links are resolved by the OS.
        for ancestor in path.ancestors() {
            match std::fs::symlink_metadata(ancestor) {
                Ok(_) => {
                    if ancestor.canonicalize().is_ok_and(|actual| contains(&physical_root, &actual)) {
                        return Ok(());
                    }
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => break,
            }
        }
    }
    Err(format!("path is outside the lab: {}", path.display()))
}

fn folder_key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let text = text.trim_end_matches('\\').to_string();
    if cfg!(windows) { text.to_ascii_lowercase() } else { text }
}

fn guard_value(value: &Value, nested: bool) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let worktree_request = matches!(object.get("action").and_then(Value::as_str),
        Some("addWorktree" | "removeWorktree" | "setWorktreeLock" | "moveWorktree" | "repairWorktree"));
    for (key, item) in object {
        let repo_key = matches!(key.as_str(), "root" | "destination" | "repo") || (nested && key == "path" && !worktree_request);
        if repo_key {
            if let Some(text) = item.as_str() {
                if !text.trim().is_empty() {
                    ensure_lab_path(Path::new(text))?;
                }
            }
        }
        if key == "request" {
            guard_value(item, true)?;
        }
    }
    Ok(())
}

fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for ch in name.chars() {
        if ch == '_' {
            upper = true;
            continue;
        }
        if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn req<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    let camel_name = camel(name);
    let value = args.get(name).or_else(|| args.get(&camel_name)).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|error| format!("{name}: {error}"))
}

fn done<T: Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

fn done_result<T: Serialize>(value: Result<T, String>) -> Result<Value, String> {
    done(value?)
}

fn layout() -> Result<Value, String> {
    let root = lab_root()?;
    let repos = root.join("repos");
    let text = |path: PathBuf| path.display().to_string();
    let mut recent = Vec::new();
    let shelf = repos.join("shelf");
    if shelf.is_dir() {
        let mut names = std::fs::read_dir(&shelf)
            .map_err(|error| error.to_string())?
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        names.sort();
        for path in names {
            if path.join(".git").exists() {
                recent.push(text(path));
            }
        }
    }
    if recent.is_empty() {
        for name in ["full", "ahead", "conflict", "even"] {
            let path = repos.join(name);
            if path.join(".git").exists() {
                recent.push(text(path));
            }
        }
    }
    let mut layout = json!({
        "root": text(root.clone()),
        "repos": text(repos.clone()),
        "recentList": recent.join("\n"),
        "remote": text(root.join("remote.git")),
        "remotePush": text(root.join("remote-push.git")),
        "full": text(repos.join("full")),
        "stage-many": text(repos.join("stage-many")),
        "stage-dense": text(repos.join("stage-dense")),
        "history-images": text(repos.join("history-images")),
        "tags": text(repos.join("tags")),
        "conflict": text(repos.join("conflict")),
        "merge": text(repos.join("merge")),
        "rebase": text(repos.join("rebase")),
        "operation": text(repos.join("operation")),
        "pull-deleted": text(repos.join("pull-deleted")),
        "pull-noop": text(repos.join("pull-noop")),
        "pull-disjoint": text(repos.join("pull-disjoint")),
        "checkout-dirty": text(repos.join("checkout-dirty")),
        "checkout-index": text(repos.join("checkout-index")),
        "checkout-conflict": text(repos.join("checkout-conflict")),
        "unstage-initial": text(repos.join("unstage-initial")),
        "discard-unstaged": text(repos.join("discard-unstaged")),
        "worktree": text(repos.join("worktree")),
        "worktree-bare.git": text(repos.join("worktree-bare.git")),
        "stage-conflict-paths": text(repos.join("stage-conflict-paths")),
        "submodule-diff": text(repos.join("submodule-diff")),
        "submodule-remote": text(repos.join("submodule-remote")),
        "submodule-foreign-path": text(repos.join("submodule-foreign-path")),
        "submodule-health": text(repos.join("submodule-health")),
        "cherry": text(repos.join("cherry")),
        "revert": text(repos.join("revert")),
        "detached": text(repos.join("detached")),
        "unborn": text(repos.join("unborn")),
        "bisect": text(repos.join("bisect")),
        "ahead": text(repos.join("ahead")),
        "behind": text(repos.join("behind")),
        "gone-upstream": text(repos.join("gone-upstream")),
        "even": text(repos.join("even")),
        "unity": text(repos.join("unity")),
        "duplicate": text(repos.join("copies").join("full")),
        "pushbox": text(repos.join("pushbox")),
    });
    for name in [
        "python-bytecode",
        "commit-deleted-file",
        "refspecs-patches",
        "statistics",
        "ai-merge-many",
        "ai-conflict-many",
        "worktree-status",
        "branch-sync",
    ] {
        layout[name] = json!(text(repos.join(name)));
    }
    Ok(layout)
}

fn save_revision_lab(path: Option<String>, rev: String, file: String) -> Result<(), String> {
    let repo = super::repo_from(path)?;
    let bytes = awegit_git::revision_bytes(&repo, &rev, &file).map_err(|error| error.to_string())?;
    let name = file.rsplit(['/', '\\']).next().filter(|item| !item.is_empty()).unwrap_or("file");
    let dir = lab_root()?.join("saved");
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    std::fs::write(dir.join(name), bytes).map_err(|error| error.to_string())
}

fn read_lab_ssh() -> Result<String, String> {
    let path = lab_root()?.join("ssh-config");
    if !path.exists() {
        return Ok("Host lab\n  User git\n".to_string());
    }
    std::fs::read_to_string(path).map_err(|error| error.to_string())
}

fn write_lab_ssh(text: String) -> Result<(), String> {
    if text.contains('\0') {
        return Err("ssh config contains a null".into());
    }
    let path = lab_root()?.join("ssh-config");
    std::fs::write(path, text).map_err(|error| error.to_string())
}

fn restore_repo(name: String) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("lab restore needs a repository name".into());
    }
    let root = lab_root()?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "AWEGIT_LAB has no parent".to_string())?;
    let script = root.join("scripts").join("lab-seed.mjs");
    if !script.is_file() {
        return Err(format!("missing {}", script.display()));
    }
    let status = std::process::Command::new("node")
        .arg(&script)
        .arg(&name)
        .current_dir(&root)
        .env("AWEGIT_LAB", lab_root()?)
        .status()
        .map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("lab restore {name} failed"));
    }
    Ok(())
}

fn dispatch(command: &str, args: &Value) -> Result<Value, String> {
    if super::tasks::handles(command) {
        let id = super::tasks::enqueue(command, args)?;
        return super::tasks::run(&id, || super::tasks::execute(command, args), |value| super::tasks::outcome(command, args, value));
    }
    match command {
        "operation_tasks" => Ok(json!(super::operation_tasks(req(args, "after")?, req(args, "session")?))),
        "cancel_task" => done_result(super::cancel_task(req(args, "id")?)),
        "lab_layout" => layout(),
        "lab_restore" => done_result(restore_repo(req(args, "name")?)),
        "workspace_status" => done_result(super::workspace_status(req(args, "path")?)),
        "workspace_status_paths" => done_result(super::workspace_status_paths(req(args, "path")?, req(args, "files")?)),
        "staged_sizes" => done_result(super::staged_sizes(req(args, "path")?, req(args, "files")?)),
        "status_probe" => {
            let path: Option<String> = req(args, "path")?;
            let repo = super::repo_from(path)?;
            // The lab watcher is a stub, so a quiet fingerprint cannot skip the work tree here.
            done_result(super::status_cache::probe(&repo, false))
        }
        "load_status_cache" => {
            let path: Option<String> = req(args, "path")?;
            let repo = super::repo_from(path)?;
            done(super::status_cache::load(&repo))
        }
        "stage_all" => done_result(super::stage_all(req(args, "path")?)),
        "unstage_all" => done_result(super::unstage_all(req(args, "path")?)),
        "stage_path" => done_result(super::stage_path(req(args, "path")?, req(args, "file")?, req(args, "files")?, req(args, "filtered")?, req(args, "incremental")?)),
        "unstage_path" => done_result(super::unstage_path(req(args, "path")?, req(args, "file")?, req(args, "files")?, req(args, "filtered")?, req(args, "incremental")?)),
        "remove_stale_lock" => done_result(super::remove_stale_lock(req(args, "path")?, req(args, "lock")?, req(args, "allow_active")?)),
        "stale_index_lock" => done_result(super::stale_index_lock(req(args, "path")?, req(args, "error")?, req(args, "allow_active")?)),
        "commit_changes" => done_result(super::commit_changes(
            req(args, "path")?,
            req(args, "summary")?,
            req(args, "description")?,
            req(args, "amend")?,
            req(args, "sign_off")?,
            req(args, "skip_hooks")?,
        )),
        "file_diff" => done_result(super::file_diff(
            req(args, "path")?,
            req(args, "file")?,
            req(args, "staged")?,
            req(args, "unified")?,
            req(args, "ignore_space")?,
            req(args, "load")?,
        )),
        "commit_log" => done_result(super::commit_log(
            req(args, "path")?,
            req(args, "limit")?,
            req(args, "all")?,
            req(args, "order")?,
            req(args, "revs")?,
            req(args, "offset")?,
            req(args, "default_branch")?,
            req(args, "defer_remote_state")?,
        )),
        "commit_remote_marks" => done_result(super::commit_remote_marks(req(args, "path")?, req(args, "ids")?, req(args, "default_branch")?)),
        "commit_detail" => done_result(super::commit_detail(req(args, "path")?, req(args, "id")?)),
        "locate_ref" => done_result(super::locate_ref(req(args, "path")?, req(args, "name")?, req(args, "order")?)),
        "repository_refs" => done_result(super::repository_refs(req(args, "path")?)),
        "submodule_remote_status" => done_result(super::submodule_remote_status(req(args, "path")?, req(args, "submodule")?)),
        "linked_worktree_paths" => done(super::linked_worktree_paths(req(args, "paths")?)),
        "worktree_statuses" => done_result(tauri::async_runtime::block_on(super::worktree_statuses(req(args, "path")?, req(args, "targets")?))),
        "worktree_integrations" => done_result(tauri::async_runtime::block_on(super::worktree_integrations(req(args, "path")?, req(args, "base")?, req(args, "heads")?))),
        "worktree_details" => done_result(super::worktree_details(req(args, "path")?, req(args, "target")?)),
        "worktree_compare" => done_result(super::worktree_compare(req(args, "path")?, req(args, "head")?, req(args, "base")?)),
        "worktree_prune_preview" => done_result(super::worktree_prune_preview(req(args, "path")?)),
        "commit_files" => done_result(super::commit_files(req(args, "path")?, req(args, "id")?)),
        "show_commit_file" => done_result(super::show_commit_file(
            req(args, "path")?,
            req(args, "id")?,
            req(args, "file")?,
            req(args, "unified")?,
            req(args, "ignore_space")?,
        )),
        "in_progress" => done_result(super::in_progress(req(args, "path")?)),
        "file_history" => done_result(super::file_history(req(args, "path")?, req(args, "file")?, req(args, "limit")?, req(args, "offset")?)),
        "blame_file" => done_result(super::blame_file(req(args, "path")?, req(args, "file")?, req(args, "start")?, req(args, "end")?, req(args, "version")?)),
        "blame_source" => done_result(super::blame_source(req(args, "path")?, req(args, "file")?)),
        "mutate" => done_result(super::mutate(req(args, "path")?, req(args, "request")?, req(args, "retryStash")?)),
        "operation_flow" => done_result(super::operation_flow(req(args, "path")?, req(args, "id")?)),
        "operation_history" => done_result(super::operation_history(req(args, "path")?, req(args, "offset")?, req(args, "limit")?)),
        "load_settings" => done_result(super::load_settings()),
        "font_data" => done_result(super::font_data(req(args, "id")?)),
        "download_font" => done_result(super::download_font(req(args, "id")?, req(args, "requestId")?)),
        "download_google_font" => done_result(super::download_google_font(req(args, "name")?, req(args, "requestId")?)),
        "recognize_google_font" => done_result(super::recognize_google_font(req(args, "name")?)),
        "font_download_progress" => done(super::font_download_progress(req(args, "requestId")?)),
        "font_cache_info" => done_result(super::font_cache_info()),
        "open_font_folder" => Ok(Value::Null),
        "save_settings" => super::on_settings_lane({ let values = req(args, "values")?; let fields = req(args, "fields")?; let before = req(args, "before")?; move || done_result(super::save_settings(values, fields, before)) })?,
        "settings_path" => done_result(super::settings_path()),
        "export_settings_backup" => {
            let dir = lab_root()?.join("backups");
            std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
            let stamp = chrono::Local::now().format("%Y-%m-%d").to_string();
            let target = dir.join(super::settings::backup_name(&stamp));
            super::settings::backup_to(&target)?;
            done(Some(target.display().to_string()))
        }
        "import_fork_settings" => {
            let path: Option<String> = req(args, "path")?;
            if path.as_deref().map(str::trim).unwrap_or("").is_empty() {
                return Err("fork-settings-missing".into());
            }
            super::on_settings_lane(move || done_result(super::import_fork_settings(path)))?
        }
        "external_tools" => done(super::external_tools()),
        "common_tools" => done(crate::tools::common_tools()),
        "detect_terminal_clis" => done(std::collections::BTreeMap::<String, String>::new()),
        "terminal_cli_presets" => done(crate::tools::default_terminal_clis()),
        "detect_agent_desktops" => done(std::collections::BTreeMap::<String, String>::new()),
        "agent_desktop_presets" => done(crate::tools::default_agent_desktops()),
        "editor_tools" => done(crate::tools::editor_tools()),
        "program_exists" => done(super::program_exists(req(args, "path")?)),
        "watch_repository" => Ok(Value::Null),
        "open_terminal" => Ok(Value::Null),
        "open_agent_desktop" => {
            let prompt: Option<String> = req(args, "prompt")?;
            let mut prompt_file = None;
            let test_launch = args.get("testLaunch").and_then(Value::as_bool) == Some(true);
            if let Some(prompt) = prompt.filter(|_| !test_launch) {
                let repo = super::repo_from(req(args, "path")?)?;
                let file = crate::tools::conflict_brief_path(&repo, &prompt)?;
                prompt_file = Some(file.display().to_string());
            }
            done(crate::tools::AgentDesktopOpened { prefilled: false, prompt_file })
        }
        "conflict_agent_plan" => done_result(tauri::async_runtime::block_on({
            let template = args.get("template").and_then(|value| value.as_str()).map(str::to_string);
            super::conflict_agent_plan(req(args, "path")?, req(args, "locale")?, template, args.get("fakeignore").and_then(|value| value.as_bool()))
        })),
        "conflict_prompt_default" => done(awegit_git::prompt_template(
            &req::<Option<String>>(args, "locale")?.unwrap_or_default(),
        )),
        "fakeignore_prompt" => done_result(tauri::async_runtime::block_on(super::fakeignore_prompt(
            req(args, "path")?,
            req(args, "locale")?,
            req(args, "purpose")?,
        ))),
        "launch_conflict_agent" => {
            let repo = super::repo_from(req(args, "path")?)?;
            let prompt: String = req(args, "prompt")?;
            let brief = crate::tools::conflict_brief_path(&repo, &prompt)?;
            done(crate::tools::ConflictAgentOpened {
                brief_path: brief.display().to_string(),
                opened: "lab".into(),
                paste_required: args.get("kind").and_then(Value::as_str) == Some("desktop"),
            })
        }
        "clipboard_text" => done("https://example.invalid/team/clipboard-demo.git"),
        "pick_directory" => done(Some(lab_root()?.join("repos").display().to_string())),
        "pick_file" => {
            let kind: Option<String> = req(args, "kind")?;
            let file = if kind.as_deref() == Some("patch") {
                lab_root()?.join("saved").join("commits.patch")
            } else {
                lab_root()?.join("repos").join("full").join("README.md")
            };
            done(file.exists().then(|| file.display().to_string()))
        }
        "suggest_commit_message" => {
            let style: Option<String> = req(args, "style")?;
            done(crate::ai::Suggestion {
                summary: "fix: 更新实验室场景".into(),
                description: if style.as_deref() == Some("long") { "实验室生成的提交说明。".into() } else { String::new() },
            })
        }
        "test_ai_endpoint" => done(1_u32),
        "list_ai_models" => done(vec!["lab-model".to_string()]),
        "file_preview" => done_result(super::file_preview(req(args, "path")?, req(args, "file")?, req(args, "staged")?)),
        "binary_diff" => done_result(super::binary_diff(
            req(args, "path")?,
            req(args, "file")?,
            req(args, "oldFile")?,
            req(args, "old")?,
            req(args, "new")?,
        )),
        "excel_diff" => done_result(super::excel_diff(
            req(args, "path")?,
            req(args, "file")?,
            req(args, "oldFile")?,
            req(args, "old")?,
            req(args, "new")?,
        )),
        "excel_merge_preview" => done_result(super::excel_merge_preview(
            req(args, "path")?,
            req(args, "file")?,
            req(args, "baseSide")?,
        )),
        "cancel_operation" => done_result(super::cancel_operation(req(args, "path")?)),
        "cancel_reads" => Ok(Value::Null),
        "remove_index_lock" => done(false),
        "save_hidden_refs" => done_result(super::save_hidden_refs(req(args, "path")?, req(args, "names")?)),
        "save_expanded_groups" => done_result(super::save_expanded_groups(req(args, "path")?, req(args, "names")?)),
        "save_sign_off" => done_result(super::save_sign_off(req(args, "path")?, req(args, "enabled")?, req(args, "format")?)),
        "set_passphrase" => done_result(super::set_passphrase(req(args, "user")?, req(args, "secret")?)),
        "approve_credential" => Ok(Value::Null),
        "check_for_update" => Ok(Value::Null),
        "app_version" => done(super::app_version()),
        "app_info" => done(super::build_info()),
        "update_release_page" => done(super::updates::release_page()),
        "download_update" => Ok(Value::Null),
        "conflict_sides" => done_result(super::read_conflict_sides(req(args, "path")?, req(args, "file")?, req(args, "layout")?)),
        "stash_patch" => done_result(super::stash_patch(req(args, "path")?, req(args, "rev")?)),
        "conflict_view" => done_result(super::conflict_view(req(args, "path")?, req(args, "file")?)),
        "compare_files" => done_result(super::compare_files(req(args, "path")?, req(args, "from")?, req(args, "to")?)),
        "compare_file" => done_result(super::compare_file(
            req(args, "path")?,
            req(args, "from")?,
            req(args, "to")?,
            req(args, "file")?,
            req(args, "unified")?,
            req(args, "ignore_space")?,
        )),
        "commit_on_branch" => done_result(super::commit_on_branch(req(args, "path")?, req(args, "id")?)),
        "baseline_files" => done_result(super::baseline_files(req(args, "path")?, req(args, "base")?, req(args, "fakeIgnore")?)),
        "baseline_file" => done_result(super::baseline_file(
            req(args, "path")?,
            req(args, "base")?,
            req(args, "file")?,
            req(args, "unified")?,
            req(args, "ignore_space")?,
        )),
        "baseline_file_history" => done_result(super::baseline_file_history(
            req(args, "path")?,
            req(args, "base")?,
            req(args, "file")?,
        )),
        "set_repo_author" => done_result(super::set_repo_author(req(args, "path")?, req(args, "name")?, req(args, "email")?)),
        "revision_preview" => done_result(super::revision_preview(req(args, "path")?, req(args, "rev")?, req(args, "file")?)),
        "blob_view" => done_result(super::blob_view(req(args, "path")?, req(args, "rev")?, req(args, "file")?)),
        "revision_copy_support" => done_result(super::revision_copy_support(req(args, "path")?, req(args, "file")?)),
        "revision_copy_formats" => done_result(Ok(super::revision_copy_formats())),
        "create_revision_copy" => done_result(super::create_revision_copy(req(args, "path")?, req(args, "rev")?, req(args, "file")?)),
        "remove_revision_copy" => done_result(super::remove_revision_copy(
            req(args, "path")?,
            req(args, "file")?,
            req(args, "copy")?,
            req(args, "force")?,
        )),
        "reflog" => done_result(super::reflog(req(args, "path")?, req(args, "limit")?, req(args, "offset")?)),
        "commit_tree" => done_result(super::commit_tree(req(args, "path")?, req(args, "rev")?)),
        "repository_summary" => {
            let path: String = req(args, "path")?;
            ensure_lab_path(Path::new(&path))?;
            done_result(super::repository_summary(path))
        }
        "repository_inspection" => done_result(crate::repo_inspection::repository_inspection(req(args, "path")?)),
        "rebase_conflicts" => done_result(super::rebase_conflicts(req(args, "path")?, req(args, "onto")?)),
        "lfs_locks" => done_result(super::lfs_locks(req(args, "path")?, req(args, "list")?)),
        "launch_tool" => Ok(Value::Null),
        "forge_notifications" => done(vec![crate::forge::Notice {
            id: "lab-1".into(),
            title: "实验室通知".into(),
            url: "https://example.com/lab/notice".into(),
            unread: true,
        }]),
        "forge_pulls" => done(vec![crate::forge::PullRequest {
            title: "实验室拉取请求".into(),
            author: "lab".into(),
            branch: "topic".into(),
            url: "https://example.com/lab/pull/1".into(),
        }]),
        "repo_facts" => done_result(super::repo_facts(req(args, "path")?, req(args, "full")?)),
        "repository_statistics" => done_result(super::read_statistics(req(args, "path")?, req(args, "query")?)),
        "scan_repositories" => {
            let root: String = req(args, "root")?;
            ensure_lab_path(Path::new(&root))?;
            done_result(super::scan_repositories(root, req(args, "depth")?))
        }
        "scan_repositories_page" => done_result(super::scan_repositories_page(req(args, "root")?, req(args, "depth")?, req(args, "cursor")?)),
        "mark_notification" => Ok(Value::Null),
        "create_github_repo" => done("https://example.com/lab/hosted.git".to_string()),
        "generate_ssh_key" => done("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILabKey awegit-lab".to_string()),
        "search_commits" => done_result(super::search_commits(req(args, "path")?, req(args, "kind")?, req(args, "needle")?)),
        "search_log" => done_result(super::search_log(
            req(args, "path")?,
            req(args, "field")?,
            req(args, "scope")?,
            req(args, "query")?,
            req(args, "limit")?,
            req(args, "order")?,
            req(args, "offset")?,
        )),
        "cherry_preview" => done_result(super::cherry_preview(req(args, "path")?, req(args, "rev")?)),
        "merge_preview" => done_result(super::merge_preview(req(args, "path")?, req(args, "name")?)),
        "merge_state" => done_result(super::merge_state(req(args, "path")?)),
        "merged_branches" => done_result(super::merged_branches(req(args, "path")?)),
        "pick_history" => done_result(super::pick_history(req(args, "path")?, req(args, "file")?, req(args, "text")?)),
        "activity_log" => done(crate::perf::activity()),
        "create_hosted_repo" => done("https://example.com/lab/hosted.git".to_string()),
        "account_services" => done(crate::accounts::services()),
        "sync_accounts" => done_result(super::load_settings()),
        "save_window_bounds" => Ok(Value::Null),
        "test_account" => done(crate::accounts::lab_probe()),
        "avatar_image" => Err("lab has no avatars".into()),
        "browser_login" => done(crate::accounts::lab_login()),
        "cancel_browser_login" => Ok(Value::Null),
        "remote_matches" => done(vec![crate::accounts::lab_remote()]),
        "save_remote_account" => done_result(super::save_remote_account(req(args, "path")?, req(args, "remote")?, req(args, "accountId")?)),
        "device_start" => done(crate::forge::DeviceStart {
            verification_uri: "https://example.com/lab/device".into(),
            user_code: "LAB-CODE".into(),
        }),
        "device_poll" => done("pending".to_string()),
        "review_branch" => done("实验室审查：这个分支可以合并。".to_string()),
        "read_ssh_config" => done_result(read_lab_ssh()),
        "write_ssh_config" => done_result(write_lab_ssh(req(args, "text")?)),
        "open_editor" | "open_worktree_editor" => Ok(Value::Null),
        "open_file" => {
            let path: String = req(args, "path")?;
            ensure_lab_path(Path::new(&path))?;
            done_result(super::default_file_target(Path::new(&path), &[]).map(|_| ()))
        }
        "open_window" => Ok(Value::Null),
        "reveal_commit" => Ok(Value::Null),
        "save_revision" => done_result(save_revision_lab(req(args, "path")?, req(args, "rev")?, req(args, "file")?)),
        "remote_refspecs" => done_result(super::remote_refspecs(req(args, "path")?, req(args, "name")?)),
        "export_file_patch" => {
            let repo = super::repo_from(req(args, "path")?)?;
            let files: Vec<String> = req(args, "files")?;
            let dir = lab_root()?.join("saved");
            std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
            done_result(super::export_file_patch_to(&repo, req(args, "source")?, &files, &dir.join("changes.patch")).map(|()| true))
        }
        "export_patch" => {
            let repo = super::repo_from(req(args, "path")?)?;
            let first: String = req(args, "first")?;
            let last: String = req(args, "last")?;
            let dir = lab_root()?.join("saved");
            std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
            done_result(super::export_patch_to(&repo, &first, &last, &dir.join("commits.patch")).map(|()| true))
        }
        "log_client" => {
            crate::perf::client(req(args, "entries")?);
            Ok(Value::Null)
        }
        "perf_snapshot" => done(crate::perf::snapshot()),
        "diagnostics" => done(crate::perf::diagnostics()),
        "open_log_folder" => Ok(Value::Null),
        "reveal_path" => Ok(Value::Null),
        "git_runtime" => done(serde_json::json!({
            "program": "git",
            "version": "2.56.0",
            "mergeTree": true,
            "lfs": true,
            "minimum": true
        })),
        other => Err(format!("unknown lab command {other}")),
    }
}

pub fn lab_invoke(command: &str, args: Value) -> Result<Value, String> {
    let _guard = enter();
    guard_value(&args, false)?;
    dispatch(command, &args)
}

pub fn run_lab() {
    isolate_lab_secrets();
    crate::perf::init();
    awegit_git::set_trace(crate::perf::git);
    awegit_git::set_timing_trace(crate::perf::stage);
    crate::tasks::install_progress();
    let port = std::env::var("AWEGIT_LAB_PORT").unwrap_or_else(|_| "1429".into());
    let address = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&address).unwrap_or_else(|error| {
        eprintln!("awegit-lab could not listen on {address}: {error}");
        std::process::exit(1);
    });
    eprintln!("awegit-lab listening on {address}");
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        std::thread::spawn(move || {
            if let Err(error) = serve(&mut stream) {
                let body = json!({ "ok": false, "error": error }).to_string();
                write_response(&mut stream, &body);
            }
        });
    }
}

fn serve(stream: &mut TcpStream) -> Result<(), String> {
    stream.set_read_timeout(Some(Duration::from_secs(30))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(60))).ok();
    let mut buf = Vec::new();
    let mut tmp = [0_u8; 8192];
    let header_end = loop {
        let read = stream.read(&mut tmp).map_err(|error| error.to_string())?;
        if read == 0 {
            return Err("connection closed".into());
        }
        buf.extend_from_slice(&tmp[..read]);
        if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 1024 * 1024 {
            return Err("request header is too large".into());
        }
    };
    let header = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut path = String::from("/");
    let mut content_len = 0_usize;
    for (index, line) in header.split("\r\n").enumerate() {
        if index == 0 {
            path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
        } else if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            content_len = rest.trim().parse().unwrap_or(0);
        }
    }
    if content_len > 8 * 1024 * 1024 {
        return Err("request body is too large".into());
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_len {
        let read = stream.read(&mut tmp).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..read]);
    }
    body.truncate(content_len);
    let route = path.split('?').next().unwrap_or("/");
    if route == "/health" {
        write_response(stream, r#"{"ok":true}"#);
        return Ok(());
    }
    if let Some(id) = route.strip_prefix("/font/") {
        let _guard = enter();
        let dir = super::fonts::cache_dir()?;
        ensure_lab_path(&dir)?;
        let bytes = super::fonts::cached_bytes(id)?;
        let header = format!("HTTP/1.1 200 OK\r\nContent-Type: font/ttf\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", bytes.len());
        stream.write_all(header.as_bytes()).and_then(|_| stream.write_all(&bytes)).map_err(|error| error.to_string())?;
        return Ok(());
    }
    if route != "/invoke" {
        return Err(format!("unknown lab route {route}"));
    }
    let request: Value = serde_json::from_slice(&body).map_err(|error| error.to_string())?;
    let command = request.get("cmd").and_then(Value::as_str).unwrap_or("").to_string();
    let args = request.get("args").cloned().unwrap_or_else(|| json!({}));
    if matches!(command.as_str(), "download_font" | "download_google_font" | "recognize_google_font") {
        // Keep polling and UI requests available during a slow optional font download.
        let mut reply = stream.try_clone().map_err(|error| error.to_string())?;
        std::thread::spawn(move || write_response(&mut reply, &invoke_response(&command, args)));
    } else {
        write_response(stream, &invoke_response(&command, args));
    }
    Ok(())
}

fn invoke_response(command: &str, args: Value) -> String {
    let _span = (!matches!(command, "log_client" | "perf_snapshot"))
        .then(|| super::perf::command_with_id(&command, args.get("__perf").and_then(Value::as_str)));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lab_invoke(&command, args)));
    let payload = match outcome {
        Ok(Ok(value)) => json!({ "ok": true, "value": value }),
        Ok(Err(error)) => json!({ "ok": false, "error": error }),
        Err(_) => json!({ "ok": false, "error": format!("lab command panicked: {command}") }),
    };
    payload.to_string()
}

fn write_response(stream: &mut TcpStream, body: &str) {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}
