//! Stage, unstage, and commit through the `git` command.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::cli::{
    check_path, check_rev, commit_config, run, run_capped, run_compacted_paths, run_env, run_paths, run_stdin, with_read,
};
use crate::{in_progress, Error, InProgress};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRequest {
    pub summary: String,
    pub description: String,
    pub amend: bool,
    pub sign_off: bool,
    /// Empty keeps Git's own `Signed-off-by` line. `%user` and `%email` are replaced otherwise.
    pub sign_off_format: String,
    /// When true, `git commit` gets `--no-verify` for this commit only.
    pub skip_hooks: bool,
    /// Editor commits check the subject against the built-in commit-msg rule and drop `#` commentary.
    pub convention: bool,
    /// Types the convention accepts. Empty keeps the built-in list.
    pub types: Vec<String>,
}

/// Stage the given work-tree paths, including new files.
pub fn stage_paths(repo: &Path, paths: &[String]) -> Result<(), Error> {
    stage_paths_with(repo, paths, false)
}

/// Stage a stage-all selection. The caller removes `.fakeignore` matches right
/// after, so hidden changes may be covered by the same directory pathspec.
pub fn stage_paths_peeling_fakeignored(repo: &Path, paths: &[String]) -> Result<(), Error> {
    stage_paths_with(repo, paths, true)
}

fn stage_paths_with(repo: &Path, paths: &[String], peel_fakeignored: bool) -> Result<(), Error> {
    if paths.is_empty() {
        return Ok(());
    }
    match compact_selection_pathspecs(repo, paths, false, peel_fakeignored)? {
        Some(compacted) => {
            run_compacted_paths(repo, &["add"], &compacted.pathspecs)?;
            if !compacted.peel.is_empty() {
                run_paths(repo, &["reset", "--quiet", "--no-refresh"], &compacted.peel)?;
            }
            Ok(())
        }
        None => run_paths(repo, &["add"], paths).map(|_| ()),
    }
}

/// Git matches every changed path against each literal pathspec. Thousands of
/// them take minutes on a large repository where one directory pathspec takes
/// seconds, so large selections are compacted when that is exact.
const LARGE_SELECTION_PATHS: usize = 512;
const LARGE_SELECTION_BYTES: usize = 64 * 1024;
const ROOT_PATHSPEC: &str = ".";

struct SelectionPathspecs {
    pathspecs: Vec<String>,
    peel: Vec<String>,
}

struct CompactedSelection {
    pathspecs: Vec<String>,
    directories: Vec<String>,
}

/// Size of one path as it sits in the index, which is the content of the next commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedFileSize {
    pub path: String,
    pub bytes: u64,
}

/// Index blob sizes for the given staged paths. A staged deletion and a gitlink
/// have no blob, so they are omitted; the caller treats a missing path as zero.
pub fn staged_sizes(repo: &Path, paths: &[String]) -> Result<Vec<StagedFileSize>, Error> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    for path in paths {
        check_path(path)?;
    }
    let wanted: HashSet<_> = paths.iter().map(|path| {
        if cfg!(windows) { path.replace('\\', "/").into_bytes() } else { path.as_bytes().to_vec() }
    }).collect();
    let listing = crate::ops::list_index_paths(repo, paths, true)?.stdout;
    let mut entries: Vec<(String, String)> = Vec::new();
    for record in listing.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let Some(tab) = record.iter().position(|byte| *byte == b'\t') else { continue };
        if !wanted.contains(&record[tab + 1..]) { continue; }
        let header = &record[..tab];
        let path = std::str::from_utf8(&record[tab + 1..])
            .map_err(|_| Error::Git("path is not utf-8".into()))?
            .to_string();
        let mut fields = header.split(|byte| *byte == b' ');
        let mode = fields.next().unwrap_or_default();
        let object = fields.next().unwrap_or_default();
        let stage = fields.next().unwrap_or_default();
        // Conflict stages and gitlinks cannot become blob content in a commit.
        if stage != b"0".as_slice() || mode == b"160000".as_slice() {
            continue;
        }
        let object = std::str::from_utf8(object)
            .map_err(|_| Error::Git("object id is not utf-8".into()))?
            .to_string();
        entries.push((path, object));
    }
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = HashSet::new();
    let mut input = String::new();
    for (_, object) in &entries {
        if seen.insert(object.as_str()) {
            input.push_str(object);
            input.push('\n');
        }
    }
    let output = run_stdin(repo, &["cat-file", "--batch-check"], input.as_bytes())?;
    let listing = String::from_utf8_lossy(&output.stdout);
    let mut sizes = HashMap::new();
    for line in listing.lines() {
        let mut fields = line.split(' ');
        let (Some(object), Some(kind), Some(size)) = (fields.next(), fields.next(), fields.next()) else { continue };
        if kind != "blob" {
            continue;
        }
        if let Ok(bytes) = size.parse() {
            sizes.insert(object.to_string(), bytes);
        }
    }
    Ok(entries
        .into_iter()
        .filter_map(|(path, object)| sizes.get(&object).map(|bytes| StagedFileSize { path, bytes: *bytes }))
        .collect())
}

/// Replace a complete file selection with its directory only after checking
/// Git's tracked and non-ignored paths. Hidden scratch files and unselected
/// children keep the original, literal selection.
pub fn compact_directory_paths(repo: &Path, directory: &str, files: Vec<String>) -> Result<Vec<String>, Error> {
    check_path(directory)?;
    for file in &files { check_path(file)?; }
    let output = run(repo, &["--literal-pathspecs", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", directory])?;
    let listed: std::collections::HashSet<String> = porcelain_z_paths(&output.stdout)?.into_iter().collect();
    let selected: std::collections::HashSet<&str> = files.iter().map(String::as_str).collect();
    if !selected.is_empty() && listed.len() == selected.len() && listed.iter().all(|path| selected.contains(path.as_str())) {
        Ok(vec![directory.to_string()])
    } else {
        Ok(files)
    }
}

/// Stage every change in the work tree. Ignored files stay ignored, and unresolved conflicts are left alone.
pub fn stage_all(repo: &Path) -> Result<(), Error> {
    let unmerged = unmerged_paths(repo)?;
    if unmerged.is_empty() {
        return run(repo, &["add", "-A", "--", "."]).map(|_| ());
    }
    let blocked: std::collections::HashSet<String> = unmerged.into_iter().collect();
    let status = run(repo, &["status", "--porcelain", "-z"])?;
    let paths = status_record_paths(&status.stdout)?
        .into_iter()
        .filter(|path| !blocked.contains(path))
        .collect::<Vec<_>>();
    stage_path_chunks(repo, &paths)
}

fn utf8_field(bytes: &[u8]) -> Result<String, Error> {
    std::str::from_utf8(bytes)
        .map(str::to_string)
        .map_err(|_| Error::Git("path is not utf-8".into()))
}

/// NUL-separated paths. Space, tab, newline, and non-ASCII bytes stay in the path.
/// A path that is not UTF-8 is an error, because the JSON API stores paths as strings.
pub fn porcelain_z_paths(bytes: &[u8]) -> Result<Vec<String>, Error> {
    let mut paths = Vec::new();
    for part in bytes.split(|byte| *byte == 0) {
        if part.is_empty() {
            continue;
        }
        paths.push(utf8_field(part)?);
    }
    Ok(paths)
}

/// Work-tree changes from `git status --porcelain -z`. A staged rename's old
/// name is already absent from the index and must not be passed to `git add`.
fn status_record_paths(bytes: &[u8]) -> Result<Vec<String>, Error> {
    let parts: Vec<&[u8]> = bytes.split(|byte| *byte == 0).collect();
    let mut paths = Vec::new();
    let mut index = 0;
    while index < parts.len() {
        let part = parts[index];
        index += 1;
        if part.len() < 4 {
            continue;
        }
        let code = &part[..2];
        let path = utf8_field(&part[3..])?;
        if code[1] != b' ' && code != b"!!" && !path.is_empty() {
            paths.push(path);
        }
        if code.contains(&b'R') || code.contains(&b'C') {
            if let Some(next) = parts.get(index) {
                if code[1] == b'R' && !next.is_empty() {
                    paths.push(utf8_field(next)?);
                }
                index += 1;
            }
        }
    }
    Ok(paths)
}

fn stage_path_chunks(repo: &Path, paths: &[String]) -> Result<(), Error> {
    // Without pathspecs `add -A` would also stage every unresolved conflict.
    if paths.is_empty() {
        return Ok(());
    }
    run_paths(repo, &["add", "-A"], paths).map(|_| ())
}

/// Paths that still have unmerged index entries.
fn unmerged_paths(repo: &Path) -> Result<Vec<String>, Error> {
    let output = run(repo, &["ls-files", "-u", "-z"])?;
    let mut paths = std::collections::BTreeSet::new();
    for entry in porcelain_z_paths(&output.stdout)? {
        if let Some((_, path)) = entry.split_once('\t') {
            if !path.is_empty() {
                paths.insert(path.to_string());
            }
        }
    }
    Ok(paths.into_iter().collect())
}

/// Remove the given paths from the index and leave the work tree as it is.
pub fn unstage_paths(repo: &Path, paths: &[String]) -> Result<(), Error> {
    if paths.is_empty() {
        return Ok(());
    }
    // Path-limited reset only changes the index. Its implicit HEAD also handles
    // an unborn branch without a failing restore/rm fallback or touching files.
    // The caller reads status after the write. Reset's default refresh would
    // stat/hash unrelated work-tree files before that second scan.
    match compact_selection_pathspecs(repo, paths, true, false)? {
        Some(compacted) => run_compacted_paths(repo, &["reset", "--quiet", "--no-refresh"], &compacted.pathspecs).map(|_| ()),
        None => run_paths(repo, &["reset", "--quiet", "--no-refresh"], paths).map(|_| ()),
    }
}

/// Unstage everything that is currently in the index relative to `HEAD`.
pub fn unstage_all(repo: &Path) -> Result<(), Error> {
    run(repo, &["reset", "--quiet", "--no-refresh", "--", "."]).map(|_| ())
}

fn compact_selection_pathspecs(repo: &Path, paths: &[String], unstage: bool, peel_fakeignored: bool) -> Result<Option<SelectionPathspecs>, Error> {
    let bytes: usize = paths.iter().map(|path| path.len() + 1).sum();
    if paths.len() <= LARGE_SELECTION_PATHS && bytes <= LARGE_SELECTION_BYTES {
        return Ok(None);
    }
    let mut selected = Vec::with_capacity(paths.len());
    let mut seen = HashSet::with_capacity(paths.len());
    for path in paths {
        let path = check_path(path)?;
        let path = if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
        if seen.insert(path.clone()) {
            selected.push(path);
        }
    }
    let Some(SelectionChanges { staged, unstaged, intent_to_add }) = selection_changes(repo) else {
        return Ok(None);
    };
    let selected_set: HashSet<&str> = selected.iter().map(String::as_str).collect();
    let mut changes;
    let mut hidden_peel = Vec::new();
    if unstage {
        changes = staged;
    } else {
        changes = unstaged;
        if peel_fakeignored {
            drop_fakeignored(repo, &mut changes);
        } else {
            hidden_peel = peelable_fakeignored(repo, &selected_set, &staged, &intent_to_add, &mut changes);
        }
    }
    let Some(compacted) = compact_selection(&selected, &changes) else {
        return Ok(None);
    };
    let peel: Vec<String> = {
        let directories: HashSet<&str> = compacted.directories.iter().map(String::as_str).collect();
        hidden_peel
            .into_iter()
            .filter(|path| pathspec_keys(path).any(|key| directories.contains(key)))
            .collect()
    };
    Ok(Some(SelectionPathspecs { pathspecs: compacted.pathspecs, peel }))
}

struct SelectionChanges {
    staged: HashSet<String>,
    unstaged: HashSet<String>,
    intent_to_add: HashSet<String>,
}

/// Staged and unstaged work-tree change paths from `git status`. Returns `None`
/// when the listing cannot be used, so the caller keeps the literal selection.
fn selection_changes(repo: &Path) -> Option<SelectionChanges> {
    let output = run_env(
        repo,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames", "--ignore-submodules=none"],
        &[("GIT_OPTIONAL_LOCKS", "0")],
    ).ok()?;
    let mut staged = HashSet::new();
    let mut unstaged = HashSet::new();
    let mut intent_to_add = HashSet::new();
    let mut records = output.stdout.split(|byte| *byte == 0);
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        if record.len() < 4 {
            return None;
        }
        let x = record[0];
        let y = record[1];
        let path = std::str::from_utf8(&record[3..]).ok()?.to_string();
        let previous = if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
            Some(std::str::from_utf8(records.next()?).ok()?.to_string())
        } else {
            None
        };
        if x == b'!' || y == b'!' {
            continue;
        }
        if x == b' ' && y == b'A' {
            intent_to_add.insert(path.clone());
        }
        if y != b' ' {
            if let Some(previous) = &previous {
                unstaged.insert(previous.clone());
            }
            unstaged.insert(path.clone());
        }
        if x != b' ' && x != b'?' {
            if let Some(previous) = &previous {
                staged.insert(previous.clone());
            }
            staged.insert(path);
        }
    }
    Some(SelectionChanges { staged, unstaged, intent_to_add })
}

fn drop_fakeignored(repo: &Path, changes: &mut HashSet<String>) {
    if changes.is_empty() {
        return;
    }
    let root = crate::discover(repo).unwrap_or_else(|| repo.to_path_buf());
    if !root.join(".fakeignore").is_file() {
        return;
    }
    let paths: Vec<&str> = changes.iter().map(String::as_str).collect();
    let hidden: HashSet<String> = paths
        .iter()
        .zip(crate::fakeignore::hides_paths(&root, &paths))
        .filter_map(|(path, hidden)| hidden.then(|| (*path).to_string()))
        .collect();
    changes.retain(|path| !hidden.contains(path));
}

/// `.fakeignore` paths without staged content can ride along with a directory
/// pathspec and be reset right after. Staged content, intent-to-add entries and
/// paths under an explicitly selected directory stay blockers.
fn peelable_fakeignored(
    repo: &Path,
    selected: &HashSet<&str>,
    staged: &HashSet<String>,
    intent_to_add: &HashSet<String>,
    changes: &mut HashSet<String>,
) -> Vec<String> {
    if changes.is_empty() {
        return Vec::new();
    }
    let root = crate::discover(repo).unwrap_or_else(|| repo.to_path_buf());
    if !root.join(".fakeignore").is_file() {
        return Vec::new();
    }
    let paths: Vec<&str> = changes.iter().map(String::as_str).collect();
    let hidden = crate::fakeignore::hides_paths(&root, &paths);
    let mut peel = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let path: &str = path;
        if !hidden[index]
            || selected.contains(path)
            || staged.contains(path)
            || intent_to_add.contains(path)
            || check_path(path).is_err()
            || pathspec_keys(path).skip(1).any(|key| selected.contains(key))
        {
            continue;
        }
        peel.push(path.to_string());
    }
    for path in &peel {
        changes.remove(path);
    }
    peel
}

fn pathspec_keys(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |current| current.rsplit_once('/').map(|(parent, _)| parent))
        .chain(std::iter::once(ROOT_PATHSPEC))
}

/// Replace a selection that exactly covers the changes under a directory with
/// that directory pathspec. Clean tracked files and ignored files do not block
/// a directory; an unselected change under it does.
fn compact_selection(selected: &[String], changes: &HashSet<String>) -> Option<CompactedSelection> {
    if selected.len() < 2 {
        return None;
    }
    let mut selected_count: HashMap<&str, usize> = HashMap::new();
    let mut selected_changed: HashMap<&str, usize> = HashMap::new();
    for path in selected {
        let changed = changes.contains(path);
        for key in pathspec_keys(path) {
            *selected_count.entry(key).or_default() += 1;
            if changed {
                *selected_changed.entry(key).or_default() += 1;
            }
        }
    }
    let mut changed_count: HashMap<&str, usize> = HashMap::new();
    for path in changes {
        for key in pathspec_keys(path) {
            *changed_count.entry(key).or_default() += 1;
        }
    }
    let mut candidates: Vec<&str> = selected_count
        .iter()
        .filter(|(_, count)| **count >= 2)
        .map(|(key, _)| *key)
        .collect();
    candidates.sort_by_key(|key| if *key == ROOT_PATHSPEC { 0 } else { key.split('/').count() });
    let mut chosen: Vec<&str> = Vec::new();
    let mut chosen_set: HashSet<&str> = HashSet::new();
    for dir in candidates {
        if pathspec_keys(dir).any(|key| chosen_set.contains(key)) {
            continue;
        }
        let count = selected_count.get(dir).copied().unwrap_or(0);
        if selected_changed.get(dir).copied().unwrap_or(0) == count
            && changed_count.get(dir).copied().unwrap_or(0) == count
        {
            chosen.push(dir);
            chosen_set.insert(dir);
        }
    }
    if chosen.is_empty() {
        return None;
    }
    let directories: Vec<String> = chosen.iter().map(|dir| (*dir).to_string()).collect();
    let mut output = directories.clone();
    for path in selected {
        if !pathspec_keys(path).any(|key| chosen_set.contains(key)) {
            output.push(path.clone());
        }
    }
    (output.len() < selected.len()).then_some(CompactedSelection { pathspecs: output, directories })
}

/// Create a commit from the index. An empty summary is rejected before `git` runs.
pub fn commit(repo: &Path, request: CommitRequest) -> Result<(), Error> {
    let summary = request.summary.trim();
    if summary.is_empty() {
        return Err(Error::EmptySummary);
    }
    if let Some(flow) = in_progress(repo)? {
        if !matches!(flow, InProgress::Merge) {
            return Err(Error::Git(
                match flow {
                    InProgress::Rebase => {
                        "a rebase is in progress; continue the rebase instead of committing"
                    }
                    InProgress::CherryPick => {
                        "a cherry-pick is in progress; continue or skip it instead of committing"
                    }
                    InProgress::Revert => {
                        "a revert is in progress; continue or skip it instead of committing"
                    }
                    InProgress::Am => "a patch import is in progress; continue or skip it instead of committing",
                    InProgress::Merge => unreachable!(),
                }
                .into(),
            ));
        }
    }
    if !unmerged_paths(repo)?.is_empty() {
        return Err(Error::Git("resolve all conflicts before committing".into()));
    }
    if request.convention && !commit_subject_allowed(summary, &request.types) {
        return Err(Error::Git(convention_error(&request.types)));
    }
    let mut description = if request.convention {
        strip_commentary(&request.description)
    } else {
        request.description.trim().to_string()
    };
    let mut git_signoff = false;
    if request.sign_off {
        let format = request.sign_off_format.trim();
        if format.is_empty() || format == "Signed-off-by: %user <%email>" {
            git_signoff = true;
        } else {
            let line = sign_off_line(repo, format);
            if !description.contains(&line) {
                if !description.is_empty() {
                    description.push_str("\n\n");
                }
                description.push_str(&line);
            }
        }
    }
    let mut args = commit_config(repo);
    args.push("commit".to_string());
    // The message goes through stdin: a merge body can list hundreds of files and
    // Windows rejects a command line longer than 32K characters.
    args.push("-F".to_string());
    args.push("-".to_string());
    if request.amend {
        args.push("--amend".to_string());
    }
    if git_signoff {
        args.push("--signoff".to_string());
    }
    if request.skip_hooks {
        args.push("--no-verify".to_string());
    }
    let mut message = summary.to_string();
    if !description.is_empty() {
        message.push_str("\n\n");
        message.push_str(&description);
    }
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    if crate::cli::has_local_author(repo) {
        crate::cli::run_stdin_repo_author(repo, &borrowed, message.as_bytes()).map(|_| ())?;
    } else {
        run_stdin(repo, &borrowed, message.as_bytes()).map(|_| ())?;
    }
    // A commit can be the step that concludes a paused merge. Put back the one
    // autostash that operation kept now that no flow is left.
    crate::autostash::finish_if_settled(repo)?;
    Ok(())
}

const COMMIT_TYPES: [&str; 10] = [
    "feat", "fix", "docs", "art", "style", "refactor", "test", "chore", "perf", "revert",
];

/// Types the convention accepts, with configured names in lowercase. Empty keeps the built-in list.
fn allowed_types(types: &[String]) -> Vec<String> {
    let configured: Vec<String> = types
        .iter()
        .map(|item| item.trim().to_ascii_lowercase())
        .filter(|item| !item.is_empty())
        .collect();
    if configured.is_empty() {
        COMMIT_TYPES.iter().map(|item| item.to_string()).collect()
    } else {
        configured
    }
}

fn convention_error(types: &[String]) -> String {
    let allowed = allowed_types(types);
    let example = allowed.first().map(String::as_str).unwrap_or("feat");
    format!(
        "ERROR: 提交信息不符合规范。\n允许格式: type:描述 或 type: 描述（冒号后空格可选）\n允许类型: {}\n示例: {example}: 新增挂机奖励结算逻辑",
        allowed.join("|")
    )
}

/// Same rule as the commit-msg hook: `type: description`, with an optional space after the colon.
fn commit_subject_allowed(summary: &str, types: &[String]) -> bool {
    let Some((kind, rest)) = summary.split_once(':') else {
        return false;
    };
    if !allowed_types(types).iter().any(|item| item == kind) {
        return false;
    }
    let rest = rest.trim_start_matches([' ', '\t', '\u{000B}', '\u{000C}', '\r']);
    rest.chars().next().is_some_and(|ch| !ch.is_whitespace())
}

/// Drop git commentary (`#` lines) and the blank lines that only separated them.
fn strip_commentary(text: &str) -> String {
    let mut kept = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches([' ', '\t']);
        if line.trim_start().starts_with('#') {
            continue;
        }
        kept.push(line);
    }
    while kept.first().is_some_and(|line| line.trim().is_empty()) {
        kept.remove(0);
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    let mut out = String::new();
    let mut blank = false;
    for line in kept {
        if line.trim().is_empty() {
            if blank {
                continue;
            }
            blank = true;
        } else {
            blank = false;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

fn sign_off_line(repo: &Path, format: &str) -> String {
    let (session, _) = crate::cli::session_snapshot();
    let user = if session.author_name.is_empty() {
        config_value(repo, "user.name").unwrap_or_else(|| "AweGit".into())
    } else {
        session.author_name
    };
    let email = if session.author_email.is_empty() {
        config_value(repo, "user.email").unwrap_or_else(|| "awegit@localhost".into())
    } else {
        session.author_email
    };
    format.replace("%user", &user).replace("%email", &email)
}

fn config_value(repo: &Path, key: &str) -> Option<String> {
    let output = run(repo, &["config", "--get", key]).ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// First bytes of a file, for format sniffing without reading a huge payload.
fn file_prefix(path: PathBuf, count: usize) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut bytes = vec![0u8; count];
    let read = file.read(&mut bytes).ok()?;
    bytes.truncate(read);
    Some(bytes)
}

/// One line of a unified diff, ready for the file view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
    /// Index into the file that `stage_line` edits. Absent for context and headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_at: Option<u32>,
    /// Index into the worktree file that `discard_line` edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_at: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Add,
    Delete,
    Hunk,
    Context,
    Meta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub staged: bool,
    pub binary: bool,
    pub truncated: bool,
    /// Large text that the window should read only after the user asks for it.
    pub loadable: bool,
    pub lines: Vec<DiffLine>,
    /// How many zero-context hunks can be staged one at a time.
    pub hunks: u32,
    /// Bytes on the old side. `None` when that side has no file, as in a new file.
    pub old_bytes: Option<u64>,
    /// Bytes on the new side. `None` when the file was deleted.
    pub new_bytes: Option<u64>,
}

const MAX_DIFF_LINES: usize = 4_000;
const MAX_UNTRACKED_BYTES: u64 = 8_000_000;
const MAX_LINE_EDIT_BYTES: usize = 16_000_000;
const MAX_LFS_POINTER_BYTES: u64 = 4096;
const MAX_DIFF_BYTES: usize = 8_000_000;
const MAX_LARGE_FILE: u64 = 2_000_000;
const MAX_PREVIEW_BYTES: u64 = 8_000_000;
const MAX_BLOB_READ_BYTES: u64 = 8_000_000;
const MAX_BLOB_TEXT_BYTES: usize = 200_000;
const MAX_CONFLICT_TEXT_BYTES: usize = MAX_BLOB_READ_BYTES as usize;

/// Stage or unstage a single hunk. Hunks come from a zero-context diff, so adjacent edits stay separate.
pub fn stage_hunk(
    repo: &Path,
    path: &str,
    index: u32,
    unstage: bool,
    ignore_space: bool,
) -> Result<(), Error> {
    let path = check_path(path)?;
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--no-ext-diff",
        "--no-color",
        "--unified=0",
    ];
    if ignore_space {
        args.push("--ignore-all-space");
    }
    if unstage {
        args.push("--cached");
    }
    args.push("--");
    args.push(path);
    let output = run(repo, &args)?;
    let (preamble, hunks) = split_hunks_bytes(&output.stdout);
    if hunks.is_empty() {
        if !unstage && index == 0 && !in_index(repo, path)? {
            return stage_paths(repo, &[path.to_string()]);
        }
        return Err(Error::Git(format!("hunk {index} is not in {path}")));
    }
    let hunk = hunks
        .get(index as usize)
        .ok_or_else(|| Error::Git(format!("hunk {index} is not in {path}")))?;
    let mut patch = preamble.to_vec();
    patch.extend_from_slice(hunk);
    if !patch.ends_with(b"\n") {
        patch.push(b'\n');
    }
    let mut apply = vec!["apply", "--cached", "--unidiff-zero"];
    if unstage {
        apply.push("--reverse");
    }
    run_stdin(repo, &apply, &patch).map(|_| ())
}

/// Stage or unstage one added or removed line. `at` is the index carried on that diff line.
pub fn stage_line(
    repo: &Path,
    path: &str,
    text: &str,
    addition: bool,
    at: u32,
    unstage: bool,
) -> Result<(), Error> {
    let path = check_path(path)?;
    if text.contains(['\n', '\r', '\0']) {
        return Err(Error::Git("a staged line cannot contain a newline".into()));
    }
    let current = index_blob(repo, path)?;
    let current = decode_text(&current, path, "stage the whole file instead")?;
    let (mut lines, eol) = split_keep_eol(&current);
    let remove = unstage == addition;
    if remove {
        if !remove_line(&mut lines, at as usize, text) {
            return Err(Error::Git(format!("line {at} is not in {path}")));
        }
    } else {
        insert_line(&mut lines, at as usize, text, &eol);
    }
    write_index(repo, path, lines.concat().as_bytes())
}

/// Drop one unstaged hunk from the work tree. The index is left alone.
pub fn discard_hunk(repo: &Path, path: &str, index: u32, ignore_space: bool) -> Result<(), Error> {
    let path = check_path(path)?;
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--no-ext-diff",
        "--no-color",
        "--unified=0",
    ];
    if ignore_space {
        args.push("--ignore-all-space");
    }
    args.push("--");
    args.push(path);
    let output = run(repo, &args)?;
    let (preamble, hunks) = split_hunks_bytes(&output.stdout);
    let hunk = hunks
        .get(index as usize)
        .ok_or_else(|| Error::Git(format!("hunk {index} is not in {path}")))?;
    let mut patch = preamble.to_vec();
    patch.extend_from_slice(hunk);
    if !patch.ends_with(b"\n") {
        patch.push(b'\n');
    }
    run_stdin(repo, &["apply", "--reverse", "--unidiff-zero"], &patch).map(|_| ())
}

/// Drop or restore one unstaged line in the work tree.
pub fn discard_line(
    repo: &Path,
    path: &str,
    text: &str,
    addition: bool,
    at: u32,
) -> Result<(), Error> {
    let path = check_path(path)?;
    if text.contains(['\n', '\r', '\0']) {
        return Err(Error::Git(
            "a discarded line cannot contain a newline".into(),
        ));
    }
    let full = repo.join(path);
    if !full.starts_with(repo) {
        return Err(Error::Path(path.to_string()));
    }
    if std::fs::metadata(&full)
        .map(|meta| meta.len() > MAX_LINE_EDIT_BYTES as u64)
        .unwrap_or(false)
    {
        return Err(too_large_for_lines(path));
    }
    let current = match std::fs::read(&full) {
        Ok(bytes) => decode_text(&bytes, path, "discard the whole file instead")?,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Read {
                path: path.to_string(),
                source,
            })
        }
    };
    let (mut lines, eol) = split_keep_eol(&current);
    if addition {
        if !remove_line(&mut lines, at as usize, text) {
            return Err(Error::Git(format!("line {at} is not in {path}")));
        }
    } else {
        insert_line(&mut lines, at as usize, text, &eol);
    }
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Read {
            path: path.to_string(),
            source,
        })?;
    }
    std::fs::write(&full, lines.concat().as_bytes()).map_err(|source| Error::Read {
        path: path.to_string(),
        source,
    })
}

fn decode_text(bytes: &[u8], path: &str, hint: &str) -> Result<String, Error> {
    String::from_utf8(bytes.to_vec())
        .map_err(|_| Error::Git(format!("{path} is not valid UTF-8; {hint}")))
}

/// Split text into lines that keep their CRLF/LF terminator.
fn split_keep_eol(text: &str) -> (Vec<String>, String) {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    (
        text.split_inclusive('\n').map(str::to_string).collect(),
        eol.to_string(),
    )
}

fn line_text(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

fn remove_line(lines: &mut Vec<String>, index: usize, text: &str) -> bool {
    if lines.get(index).map(|line| line_text(line)) != Some(text) {
        return false;
    }
    let removed = lines.remove(index);
    // The removed line was the unterminated last line: the new last line must not
    // gain a trailing newline just because the old separator became the end.
    if !removed.ends_with('\n') {
        if let Some(last) = lines.last_mut() {
            if last.ends_with('\n') {
                last.pop();
                if last.ends_with('\r') {
                    last.pop();
                }
            }
        }
    }
    true
}

/// Insert a line using the file's line ending and keep a missing trailing newline missing.
fn insert_line(lines: &mut Vec<String>, index: usize, text: &str, eol: &str) {
    if lines.is_empty() {
        lines.push(format!("{text}{eol}"));
        return;
    }
    let index = index.min(lines.len());
    if index == lines.len() && !lines.last().is_some_and(|line| line.ends_with('\n')) {
        if let Some(last) = lines.last_mut() {
            last.push_str(eol);
        }
        lines.push(text.to_string());
        return;
    }
    lines.insert(index, format!("{text}{eol}"));
}

/// One line to stage, unstage, or discard. `at` uses the index carried on the diff line.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineEdit {
    pub text: String,
    pub addition: bool,
    pub at: u32,
}

/// Apply several line edits to the index blob in one write.
pub fn stage_lines(
    repo: &Path,
    path: &str,
    lines: &[LineEdit],
    unstage: bool,
) -> Result<(), Error> {
    let path = check_path(path)?;
    for line in lines {
        check_line_text(line, "staged")?;
    }
    let current = index_blob(repo, path)?;
    if current.len() > MAX_LINE_EDIT_BYTES {
        return Err(too_large_for_lines(path));
    }
    let current = decode_text(&current, path, "stage the whole file instead")?;
    let (mut body, eol) = split_keep_eol(&current);
    apply_line_edits(&mut body, lines, &eol, |edit| unstage == edit.addition)?;
    write_index(repo, path, body.concat().as_bytes())
}

/// Drop several unstaged lines from the work tree in one read and one write.
pub fn discard_lines(repo: &Path, path: &str, lines: &[LineEdit]) -> Result<(), Error> {
    let path = check_path(path)?;
    for line in lines {
        check_line_text(line, "discarded")?;
    }
    let full = repo.join(path);
    if !full.starts_with(repo) {
        return Err(Error::Path(path.to_string()));
    }
    if std::fs::metadata(&full)
        .map(|meta| meta.len() > MAX_LINE_EDIT_BYTES as u64)
        .unwrap_or(false)
    {
        return Err(too_large_for_lines(path));
    }
    let current = match std::fs::read(&full) {
        Ok(bytes) => decode_text(&bytes, path, "discard the whole file instead")?,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Read {
                path: path.to_string(),
                source,
            })
        }
    };
    let (mut body, eol) = split_keep_eol(&current);
    apply_line_edits(&mut body, lines, &eol, |edit| edit.addition)?;
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Read {
            path: path.to_string(),
            source,
        })?;
    }
    std::fs::write(&full, body.concat().as_bytes()).map_err(|source| Error::Read {
        path: path.to_string(),
        source,
    })
}

fn check_line_text(line: &LineEdit, verb: &str) -> Result<(), Error> {
    if line.text.contains(['\n', '\r', '\0']) {
        return Err(Error::Git(format!(
            "a {verb} line cannot contain a newline"
        )));
    }
    Ok(())
}

fn apply_line_edits(
    body: &mut Vec<String>,
    edits: &[LineEdit],
    eol: &str,
    remove: impl Fn(&LineEdit) -> bool,
) -> Result<(), Error> {
    let unterminated = body.last().is_some_and(|line| !line.ends_with('\n'));
    let mut ordered: Vec<&LineEdit> = edits.iter().collect();
    ordered.sort_by(|left, right| {
        right
            .at
            .cmp(&left.at)
            .then_with(|| remove(right).cmp(&remove(left)))
    });
    for edit in ordered {
        let at = edit.at as usize;
        if remove(edit) {
            if !remove_line(body, at, &edit.text) {
                return Err(Error::Git(format!("line {} is not in the file", edit.at)));
            }
        } else {
            // Replacing the entire file leaves no previous line to carry its EOF style.
            if body.is_empty() && unterminated {
                body.push(edit.text.clone());
            } else {
                insert_line(body, at, &edit.text, eol);
            }
        }
    }
    Ok(())
}

/// The three conflict stages plus the working tree text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictSides {
    /// Common ancestor from index stage 1. An empty string means the path has no base blob.
    pub base: String,
    pub ours: String,
    pub theirs: String,
    pub working: String,
}

pub fn conflict_sides(repo: &Path, path: &str) -> Result<ConflictSides, Error> {
    let path = check_path(path)?;
    let stages = stage_oids(repo, path)?;
    Ok(ConflictSides {
        base: show_existing_stage(repo, path, 1, stages[1].is_some())?,
        ours: show_existing_stage(repo, path, 2, stages[2].is_some())?,
        theirs: show_existing_stage(repo, path, 3, stages[3].is_some())?,
        working: read_conflict_text(&repo.join(path), path)?,
    })
}

/// Include unchanged lines so all three merge editors can use the same row index.
pub fn conflict_combined_diff(repo: &Path, path: &str) -> Result<Option<String>, Error> {
    let path = check_path(path)?;
    let args = [
        "--literal-pathspecs", "diff", "-c", "--no-color", "--no-ext-diff", "--no-textconv",
        "--no-renames", "--unified=200000", "--", path,
    ];
    let (output, capped) = run_capped(repo, &args, 2 * MAX_CONFLICT_TEXT_BYTES)?;
    Ok((!capped && !output.stdout.is_empty())
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned()))
}

fn show_existing_stage(repo: &Path, path: &str, stage: u8, present: bool) -> Result<String, Error> {
    if !present {
        return Ok(String::new());
    }
    show_stage(repo, path, stage)
}

fn show_stage(repo: &Path, path: &str, stage: u8) -> Result<String, Error> {
    match run_capped(repo, &["show", &format!(":{stage}:{path}")], MAX_CONFLICT_TEXT_BYTES) {
        Ok((_output, true)) => Err(Error::Git(format!("conflict side exceeds {} bytes", MAX_CONFLICT_TEXT_BYTES))),
        Ok((output, false)) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        Err(error) if error.to_string().starts_with("awegit:cancelled:") => Err(error),
        Err(_) => Ok(String::new()),
    }
}

fn read_conflict_text(path: &Path, display: &str) -> Result<String, Error> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(source) => return Err(Error::Read { path: display.to_string(), source }),
    };
    let mut bytes = Vec::new();
    file.take((MAX_CONFLICT_TEXT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|source| Error::Read { path: display.to_string(), source })?;
    if bytes.len() > MAX_CONFLICT_TEXT_BYTES {
        return Err(Error::Git(format!("conflict working file exceeds {} bytes", MAX_CONFLICT_TEXT_BYTES)));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The commit a conflict side comes from, so the merge panel can name it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictCommit {
    pub id: String,
    pub short: String,
    pub subject: String,
    pub author: String,
    pub email: String,
    /// Unix seconds from `%at`.
    pub at: i64,
}

/// One side of an unmerged path: the name Git would show, and how it differs from the base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictParty {
    pub label: String,
    pub state: String,
    pub bytes: u64,
    pub commit: Option<ConflictCommit>,
    /// Commits since the two sides diverged that changed this side's file.
    pub revisions: Vec<ConflictCommit>,
}

/// Labels and change kinds for the two sides of an unmerged file.
///
/// Ours is the current branch (the right side). Theirs is the incoming side:
/// the other branch, the commit being replayed, or `stash/patch` when the blob
/// belongs to a stash's working tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictView {
    pub ours: ConflictParty,
    pub theirs: ConflictParty,
    pub binary: bool,
    pub kind: String,
    pub base_path: Option<String>,
    pub ours_path: Option<String>,
    pub theirs_path: Option<String>,
}

pub fn conflict_view(repo: &Path, path: &str) -> Result<ConflictView, Error> {
    let path = check_path(path)?;
    let mut entries = stage_entries(repo, Some(path))?;
    let mut stages = stage_oids_from(&entries, path);
    if stages[2].is_none() || stages[3].is_none() {
        entries = stage_entries(repo, None)?;
        stages = stage_oids_from(&entries, path);
    }
    if stages[2].is_none() && stages[3].is_none() {
        return Err(Error::Git(format!("{path} is not unmerged")));
    }
    let base = stages[1].as_deref();
    let (their_label, their_rev) = theirs_party(repo, path, stages[3].as_deref());
    let (sizes, binary_blob) = conflict_blob_info(repo, &stages);
    let (ours_commit, theirs_commit) = conflict_commits(repo, their_rev.as_deref());
    let binary = binary_blob || file_has_nul(repo, path);
    let ours_state = side_state(base, stages[2].as_deref());
    let theirs_state = side_state(base, stages[3].as_deref());
    let range = conflict_range(repo);
    let (base_path, ours_path, theirs_path) = conflict_paths(repo, &entries, path, range.as_ref());
    let (ours_revisions, theirs_revisions) = conflict_revision_lists(
        repo, range.as_ref(),
        theirs_path.as_deref().unwrap_or(path),
        ours_path.as_deref().unwrap_or(path),
    );
    let paths_differ = [base_path.as_deref(), ours_path.as_deref(), theirs_path.as_deref()]
        .into_iter()
        .flatten()
        .collect::<std::collections::BTreeSet<_>>()
        .len() > 1;
    let kind = if binary {
        "binary"
    } else if (ours_state == "deleted" && theirs_state != "deleted")
        || (theirs_state == "deleted" && ours_state != "deleted")
    {
        "deleteModify"
    } else if paths_differ && base_path.is_some() && ours_path.is_some() && theirs_path.is_some() {
        "rename"
    } else if paths_differ {
        "path"
    } else {
        "content"
    };
    Ok(ConflictView {
        ours: ConflictParty {
            label: ours_label(repo),
            state: ours_state.into(),
            bytes: stages[2].as_ref().and_then(|oid| sizes.get(oid)).copied().unwrap_or(0),
            commit: ours_commit,
            revisions: ours_revisions,
        },
        theirs: ConflictParty {
            label: their_label,
            state: theirs_state.into(),
            bytes: stages[3].as_ref().and_then(|oid| sizes.get(oid)).copied().unwrap_or(0),
            commit: theirs_commit,
            revisions: theirs_revisions,
        },
        binary,
        kind: kind.into(),
        base_path,
        ours_path,
        theirs_path,
    })
}

fn commit_info(repo: &Path, rev: &str) -> Option<ConflictCommit> {
    let text = git_text(
        repo,
        &[
            "log",
            "-1",
            "--format=%H%x1f%h%x1f%s%x1f%an%x1f%ae%x1f%at",
            rev,
        ],
    )?;
    parse_conflict_commit(&text)
}

fn parse_conflict_commit(text: &str) -> Option<ConflictCommit> {
    let mut fields = text.split('\x1f');
    let id = fields.next()?.trim().to_string();
    let short = fields.next()?.trim().to_string();
    let subject = fields.next()?.trim().to_string();
    let author = fields.next()?.trim().to_string();
    let email = fields.next().unwrap_or("").trim().to_string();
    let at = fields.next()?.trim().parse().ok()?;
    if id.is_empty() {
        return None;
    }
    Some(ConflictCommit {
        id,
        short,
        subject,
        author,
        email,
        at,
    })
}

fn conflict_commits(repo: &Path, theirs: Option<&str>) -> (Option<ConflictCommit>, Option<ConflictCommit>) {
    let Some(theirs) = theirs else { return (commit_info(repo, "HEAD"), None) };
    let args = ["log", "--no-walk=unsorted", "--format=%H%x1f%h%x1f%s%x1f%an%x1f%ae%x1f%at%x1e", "HEAD", theirs];
    if let Some(text) = git_text(repo, &args) {
        let mut commits = text.split('\x1e').filter_map(|text| parse_conflict_commit(text.trim()));
        if let Some(ours) = commits.next() {
            let theirs = commits.next().unwrap_or_else(|| ours.clone());
            return (Some(ours), Some(theirs));
        }
    }
    (commit_info(repo, "HEAD"), commit_info(repo, theirs))
}

struct ConflictRange {
    src: String,
    base: String,
    replay: bool,
}

// Resolve the operation once for both rename searches and both history lists.
fn conflict_range(repo: &Path) -> Option<ConflictRange> {
    let (head, replay) = match in_progress(repo).ok()?? {
        InProgress::Rebase => ("REBASE_HEAD", true),
        InProgress::CherryPick => ("CHERRY_PICK_HEAD", true),
        InProgress::Revert => ("REVERT_HEAD", true),
        InProgress::Merge => ("MERGE_HEAD", false),
        InProgress::Am => return None,
    };
    let src = revision_of(repo, head)?;
    let base = git_text(repo, &["merge-base", &src, "HEAD"])?;
    let base = base.trim().to_string();
    matches!(base.len(), 40 | 64).then_some(ConflictRange { src, base, replay })
}

/// Commit lists for both sides, so the conflict card can name the commits
/// that actually changed each version of the file.
///
/// A replay (rebase, cherry-pick, revert) lists just the commit being replayed
/// on the incoming side, while the current side lists every commit from the
/// merge base to HEAD that touched the file. A merge lists both sides from the
/// merge base. Stash and patch conflicts have no commit range and stay empty.
fn conflict_revision_lists(
    repo: &Path,
    range: Option<&ConflictRange>,
    theirs_path: &str,
    ours_path: &str,
) -> (Vec<ConflictCommit>, Vec<ConflictCommit>) {
    let Some(ConflictRange { src, base, replay }) = range else { return (Vec::new(), Vec::new()) };
    let src_from = if *replay { format!("{src}~") } else { base.to_string() };
    let ours = revisions_between(repo, base, "HEAD", ours_path);
    let theirs = revisions_between(repo, &src_from, src, theirs_path);
    (ours, theirs)
}

fn revision_of(repo: &Path, rev: &str) -> Option<String> {
    git_text(repo, &["rev-parse", "--verify", "--quiet", rev]).and_then(|text| {
        text.lines()
            .next()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
    })
}

fn revisions_between(repo: &Path, from: &str, to: &str, path: &str) -> Vec<ConflictCommit> {
    let range = format!("{from}..{to}");
    let args = [
        "log",
        "--no-show-signature",
        "--date-order",
        "--format=%H%x1f%h%x1f%s%x1f%an%x1f%ae%x1f%at%x1e",
        range.as_str(),
        "--",
        path,
    ];
    let Some(text) = git_text(repo, &args) else { return Vec::new() };
    text.split('\x1e')
        .filter_map(|record| parse_conflict_commit(record.trim()))
        .collect()
}

// Read only small local objects directly. The capped Git reader handles
// large blobs and repositories with objects not available to gitoxide.
pub(crate) fn small_blob(repo: &gix::Repository, oid: &str) -> Option<Vec<u8>> {
    let id = gix::ObjectId::from_hex(oid.as_bytes()).ok()?;
    if repo.find_header(id).ok()?.size() > 256 * 1024 { return None; }
    Some(repo.find_blob(id).ok()?.detach().data)
}

fn conflict_blob_info(repo: &Path, stages: &[Option<String>; 4]) -> (HashMap<String, u64>, bool) {
    if let Ok(opened) = crate::open_repo(repo) {
        let mut sizes = HashMap::new();
        let mut binary = false;
        for oid in stages.iter().flatten() {
            if sizes.contains_key(oid) { continue; }
            let Some(bytes) = small_blob(&opened, oid) else { break };
            sizes.insert(oid.clone(), bytes.len() as u64);
            binary |= bytes[..bytes.len().min(8192)].contains(&0);
        }
        if stages.iter().flatten().all(|oid| sizes.contains_key(oid)) {
            return (sizes, binary);
        }
    }
    let sizes = conflict_sizes(repo, stages);
    let binary = stages.iter().flatten().any(|oid| blob_has_nul_with_size(repo, oid, sizes.get(oid).copied()));
    (sizes, binary)
}

fn conflict_sizes(repo: &Path, stages: &[Option<String>; 4]) -> HashMap<String, u64> {
    let mut oids: Vec<_> = stages.iter().flatten().cloned().collect();
    oids.sort();
    oids.dedup();
    let body = format!("{}\n", oids.join("\n"));
    let Ok(output) = run_stdin(repo, &["cat-file", "--batch-check=%(objectname) %(objectsize)"], body.as_bytes()) else { return HashMap::new() };
    String::from_utf8_lossy(&output.stdout).lines().filter_map(|line| {
        let (oid, size) = line.split_once(' ')?;
        Some((oid.to_string(), size.parse().ok()?))
    }).collect()
}

#[derive(Debug, Clone)]
struct StageEntry {
    path: String,
    stage: u8,
    oid: String,
}

fn stage_entries(repo: &Path, path: Option<&str>) -> Result<Vec<StageEntry>, Error> {
    let mut args = vec!["--literal-pathspecs", "ls-files", "-u", "--stage", "-z"];
    if let Some(path) = path {
        args.extend(["--", path]);
    }
    let refs: Vec<&str> = args.iter().copied().collect();
    let output = run(repo, &refs)?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();
    for record in text.split('\0') {
        let Some((meta, path)) = record.split_once('\t') else { continue };
        let mut fields = meta.split_whitespace();
        let _mode = fields.next();
        let Some(oid) = fields.next() else { continue };
        let Ok(stage) = fields.next().unwrap_or("").parse::<u8>() else { continue };
        if (1..=3).contains(&stage) && !path.is_empty() && oid.len() >= 7 {
            entries.push(StageEntry { path: path.to_string(), stage, oid: oid.to_string() });
        }
    }
    Ok(entries)
}

fn stage_oids(repo: &Path, path: &str) -> Result<[Option<String>; 4], Error> {
    Ok(stage_oids_from(&stage_entries(repo, Some(path))?, path))
}

fn stage_oids_from(entries: &[StageEntry], path: &str) -> [Option<String>; 4] {
    let mut stages = [None, None, None, None];
    for entry in entries {
        if entry.path == path {
            stages[entry.stage as usize] = Some(entry.oid.clone());
        }
    }
    stages
}

fn conflict_paths(repo: &Path, entries: &[StageEntry], path: &str, range: Option<&ConflictRange>) -> (Option<String>, Option<String>, Option<String>) {
    let mut paths = [None, None, None];
    for entry in entries {
        if entry.path == path {
            paths[entry.stage as usize - 1] = Some(entry.path.clone());
        }
    }
    // Git's unmerged index keeps the destination path for many rename
    // conflicts and omits the source name. Recover each side from the
    // in-progress operation's NUL-safe rename summaries.
    if let Some((previous, current)) = range.and_then(|r| rename_pair(repo, &format!("{}..{}", r.base, r.src), path)) {
        if current == path {
            paths[0] = Some(previous.clone());
            if paths[1].is_none() {
                paths[1] = Some(previous);
            }
            if paths[2].is_none() {
                paths[2] = Some(current);
            }
        }
    }
    if let Some((previous, current)) = range.and_then(|r| rename_pair(repo, &format!("{}..HEAD", r.base), path)) {
        if current == path {
            if paths[0].is_none() {
                paths[0] = Some(previous.clone());
            }
            if paths[1].is_none() {
                paths[1] = Some(current);
            }
            if paths[2].is_none() {
                paths[2] = Some(previous);
            }
        }
    }
    (paths[0].clone(), paths[1].clone(), paths[2].clone())
}

fn rename_pair(repo: &Path, range: &str, path: &str) -> Option<(String, String)> {
    for rename_flag in ["-M", "-M0"] {
        let Ok(output) = run(repo, &["diff", "--name-status", "-z", rename_flag, "--no-ext-diff", range]) else {
            continue;
        };
        let files = parse_merge_name_status(&output.stdout);
        if let Some(rename) = files.iter().find(|file| {
            file.previous_path.as_deref() == Some(path) || file.path == path
        }) {
            if let Some(previous) = &rename.previous_path {
                return Some((previous.clone(), rename.path.clone()));
            }
        }
        if !files.iter().any(|file| file.status == "A" || file.status == "D") { break; }
        let additions: Vec<_> = files.iter().filter(|file| file.status == "A" && file.path == path).collect();
        let deletions: Vec<_> = files.iter().filter(|file| file.status == "D").collect();
        if additions.len() == 1 && deletions.len() == 1 {
            return Some((deletions[0].path.clone(), additions[0].path.clone()));
        }
    }
    None
}

fn parse_merge_name_status(stdout: &[u8]) -> Vec<MergeNameStatus> {
    let mut records = stdout.split(|byte| *byte == 0).filter(|record| !record.is_empty());
    let mut files = Vec::new();
    while let Some(status) = records.next() {
        let Some(first) = records.next() else { break };
        let Some(kind) = status.first().copied() else { continue };
        let (path, previous_path) = if matches!(kind, b'R' | b'C') {
            let Some(path) = records.next() else { break };
            (path, (kind == b'R').then(|| String::from_utf8_lossy(first).into_owned()))
        } else {
            (first, None)
        };
        if path.is_empty() {
            continue;
        }
        files.push(MergeNameStatus {
            status: String::from_utf8_lossy(&status[..1]).into_owned(),
            path: String::from_utf8_lossy(path).into_owned(),
            previous_path,
        });
    }
    files
}

struct MergeNameStatus {
    status: String,
    path: String,
    previous_path: Option<String>,
}

fn side_state(base: Option<&str>, side: Option<&str>) -> &'static str {
    match (base, side) {
        (None, Some(_)) => "added",
        (_, None) => "deleted",
        (Some(base), Some(side)) if base == side => "unchanged",
        (Some(_), Some(_)) => "modified",
    }
}

fn ours_label(repo: &Path) -> String {
    if matches!(in_progress(repo).ok().flatten(), Some(InProgress::Rebase)) {
        if let Some(name) = rebase_onto_label(repo) {
            return name;
        }
    }
    head_label(repo)
}

/// Label for the incoming side plus the revision its commit details come from.
fn theirs_party(repo: &Path, path: &str, theirs: Option<&str>) -> (String, Option<String>) {
    match in_progress(repo).ok().flatten() {
        Some(InProgress::Merge) => (
            named_ref(repo, "MERGE_HEAD")
                .or_else(|| merge_message_name(repo))
                .or_else(|| subject_of(repo, "MERGE_HEAD"))
                .unwrap_or_else(|| "theirs".into()),
            Some("MERGE_HEAD".into()),
        ),
        Some(InProgress::Rebase) => (
            rebase_head_label(repo)
                .or_else(|| subject_of(repo, "REBASE_HEAD"))
                .unwrap_or_else(|| "theirs".into()),
            Some("REBASE_HEAD".into()),
        ),
        Some(InProgress::CherryPick) => (
            subject_of(repo, "CHERRY_PICK_HEAD").unwrap_or_else(|| "cherry-pick".into()),
            Some("CHERRY_PICK_HEAD".into()),
        ),
        Some(InProgress::Revert) => (
            subject_of(repo, "REVERT_HEAD").unwrap_or_else(|| "revert".into()),
            Some("REVERT_HEAD".into()),
        ),
        Some(InProgress::Am) => ("patch".into(), None),
        None => match theirs.and_then(|oid| stash_party(repo, path, oid)) {
            Some((label, rev)) => (label, Some(rev)),
            None => ("theirs".into(), None),
        },
    }
}

fn head_label(repo: &Path) -> String {
    match git_text(repo, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        Some(name) if name != "HEAD" => name,
        _ => "HEAD".into(),
    }
}

fn named_ref(repo: &Path, rev: &str) -> Option<String> {
    let text = git_text(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname:short)",
            "--points-at",
            rev,
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    let names: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    names
        .iter()
        .copied()
        .find(|name| !name.contains('/'))
        .or_else(|| names.first().copied())
        .map(str::to_string)
}

fn subject_of(repo: &Path, rev: &str) -> Option<String> {
    let text = git_text(repo, &["log", "-1", "--format=%s", rev])?;
    let line = text.lines().next()?.trim();
    if line.is_empty() {
        None
    } else {
        Some(line.to_string())
    }
}

fn merge_message_name(repo: &Path) -> Option<String> {
    let text = git_file(repo, "MERGE_MSG")?;
    let line = text.lines().next()?.trim();
    let start = line.find('\'')?;
    let rest = &line[start + 1..];
    let end = rest.find('\'')?;
    let name = rest[..end].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn rebase_head_label(repo: &Path) -> Option<String> {
    for name in ["rebase-merge/head-name", "rebase-apply/head-name"] {
        if let Some(text) = git_file(repo, name) {
            return Some(short_ref(&text));
        }
    }
    None
}

fn rebase_onto_label(repo: &Path) -> Option<String> {
    for name in ["rebase-merge/onto", "rebase-apply/onto"] {
        if let Some(sha) = git_file(repo, name) {
            if let Some(label) = named_ref(repo, sha.trim()) {
                return Some(label);
            }
        }
    }
    None
}

fn short_ref(name: &str) -> String {
    name.trim()
        .trim_start_matches("refs/heads/")
        .trim_start_matches("refs/remotes/")
        .to_string()
}

/// `stash/patch` is the stash commit's work tree. `stash/index` is its index parent.
/// The returned revision is the stash entry itself, which is what the stash list shows.
fn stash_party(repo: &Path, path: &str, oid: &str) -> Option<(String, String)> {
    let list = git_text(repo, &["stash", "list", "--format=%H"])?;
    // A stash conflict is rare; checking the first few entries is enough and avoids
    // dozens of `rev-parse` processes when a repository keeps a long stash list.
    for hash in list
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(10)
    {
        let spec = format!("{hash}:{path}");
        if git_text(repo, &["rev-parse", "--verify", "--quiet", &spec]).as_deref() == Some(oid) {
            return Some(("stash/patch".into(), hash.to_string()));
        }
        let index = format!("{hash}^2:{path}");
        if git_text(repo, &["rev-parse", "--verify", "--quiet", &index]).as_deref() == Some(oid) {
            return Some(("stash/index".into(), hash.to_string()));
        }
    }
    None
}

fn git_text(repo: &Path, args: &[&str]) -> Option<String> {
    let output = run(repo, args).ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn git_file(repo: &Path, name: &str) -> Option<String> {
    // These merge/rebase files belong to this worktree, including linked worktrees.
    let path = crate::model::absolute_git_dir(repo).ok()?.join(name);
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

pub(crate) fn file_has_nul(repo: &Path, path: &str) -> bool {
    let mut file = match File::open(repo.join(path)) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut buf = [0u8; 8192];
    let read = file.read(&mut buf).unwrap_or(0);
    buf[..read].contains(&0)
}

fn blob_has_nul_with_size(repo: &Path, oid: &str, size: Option<u64>) -> bool {
    if matches!(size, Some(size) if size > MAX_BLOB_READ_BYTES) {
        return true;
    }
    run_capped(repo, &["cat-file", "blob", oid], 8192)
        .map(|(output, _)| output.stdout.contains(&0))
        .unwrap_or(false)
}

pub fn resolve_conflict(repo: &Path, path: &str, side: &str, text: &str) -> Result<(), Error> {
    let path = check_path(path)?;
    if side == "text" {
        if text.contains('\0') {
            return Err(Error::Git("conflict text contains a null".into()));
        }
        let full = repo.join(path);
        std::fs::write(&full, text).map_err(|source| Error::Read {
            path: path.to_string(),
            source,
        })?;
        return run(repo, &["--literal-pathspecs", "add", "--", path]).map(|_| ());
    }
    if side == "ours" || side == "theirs" {
        return resolve_conflicts(repo, &[path.to_string()], side);
    }
    match side {
        "both" => {
            let theirs = show_stage(repo, path, 3)?;
            let ours = show_stage(repo, path, 2)?;
            let mut body = theirs;
            if !body.is_empty() && !body.ends_with('\n') {
                body.push('\n');
            }
            body.push_str(&ours);
            if !body.is_empty() && !body.ends_with('\n') {
                body.push('\n');
            }
            let full = repo.join(path);
            std::fs::write(&full, body).map_err(|source| Error::Read {
                path: path.to_string(),
                source,
            })?;
            run(repo, &["--literal-pathspecs", "add", "--", path]).map(|_| ())
        }
        "mark" => run(repo, &["--literal-pathspecs", "add", "--", path]).map(|_| ()),
        other => Err(Error::Git(format!("unknown conflict side {other}"))),
    }
}

/// Keep `ours` or `theirs` for many unmerged paths with one index write.
///
/// A side that deleted the file has no stage entry, so those paths are removed
/// instead of checked out. Taking that side through `checkout` would fail.
pub fn resolve_conflicts(repo: &Path, paths: &[String], side: &str) -> Result<(), Error> {
    if paths.is_empty() {
        return Ok(());
    }
    let (flag, stage) = match side {
        "ours" => ("--ours", 2),
        "theirs" => ("--theirs", 3),
        other => return Err(Error::Git(format!("unknown conflict side {other}"))),
    };
    let stages = unmerged_stages(repo)?;
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for path in paths {
        check_path(path)?;
        if stages.get(path).map_or(true, |entry| entry[stage]) {
            kept.push(path.clone());
        } else {
            removed.push(path.clone());
        }
    }
    if !kept.is_empty() {
        run_paths(repo, &["checkout", flag], &kept)?;
        run_paths(repo, &["add"], &kept)?;
    }
    if !removed.is_empty() {
        run_paths(repo, &["rm", "-q", "-f"], &removed)?;
    }
    Ok(())
}

/// Index stages present for each unmerged path, indexed by stage number.
fn unmerged_stages(repo: &Path) -> Result<std::collections::BTreeMap<String, [bool; 4]>, Error> {
    let output = run(repo, &["ls-files", "-u", "-z"])?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut stages: std::collections::BTreeMap<String, [bool; 4]> =
        std::collections::BTreeMap::new();
    for entry in text.split('\0') {
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        if path.is_empty() {
            continue;
        }
        let Some(stage) = meta
            .split_whitespace()
            .nth(2)
            .and_then(|value| value.parse::<usize>().ok())
        else {
            continue;
        };
        if stage < 4 {
            stages.entry(path.to_string()).or_insert([false; 4])[stage] = true;
        }
    }
    Ok(stages)
}

fn too_large_for_lines(path: &str) -> Error {
    Error::Git(format!(
        "{path} is too large for line editing; edit the whole file instead"
    ))
}

fn index_blob(repo: &Path, path: &str) -> Result<Vec<u8>, Error> {
    let spec = format!(":{path}");
    if matches!(spec_size(repo, &spec), Some(size) if size > MAX_LINE_EDIT_BYTES as u64) {
        return Err(too_large_for_lines(path));
    }
    match run(repo, &["show", &spec]) {
        Ok(output) => Ok(output.stdout),
        Err(Error::Git(_)) if !in_index(repo, path)? => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn write_index(repo: &Path, path: &str, body: &[u8]) -> Result<(), Error> {
    let hashed = run_stdin(repo, &["hash-object", "-w", "--stdin"], body)?;
    let hash = String::from_utf8_lossy(&hashed.stdout).trim().to_string();
    if hash.len() < 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::Git("git hash-object returned no id".into()));
    }
    let mode = index_mode(repo, path);
    // The three-argument form keeps commas in a path out of the `mode,hash,path` split.
    run(
        repo,
        &["update-index", "--add", "--cacheinfo", &mode, &hash, path],
    )
    .map(|_| ())
}

fn index_mode(repo: &Path, path: &str) -> String {
    let Ok(output) = run(repo, &["--literal-pathspecs", "ls-files", "-s", "--", path]) else {
        return "100644".into();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace()
        .next()
        .filter(|mode| mode.len() == 6 && mode.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or("100644")
        .to_string()
}

/// Byte-level variant: non-UTF-8 file contents must reach `git apply` unchanged.
fn split_hunks_bytes(text: &[u8]) -> (&[u8], Vec<&[u8]>) {
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"@@") {
            starts.push(offset);
        }
        offset += line.len();
    }
    let Some(&first) = starts.first() else {
        return (text, Vec::new());
    };
    let mut hunks = Vec::with_capacity(starts.len());
    for (index, &start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(text.len());
        hunks.push(&text[start..end]);
    }
    (&text[..first], hunks)
}

/// Unified diff for one path. `staged` selects the index rather than the work tree.
pub fn file_diff(repo: &Path, path: &str, staged: bool) -> Result<FileDiff, Error> {
    file_diff_with(repo, path, staged, 3, false, false)
}

/// `context` is the number of unchanged lines around each hunk. A large value shows the whole file.
/// `load_large` reads past [`MAX_LARGE_FILE`]; callers set it only after the user asks.
pub fn file_diff_with(
    repo: &Path,
    path: &str,
    staged: bool,
    context: u32,
    ignore_space: bool,
    load_large: bool,
) -> Result<FileDiff, Error> {
    let path = check_path(path)?;
    if let Ok(meta) = std::fs::metadata(repo.join(path)) {
        if meta.is_file() && meta.len() > MAX_LARGE_FILE {
            let previewable = file_prefix(repo.join(path), 32).is_some_and(|bytes| {
                image_kind(&bytes).is_some()
                    || (bytes.len() >= 18 && bytes[2] == 2 && matches!(bytes[16], 24 | 32))
            });
            if previewable {
                let (old_bytes, new_bytes) = side_sizes(repo, path, staged);
                return Ok(FileDiff {
                    path: path.to_string(),
                    staged,
                    binary: true,
                    truncated: true,
                    loadable: false,
                    lines: Vec::new(),
                    hunks: 0,
                    old_bytes,
                    new_bytes,
                });
            }
            // Big text — Unity YAML assets and the like — usually carries a small
            // diff. Offer it on demand instead of reading the file with every select.
            let text = !file_has_nul(repo, path);
            if !text || !load_large {
                let (old_bytes, new_bytes) = side_sizes(repo, path, staged);
                return Ok(FileDiff {
                    path: path.to_string(),
                    staged,
                    binary: !text,
                    truncated: !text,
                    loadable: text,
                    lines: Vec::new(),
                    hunks: 0,
                    old_bytes,
                    new_bytes,
                });
            }
        }
    }
    let unified = format!("--unified={}", context.min(1_000_000));
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--no-ext-diff",
        "--no-color",
        "--submodule=short",
        unified.as_str(),
    ];
    if ignore_space {
        args.push("--ignore-all-space");
    }
    if staged {
        args.push("--cached");
    }
    args.push("--");
    args.push(path);
    // The displayed diff and the zero-context hunk count are independent; running them
    // together removes one process round-trip from every file open.
    let (output, capped, hunks) = std::thread::scope(|scope| {
        let hunks =
            scope.spawn(|| crate::cli::with_read(|| zero_hunks(repo, path, staged, ignore_space)));
        let (output, capped) = crate::cli::with_read(|| run_capped(repo, &args, MAX_DIFF_BYTES))?;
        let hunks = hunks.join().unwrap_or(Ok(0));
        Ok::<_, Error>((output, capped, hunks))
    })?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !staged && text.trim().is_empty() && !in_index(repo, path)? {
        return diff_untracked(repo, path, load_large);
    }
    let mut parsed = parse_diff(path, staged, &text);
    parsed.truncated |= capped;
    parsed.hunks = hunks.unwrap_or(0);
    if text.contains("git-lfs.github.com/spec") {
        parsed.lines.insert(
            0,
            DiffLine {
                kind: DiffLineKind::Meta,
                text: "Git LFS pointer".into(),
                stage_at: None,
                work_at: None,
            },
        );
    }
    if parsed.binary {
        if let Some(lines) = lfs_pointer_diff(repo, path, staged) {
            parsed.binary = false;
            parsed.lines = lines;
        }
    }
    if parsed.binary || parsed.loadable {
        let (old_bytes, new_bytes) = side_sizes(repo, path, staged);
        parsed.old_bytes = old_bytes;
        parsed.new_bytes = new_bytes;
    }
    Ok(parsed)
}

/// Net diff from `base` to the working tree for one path.
pub fn baseline_file(repo: &Path, base: &str, path: &str, context: u32) -> Result<FileDiff, Error> {
    baseline_file_with(repo, base, path, context, false)
}

pub fn baseline_file_with(
    repo: &Path,
    base: &str,
    path: &str,
    context: u32,
    ignore_space: bool,
) -> Result<FileDiff, Error> {
    let base = check_rev(base)?;
    let path = check_path(path)?;
    if !crate::model::commit_on_branch(repo, base)? {
        return Err(Error::Git("baseline is not on the current branch".into()));
    }
    let unified = format!("--unified={}", context.min(1_000_000));
    let (output, capped) = with_read(|| {
        let mut args = vec![
            "--literal-pathspecs",
            "diff",
            "--no-ext-diff",
            "--no-color",
            "--submodule=short",
            unified.as_str(),
        ];
        if ignore_space {
            args.push("--ignore-all-space");
        }
        args.extend([base, "--", path]);
        run_capped(repo, &args, MAX_DIFF_BYTES)
    })?;
    let text = String::from_utf8_lossy(&output.stdout);
    if text.trim().is_empty() && !in_index(repo, path)? && repo.join(path).is_file() {
        return diff_untracked(repo, path, false);
    }
    let mut parsed = parse_diff(path, false, &text);
    parsed.truncated |= capped;
    if parsed.binary {
        parsed.old_bytes = spec_size(repo, &format!("{base}:{path}"));
        parsed.new_bytes = std::fs::metadata(repo.join(path))
            .ok()
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len());
    }
    Ok(parsed)
}

/// Byte sizes of the two sides of a change. A side without a file is `None`.
fn side_sizes(repo: &Path, path: &str, staged: bool) -> (Option<u64>, Option<u64>) {
    let old_spec = if staged {
        format!("HEAD:{path}")
    } else {
        format!(":{path}")
    };
    let new_spec = format!(":{path}");
    let old = spec_size(repo, &old_spec);
    let new = if staged {
        spec_size(repo, &new_spec)
    } else {
        std::fs::metadata(repo.join(path))
            .ok()
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len())
    };
    (old, new)
}

pub(crate) fn spec_size(repo: &Path, spec: &str) -> Option<u64> {
    run(repo, &["cat-file", "-s", spec])
        .ok()
        .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse().ok())
}

fn lfs_pointer_diff(repo: &Path, path: &str, staged: bool) -> Option<Vec<DiffLine>> {
    let left_spec = if staged {
        format!("HEAD:{path}")
    } else {
        format!(":{path}")
    };
    let read_spec = |spec: &str| match spec_size(repo, spec) {
        Some(size) if size <= MAX_LFS_POINTER_BYTES => {
            run(repo, &["show", spec]).ok().map(|output| output.stdout)
        }
        _ => None,
    };
    let right_bytes = if staged {
        read_spec(&format!(":{path}"))
    } else {
        let full = repo.join(path);
        match std::fs::metadata(&full) {
            Ok(meta) if meta.len() <= MAX_LFS_POINTER_BYTES => std::fs::read(&full).ok(),
            _ => None,
        }
    };
    let left_bytes = read_spec(&left_spec).unwrap_or_default();
    let right_bytes = right_bytes.unwrap_or_default();
    let left = lfs_pointer(&left_bytes);
    let right = lfs_pointer(&right_bytes);
    if left.is_none() && right.is_none() {
        return None;
    }
    let mut lines = vec![DiffLine {
        kind: DiffLineKind::Meta,
        text: "Git LFS pointer".into(),
        stage_at: None,
        work_at: None,
    }];
    if left == right {
        for row in right.unwrap_or_default().lines() {
            lines.push(DiffLine {
                kind: DiffLineKind::Context,
                text: format!(" {row}"),
                stage_at: None,
                work_at: None,
            });
        }
        return Some(lines);
    }
    for row in left.unwrap_or_default().lines() {
        lines.push(DiffLine {
            kind: DiffLineKind::Delete,
            text: format!("-{row}"),
            stage_at: None,
            work_at: None,
        });
    }
    for row in right.unwrap_or_default().lines() {
        lines.push(DiffLine {
            kind: DiffLineKind::Add,
            text: format!("+{row}"),
            stage_at: None,
            work_at: None,
        });
    }
    Some(lines)
}

fn lfs_pointer(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    if text.starts_with("version https://git-lfs.github.com/spec") {
        Some(text.to_string())
    } else {
        None
    }
}

fn zero_hunks(repo: &Path, path: &str, staged: bool, ignore_space: bool) -> Result<u32, Error> {
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--no-ext-diff",
        "--no-color",
        "--unified=0",
    ];
    if ignore_space {
        args.push("--ignore-all-space");
    }
    if staged {
        args.push("--cached");
    }
    args.push("--");
    args.push(path);
    let (output, _) = run_capped(repo, &args, 1_000_000)?;
    Ok(count_hunk_markers(&output.stdout))
}

/// Count `@@` hunk headers without rewriting non-UTF-8 bytes in the diff.
fn count_hunk_markers(bytes: &[u8]) -> u32 {
    let mut count = 0u32;
    let mut at_line = true;
    let mut index = 0;
    while index < bytes.len() {
        if at_line && bytes[index..].starts_with(b"@@") {
            count += 1;
        }
        at_line = bytes[index] == b'\n';
        index += 1;
    }
    count
}

/// Diff from `base` to `HEAD` using the three-dot form.
pub fn range_diff(repo: &Path, base: &str) -> Result<String, Error> {
    let base = base.trim();
    if base.is_empty() || base.starts_with('-') || base.contains(['\n', '\r', '\0', ' ']) {
        return Err(Error::Rev(base.to_string()));
    }
    let spec = format!("{base}...HEAD");
    let (output, _) = run_capped(
        repo,
        &["diff", "--no-color", "--no-ext-diff", &spec],
        4_000_000,
    )?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Staged diff only. Commit suggestions must not describe unstaged work.
pub fn staged_diff(repo: &Path) -> Result<String, Error> {
    let (staged, _) = run_capped(
        repo,
        &["diff", "--cached", "--no-color", "--no-ext-diff"],
        1_000_000,
    )?;
    Ok(String::from_utf8_lossy(&staged.stdout).into_owned())
}

/// Staged and unstaged diffs, capped, for a commit-message suggestion.
pub fn workspace_diff(repo: &Path) -> Result<String, Error> {
    let (staged, _) = run_capped(
        repo,
        &["diff", "--cached", "--no-color", "--no-ext-diff"],
        200_000,
    )?;
    let (work, _) = run_capped(repo, &["diff", "--no-color", "--no-ext-diff"], 200_000)?;
    let mut text = String::new();
    if !staged.stdout.is_empty() {
        text.push_str("STAGED\n");
        text.push_str(&String::from_utf8_lossy(&staged.stdout));
    }
    if !work.stdout.is_empty() {
        text.push_str("UNSTAGED\n");
        text.push_str(&String::from_utf8_lossy(&work.stdout));
    }
    const LIMIT: usize = 12_000;
    if text.len() > LIMIT {
        let mut at = LIMIT;
        while at > 0 && !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
    Ok(text)
}

fn in_index(repo: &Path, path: &str) -> Result<bool, Error> {
    let output = run(repo, &["--literal-pathspecs", "ls-files", "--", path])?;
    Ok(!output.stdout.is_empty())
}

fn diff_untracked(repo: &Path, path: &str, load_large: bool) -> Result<FileDiff, Error> {
    let full = repo.join(path);
    let metadata = match std::fs::metadata(&full) {
        Ok(metadata) => metadata,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(FileDiff {
                path: path.to_string(),
                staged: false,
                binary: false,
                truncated: false,
                loadable: false,
                lines: Vec::new(),
                hunks: 0,
                old_bytes: None,
                new_bytes: None,
            });
        }
        Err(source) => {
            return Err(Error::Read {
                path: path.to_string(),
                source,
            });
        }
    };
    if !metadata.is_file() {
        return Ok(FileDiff {
            path: path.to_string(),
            staged: false,
            binary: true,
            truncated: false,
            loadable: false,
            lines: Vec::new(),
            hunks: 0,
            old_bytes: None,
            new_bytes: None,
        });
    }
    if metadata.len() > MAX_UNTRACKED_BYTES {
        let previewable = file_prefix(full.clone(), 32).is_some_and(|bytes| {
            image_kind(&bytes).is_some()
                || (bytes.len() >= 18 && bytes[2] == 2 && matches!(bytes[16], 24 | 32))
        });
        let text = !previewable && !file_has_nul(repo, path);
        return Ok(FileDiff {
            path: path.to_string(),
            staged: false,
            binary: !text,
            truncated: true,
            loadable: false,
            lines: if text {
                vec![DiffLine {
                    kind: DiffLineKind::Meta,
                    text: "large file skipped".into(),
                    stage_at: None,
                    work_at: None,
                }]
            } else {
                Vec::new()
            },
            hunks: 0,
            old_bytes: None,
            new_bytes: Some(metadata.len()),
        });
    }
    if metadata.len() > MAX_LARGE_FILE && !load_large {
        let text = !file_has_nul(repo, path);
        return Ok(FileDiff {
            path: path.to_string(),
            staged: false,
            binary: !text,
            truncated: false,
            loadable: text,
            lines: Vec::new(),
            hunks: 0,
            old_bytes: None,
            new_bytes: Some(metadata.len()),
        });
    }
    let bytes = std::fs::read(&full).map_err(|source| Error::Read {
        path: path.to_string(),
        source,
    })?;
    if bytes.contains(&0) {
        return Ok(FileDiff {
            path: path.to_string(),
            staged: false,
            binary: true,
            truncated: false,
            loadable: false,
            lines: Vec::new(),
            hunks: 0,
            old_bytes: None,
            new_bytes: Some(bytes.len() as u64),
        });
    }
    let text = String::from_utf8_lossy(&bytes);
    let trimmed = text.strip_suffix('\n').unwrap_or(&text);
    let mut body: Vec<DiffLine> = Vec::new();
    let mut truncated = false;
    for (index, line) in trimmed.split('\n').enumerate() {
        if index == MAX_DIFF_LINES {
            truncated = true;
            break;
        }
        body.push(DiffLine {
            kind: DiffLineKind::Add,
            text: format!("+{}", line.trim_end_matches('\r')),
            stage_at: Some(index as u32),
            work_at: Some(index as u32),
        });
    }
    let mut lines = vec![DiffLine {
        kind: DiffLineKind::Hunk,
        text: format!("@@ -0,0 +1,{} @@", body.len()),
        stage_at: None,
        work_at: None,
    }];
    lines.append(&mut body);
    Ok(FileDiff {
        path: path.to_string(),
        staged: false,
        binary: false,
        truncated,
        loadable: false,
        lines,
        hunks: 1,
        old_bytes: None,
        new_bytes: Some(bytes.len() as u64),
    })
}

pub(crate) fn parse_diff(path: &str, staged: bool, text: &str) -> FileDiff {
    let mut lines = Vec::new();
    let mut binary = false;
    let mut truncated = false;
    let mut in_hunk = false;
    let mut old_i = 0u32;
    let mut new_i = 0u32;
    let mut insert_at = 0u32;
    for raw in text.lines() {
        if raw.starts_with("Binary files ") || raw.starts_with("GIT binary patch") {
            binary = true;
            break;
        }
        if raw.starts_with("diff --git ") {
            in_hunk = false;
            continue;
        }
        if raw.starts_with("index ") {
            continue;
        }
        if lines.len() == MAX_DIFF_LINES {
            truncated = true;
            break;
        }
        if raw.starts_with("@@") {
            if let Some((old_start, old_count, new_start, new_count)) = hunk_header(raw) {
                in_hunk = true;
                old_i = old_start.saturating_sub(1);
                new_i = if new_count == 0 { new_start } else { new_start.saturating_sub(1) };
                insert_at = if old_count == 0 { old_start } else { old_i };
            }
            lines.push(DiffLine {
                kind: DiffLineKind::Hunk,
                text: raw.to_string(),
                stage_at: None,
                work_at: None,
            });
            continue;
        }
        // The pane already names the file, so its ---/+++ header adds nothing.
        if !in_hunk && (raw.starts_with("--- ") || raw.starts_with("+++ ")) {
            continue;
        }
        let kind = if !in_hunk {
            DiffLineKind::Meta
        } else if raw.starts_with('+') {
            // Inside a hunk a leading --- / +++ is content, not another file header.
            DiffLineKind::Add
        } else if raw.starts_with('-') {
            DiffLineKind::Delete
        } else if raw.starts_with(' ') {
            DiffLineKind::Context
        } else {
            DiffLineKind::Meta
        };
        let mut stage_at = None;
        let mut work_at = None;
        if in_hunk {
            match kind {
                DiffLineKind::Context => {
                    insert_at = old_i + 1;
                    old_i += 1;
                    new_i += 1;
                }
                DiffLineKind::Delete => {
                    stage_at = Some(if staged { new_i } else { old_i });
                    work_at = Some(new_i);
                    old_i += 1;
                }
                DiffLineKind::Add => {
                    stage_at = Some(if staged { new_i } else { insert_at });
                    work_at = Some(new_i);
                    new_i += 1;
                }
                _ => {}
            }
        }
        lines.push(DiffLine {
            kind,
            text: raw.to_string(),
            stage_at,
            work_at,
        });
    }
    FileDiff {
        path: path.to_string(),
        staged,
        binary,
        truncated,
        loadable: false,
        lines,
        hunks: 0,
        old_bytes: None,
        new_bytes: None,
    }
}

fn hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let new = rest.split_once(' ')?.0;
    let (old_start, old_count) = split_count(old)?;
    let (new_start, new_count) = split_count(new)?;
    Some((old_start, old_count, new_start, new_count))
}

fn split_count(text: &str) -> Option<(u32, u32)> {
    if let Some((count, size)) = text.split_once(',') {
        Some((count.parse().ok()?, size.parse().ok()?))
    } else {
        Some((text.parse().ok()?, 1))
    }
}

/// Image bytes from the work tree, when the path is a png, jpeg, gif, webp, or bmp.
pub fn file_preview(repo: &Path, path: &str) -> Result<Option<FilePreview>, Error> {
    let path = check_path(path)?;
    let full = repo.join(path);
    let metadata = match std::fs::metadata(&full) {
        Ok(metadata) => metadata,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(Error::Read {
                path: path.to_string(),
                source,
            })
        }
    };
    if !metadata.is_file() || metadata.len() > MAX_PREVIEW_BYTES {
        return Ok(None);
    }
    let bytes = match std::fs::read(&full) {
        Ok(bytes) => bytes,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(Error::Read {
                path: path.to_string(),
                source,
            })
        }
    };
    Ok(preview_from_bytes(path, &bytes))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreview {
    pub mime: String,
    pub data_url: String,
    pub animated: bool,
}

/// Image stored at `rev:path`, using the same formats as [`file_preview`].
pub fn blob_preview(repo: &Path, rev: &str, path: &str) -> Result<Option<FilePreview>, Error> {
    if blob_size(repo, rev, path)? > MAX_PREVIEW_BYTES {
        return Ok(None);
    }
    let bytes = blob_bytes(repo, rev, path)?;
    Ok(preview_from_bytes(path, &bytes))
}

/// Image stored in the index, without reading the work tree or requiring HEAD.
pub fn index_preview(repo: &Path, path: &str) -> Result<Option<FilePreview>, Error> {
    let path = check_path(path)?;
    let spec = format!(":{path}");
    let Some(size) = spec_size(repo, &spec) else {
        return Ok(None);
    };
    if size > MAX_PREVIEW_BYTES {
        return Ok(None);
    }
    let bytes = run(repo, &["cat-file", "-p", &spec])?.stdout;
    Ok(preview_from_bytes(path, &bytes))
}

/// Text or image at `rev:path`. Text is capped so a huge blob does not fill the window.
pub fn blob_view(repo: &Path, rev: &str, path: &str) -> Result<BlobView, Error> {
    let size = blob_size(repo, rev, path)?;
    if size > MAX_BLOB_READ_BYTES {
        return Ok(BlobView {
            binary: false,
            text: String::new(),
            preview: None,
            truncated: true,
        });
    }
    let bytes = blob_bytes(repo, rev, path)?;
    if let Some(preview) = preview_from_bytes(path, &bytes) {
        return Ok(BlobView {
            binary: true,
            text: String::new(),
            preview: Some(preview),
            truncated: false,
        });
    }
    if bytes.iter().take(800).any(|byte| *byte == 0) {
        return Ok(BlobView {
            binary: true,
            text: String::new(),
            preview: None,
            truncated: false,
        });
    }
    let end = bytes.len().min(MAX_BLOB_TEXT_BYTES);
    Ok(BlobView {
        binary: false,
        text: String::from_utf8_lossy(&bytes[..end]).into_owned(),
        preview: None,
        truncated: bytes.len() > end,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobView {
    pub binary: bool,
    pub text: String,
    pub preview: Option<FilePreview>,
    pub truncated: bool,
}

fn blob_size(repo: &Path, rev: &str, path: &str) -> Result<u64, Error> {
    let rev = crate::cli::check_rev(rev)?;
    let path = check_path(path)?;
    let spec = format!("{rev}:{path}");
    let output = crate::cli::run(repo, &["cat-file", "-s", &spec])?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap_or(0))
}

fn blob_bytes(repo: &Path, rev: &str, path: &str) -> Result<Vec<u8>, Error> {
    let rev = crate::cli::check_rev(rev)?;
    let path = check_path(path)?;
    let spec = format!("{rev}:{path}");
    let output = crate::cli::run(repo, &["cat-file", "-p", &spec])?;
    Ok(output.stdout)
}

/// Bytes of `rev:path`, for saving a historical copy.
pub fn revision_bytes(repo: &Path, rev: &str, path: &str) -> Result<Vec<u8>, Error> {
    blob_bytes(repo, rev, path)
}

fn preview_from_bytes(path: &str, bytes: &[u8]) -> Option<FilePreview> {
    if bytes.len() > 8_000_000 {
        return None;
    }
    if let Some(bmp) = Path::new(path).extension().and_then(|ext| ext.to_str())
        .filter(|ext| ext.eq_ignore_ascii_case("tga")).and_then(|_| tga_to_bmp(bytes)) {
        return Some(FilePreview {
            mime: "image/bmp".into(),
            data_url: format!("data:image/bmp;base64,{}", base64_encode(&bmp)),
            animated: false,
        });
    }
    let (mime, animated) = image_kind(bytes)?;
    Some(FilePreview {
        mime: mime.into(),
        data_url: format!("data:{mime};base64,{}", base64_encode(bytes)),
        animated,
    })
}

/// Write the two sides of a file into temporary files and expand `{left}` `{right}` `{file}`.
pub fn launch_diff_tool(
    repo: &Path,
    template: &str,
    file: &str,
    staged: bool,
) -> Result<(), Error> {
    let path = check_path(file)?;
    let left_spec = if staged {
        format!("HEAD:{path}")
    } else {
        format!(":{path}")
    };
    let left_bytes = crate::cli::run(repo, &["cat-file", "-p", &left_spec])
        .map(|output| output.stdout)
        .unwrap_or_default();
    let right_bytes = if staged {
        crate::cli::run(repo, &["cat-file", "-p", &format!(":{path}")])
            .map(|output| output.stdout)
            .unwrap_or_default()
    } else {
        std::fs::read(repo.join(path)).unwrap_or_default()
    };
    let dir = tool_scratch();
    let left = write_copy(&dir, "left", path, &left_bytes)?;
    let right = write_copy(&dir, "right", path, &right_bytes)?;
    let absolute = repo.join(path).display().to_string();
    launch_template(
        repo,
        template,
        path,
        &[
            ("{left}", &left),
            ("{right}", &right),
            ("{file}", &absolute),
        ],
        None,
    )
}

/// Diff two revisions of one path. A missing side is an empty file.
pub fn launch_diff_pair(
    repo: &Path,
    template: &str,
    file: &str,
    left_rev: &str,
    right_rev: &str,
) -> Result<(), Error> {
    let path = check_path(file)?;
    let left_bytes = blob_bytes(repo, left_rev, path).unwrap_or_default();
    let right_bytes = blob_bytes(repo, right_rev, path).unwrap_or_default();
    let dir = tool_scratch();
    let left = write_copy(&dir, "left", path, &left_bytes)?;
    let right = write_copy(&dir, "right", path, &right_bytes)?;
    let absolute = repo.join(path).display().to_string();
    launch_template(
        repo,
        template,
        path,
        &[
            ("{left}", &left),
            ("{right}", &right),
            ("{file}", &absolute),
        ],
        None,
    )
}

/// Write ours, theirs, and the base, then expand `{ours}` `{theirs}` `{base}` `{working}` `{file}`.
///
/// `{working}` and `{file}` are the work-tree file, so the tool saves the merge back into the repository.
pub fn launch_merge_tool(repo: &Path, template: &str, file: &str) -> Result<(), Error> {
    let path = check_path(file)?;
    let dir = tool_scratch();
    let ours = write_copy(&dir, "ours", path, &stage_bytes(repo, path, 2))?;
    let theirs = write_copy(&dir, "theirs", path, &stage_bytes(repo, path, 3))?;
    let base = write_copy(&dir, "base", path, &stage_bytes(repo, path, 1))?;
    let working = repo.join(path).display().to_string();
    launch_template(
        repo,
        template,
        path,
        &[
            ("{ours}", &ours),
            ("{theirs}", &theirs),
            ("{base}", &base),
            ("{working}", &working),
            ("{file}", &working),
        ],
        None,
    )
}

/// How a text editor opens a file: in the project window or a separate one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditorWindow {
    /// Focus the window that already has the project open, or open the project.
    Project,
    /// A fresh window with a temporary profile, independent of Agent sessions.
    Separate,
}

/// Open a work-tree file in an editor, expanding `{file}` to the full path
/// and `{line}` to the line to reveal. Line 0 means the top of the file.
pub fn launch_editor(
    repo: &Path,
    template: &str,
    file: &str,
    line: u32,
    window: EditorWindow,
) -> Result<(), Error> {
    let path = check_path(file)?;
    let absolute = repo.join(path).display().to_string();
    let line = line.max(1).to_string();
    launch_template(
        repo,
        template,
        path,
        &[("{file}", &absolute), ("{line}", &line)],
        Some(window),
    )
}

pub fn launch_folder_editor(repo: &Path, template: &str) -> Result<(), Error> {
    let absolute = repo.display().to_string();
    launch_template(repo, template, ".", &[("{file}", &absolute), ("{line}", "1")], None)
}

fn stage_bytes(repo: &Path, path: &str, stage: u8) -> Vec<u8> {
    match run(repo, &["show", &format!(":{stage}:{path}")]) {
        Ok(output) => output.stdout,
        Err(_) => Vec::new(),
    }
}

fn tool_scratch() -> PathBuf {
    let tick = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join("awegit-tool");
    prune_tool_scratch(&root);
    root.join(format!("{tick}-{}", std::process::id()))
}

/// External diff/merge tools keep their copies until the app exits; drop day-old ones.
fn prune_tool_scratch(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let Some(cutoff) =
        std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(24 * 60 * 60))
    else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() && meta.modified().map(|at| at < cutoff).unwrap_or(false) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn write_copy(dir: &Path, role: &str, rel: &str, bytes: &[u8]) -> Result<String, Error> {
    let folder = dir.join(role);
    std::fs::create_dir_all(&folder).map_err(|source| Error::Read {
        path: folder.display().to_string(),
        source,
    })?;
    let dest = folder.join(leaf_name(rel));
    std::fs::write(&dest, bytes).map_err(|source| Error::Read {
        path: dest.display().to_string(),
        source,
    })?;
    Ok(dest.display().to_string())
}

fn leaf_name(rel: &str) -> String {
    let leaf = Path::new(rel)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let cleaned: String = leaf
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

fn launch_template(
    cwd: &Path,
    template: &str,
    file: &str,
    vars: &[(&str, &str)],
    editor_window: Option<EditorWindow>,
) -> Result<(), Error> {
    let raw = template.trim();
    if raw.is_empty() {
        return Err(tool_failure("empty", "", raw, "", file, None));
    }
    let raw_program = split_command(raw).into_iter().next().unwrap_or_default();
    let command = expand_template(raw, vars);
    let args = split_command(&command);
    let Some((program, rest)) = args.split_first() else {
        return Err(tool_failure("empty", "", raw, &command, file, None));
    };
    if raw_program.contains('{') {
        return Err(tool_failure(
            "no-program",
            program,
            raw,
            &command,
            file,
            None,
        ));
    }
    let cursor_args;
    let program = match editor_window {
        Some(_) => preferred_editor_program(program),
        None => program.clone(),
    };
    let rest = match editor_window {
        Some(window) if is_cursor_editor(&program) => {
            cursor_args = match window {
                EditorWindow::Project => cursor_project_arguments(cwd, rest),
                EditorWindow::Separate => cursor_separate_arguments(rest),
            };
            cursor_args.as_slice()
        }
        _ => rest,
    };
    match classify_program(&program) {
        ToolLaunch::Missing => Err(tool_failure("missing", &program, raw, &command, file, None)),
        ToolLaunch::Directory => Err(tool_failure(
            "directory",
            &program,
            raw,
            &command,
            file,
            None,
        )),
        ToolLaunch::NotProgram => Err(tool_failure(
            "not-program",
            &program,
            raw,
            &command,
            file,
            None,
        )),
        ToolLaunch::Direct | ToolLaunch::Batch => spawn_tool(&program, rest, cwd)
            .map(|_| ())
            .map_err(|source| tool_failure("spawn", &program, raw, &command, file, Some(&source))),
    }
}

fn is_cursor_editor(program: &str) -> bool {
    Path::new(program).file_name().and_then(|name| name.to_str()).is_some_and(|name| {
        ["cursor", "cursor.exe", "cursor.cmd"].iter().any(|cursor| name.eq_ignore_ascii_case(cursor))
    })
}

/// Cursor's CLI shim starts Node before the app; the app executable beside it opens faster.
fn preferred_editor_program(program: &str) -> String {
    let shim = Path::new(program);
    let is_shim = shim.file_name().and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("cursor.cmd"));
    if !is_shim {
        return program.to_string();
    }
    let Some(mut install) = shim.parent() else {
        return program.to_string();
    };
    for part in ["bin", "app", "resources"] {
        let matched = install.file_name().and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(part));
        if !matched {
            return program.to_string();
        }
        let Some(parent) = install.parent() else {
            return program.to_string();
        };
        install = parent;
    }
    let exe = install.join("Cursor.exe");
    if exe.is_file() {
        exe.display().to_string()
    } else {
        program.to_string()
    }
}

fn cursor_project_arguments(folder: &Path, args: &[String]) -> Vec<String> {
    // Passing the project folder lets Cursor focus the window already open on it
    // instead of opening the file on its own; a forced window would skip that match.
    let mut rooted = vec![folder.display().to_string()];
    rooted.extend(
        args.iter()
            .filter(|arg| {
                let flag = arg.split_once('=').map_or(arg.as_str(), |(flag, _)| flag);
                !matches!(flag, "-r" | "--reuse-window" | "-n" | "--new-window")
            })
            .cloned(),
    );
    rooted
}

fn cursor_separate_arguments(args: &[String]) -> Vec<String> {
    // Open a separate IDE window so its editor state is independent of Agent sessions.
    let mut isolated = vec!["--classic".to_string(), "--new-window".to_string()];
    if !args.iter().any(|arg| arg == "--profile" || arg.starts_with("--profile=") || arg == "--profile-temp") {
        isolated.push("--profile-temp".into());
    }
    isolated.extend(args.iter().filter(|arg| {
        let flag = arg.split_once('=').map_or(arg.as_str(), |(flag, _)| flag);
        !matches!(flag, "-r" | "--reuse-window" | "-n" | "--new-window" | "--classic" | "--no-classic" | "--glass" | "--no-glass")
    }).cloned());
    isolated
}

enum ToolLaunch {
    Direct,
    Batch,
    Missing,
    Directory,
    NotProgram,
}

fn classify_program(program: &str) -> ToolLaunch {
    let path = Path::new(program);
    if is_batch(program) {
        return if path.is_file() {
            ToolLaunch::Batch
        } else {
            ToolLaunch::Missing
        };
    }
    if path.is_dir() {
        return ToolLaunch::Directory;
    }
    if path.is_file() {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "exe" || ext == "com" || looks_like_pe(path) {
            return ToolLaunch::Direct;
        }
        return ToolLaunch::NotProgram;
    }
    let rooted = program.contains(':') || program.contains('\\') || program.contains('/');
    if rooted {
        ToolLaunch::Missing
    } else {
        ToolLaunch::Direct
    }
}

fn looks_like_pe(path: &Path) -> bool {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut magic = [0u8; 2];
    Read::read_exact(&mut file, &mut magic).is_ok() && magic == *b"MZ"
}

fn is_batch(program: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let lower = program.to_ascii_lowercase();
    lower.ends_with(".cmd") || lower.ends_with(".bat")
}

fn spawn_tool(program: &str, args: &[String], cwd: &Path) -> std::io::Result<std::process::Child> {
    if is_batch(program) {
        // cmd.exe reads its own command line, so an ampersand in a repository path
        // becomes a second command even when Rust quotes the argument.
        if !batch_argument_safe(program) || args.iter().any(|arg| !batch_argument_safe(arg)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a batch tool path or argument contains a cmd.exe metacharacter",
            ));
        }
        // CreateProcess cannot run a batch file (os error 193). cmd.exe can.
        // Arguments stay separate so Rust quotes paths that contain spaces.
        let mut command = std::process::Command::new("cmd.exe");
        command
            .current_dir(cwd)
            .arg("/d")
            .arg("/c")
            .arg(program)
            .args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        crate::cli::add_git_fallback(&mut command);
        return command.spawn();
    }
    let mut command = std::process::Command::new(program);
    crate::cli::add_git_fallback(&mut command);
    command.args(args).current_dir(cwd).spawn()
}

fn batch_argument_safe(value: &str) -> bool {
    !value.chars().any(|ch| {
        matches!(
            ch,
            '"' | '%' | '&' | '|' | '<' | '>' | '^' | '(' | ')' | '\r' | '\n'
        )
    })
}

fn expand_template(template: &str, vars: &[(&str, &str)]) -> String {
    let mut text = template.to_string();
    for (key, value) in vars {
        text = replace_var(&text, key, value);
    }
    text
}

fn replace_var(text: &str, key: &str, value: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(index) = rest.find(key) {
        let quoted = index > 0 && matches!(rest.as_bytes()[index - 1], b'"' | b'\'');
        out.push_str(&rest[..index]);
        if !quoted && value.chars().any(|ch| ch.is_whitespace()) {
            out.push('"');
            out.push_str(value);
            out.push('"');
        } else {
            out.push_str(value);
        }
        rest = &rest[index + key.len()..];
    }
    out.push_str(rest);
    out
}

fn tool_failure(
    kind: &str,
    program: &str,
    template: &str,
    command: &str,
    file: &str,
    os: Option<&std::io::Error>,
) -> Error {
    let mut lines = Vec::new();
    lines.push("Could not start the external tool.".to_string());
    lines.push(format!("file: {file}"));
    if let Some(os) = os {
        lines.push(format!("system: {os}"));
    }
    let bad_exe = kind == "not-program"
        || kind == "no-program"
        || os.and_then(|err| err.raw_os_error()) == Some(193);
    if bad_exe {
        lines.push("os error 193 (ERROR_BAD_EXE_FORMAT): \"%1 不是有效的 Win32 应用程序\". Windows leaves %1 blank; %1 is the program path below, and that file is not a Win32 application.".into());
    }
    match kind {
        "empty" => lines.push("The tool command is empty. Set the program path in Preferences.".into()),
        "no-program" => {
            lines.push("The command does not start with a program. The first item is a placeholder, so Windows is asked to execute a temporary copy of the conflicted file.".into());
            lines.push("Set the tool's .exe path in Preferences and keep the placeholders as arguments. Example: \"C:\\Path\\CodeBuddy.exe\" {ours} {theirs} {working} {file}".into());
        }
        "not-program" => lines.push("The program path exists, but it is a document or another non-executable. Point it at the real .exe. A .cmd or .bat file is started through cmd.exe.".into()),
        "missing" => {
            lines.push("The program path does not exist.".into());
            lines.push("If the path contains spaces, wrap the program in double quotes.".into());
        }
        "directory" => lines.push("The program path is a directory, not an executable.".into()),
        _ => {}
    }
    if !template.is_empty() {
        lines.push(String::new());
        lines.push(format!("template: {template}"));
    }
    if !program.is_empty() {
        lines.push(format!("program: {program}"));
    }
    if !command.is_empty() {
        lines.push(format!("command: {command}"));
    }
    Error::Git(lines.join("\n"))
}

fn split_command(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for ch in text.chars() {
        match (quote, ch) {
            (None, '"' | '\'') => quote = Some(ch),
            (Some(mark), ch) if ch == mark => quote = None,
            (None, ' ' | '\t') => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

fn image_kind(bytes: &[u8]) -> Option<(&'static str, bool)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(("image/png", false));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(("image/jpeg", false));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let frames = bytes
            .windows(8)
            .filter(|window| *window == b"\x21\xF9\x04")
            .count();
        return Some(("image/gif", frames > 1));
    }
    if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        let animated = bytes.windows(4).any(|window| window == b"ANIM");
        return Some(("image/webp", animated));
    }
    if bytes.starts_with(b"BM") {
        return Some(("image/bmp", false));
    }
    if bytes.len() >= 22 && bytes.starts_with(b"\0\0\x01\0") && bytes[4..6] != [0, 0] {
        return Some(("image/x-icon", false));
    }
    if bytes.starts_with(b"%PDF") {
        return Some(("application/pdf", false));
    }
    None
}

/// Uncompressed true-color TGA (type 2, 24 or 32 bits) as a bottom-up BMP.
fn tga_to_bmp(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 18 || bytes[2] != 2 {
        return None;
    }
    let id_len = bytes[0] as usize;
    let bpp = bytes[16];
    if bpp != 24 && bpp != 32 {
        return None;
    }
    let width = u16::from_le_bytes(bytes.get(12..14)?.try_into().ok()?) as usize;
    let height = u16::from_le_bytes(bytes.get(14..16)?.try_into().ok()?) as usize;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return None;
    }
    let pixel = (bpp / 8) as usize;
    let start = 18 + id_len;
    let need = width.checked_mul(height)?.checked_mul(pixel)?;
    let pixels = bytes.get(start..start + need)?;
    let top_origin = bytes[17] & 0x20 != 0;
    let row_stride = (width * 3 + 3) & !3;
    let pixel_bytes = row_stride * height;
    let mut bmp = vec![0u8; 54 + pixel_bytes];
    bmp[0] = b'B';
    bmp[1] = b'M';
    let size = bmp.len() as u32;
    bmp[2..6].copy_from_slice(&size.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&(width as u32).to_le_bytes());
    bmp[22..26].copy_from_slice(&(height as u32).to_le_bytes());
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
    bmp[34..38].copy_from_slice(&(pixel_bytes as u32).to_le_bytes());
    for y in 0..height {
        let src_y = if top_origin { height - 1 - y } else { y };
        for x in 0..width {
            let src = (src_y * width + x) * pixel;
            let dst = 54 + y * row_stride + x * 3;
            bmp[dst] = pixels[src];
            bmp[dst + 1] = pixels.get(src + 1).copied()?;
            bmp[dst + 2] = pixels.get(src + 2).copied()?;
        }
    }
    Some(bmp)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;
        let value = (first << 16) | (second << 8) | third;
        out.push(TABLE[((value >> 18) & 63) as usize] as char);
        out.push(TABLE[((value >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((value >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(value & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod porcelain_tests {
    use super::{
        commit_subject_allowed, count_hunk_markers, porcelain_z_paths, status_record_paths,
    };

    #[test]
    fn cursor_file_open_targets_the_project_window() {
        let args = ["--reuse-window=true", "--glass", "-g", "D:/My Git/src/lib.rs:23"].map(str::to_string);
        assert!(super::is_cursor_editor("D:/My Cursor/Cursor.exe"));
        assert!(super::is_cursor_editor("D:/My Cursor/resources/app/bin/cursor.cmd"));
        assert!(!super::is_cursor_editor("D:/My Cursor/Code.exe"));
        assert_eq!(
            super::cursor_project_arguments(std::path::Path::new("D:/My Git"), &args),
            ["D:/My Git", "--glass", "-g", "D:/My Git/src/lib.rs:23"]
        );
        assert_eq!(
            super::cursor_project_arguments(std::path::Path::new("D:/My Git"), &["--profile=Custom".into()]),
            ["D:/My Git", "--profile=Custom"]
        );
    }

    #[test]
    fn cursor_file_open_can_use_a_separate_window() {
        let args = ["--reuse-window=true", "--glass", "-g", "D:/My Git/src/lib.rs:23"].map(str::to_string);
        assert_eq!(
            super::cursor_separate_arguments(&args),
            ["--classic", "--new-window", "--profile-temp", "-g", "D:/My Git/src/lib.rs:23"]
        );
        assert_eq!(
            super::cursor_separate_arguments(&["--profile=Custom".into()]),
            ["--classic", "--new-window", "--profile=Custom"]
        );
    }

    #[test]
    fn cursor_cli_shim_launches_the_app_executable() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("awegit-cursor-shim-{nanos}"));
        let shim = root.join("resources").join("app").join("bin").join("cursor.cmd");
        std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
        std::fs::write(&shim, "").unwrap();
        assert_eq!(
            super::preferred_editor_program(&shim.display().to_string()),
            shim.display().to_string()
        );
        let exe = root.join("Cursor.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        assert_eq!(
            super::preferred_editor_program(&shim.display().to_string()),
            exe.display().to_string()
        );
        assert_eq!(super::preferred_editor_program("code"), "code");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn configured_types_replace_the_builtin_rule() {
        let types = vec!["ui".to_string(), "feat".to_string()];
        assert!(commit_subject_allowed("ui: 调整按钮", &types));
        assert!(commit_subject_allowed("feat: 新增", &types));
        assert!(!commit_subject_allowed("fix: 修复", &types));
        assert!(commit_subject_allowed("fix: 修复", &[]));
        assert!(!commit_subject_allowed("ui: 调整按钮", &[]));
    }

    #[test]
    fn nul_paths_keep_space_tab_newline_and_unicode() {
        let raw = b"a b.txt\0\xE4\xB8\xAD\xE6\x96\x87.txt\0a\tb\nc.txt\0";
        let paths = porcelain_z_paths(raw).unwrap();
        assert_eq!(
            paths,
            vec![
                "a b.txt".to_string(),
                "中文.txt".to_string(),
                "a\tb\nc.txt".to_string()
            ]
        );
    }

    #[test]
    fn a_non_utf8_path_is_an_error() {
        let error = porcelain_z_paths(b"ok.txt\0\xFF\xFE\0").unwrap_err();
        assert!(error.to_string().contains("utf-8"), "{error}");
    }

    #[test]
    fn status_records_keep_only_paths_that_need_staging() {
        let raw = b" M a b.txt\0?? \xE4\xB8\xAD\xE6\x96\x87.txt\0R  staged.txt\0old-staged.txt\0RM edited.txt\0old-edited.txt\0 R new name\0old\nname.txt\0D  deleted.txt\0";
        let paths = status_record_paths(raw).unwrap();
        assert_eq!(
            paths,
            vec![
                "a b.txt".to_string(),
                "中文.txt".to_string(),
                "edited.txt".to_string(),
                "new name".to_string(),
                "old\nname.txt".to_string()
            ]
        );
    }

    #[test]
    fn hunk_markers_count_without_lossy_text() {
        let bytes = b"@@ -1 +1 @@\n binary \xFF\n@@ -2 +2 @@\n";
        assert_eq!(count_hunk_markers(bytes), 2);
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    fn set(paths: &[&str]) -> HashSet<String> {
        paths.iter().map(|path| (*path).to_string()).collect()
    }

    fn compact(selected: &[String], changes: &HashSet<String>) -> Option<Vec<String>> {
        compact_selection(selected, changes).map(|compacted| compacted.pathspecs)
    }

    #[test]
    fn full_root_selection_compacts_to_one_pathspec() {
        let selected: Vec<String> = (0..600).map(|index| format!("pkg{}/file-{index}.txt", index % 7)).collect();
        let changes = selected.iter().cloned().collect();
        assert_eq!(compact(&selected, &changes), Some(vec![".".to_string()]));
    }

    #[test]
    fn directory_compaction_requires_every_change_under_it() {
        let selected: Vec<String> = vec!["pkg/a.txt".into(), "pkg/b.txt".into(), "other/x.txt".into()];
        let changes: HashSet<String> = selected.iter().cloned().chain(["other/y.txt".to_string()]).collect();
        assert_eq!(
            compact(&selected, &changes),
            Some(vec!["pkg".to_string(), "other/x.txt".to_string()])
        );
        let partial: Vec<String> = vec!["pkg/a.txt".into(), "pkg/b.txt".into()];
        let changes: HashSet<String> = partial.iter().cloned().chain(["pkg/c.txt".to_string()]).collect();
        assert_eq!(compact(&partial, &changes), None);
        assert_eq!(compact(&selected, &set(&["pkg/a.txt", "other/x.txt"])), None);
        assert_eq!(compact(&selected, &set(&selected.iter().map(String::as_str).collect::<Vec<_>>())), Some(vec![".".to_string()]));
    }
}
