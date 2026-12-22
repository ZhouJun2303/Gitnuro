//! Commit graph and the sidebar's branches, remotes, tags, stashes, submodules, and worktrees.
//!
//! These reads go through `git` porcelain so decorations, ahead/behind, and submodule
//! state match the Git the user already has installed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::ScopedJoinHandle;

use serde::{Deserialize, Serialize};

use crate::change::{parse_diff, porcelain_z_paths, spec_size, FileDiff};
use crate::cli::{check_path, check_rev, run, run_capped, run_output, run_stdin_output, with_read};
use crate::worktree::{self, WorktreeRow};
use crate::{ChangeKind, Error, FileChange};

static LFS_INSTALLED: OnceLock<bool> = OnceLock::new();
static REMOTE_STATE_CACHE: OnceLock<Mutex<BTreeMap<String, RemoteStateCache>>> = OnceLock::new();
static REFS_CACHE: OnceLock<Mutex<BTreeMap<String, CachedRefs>>> = OnceLock::new();

fn capped_output_error(limit: usize) -> Error {
    Error::Git(format!("git output exceeded the {} byte read limit", limit))
}

struct RemoteStateCache {
    has_remotes: bool,
    local_only: Arc<HashSet<String>>,
    remote_only: HashMap<String, Arc<HashSet<String>>>,
}

fn remote_state_cache() -> &'static Mutex<BTreeMap<String, RemoteStateCache>> {
    REMOTE_STATE_CACHE.get_or_init(Default::default)
}

struct CachedRefs {
    stamp: String,
    refs: RefSnapshot,
}

fn refs_cache() -> &'static Mutex<BTreeMap<String, CachedRefs>> {
    REFS_CACHE.get_or_init(Default::default)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitRow {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub author: String,
    pub when: String,
    pub parents: Vec<String>,
    pub refs: Vec<String>,
    pub lane: u32,
    /// Unix seconds from `%at`. Zero when the log line has no timestamp.
    #[serde(default)]
    pub at: i64,
    /// Author email from `%ae`, used only for an optional avatar.
    #[serde(default)]
    pub email: String,
    /// Whether this commit has not been pushed to any remote.
    #[serde(default)]
    pub unpushed: bool,
    /// Whether this commit is on a remote but not yet reachable from a local branch.
    #[serde(default)]
    pub remote_only: bool,
}

/// Author, committer, and message body for the history detail pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub id: String,
    pub summary: String,
    pub body: String,
    pub author: String,
    pub author_email: String,
    pub author_at: i64,
    pub committer: String,
    pub committer_email: String,
    pub committer_at: i64,
    pub parents: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchRow {
    pub name: String,
    pub upstream: Option<String>,
    /// Remote-tracking ref without the refs/remotes/ prefix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRow {
    pub name: String,
    pub url: Option<String>,
    pub head: Option<String>,
    pub branches: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashRow {
    pub name: String,
    pub summary: String,
    /// Commit id of the stash. Empty when this Git does not print it.
    #[serde(default)]
    pub id: String,
    /// First parent, the commit the stash was taken from.
    #[serde(default)]
    pub parent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmoduleRow {
    pub path: String,
    /// Checked-out commit. Empty if HEAD is unavailable.
    pub id: String,
    /// Gitlink commit recorded in the superproject index.
    #[serde(default)]
    pub recorded: String,
    /// The competing gitlinks in an unmerged index (base, ours, theirs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<[Option<String>; 3]>,
    /// Checked-out branch. Empty for a detached HEAD or a missing checkout.
    #[serde(default)]
    pub branch: String,
    /// Target branch named in `.gitmodules`, with "." resolved against the superproject.
    #[serde(default)]
    pub configured_branch: String,
    pub inherits_branch: bool,
    pub ready: bool,
    pub broken_checkout: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_error: Option<String>,
    pub config_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefSnapshot {
    #[serde(default)]
    pub revision: u64,
    /// Commit HEAD points at, so the UI can tell which history row is rewordable.
    #[serde(default)]
    pub head: Option<String>,
    /// Commit IDs that determine the default branch history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_history_tips: Option<Vec<String>>,
    pub branches: Vec<BranchRow>,
    pub labels: BTreeMap<String, Vec<String>>,
    pub remotes: Vec<RemoteRow>,
    pub tags: Vec<TagRow>,
    pub stashes: Vec<StashRow>,
    pub submodules: Vec<SubmoduleRow>,
    pub worktrees: Vec<WorktreeRow>,
    /// Branch names hidden in the sidebar. Stored in `.git/awegit` as `awegit.hiddenRef`,
    /// the same file the Kotlin client writes. The current branch is still shown.
    #[serde(default)]
    pub hidden_refs: Vec<String>,
    /// Open branch groups for this repository. An empty list means every group is open.
    #[serde(default)]
    pub expanded_groups: Vec<String>,
    /// True when `.git/awegit` has a `signoff.enabled` key.
    #[serde(default)]
    pub sign_off_set: bool,
    #[serde(default)]
    pub sign_off: bool,
    #[serde(default)]
    pub sign_off_format: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InProgress {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Am,
}

pub fn commit_log(repo: &Path, limit: usize) -> Result<Vec<CommitRow>, Error> {
    log_with(repo, limit, true, &[], &[], false)
}

pub fn commit_log_sorted(repo: &Path, limit: usize, topo: bool) -> Result<Vec<CommitRow>, Error> {
    log_with(repo, limit, true, &[], &[], topo)
}

/// Commits reachable from `HEAD` only, without `--all`.
pub fn branch_commits(repo: &Path, limit: usize) -> Result<Vec<CommitRow>, Error> {
    log_with(repo, limit, false, &[], &[], false)
}

pub fn branch_commits_sorted(
    repo: &Path,
    limit: usize,
    topo: bool,
) -> Result<Vec<CommitRow>, Error> {
    log_with(repo, limit, false, &[], &[], topo)
}

/// History of the checked-out branch and its visible upstream. An empty scope
/// asks the caller for all branches, including detached worktree tips.
pub fn current_branch_log_revisions(repo: &Path) -> Result<Vec<String>, Error> {
    let opened = crate::open_repo(repo)?;
    current_branch_revisions(repo, &opened)
}

fn current_branch_revisions(repo: &Path, opened: &gix::Repository) -> Result<Vec<String>, Error> {
    let head = opened.head()?;
    let Some(current) = head.referent_name().filter(|_| !opened.is_bare() && head.id().is_some()) else {
        return Ok(Vec::new());
    };
    let current_ref = current.as_bstr().to_string();
    let mut revisions = vec![current_ref.clone()];
    if opened.branch_remote_ref_name(current, gix::remote::Direction::Fetch).is_none() {
        return Ok(revisions);
    }
    let upstream = match standard_upstream(opened, &current_ref) {
        Some(upstream) => upstream,
        None => {
            let output = with_read(|| run_output(repo, &["rev-parse", "--verify", "--quiet", "--symbolic-full-name", "@{upstream}"]))?;
            output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
        }
    };
    if let Some(upstream_ref) = upstream {
        let name = upstream_ref.strip_prefix("refs/remotes/").or_else(|| upstream_ref.strip_prefix("refs/heads/"));
        let visible = name.is_some_and(|name| {
            !hidden_refs(repo).iter().any(|hidden| name == hidden || (hidden.ends_with('/') && name.starts_with(hidden)))
        });
        if upstream_ref != current_ref && visible {
            revisions.push(upstream_ref);
        }
    }
    Ok(revisions)
}

fn current_history_tips(repo: &Path, opened: &gix::Repository) -> Option<Vec<String>> {
    let revisions = current_branch_revisions(repo, opened).ok()?;
    if revisions.is_empty() { return None; }
    let mut tips = Vec::with_capacity(revisions.len());
    for name in revisions {
        let mut reference = opened.find_reference(name.as_str()).ok()?;
        tips.push(reference.peel_to_id_in_place().ok()?.to_string());
    }
    tips.sort();
    tips.dedup();
    Some(tips)
}

/// Resolve the default fetch mapping in process. Git handles custom mappings and symbolic targets.
fn standard_upstream(repo: &gix::Repository, current: &str) -> Option<Option<String>> {
    let branch = current.strip_prefix("refs/heads/")?;
    let config = repo.config_snapshot();
    let remote = config.strings(format!("branch.{branch}.remote"))?;
    let merge = config.strings(format!("branch.{branch}.merge"))?;
    let ([remote], [merge]) = (remote.as_slice(), merge.as_slice()) else { return None };
    let remote = std::str::from_utf8(remote.as_ref()).ok()?;
    if remote == "." { return None; }
    let branch = std::str::from_utf8(merge.as_ref()).ok()?.strip_prefix("refs/heads/")?;
    let specs = config.strings(format!("remote.{remote}.fetch"))?;
    let expected = format!("+refs/heads/*:refs/remotes/{remote}/*");
    if specs.len() != 1 || specs[0].as_ref() != gix::bstr::BStr::new(expected.as_bytes()) { return None; }
    let upstream = format!("refs/remotes/{remote}/{branch}");
    match repo.try_find_reference(upstream.as_str()).ok()? {
        Some(reference) if reference.name().as_bstr() == upstream.as_bytes()
            && reference.target().try_id().is_some() => Some(Some(upstream)),
        None => Some(None),
        Some(_) => None,
    }
}

/// Commits reachable from the named revisions, such as the current branch and its upstream.
pub fn commits_from(
    repo: &Path,
    limit: usize,
    revs: &[String],
    topo: bool,
) -> Result<Vec<CommitRow>, Error> {
    let checked: Vec<&str> = revs
        .iter()
        .map(|rev| check_rev(rev))
        .collect::<Result<_, _>>()?;
    log_with(repo, limit, false, &[], &checked, topo)
}

/// Commits matching a sidebar search.
///
/// `field` is `message`, `author`, `path`, or `diff`. `scope` is `repository`
/// (branches, remotes, and detached worktree tips) or `branch` (`HEAD` only). The query is one argv
/// token, never a separate option.
pub fn search_log(
    repo: &Path,
    field: &str,
    scope: &str,
    query: &str,
    limit: usize,
    topo: bool,
) -> Result<Vec<CommitRow>, Error> {
    search_log_page(repo, field, scope, query, limit, topo, 0)
}

pub fn search_log_page(repo: &Path, field: &str, scope: &str, query: &str, limit: usize, topo: bool, offset: usize) -> Result<Vec<CommitRow>, Error> {
    search_log_page_with_revision(repo, field, scope, query, limit, topo, offset, None)
}

pub fn search_log_page_with_revision(
    repo: &Path,
    field: &str,
    scope: &str,
    query: &str,
    limit: usize,
    topo: bool,
    offset: usize,
    revision: Option<u64>,
) -> Result<Vec<CommitRow>, Error> {
    let query = query.trim();
    if query.is_empty() || query.starts_with('-') || query.contains(['\n', '\r', '\0']) {
        return Err(Error::Rev(query.to_string()));
    }
    if field == "path" && query.contains("..") {
        return Err(Error::Path(query.to_string()));
    }
    if scope == "branch" && !has_head(repo)? {
        return Ok(Vec::new());
    }
    let limit_text = limit.clamp(1, 100_000).to_string();
    let order = if topo { "--topo-order" } else { "--date-order" };
    let mut owned = vec![
        "log".to_string(),
        format!("--skip={}", offset.min(100_000)),
        "-n".to_string(),
        limit_text,
        order.to_string(),
        "-z".to_string(),
        "--pretty=format:%H%x1f%P%x1f%an%x1f%ar%x1f%s%x1f%D%x1f%at%x1f%ae".to_string(),
    ];
    if scope != "branch" {
        owned.insert(1, "--remotes".to_string());
        owned.insert(1, "--branches".to_string());
        owned.extend(worktree::detached_heads(repo)?);
    }
    match field {
        "author" => {
            owned.push("--regexp-ignore-case".to_string());
            owned.push("--fixed-strings".to_string());
            owned.push(format!("--author={query}"));
        }
        "path" => {
            owned.push("--".to_string());
            owned.push(format!("*{query}*"));
        }
        "diff" => owned.push(format!("-S{query}")),
        _ => {
            owned.push("--regexp-ignore-case".to_string());
            owned.push("--fixed-strings".to_string());
            owned.push(format!("--grep={query}"));
        }
    }
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    let (output, truncated) = with_read(|| run_capped(repo, &args, 16_000_000))?;
    if truncated {
        return Err(capped_output_error(16_000_000));
    }
    let mut commits = parse_commits(&String::from_utf8_lossy(&output.stdout));
    assign_lanes(&mut commits);
    with_read(|| mark_remote_state(repo, &mut commits, &[], revision));
    Ok(commits)
}

/// The commit `name` points at, plus a history page large enough to contain it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedRef {
    pub id: String,
    pub commits: Vec<CommitRow>,
}

/// Resolve a branch or tag, then grow `--all` history until that commit is in the page.
///
/// Searching by decoration name fails when the commit is older than the first page,
/// and also when two clicks of a double-click race a checkout. The id is resolved
/// first so the caller can select it even if decorations are missing.
/// History pages stop growing here. A ref far below this still opens: the commit is
/// prepended so the UI can select it without materialising the whole repository.
const MAX_LOCATE_COMMITS: usize = 20_000;

pub fn locate_ref(repo: &Path, name: &str, topo: bool) -> Result<LocatedRef, Error> {
    locate_ref_from(repo, name, topo, 500)
}

pub(crate) fn locate_ref_from(
    repo: &Path,
    name: &str,
    topo: bool,
    start: usize,
) -> Result<LocatedRef, Error> {
    let name = check_rev(name)?;
    let peeled = format!("{name}^{{commit}}");
    let output = with_read(|| run(repo, &["rev-parse", "--verify", &peeled]))?;
    let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if id.len() < 7 {
        return Err(Error::Rev(name.to_string()));
    }
    let mut limit = start.clamp(1, MAX_LOCATE_COMMITS);
    loop {
        let commits = log_with(repo, limit, true, &[], &[], topo)?;
        if commits.iter().any(|commit| commit.id == id) {
            return Ok(LocatedRef { id, commits });
        }
        if commits.len() < limit || limit >= MAX_LOCATE_COMMITS {
            let mut commits = commits;
            if let Ok(extra) = log_with(repo, 1, false, &[], &[name], topo) {
                if extra.iter().any(|commit| commit.id == id)
                    && !commits.iter().any(|commit| commit.id == id)
                {
                    commits.splice(0..0, extra);
                }
            }
            return Ok(LocatedRef { id, commits });
        }
        limit = limit.saturating_mul(4).min(MAX_LOCATE_COMMITS);
    }
}

pub fn file_history(repo: &Path, path: &str, limit: usize) -> Result<Vec<CommitRow>, Error> {
    let path = check_path(path)?;
    log_with(repo, limit, false, &[path], &[], false)
}

fn log_with(
    repo: &Path,
    limit: usize,
    all: bool,
    path: &[&str],
    revs: &[&str],
    topo: bool,
) -> Result<Vec<CommitRow>, Error> {
    log_page(repo, limit, all, path, revs, topo, 0, None)
}

pub fn commit_log_page(repo: &Path, limit: usize, all: bool, revs: &[String], topo: bool, offset: usize) -> Result<Vec<CommitRow>, Error> {
    commit_log_page_with_revision(repo, limit, all, revs, topo, offset, None)
}

pub fn commit_log_page_with_revision(
    repo: &Path,
    limit: usize,
    all: bool,
    revs: &[String],
    topo: bool,
    offset: usize,
    revision: Option<u64>,
) -> Result<Vec<CommitRow>, Error> {
    let checked = revs.iter().map(|rev| check_rev(rev)).collect::<Result<Vec<_>, _>>()?;
    log_page(repo, limit, all, &[], &checked, topo, offset, revision)
}

/// The initial history view can display commits before walking remote reachability.
pub fn initial_commit_log(repo: &Path, limit: usize, revs: &[String], topo: bool) -> Result<Vec<CommitRow>, Error> {
    let checked = revs.iter().map(|rev| check_rev(rev)).collect::<Result<Vec<_>, _>>()?;
    read_log_page(repo, limit, true, &[], &checked, topo, 0)
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitRemoteMarks {
    pub unpushed: Vec<String>,
    pub remote_only: Vec<String>,
}

pub fn commit_remote_marks(repo: &Path, revs: &[String], ids: Vec<String>, revision: u64) -> CommitRemoteMarks {
    with_read(|| {
        let revs: Vec<_> = revs.iter().map(String::as_str).collect();
        let scope = remote_scope(repo, &revs);
        let Some((local, remote)) = remote_sets(repo, &scope, Some(revision)) else {
            return CommitRemoteMarks::default();
        };
        let mut marks = CommitRemoteMarks::default();
        for id in ids {
            if local.contains(&id) { marks.unpushed.push(id.clone()); }
            if remote.contains(&id) { marks.remote_only.push(id); }
        }
        marks
    })
}

pub fn file_history_page(repo: &Path, file: &str, limit: usize, offset: usize) -> Result<Vec<CommitRow>, Error> {
    file_history_page_with_revision(repo, file, limit, offset, None)
}

pub fn file_history_page_with_revision(
    repo: &Path,
    file: &str,
    limit: usize,
    offset: usize,
    revision: Option<u64>,
) -> Result<Vec<CommitRow>, Error> {
    log_page(repo, limit, false, &[check_path(file)?], &[], false, offset, revision)
}

fn log_page(
    repo: &Path,
    limit: usize,
    all: bool,
    path: &[&str],
    revs: &[&str],
    topo: bool,
    offset: usize,
    revision: Option<u64>,
) -> Result<Vec<CommitRow>, Error> {
    let mut commits = read_log_page(repo, limit, all, path, revs, topo, offset)?;
    with_read(|| mark_remote_state(repo, &mut commits, revs, revision));
    Ok(commits)
}

fn read_log_page(
    repo: &Path,
    limit: usize,
    all: bool,
    path: &[&str],
    revs: &[&str],
    topo: bool,
    offset: usize,
) -> Result<Vec<CommitRow>, Error> {
    if revs.is_empty() && (!all || !path.is_empty()) && !has_head(repo)? {
        return Ok(Vec::new());
    }
    let limit = limit.clamp(1, 100_000).to_string();
    let order = if topo { "--topo-order" } else { "--date-order" };
    let skip = format!("--skip={}", offset.min(100_000));
    let detached_heads;
    let mut args = vec![
        "--literal-pathspecs",
        "log",
        &skip,
        "-n",
        &limit,
        order,
        "-z",
        "--pretty=format:%H%x1f%P%x1f%an%x1f%ar%x1f%s%x1f%D%x1f%at%x1f%ae",
    ];
    if !revs.is_empty() {
        // Named revisions only. Extra remote tips would walk the whole remote set.
        args.extend_from_slice(revs);
        args.push("--");
    } else if path.is_empty() && all {
        // Branches and remotes, not `--all`: tags and notes would bury the tips.
        args.insert(2, "--branches");
        args.insert(3, "--remotes");
        detached_heads = worktree::detached_heads(repo)?;
        args.extend(detached_heads.iter().map(String::as_str));
        args.push("--");
    } else if !path.is_empty() {
        args.push("--");
        args.extend_from_slice(path);
    }
    let (output, truncated) = with_read(|| run_capped(repo, &args, 16_000_000))?;
    if truncated {
        return Err(capped_output_error(16_000_000));
    }
    let mut commits = parse_commits(&String::from_utf8_lossy(&output.stdout));
    assign_lanes(&mut commits);
    Ok(commits)
}

fn has_head(repo: &Path) -> Result<bool, Error> {
    if let Ok(head) = crate::open_repo(repo).and_then(|opened| Ok(opened.head()?.id().is_some())) {
        return Ok(head);
    }
    with_read(|| run_output(repo, &["rev-parse", "--verify", "HEAD"]).map(|output| output.status.success()))
}

fn mark_remote_state(repo: &Path, commits: &mut [CommitRow], revs: &[&str], revision: Option<u64>) {
    if commits.is_empty() {
        return;
    }
    let scope = remote_scope(repo, revs);
    let Some((local_only, remote_only)) = remote_sets(repo, &scope, revision) else {
        return;
    };
    for commit in commits.iter_mut() {
        if local_only.contains(&commit.id) {
            commit.unpushed = true;
        }
        if remote_only.contains(&commit.id) {
            commit.remote_only = true;
        }
    }
}

fn remote_sets(
    repo: &Path,
    scope: &Option<(Vec<String>, Vec<String>)>,
    revision: Option<u64>,
) -> Option<(Arc<HashSet<String>>, Arc<HashSet<String>>)> {
    let cache_key = match revision {
        Some(revision) if revision > 0 => Some(format!("{}:revision:{revision}", crate::repo_key(repo))),
        Some(_) => {
            let stamp = refs_stamp(repo);
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            stamp.hash(&mut hasher);
            Some(format!("{}:stamp:{:x}", crate::repo_key(repo), hasher.finish()))
        }
        None => None,
    };
    let scope_key = scope
        .as_ref()
        .map(|(remote, local)| format!("r:{}|l:{}", remote.join("\x1f"), local.join("\x1f")))
        .unwrap_or_else(|| "all".into());
    let mut local_only = None;
    if let Some(key) = cache_key.as_deref() {
        if let Some(cached) = remote_state_cache().lock().ok()?.get(key) {
            if !cached.has_remotes {
                return None;
            }
            if let Some(remote_only) = cached.remote_only.get(&scope_key) {
                return Some((cached.local_only.clone(), remote_only.clone()));
            }
            local_only = Some(cached.local_only.clone());
        }
    }
    if local_only.is_none() && !has_remotes(repo) {
        if let Some(key) = cache_key {
            if let Ok(mut cache) = remote_state_cache().lock() {
                cache.insert(key, RemoteStateCache { has_remotes: false, local_only: Arc::default(), remote_only: HashMap::new() });
                while cache.len() > 64 {
                    let Some(oldest) = cache.keys().next().cloned() else { break };
                    cache.remove(&oldest);
                }
            }
        }
        return None;
    }
    let local_only = match local_only {
        Some(cached) => cached,
        None => read_commit_ids(repo, &["rev-list", "--all", "--not", "--remotes", "--max-count=20000"])?,
    };
    let mut remote_only_args = vec!["rev-list", "--max-count=20000"];
    match scope {
        Some((remote, local)) => {
            remote_only_args.extend(remote.iter().map(String::as_str));
            remote_only_args.push("--not");
            remote_only_args.extend(local.iter().map(String::as_str));
        }
        None => {
            remote_only_args.extend(["--remotes", "--not", "--branches"]);
            if has_head(repo).ok()? {
                remote_only_args.push("HEAD");
            }
        }
    }
    let remote_only = read_commit_ids(repo, &remote_only_args)?;
    if let Some(key) = cache_key {
        if let Ok(mut cache) = remote_state_cache().lock() {
            let entry = cache.entry(key).or_insert_with(|| RemoteStateCache { has_remotes: true, local_only: local_only.clone(), remote_only: HashMap::new() });
            entry.has_remotes = true;
            entry.local_only = local_only.clone();
            entry.remote_only.insert(scope_key, remote_only.clone());
            while cache.len() > 64 {
                let Some(oldest) = cache.keys().next().cloned() else { break };
                cache.remove(&oldest);
            }
        }
    }
    Some((local_only, remote_only))
}

fn read_commit_ids(repo: &Path, args: &[&str]) -> Option<Arc<HashSet<String>>> {
    let output = run(repo, args).ok()?;
    let ids = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    Some(Arc::new(ids))
}

/// Remote and local refs among the revisions a filtered view walks. `None` when the view is
/// not scoped to refs (all branches, file history), so the comparison covers the repository.
fn remote_scope(repo: &Path, revs: &[&str]) -> Option<(Vec<String>, Vec<String>)> {
    if revs.is_empty() {
        return None;
    }
    let resolved;
    let refs: Vec<&str> = if revs.iter().all(|rev| rev.starts_with("refs/")) {
        revs.to_vec()
    } else {
        let mut args = vec!["rev-parse", "--symbolic-full-name"];
        args.extend_from_slice(revs);
        resolved = String::from_utf8_lossy(&run(repo, &args).ok()?.stdout).into_owned();
        resolved.lines().collect()
    };
    let mut remote = Vec::new();
    let mut local = Vec::new();
    for full in refs {
        if full.starts_with("refs/remotes/") {
            remote.push(full.to_string());
        } else if full.starts_with("refs/heads/") {
            local.push(full.to_string());
        }
    }
    if remote.is_empty() || local.is_empty() {
        return None;
    }
    Some((remote, local))
}

/// A remote adds a section to `.git/config`; reading that file avoids a `git remote`
/// process on every history refresh. Falls back to the command when the file is unreadable.
fn has_remotes(repo: &Path) -> bool {
    let Ok(dir) = absolute_git_dir(repo) else {
        return run(repo, &["remote"])
            .map(|out| !out.stdout.is_empty())
            .unwrap_or(false);
    };
    let Ok(text) = std::fs::read_to_string(dir.join("config")) else {
        return run(repo, &["remote"])
            .map(|out| !out.stdout.is_empty())
            .unwrap_or(false);
    };
    text.lines()
        .map(str::trim)
        .any(|line| line.starts_with("[remote ") || line.starts_with("[remote\""))
}

fn parse_commits(text: &str) -> Vec<CommitRow> {
    let mut commits = Vec::new();
    for record in text.split('\0') {
        if record.is_empty() {
            continue;
        }
        let mut fields = record.split('\u{1f}');
        let id = fields.next().unwrap_or("").trim().to_string();
        if id.len() < 7 {
            continue;
        }
        let parents = fields
            .next()
            .unwrap_or("")
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let author = fields.next().unwrap_or("").to_string();
        let when = fields.next().unwrap_or("").to_string();
        let summary = fields.next().unwrap_or("").to_string();
        let refs = parse_decoration(fields.next().unwrap_or(""));
        let at = fields.next().unwrap_or("").trim().parse().unwrap_or(0);
        let email = fields.next().unwrap_or("").trim().to_string();
        let short_id = id.chars().take(7).collect();
        commits.push(CommitRow {
            id,
            short_id,
            summary,
            author,
            when,
            parents,
            refs,
            lane: 0,
            at,
            email,
            unpushed: false,
            remote_only: false,
        });
    }
    commits
}

pub fn commit_detail(repo: &Path, id: &str) -> Result<CommitDetail, Error> {
    let id = check_rev(id)?;
    let output = with_read(|| {
        run(
            repo,
            &[
                "log",
                "-1",
                "--no-walk",
                "--no-patch",
                "--format=%H%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%P%x1f%s%x1e%b",
                id,
            ],
        )
    })?;
    let text = String::from_utf8_lossy(&output.stdout);
    let (head, body) = text.split_once('\u{1e}').unwrap_or((text.as_ref(), ""));
    let mut fields = head.split('\u{1f}');
    let id = fields.next().unwrap_or("").trim().to_string();
    let author = fields.next().unwrap_or("").trim().to_string();
    let author_email = fields.next().unwrap_or("").trim().to_string();
    let author_at = fields.next().unwrap_or("").trim().parse().unwrap_or(0);
    let committer = fields.next().unwrap_or("").trim().to_string();
    let committer_email = fields.next().unwrap_or("").trim().to_string();
    let committer_at = fields.next().unwrap_or("").trim().parse().unwrap_or(0);
    let parents = fields
        .next()
        .unwrap_or("")
        .split_whitespace()
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect();
    let summary = fields.next().unwrap_or("").trim().to_string();
    Ok(CommitDetail {
        id,
        summary,
        body: body.trim().to_string(),
        author,
        author_email,
        author_at,
        committer,
        committer_email,
        committer_at,
        parents,
    })
}

pub fn repository_refs(repo: &Path) -> Result<RefSnapshot, Error> {
    let key = crate::repo_key(repo);
    let stamp = refs_stamp(repo);
    if let Ok(cache) = refs_cache().lock() {
        if let Some(cached) = cache.get(&key).filter(|cached| cached.stamp == stamp) {
            return Ok(cached.refs.clone());
        }
    }
    let refs = repository_refs_uncached(repo)?;
    if let Ok(mut cache) = refs_cache().lock() {
        cache.insert(key, CachedRefs { stamp, refs: refs.clone() });
        while cache.len() > 8 {
            let Some(oldest) = cache.keys().next().cloned() else { break };
            cache.remove(&oldest);
        }
    }
    Ok(refs)
}

fn repository_refs_uncached(repo: &Path) -> Result<RefSnapshot, Error> {
    let local = local_text(repo);
    let first = |text: &str, section: &str, key: &str| {
        values_in(text, section, key)
            .into_iter()
            .next()
            .unwrap_or_default()
    };
    let sign_off = first(&local, "signoff", "enabled");
    let opened = crate::open_repo(repo).ok();
    let history_tips = opened.as_ref().and_then(|opened| current_history_tips(repo, opened));
    let head = opened.as_ref()
        .and_then(|opened| opened.head().ok().map(|head| head.id().map(|id| id.to_string())))
        .unwrap_or_else(|| {
            run(repo, &["rev-parse", "--verify", "--quiet", "HEAD"])
                .ok()
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
                .filter(|id| !id.is_empty())
        });
    std::thread::scope(|scope| {
        let branches = scope.spawn(crate::timing::inherit(|| local_branches(repo)));
        let remotes = scope.spawn(crate::timing::inherit(|| remote_urls(repo)));
        let refs = scope.spawn(crate::timing::inherit(|| {
            run(repo, &["for-each-ref", "--format=%(objectname)%09%(*objectname)%09%(refname)%09%(symref)",
                "refs/heads", "refs/remotes", "refs/tags", "refs/stash"])
        }));
        let tags = scope.spawn(crate::timing::inherit(|| tags(repo)));
        let stashes = scope.spawn(crate::timing::inherit(|| stashes(repo)));
        let submodules = scope.spawn(crate::timing::inherit(|| submodules(repo)));
        let worktrees = worktree::list(repo);
        let mut remotes = joined(remotes)?;
        let labels = read_ref_inventory(&joined(refs)?.stdout, &mut remotes);
        Ok(RefSnapshot {
            revision: 0,
            head,
            current_history_tips: history_tips,
            branches: joined(branches)?,
            labels,
            remotes,
            tags: joined(tags)?,
            stashes: joined(stashes)?,
            submodules: joined(submodules)?,
            worktrees: worktrees?,
            hidden_refs: hidden_refs(repo),
            expanded_groups: values_in(&local, "awegit", "expandedGroup"),
            sign_off_set: !sign_off.is_empty(),
            sign_off: sign_off.eq_ignore_ascii_case("true"),
            sign_off_format: first(&local, "signoff", "format"),
        })
    })
}

fn refs_stamp(repo: &Path) -> String {
    let Ok(git) = absolute_git_dir(repo) else {
        return format!("missing:{}", repo.display());
    };
    let common = worktree::common_dir(repo).unwrap_or_else(|_| git.clone());
    let mut stamp = worktree::registry_stamp(&common).to_string();
    for (root, files) in [
        (&git, &["HEAD", "index", "config.worktree", "awegit", "gitnuro"][..]),
        (&common, &["HEAD", "config", "packed-refs", "refs/stash", "logs/refs/stash"][..]),
    ] {
        for relative in files {
            stamp.push('|');
            stamp.push_str(&file_mark(&root.join(relative)));
        }
    }
    for relative in ["refs/heads", "refs/remotes", "refs/tags"] {
        stamp.push('|');
        stamp.push_str(relative);
        stamp.push(':');
        stamp.push_str(&tree_mark(&common.join(relative)));
    }
    stamp.push('|');
    stamp.push_str(&file_mark(&repo.join(".gitmodules")));
    // The sidebar shows each submodule's checked-out branch and commit, and their refs change
    // without touching the superproject's own refs.
    if let Ok(text) = std::fs::read_to_string(repo.join(".gitmodules")) {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim() != "path" {
                continue;
            }
            let path = value.trim().trim_matches('"');
            let Some(git) = git_dir_of(&repo.join(path)) else {
                continue;
            };
            stamp.push_str("|sub:");
            stamp.push_str(path);
            stamp.push(':');
            stamp.push_str(&file_mark(&git.join("HEAD")));
            stamp.push(':');
            stamp.push_str(&file_mark(&git.join("packed-refs")));
            for relative in ["refs/heads", "refs/remotes"] {
                stamp.push(':');
                stamp.push_str(&tree_mark(&git.join(relative)));
            }
        }
    }
    stamp
}

fn file_mark(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(meta) => {
            let modified = meta.modified().ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let digest = if meta.is_file() && meta.len() <= 1_048_576 {
                std::fs::read(path)
                    .ok()
                    .map(|bytes| {
                        let mut hasher = std::collections::hash_map::DefaultHasher::new();
                        bytes.hash(&mut hasher);
                        hasher.finish().to_string()
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            format!("{}:{modified}:{digest}", meta.len())
        }
        Err(_) => "missing".into(),
    }
}

fn tree_mark(root: &Path) -> String {
    let mut entries = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&directory) else {
            entries.push(format!("{}:unreadable", directory.display()));
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                entries.push(format!("{}:missing", path.display()));
                continue;
            };
            if metadata.file_type().is_symlink() {
                entries.push(format!("{}:symlink", path.display()));
            } else if metadata.is_dir() {
                stack.push(path);
            } else if metadata.is_file() {
                entries.push(format!("{}:{}", path.display(), file_mark(&path)));
            }
        }
    }
    entries.sort_unstable();
    entries.join("|")
}

/// Use one ref enumeration for decorations and remote branch names.
fn read_ref_inventory(bytes: &[u8], remotes: &mut [RemoteRow]) -> BTreeMap<String, Vec<String>> {
    let mut labels: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let indexes: HashMap<String, usize> = remotes.iter().enumerate()
        .map(|(index, remote)| (remote.name.clone(), index))
        .collect();
    for line in String::from_utf8_lossy(bytes).lines() {
        let mut fields = line.split('\t');
        let object = fields.next().unwrap_or("");
        let peeled = fields.next().unwrap_or("");
        let name = fields.next().unwrap_or("");
        let symref = fields.next().unwrap_or("");
        let remote = name.strip_prefix("refs/remotes/");
        if let Some(remote_ref) = remote {
            for (split, _) in remote_ref.rmatch_indices('/') {
                let remote_name = &remote_ref[..split];
                let Some(&index) = indexes.get(remote_name) else { continue };
                let branch = &remote_ref[split + 1..];
                if branch == "HEAD" {
                    let prefix = format!("refs/remotes/{remote_name}/");
                    remotes[index].head = symref.strip_prefix(&prefix).map(str::to_string);
                } else {
                    remotes[index].branches.push(branch.to_string());
                }
                break;
            }
        }
        if remote.is_some_and(|name| name.ends_with("/HEAD") && !symref.is_empty()) { continue; }
        let short = name.strip_prefix("refs/heads/").or(remote).or_else(|| name.strip_prefix("refs/tags/"))
            .or_else(|| (name == "refs/stash").then_some("stash"));
        if let Some(short) = short {
            let id = if peeled.is_empty() { object } else { peeled };
            labels.entry(id.to_string()).or_default().push(short.to_string());
        }
    }
    for remote in remotes {
        remote.branches.sort_unstable();
    }
    labels
}

fn joined<T>(handle: ScopedJoinHandle<'_, Result<T, Error>>) -> Result<T, Error> {
    handle
        .join()
        .unwrap_or_else(|_| Err(Error::Git("a git read stopped unexpectedly".into())))
}

/// Names listed under `[awegit] hiddenRef` in `.git/awegit`, or the legacy `.git/gitnuro` file.
pub fn hidden_refs(repo: &Path) -> Vec<String> {
    let Ok(dir) = absolute_git_dir(repo) else {
        return Vec::new();
    };
    if let Ok(text) = std::fs::read_to_string(dir.join("awegit")) {
        return parse_hidden_refs(&text);
    }
    std::fs::read_to_string(dir.join("gitnuro"))
        .map(|text| parse_hidden_refs(&text))
        .unwrap_or_default()
}

/// Replace the `hiddenRef` list in `.git/awegit` and leave every other key in that file alone.
pub fn write_hidden_refs(repo: &Path, names: &[String]) -> Result<(), Error> {
    for name in names {
        if name.is_empty() || name.contains(['\n', '\r', '\0']) {
            return Err(Error::Rev(name.clone()));
        }
    }
    let dir = absolute_git_dir(repo)?;
    let path = dir.join("awegit");
    let existing = read_local(&path)?;
    let next = rewrite_hidden_refs(&existing, names);
    write_local(&path, &next)
}

/// The `index.lock` a killed write can leave behind, or `None` outside a repository.
pub fn index_lock_path(repo: &Path) -> Option<PathBuf> {
    absolute_git_dir(repo)
        .ok()
        .map(|dir| dir.join("index.lock"))
}

/// A Git command starts writing within milliseconds, so an older `index.lock`
/// belongs to a process that stopped. A live command keeps the lock well under it.
const STALE_LOCK_AGE: std::time::Duration = std::time::Duration::from_secs(10);

/// An `index.lock` left behind by a killed Git process. Recent locks stay out:
/// another Git command may be writing the index at this moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaleIndexLock {
    pub path: String,
    pub age_secs: u64,
}

pub fn stale_index_lock(repo: &Path) -> Option<StaleIndexLock> {
    let lock = index_lock_path(repo)?;
    stale_lock_at(repo, &lock)
}

/// Find the stale index lock named by a failed Git command. Submodule updates
/// write through `.git/modules/...`, so the lock can be outside the work tree's
/// own Git directory while still belonging to this repository.
pub fn stale_index_lock_for_error(repo: &Path, error: &str) -> Option<StaleIndexLock> {
    let mut found_lock_path = false;
    for candidate in lock_paths_from_error(error) {
        found_lock_path = true;
        let Some(lock) = resolve_lock_path(repo, &candidate) else {
            continue;
        };
        if let Some(stale) = stale_lock_at(repo, &lock) {
            return Some(stale);
        }
    }
    if found_lock_path {
        None
    } else {
        stale_index_lock(repo)
    }
}

/// An index lock named by a failed Git command, whether or not it has aged far
/// enough for an automatic prompt. A manual removal still asks the user to
/// confirm; this lookup only names the file that blocked the command.
pub fn index_lock_for_error(repo: &Path, error: &str) -> Option<StaleIndexLock> {
    let candidates = lock_paths_from_error(error);
    if candidates.is_empty() {
        return index_lock_path(repo).and_then(|lock| lock_at(repo, &lock));
    }
    candidates
        .iter()
        .find_map(|candidate| resolve_lock_path(repo, candidate).and_then(|lock| lock_at(repo, &lock)))
}

fn stale_lock_at(repo: &Path, lock: &Path) -> Option<StaleIndexLock> {
    let lock = lock_at(repo, lock)?;
    (lock.age_secs >= STALE_LOCK_AGE.as_secs()).then_some(lock)
}

fn lock_at(repo: &Path, lock: &Path) -> Option<StaleIndexLock> {
    let meta = std::fs::symlink_metadata(lock).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let age = meta.modified().ok()?.elapsed().ok()?;
    let shown = std::fs::canonicalize(repo)
        .ok()
        .and_then(|root| lock.strip_prefix(root).ok())
        .or_else(|| lock.strip_prefix(repo).ok())
        .map(|path| path.display().to_string().replace('\\', "/"))
        .unwrap_or_else(|| lock.display().to_string().replace('\\', "/"));
    Some(StaleIndexLock {
        path: shown,
        age_secs: age.as_secs(),
    })
}

/// Remove the exact lock the user confirmed. Re-reading the age refuses a lock
/// that a new Git process took after the prompt appeared.
pub fn remove_stale_index_lock(repo: &Path, expected: &str) -> Result<(), Error> {
    let path = resolve_lock_path(repo, Path::new(expected))
        .ok_or_else(|| Error::Git("no stale index.lock to remove".into()))?;
    let _lock = stale_lock_at(repo, &path)
        .ok_or_else(|| Error::Git("no stale index.lock to remove".into()))?;
    remove_lock_file(&path)
}

/// Remove the exact lock the user confirmed even when it is recent. The UI
/// warns that another Git program may still be writing; this path exists so a
/// lock the user can see is never impossible to clear from the app.
pub fn remove_index_lock_at(repo: &Path, expected: &str) -> Result<(), Error> {
    let path = resolve_lock_path(repo, Path::new(expected))
        .ok_or_else(|| Error::Git("no index.lock to remove".into()))?;
    let _lock = lock_at(repo, &path).ok_or_else(|| Error::Git("no index.lock to remove".into()))?;
    remove_lock_file(&path)
}

fn remove_lock_file(path: &Path) -> Result<(), Error> {
    std::fs::remove_file(path)
        .map_err(|source| Error::Git(format!("could not remove {}: {source}", path.display())))
}

fn lock_paths_from_error(error: &str) -> Vec<PathBuf> {
    const SUFFIX: &str = "index.lock";
    let lower_suffix = SUFFIX.to_ascii_lowercase();
    let mut paths = Vec::new();
    for line in error.lines() {
        let lower = line.to_ascii_lowercase();
        let Some(end) = lower.find(&lower_suffix).map(|index| index + SUFFIX.len()) else {
            continue;
        };
        let prefix = &line[..end - SUFFIX.len()];
        let start = prefix
            .rfind(['\'', '"'])
            .map(|index| index + 1)
            .or_else(|| {
                let lower_prefix = &lower[..end - SUFFIX.len()];
                ["unable to create ", "could not create "]
                    .iter()
                    .find_map(|marker| {
                        lower_prefix
                            .rfind(marker)
                            .map(|index| index + marker.len())
                    })
            })
            .or_else(|| prefix.rfind(char::is_whitespace).map(|index| index + 1))
            .unwrap_or(0);
        let path = line[start..end].trim();
        if !path.is_empty() && !paths.iter().any(|item: &PathBuf| item == Path::new(path)) {
            paths.push(PathBuf::from(path));
        }
    }
    paths
}

fn resolve_lock_path(repo: &Path, candidate: &Path) -> Option<PathBuf> {
    let path = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        repo.join(candidate)
    };
    let name = path.file_name()?.to_str()?;
    if !name.eq_ignore_ascii_case("index.lock") {
        return None;
    }
    let path = std::fs::canonicalize(path).ok()?;
    let allowed = allowed_git_dirs(repo);
    if allowed.iter().any(|root| path_is_within(&path, root)) {
        Some(path)
    } else {
        None
    }
}

fn allowed_git_dirs(repo: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = absolute_git_dir(repo) {
        dirs.push(std::fs::canonicalize(&dir).unwrap_or(dir));
    }
    if let Ok(opened) = crate::open_repo(repo) {
        let common = opened.common_dir().to_path_buf();
        let common = std::fs::canonicalize(&common).unwrap_or(common);
        if !dirs
            .iter()
            .any(|dir| path_is_within(dir, &common) && path_is_within(&common, dir))
        {
            dirs.push(common);
        }
    }
    dirs
}

fn path_is_within(path: &Path, root: &Path) -> bool {
    let path = normalized_path_key(path);
    let root = normalized_path_key(root);
    path == root || path.starts_with(&(root + "/"))
}

fn normalized_path_key(path: &Path) -> String {
    let key = crate::repo_key(path);
    if cfg!(windows) {
        if let Some(rest) = key.strip_prefix("//?/") {
            return rest
                .strip_prefix("unc/")
                .map(|unc| format!("//{unc}"))
                .unwrap_or_else(|| rest.to_string());
        }
    }
    key
}

fn read_local(path: &Path) -> Result<String, Error> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(Error::Read {
            path: path.display().to_string(),
            source,
        }),
    }
}

fn write_local(path: &Path, text: &str) -> Result<(), Error> {
    let tmp = path.with_file_name("awegit.tmp");
    std::fs::write(&tmp, text).map_err(|source| Error::Read {
        path: tmp.display().to_string(),
        source,
    })?;
    std::fs::rename(&tmp, path).map_err(|source| Error::Read {
        path: path.display().to_string(),
        source,
    })
}

/// The work tree's own git directory, shared by history, flows, and conflict readers.
pub(crate) fn absolute_git_dir(repo: &Path) -> Result<PathBuf, Error> {
    let dir = git_dir_of(repo).filter(|dir| dir.is_dir()).or_else(|| {
        crate::open_repo(repo).ok().map(|opened| opened.current_dir().join(opened.git_dir()))
    });
    if let Some(dir) = dir {
        return std::path::absolute(&dir).map_err(|source| Error::Read {
            path: dir.display().to_string(),
            source,
        });
    }
    // Git searches upwards. A disappearing nested checkout must never borrow
    // its parent's metadata, even temporarily.
    let output = run(repo, &["rev-parse", "--show-prefix", "--absolute-git-dir"])?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    if let (Some(""), Some(dir)) = (lines.next(), lines.next()) {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() && dir.is_dir() {
            return Ok(dir);
        }
    }
    Err(Error::Missing { path: repo.display().to_string() })
}

fn parse_hidden_refs(text: &str) -> Vec<String> {
    let mut section = String::new();
    let mut names = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = section_name(line) {
            section = name;
            continue;
        }
        if section != "awegit" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "hiddenRef" {
            let value = unquote_config(value.trim());
            if !value.is_empty() {
                names.push(value);
            }
        }
    }
    names
}

fn rewrite_hidden_refs(text: &str, names: &[String]) -> String {
    let mut out = String::new();
    let mut section = String::new();
    let mut saw = false;
    let mut inserted = false;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if let Some(name) = section_name(trimmed) {
            if section == "awegit" && !inserted {
                push_hidden(&mut out, names);
                inserted = true;
            }
            section = name;
            if section == "awegit" {
                saw = true;
            }
            out.push_str(raw);
            out.push('\n');
            continue;
        }
        if section == "awegit" {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim() == "hiddenRef" {
                    continue;
                }
            }
        }
        out.push_str(raw);
        out.push('\n');
    }
    if section == "awegit" && !inserted {
        push_hidden(&mut out, names);
        inserted = true;
    }
    if !saw {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("[awegit]\n");
        push_hidden(&mut out, names);
    }
    let _ = inserted;
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn section_name(line: &str) -> Option<String> {
    let rest = line.strip_prefix('[')?;
    let end = rest.find(']')?;
    Some(
        rest[..end]
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string(),
    )
}

fn push_hidden(out: &mut String, names: &[String]) {
    for name in names {
        out.push_str("\thiddenRef = ");
        out.push_str(&quote_config(name));
        out.push('\n');
    }
}

fn quote_config(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '-' | '.' | '@'))
    {
        value.to_string()
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn unquote_config(value: &str) -> String {
    let Some(inner) = value
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
    else {
        return value.to_string();
    };
    inner.replace("\\\"", "\"").replace("\\\\", "\\")
}

fn local_text(repo: &Path) -> String {
    let Ok(dir) = absolute_git_dir(repo) else {
        return String::new();
    };
    if let Ok(text) = std::fs::read_to_string(dir.join("awegit")) {
        return text;
    }
    std::fs::read_to_string(dir.join("gitnuro")).unwrap_or_default()
}

fn value_key(repo: &Path, section: &str, key: &str) -> String {
    values_in(&local_text(repo), section, key)
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn values_in(text: &str, want_section: &str, want_key: &str) -> Vec<String> {
    let mut section = String::new();
    let mut values = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = section_name(line) {
            section = name;
            continue;
        }
        if section != want_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == want_key {
            let value = unquote_config(value.trim());
            if !value.is_empty() {
                values.push(value);
            }
        }
    }
    values
}

pub fn write_expanded_groups(repo: &Path, names: &[String]) -> Result<(), Error> {
    for name in names {
        if name.is_empty() || name.contains(['\n', '\r', '\0']) {
            return Err(Error::Rev(name.clone()));
        }
    }
    rewrite_local_key(repo, "awegit", "expandedGroup", names)
}

/// `signoff.format` from `.git/awegit`. Empty when this repository has not set one.
pub fn repo_sign_off_format(repo: &Path) -> String {
    value_key(repo, "signoff", "format")
}

/// The repository's sign-off override, if configured.
pub fn repo_sign_off_enabled(repo: &Path) -> Option<bool> {
    let value = value_key(repo, "signoff", "enabled");
    (!value.is_empty()).then(|| value.eq_ignore_ascii_case("true"))
}

/// `remote<TAB>account` pairs from `.git/awegit`. Empty when this repository has not chosen any.
pub fn remote_account_overrides(repo: &Path) -> Vec<(String, String)> {
    values_in(&local_text(repo), "awegit", "remoteAccount")
        .into_iter()
        .filter_map(|value| {
            let (name, id) = value.split_once('\t')?;
            let name = name.trim();
            let id = id.trim();
            if name.is_empty() || id.is_empty() {
                None
            } else {
                Some((name.to_string(), id.to_string()))
            }
        })
        .collect()
}

/// Remember which account serves one remote. An empty account id clears that remote.
pub fn write_remote_account(repo: &Path, remote: &str, account_id: &str) -> Result<(), Error> {
    let remote = remote.trim();
    let account_id = account_id.trim();
    if remote.is_empty() || remote.contains(['\n', '\r', '\0', '\t']) || account_id.contains(['\n', '\r', '\0', '\t']) {
        return Err(Error::Rev("remote account".into()));
    }
    let mut pairs = remote_account_overrides(repo);
    pairs.retain(|(name, _)| name != remote);
    if !account_id.is_empty() {
        pairs.push((remote.to_string(), account_id.to_string()));
    }
    let lines: Vec<String> = pairs.iter().map(|(name, id)| format!("{name}\t{id}")).collect();
    rewrite_local_key(repo, "awegit", "remoteAccount", &lines)
}

pub fn write_sign_off(repo: &Path, enabled: bool, format: &str) -> Result<(), Error> {
    if format.contains(['\n', '\r', '\0']) {
        return Err(Error::Rev(format.to_string()));
    }
    let dir = absolute_git_dir(repo)?;
    let path = dir.join("awegit");
    let existing = read_local(&path)?;
    let next = rewrite_sign_off(&existing, enabled, format);
    write_local(&path, &next)
}

/// Stash commit an operation still has to put back. Empty when none is pending.
pub(crate) fn pending_autostash(repo: &Path) -> Option<String> {
    let value = value_key(repo, "autostash", "pending");
    (!value.is_empty()).then_some(value)
}

pub(crate) fn pending_autostash_deletions(repo: &Path) -> Result<Vec<String>, Error> {
    let value = value_key(repo, "autostash", "indexOnly");
    if value.is_empty() { return Ok(Vec::new()); }
    serde_json::from_str(&value).map_err(|error| Error::Git(format!("invalid autostash deletion record: {error}")))
}

pub(crate) fn set_pending_autostash(repo: &Path, oid: Option<&str>, index_only: &[String]) -> Result<(), Error> {
    let values: Vec<String> = oid
        .filter(|value| !value.is_empty())
        .map(|value| vec![value.to_string()])
        .unwrap_or_default();
    let dir = absolute_git_dir(repo)?;
    let path = dir.join("awegit");
    let existing = read_local(&path)?;
    let next = rewrite_key(&existing, "autostash", "pending", &values);
    let deletions = if oid.is_some() && !index_only.is_empty() {
        vec![serde_json::to_string(index_only).map_err(|error| Error::Git(error.to_string()))?]
    } else { Vec::new() };
    write_local(&path, &rewrite_key(&next, "autostash", "indexOnly", &deletions))
}

/// The single revert that must leave its inverse staged after conflict resolution.
pub(crate) fn revert_no_commit(repo: &Path) -> Option<String> {
    let value = value_key(repo, "revert", "noCommit");
    (!value.is_empty()).then_some(value)
}

pub(crate) fn set_revert_no_commit(repo: &Path, rev: Option<&str>) -> Result<(), Error> {
    let values = rev.map(|value| vec![value.to_string()]).unwrap_or_default();
    rewrite_local_key(repo, "revert", "noCommit", &values)
}

fn rewrite_local_key(repo: &Path, section: &str, key: &str, names: &[String]) -> Result<(), Error> {
    let dir = absolute_git_dir(repo)?;
    let path = dir.join("awegit");
    let existing = read_local(&path)?;
    let next = rewrite_key(&existing, section, key, names);
    write_local(&path, &next)
}

fn rewrite_key(text: &str, want_section: &str, want_key: &str, names: &[String]) -> String {
    let mut out = String::new();
    let mut section = String::new();
    let mut saw = false;
    let mut inserted = false;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if let Some(name) = section_name(trimmed) {
            if section == want_section && !inserted {
                push_key(&mut out, want_key, names);
                inserted = true;
            }
            section = name;
            if section == want_section {
                saw = true;
            }
            out.push_str(raw);
            out.push('\n');
            continue;
        }
        if section == want_section {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim() == want_key {
                    continue;
                }
            }
        }
        out.push_str(raw);
        out.push('\n');
    }
    if section == want_section && !inserted {
        push_key(&mut out, want_key, names);
        inserted = true;
    }
    if !saw {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('[');
        out.push_str(want_section);
        out.push_str("]\n");
        push_key(&mut out, want_key, names);
    }
    let _ = inserted;
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn push_key(out: &mut String, key: &str, names: &[String]) {
    for name in names {
        out.push('\t');
        out.push_str(key);
        out.push_str(" = ");
        out.push_str(&quote_config(name));
        out.push('\n');
    }
}

fn rewrite_sign_off(text: &str, enabled: bool, format: &str) -> String {
    let mut out = String::new();
    let mut section = String::new();
    let mut saw = false;
    let mut inserted = false;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if let Some(name) = section_name(trimmed) {
            if section == "signoff" && !inserted {
                push_sign_off(&mut out, enabled, format);
                inserted = true;
            }
            section = name;
            if section == "signoff" {
                saw = true;
            }
            out.push_str(raw);
            out.push('\n');
            continue;
        }
        if section == "signoff" {
            if let Some((key, _)) = trimmed.split_once('=') {
                let key = key.trim();
                if key == "enabled" || key == "format" {
                    continue;
                }
            }
        }
        out.push_str(raw);
        out.push('\n');
    }
    if section == "signoff" && !inserted {
        push_sign_off(&mut out, enabled, format);
        inserted = true;
    }
    if !saw {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("[signoff]\n");
        push_sign_off(&mut out, enabled, format);
    }
    let _ = inserted;
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn push_sign_off(out: &mut String, enabled: bool, format: &str) {
    out.push_str(if enabled {
        "\tenabled = true\n"
    } else {
        "\tenabled = false\n"
    });
    if !format.is_empty() {
        out.push_str("\tformat = ");
        out.push_str(&quote_config(format));
        out.push('\n');
    }
}

pub fn commit_files(repo: &Path, id: &str) -> Result<Vec<FileChange>, Error> {
    let id = check_rev(id)?;
    let (output, truncated) = with_read(|| {
        run_capped(
            repo,
            &[
                "diff-tree",
                "--no-commit-id",
                "--name-status",
                "-z",
                "-r",
                "-M",
                "--root",
                "--diff-merges=first-parent",
                id,
            ],
            8_000_000,
        )
    })?;
    if truncated {
        return Err(capped_output_error(8_000_000));
    }
    Ok(parse_name_status(&output.stdout))
}

// Only consume complete NUL-terminated records: a capped read can end inside a path.
fn nul_records(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split_inclusive(|byte| *byte == 0)
        .filter_map(|record| record.strip_suffix(&[0]))
}

pub(crate) fn parse_name_status(bytes: &[u8]) -> Vec<FileChange> {
    let mut records = nul_records(bytes);
    let mut files = Vec::new();
    while let Some(status) = records.next() {
        let Some(first) = records.next() else { break };
        if first.is_empty() {
            continue;
        }
        let (kind, path, previous) = match status.first() {
            Some(b'R' | b'C') => {
                let Some(path) = records.next() else { break };
                if status[0] == b'R' {
                    (ChangeKind::Renamed, path, Some(String::from_utf8_lossy(first).into_owned()))
                } else {
                    (ChangeKind::Added, path, None)
                }
            }
            Some(b'A') => (ChangeKind::Added, first, None),
            Some(b'D') => (ChangeKind::Deleted, first, None),
            Some(b'U') => (ChangeKind::Conflict, first, None),
            _ => (ChangeKind::Modified, first, None),
        };
        files.push(FileChange {
            path: String::from_utf8_lossy(path).into_owned(),
            kind,
            previous_path: previous,
            submodule_dirty: None,
        });
    }
    files
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameLine {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub author: String,
    pub line: u32,
    pub text: String,
    #[serde(default)]
    pub truncated: bool,
}

pub fn blame_file(repo: &Path, path: &str) -> Result<Vec<BlameLine>, Error> {
    blame_file_range(repo, path, None)
}

#[derive(Serialize)]
pub struct BlameSource { pub text: String, pub version: String, pub truncated: bool }

pub fn blame_source(repo: &Path, path: &str) -> Result<BlameSource, Error> {
    use std::{hash::{Hash, Hasher}, io::Read};
    let path = check_path(path)?;
    let file = std::fs::File::open(repo.join(path)).map_err(|source| Error::Read { path: path.to_string(), source })?;
    let mut bytes = Vec::new();
    file.take(2_000_001).read_to_end(&mut bytes).map_err(|source| Error::Read { path: path.to_string(), source })?;
    let truncated = bytes.len() > 2_000_000;
    bytes.truncate(2_000_000);
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    run_output(repo, &["rev-parse", "HEAD"])?.stdout.hash(&mut hash); bytes.hash(&mut hash);
    Ok(BlameSource { text: String::from_utf8_lossy(&bytes).into_owned(), version: format!("{:016x}", hash.finish()), truncated })
}

pub fn blame_file_range(repo: &Path, path: &str, range: Option<(usize, usize)>) -> Result<Vec<BlameLine>, Error> {
    let path = check_path(path)?;
    let range_arg = range.map(|(start, end)| format!("{},{}", start.max(1), end.max(start).min(100_000)));
    let mut args = vec!["--literal-pathspecs", "blame", "--porcelain"];
    if let Some(range) = &range_arg { args.extend(["-L", range]); }
    args.extend(["--", path]);
    let (output, capped) = with_read(|| {
        run_capped(
            repo,
            &args,
            8_000_000,
        )
    })?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = Vec::new();
    let mut id = String::new();
    let mut summary = String::new();
    let mut author = String::new();
    let mut line_no = 0_u32;
    let mut metadata = BTreeMap::<String, (String, String)>::new();
    for raw in text.lines() {
        if raw.starts_with('\t') {
            metadata.entry(id.clone()).or_insert_with(|| (author.clone(), summary.clone()));
            let short_id = id.chars().take(7).collect();
            lines.push(BlameLine {
                id: id.clone(),
                short_id,
                summary: summary.clone(),
                author: author.clone(),
                line: line_no,
                text: raw[1..].to_string(),
                truncated: false,
            });
            continue;
        }
        if raw.len() >= 40
            && raw.as_bytes()[..40]
                .iter()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            let mut parts = raw.split_whitespace();
            id = parts.next().unwrap_or("").to_string();
            // --porcelain omits author/summary once it has described this commit.
            (author, summary) = metadata.get(&id).cloned().unwrap_or_default();
            let _original = parts.next();
            line_no = parts.next().unwrap_or("0").parse().unwrap_or(line_no);
            continue;
        }
        if let Some(value) = raw.strip_prefix("summary ") {
            summary = value.to_string();
        } else if let Some(value) = raw.strip_prefix("author ") {
            author = value.to_string();
        }
    }
    if capped {
        lines.push(BlameLine {
            id: String::new(),
            short_id: String::new(),
            summary: String::new(),
            author: String::new(),
            line: 0,
            text: "…".into(),
            truncated: true,
        });
    }
    Ok(lines)
}

pub fn show_commit_file(repo: &Path, id: &str, path: &str) -> Result<FileDiff, Error> {
    show_commit_file_with(repo, id, path, 3, false)
}

pub fn show_commit_file_with(
    repo: &Path,
    id: &str,
    path: &str,
    context: u32,
    ignore_space: bool,
) -> Result<FileDiff, Error> {
    let id = check_rev(id)?;
    let path = check_path(path)?;
    let unified = format!("--unified={}", context.min(1_000_000));
    let (output, capped) = with_read(|| {
        let mut args = vec![
            "--literal-pathspecs",
            "show",
            "--no-ext-diff",
            "--no-color",
            unified.as_str(),
        ];
        if ignore_space {
            args.push("--ignore-all-space");
        }
        args.extend(["--format=", "--diff-merges=first-parent", id, "--", path]);
        run_capped(repo, &args, 8_000_000)
    })?;
    let mut parsed = parse_diff(path, false, &String::from_utf8_lossy(&output.stdout));
    parsed.truncated |= capped;
    if parsed.binary {
        parsed.old_bytes = spec_size(repo, &format!("{id}^1:{path}"));
        parsed.new_bytes = spec_size(repo, &format!("{id}:{path}"));
    }
    Ok(parsed)
}

/// Files that differ between two revisions.
pub fn compare_files(repo: &Path, from: &str, to: &str) -> Result<Vec<FileChange>, Error> {
    let from = check_rev(from)?;
    let to = check_rev(to)?;
    let (output, truncated) = with_read(|| {
        run_capped(
            repo,
            &["diff", "--name-status", "-z", "-r", "-M", from, to],
            8_000_000,
        )
    })?;
    if truncated {
        return Err(capped_output_error(8_000_000));
    }
    Ok(parse_name_status(&output.stdout))
}

/// Staged file names and diff, the current branch, and the last five subjects.
/// Fake-ignored paths are filtered before reading diff text, without changing the index.
pub fn prompt_facts(repo: &Path, fakeignore: bool) -> Result<(String, String, String, String), Error> {
    let (files, diff) = prompt_changes(repo, fakeignore)?;
    let branch = run(repo, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default();
    let branch = if branch.is_empty() {
        "HEAD".to_string()
    } else {
        branch
    };
    let recent = run(repo, &["log", "-5", "--format=%s"])
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default();
    Ok((files, branch, recent, diff))
}

fn prompt_changes(repo: &Path, fakeignore: bool) -> Result<(String, String), Error> {
    with_read(|| {
        let root = crate::discover(repo).unwrap_or_else(|| repo.to_path_buf());
        // Treat both sides of a rename separately so an ignored source or destination
        // cannot enter the prompt through the other side's diff.
        let output = run(
            &root,
            &["diff", "--cached", "--name-status", "-z", "--no-renames", "--no-relative", "--"],
        )?;
        let mut changes = parse_name_status(&output.stdout);
        crate::hide_scratch(&mut changes);
        if fakeignore {
            let opened = crate::open_repo(&root)?;
            crate::fakeignore::conceal(&root, &opened, &mut changes, &mut Vec::new());
        }

        let files = changes.iter().map(|change| change.path.as_str()).collect::<Vec<_>>().join("\n");
        let mut diff = Vec::new();
        const LIMIT: usize = 1_000_000;
        // Bound command-line length on Windows and share the output limit across batches.
        for chunk in changes.chunks(32) {
            if diff.len() >= LIMIT {
                break;
            }
            let mut args = vec![
                "--literal-pathspecs", "diff", "--cached", "--no-color", "--no-ext-diff",
                "--no-textconv", "--no-renames", "--no-relative", "--",
            ];
            args.extend(chunk.iter().map(|change| change.path.as_str()));
            let (output, _) = run_capped(&root, &args, LIMIT - diff.len())?;
            diff.extend_from_slice(&output.stdout);
        }
        Ok((files, String::from_utf8_lossy(&diff).into_owned()))
    })
}

pub fn compare_file(
    repo: &Path,
    from: &str,
    to: &str,
    path: &str,
    context: u32,
    ignore_space: bool,
) -> Result<FileDiff, Error> {
    let from = check_rev(from)?;
    let to = check_rev(to)?;
    let path = check_path(path)?;
    let unified = format!("--unified={}", context.min(1_000_000));
    let (output, capped) = with_read(|| {
        let mut args = vec![
            "--literal-pathspecs",
            "diff",
            "--no-ext-diff",
            "--no-color",
            unified.as_str(),
        ];
        if ignore_space {
            args.push("--ignore-all-space");
        }
        args.extend([from, to, "--", path]);
        run_capped(repo, &args, 8_000_000)
    })?;
    let mut parsed = parse_diff(path, false, &String::from_utf8_lossy(&output.stdout));
    parsed.truncated |= capped;
    if parsed.binary {
        parsed.old_bytes = spec_size(repo, &format!("{from}:{path}"));
        parsed.new_bytes = spec_size(repo, &format!("{to}:{path}"));
    }
    Ok(parsed)
}

/// Whether `id` really exists and is reachable from the current HEAD.
pub fn commit_on_branch(repo: &Path, id: &str) -> Result<bool, Error> {
    let id = check_rev(id)?;
    if !has_head(repo)? {
        return Ok(false);
    }
    // Staging cancels reads for the repository. A baseline check killed mid-flight
    // would read as "not on branch" and close the cumulative view, so keep this
    // tiny check outside the read scope.
    Ok(crate::ops::is_ancestor(repo, id, "HEAD"))
}

/// Net changes from `base` to the working tree, including staged, unstaged, and untracked files.
pub fn baseline_files(repo: &Path, base: &str) -> Result<Vec<FileChange>, Error> {
    let base = check_rev(base)?;
    if !commit_on_branch(repo, base)? {
        return Err(Error::Git("baseline is not on the current branch".into()));
    }
    with_read(|| {
        let (output, truncated) = run_capped(
            repo,
            &["diff", "--name-status", "-z", "-r", "-M", base],
            8_000_000,
        )?;
        if truncated {
            return Err(capped_output_error(8_000_000));
        }
        let mut files = parse_name_status(&output.stdout);
        let mut known: HashSet<String> = files.iter().map(|file| file.path.clone()).collect();
        known.extend(files.iter().filter_map(|file| file.previous_path.clone()));
        let output = run(repo, &["ls-files", "--others", "--exclude-standard", "-z"])?;
        for path in porcelain_z_paths(&output.stdout)? {
            if !known.contains(&path) {
                files.push(FileChange {
                    path,
                    kind: ChangeKind::Untracked,
                    previous_path: None,
                    submodule_dirty: None,
                });
            }
        }
        Ok(files)
    })
}

/// Net changes from `base` to the working tree, with `.fakeignore` matches left out when asked.
pub fn baseline_files_with(repo: &Path, base: &str, fake_ignore: bool) -> Result<Vec<FileChange>, Error> {
    let mut files = baseline_files(repo, base)?;
    if fake_ignore && !files.is_empty() {
        let root = crate::discover(repo).unwrap_or_else(|| repo.to_path_buf());
        if let Ok(opened) = gix::open(&root) {
            crate::fakeignore::conceal(&root, &opened, &mut files, &mut Vec::new());
        }
    }
    Ok(files)
}

/// Commits from `base` to HEAD that touched `file`, newest first.
pub fn baseline_file_history(repo: &Path, base: &str, file: &str) -> Result<Vec<CommitRow>, Error> {
    let base = check_rev(base)?;
    if !commit_on_branch(repo, base)? {
        return Err(Error::Git("baseline is not on the current branch".into()));
    }
    let file = check_path(file)?;
    let range = format!("{base}..HEAD");
    with_read(|| {
        let (output, truncated) = run_capped(
            repo,
            &[
                "--literal-pathspecs",
                "log",
                "-z",
                "--date-order",
                "--pretty=format:%H%x1f%P%x1f%an%x1f%ar%x1f%s%x1f%D%x1f%at%x1f%ae",
                &range,
                "--",
                file,
            ],
            16_000_000,
        )?;
        if truncated {
            return Err(capped_output_error(16_000_000));
        }
        Ok(parse_commits(&String::from_utf8_lossy(&output.stdout)))
    })
}

pub fn in_progress(repo: &Path) -> Result<Option<InProgress>, Error> {
    in_progress_in(&absolute_git_dir(repo)?)
}

pub(crate) fn in_progress_in(dir: &Path) -> Result<Option<InProgress>, Error> {
    let exists = |name: &str| dir.join(name).exists();
    if exists("rebase-apply/applying") {
        return Ok(Some(InProgress::Am));
    }
    if exists("rebase-merge") || exists("rebase-apply") {
        return Ok(Some(InProgress::Rebase));
    }
    if exists("MERGE_HEAD") {
        return Ok(Some(InProgress::Merge));
    }
    if exists("CHERRY_PICK_HEAD") {
        return Ok(Some(InProgress::CherryPick));
    }
    if exists("REVERT_HEAD") {
        return Ok(Some(InProgress::Revert));
    }
    // An external `git commit` clears *_HEAD but leaves the remaining queue.
    // Keep Continue/Skip/Abort available until Git finishes the sequencer.
    let todo_path = dir.join("sequencer/todo");
    match std::fs::read_to_string(&todo_path) {
        Ok(todo) => {
            for line in todo.lines() {
                match line.split_whitespace().next() {
                    Some("pick") => return Ok(Some(InProgress::CherryPick)),
                    Some("revert") => return Ok(Some(InProgress::Revert)),
                    _ => {}
                }
            }
            return Err(Error::Git("Git sequencer is still present, but its todo list has no supported operation".into()));
        }
        Err(source) if source.kind() == std::io::ErrorKind::NotFound && !exists("sequencer") => {}
        Err(source) => return Err(Error::Read { path: todo_path.display().to_string(), source }),
    }
    Ok(None)
}

fn local_branches(repo: &Path) -> Result<Vec<BranchRow>, Error> {
    let has_checkout = !crate::open_repo(repo).is_ok_and(|repo| repo.is_bare());
    // Each upstream atom makes Git resolve tracking configuration for every
    // branch. Include global and conditional config, and keep Git's full
    // tracking calculation whenever any branch has a configured upstream.
    let plain = run_output(repo, &["config", "--get-regexp", r"^branch\..*\.merge$"])
        .is_ok_and(|output| output.status.code() == Some(1) && output.stderr.is_empty());
    let format = if plain {
        "--format=%(refname:lstrip=2)%09%09%09%(HEAD)"
    } else {
        "--format=%(refname:lstrip=2)%09%(upstream:short)%09%(upstream:track)%09%(HEAD)%09%(upstream)"
    };
    let output = run(repo, &["for-each-ref", format, "refs/heads"])?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut branches = Vec::new();
    for line in text.lines() {
        let mut fields = line.split('\t');
        let name = fields.next().unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let upstream = fields
            .next()
            .filter(|item| !item.is_empty())
            .map(str::to_string);
        let track = fields.next().unwrap_or("");
        let head = fields.next().unwrap_or("");
        let remote_upstream = fields.next()
            .and_then(|reference| reference.strip_prefix("refs/remotes/"))
            .map(str::to_string);
        let (ahead, behind) = parse_track(track);
        branches.push(BranchRow {
            name,
            upstream,
            remote_upstream,
            ahead,
            behind,
            current: has_checkout && head == "*",
        });
    }
    if has_checkout && !branches.iter().any(|branch| branch.current) {
        if let Some(name) = crate::current_branch(repo)? {
            let at = branches.partition_point(|branch| branch.name < name);
            branches.insert(at, BranchRow {
                name,
                upstream: None,
                remote_upstream: None,
                ahead: 0,
                behind: 0,
                current: true,
            });
        }
    }
    Ok(branches)
}

fn remote_urls(repo: &Path) -> Result<Vec<RemoteRow>, Error> {
    let output = run(repo, &["remote", "-v"])?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut rows: Vec<RemoteRow> = Vec::new();
    for line in text.lines() {
        let Some((name, entry)) = line.split_once('\t') else { continue };
        // Partial clones append a filter such as " [blob:none]" after "(fetch)".
        let Some((url, suffix)) = entry.rsplit_once(" (fetch)") else { continue };
        if !suffix.is_empty() && !(suffix.starts_with(" [") && suffix.ends_with(']')) {
            continue;
        }
        rows.push(RemoteRow {
            name: name.to_string(),
            url: Some(url.to_string()),
            head: None,
            branches: Vec::new(),
        });
    }
    Ok(rows)
}

fn tags(repo: &Path) -> Result<Vec<TagRow>, Error> {
    let output = run(
        repo,
        &[
            "for-each-ref",
            "--sort=-creatordate",
            "--format=%(refname:lstrip=2)%09%(objectname:short)",
            "refs/tags",
        ],
    )?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .filter_map(|line| {
            let (name, id) = line.split_once('\t')?;
            if name.is_empty() {
                None
            } else {
                Some(TagRow {
                    name: name.to_string(),
                    id: id.to_string(),
                })
            }
        })
        .collect())
}

fn stashes(repo: &Path) -> Result<Vec<StashRow>, Error> {
    if crate::open_repo(repo).is_ok_and(|opened| {
        opened.is_bare() || matches!(opened.try_find_reference("refs/stash"), Ok(None))
    }) {
        return Ok(Vec::new());
    }
    let output = run(
        repo,
        &["stash", "list", "--pretty=format:%H%x09%P%x09%gd%x09%gs"],
    )?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\t');
            let id = parts.next()?.to_string();
            let parents = parts.next()?.to_string();
            let name = parts.next()?.to_string();
            let summary = parts.next()?.to_string();
            let parent = parents.split_whitespace().next().unwrap_or("").to_string();
            Some(StashRow {
                name,
                summary,
                id,
                parent,
            })
        })
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReflogRow {
    pub id: String,
    pub short_id: String,
    pub selector: String,
    pub summary: String,
}

/// Recent HEAD movements. `selector` is a name such as `HEAD@{0}`.
pub fn reflog(repo: &Path, limit: usize) -> Result<Vec<ReflogRow>, Error> {
    reflog_page(repo, limit, 0)
}

pub fn reflog_page(repo: &Path, limit: usize, offset: usize) -> Result<Vec<ReflogRow>, Error> {
    let limit = limit.clamp(1, 2000);
    let output = run(
        repo,
        &[
            "reflog",
            &format!("--skip={}", offset.min(100_000)),
            &format!("-n{limit}"),
            "--format=%H%x09%h%x09%gd%x09%gs",
        ],
    )?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\t');
            Some(ReflogRow {
                id: parts.next()?.to_string(),
                short_id: parts.next()?.to_string(),
                selector: parts.next()?.to_string(),
                summary: parts.next().unwrap_or("").to_string(),
            })
        })
        .collect())
}

/// Paths in the tree of `rev`.
pub fn commit_tree(repo: &Path, rev: &str) -> Result<Vec<String>, Error> {
    let rev = check_rev(rev)?;
    let (output, truncated) =
        with_read(|| run_capped(repo, &["ls-tree", "-r", "--name-only", "-z", rev], 8_000_000))?;
    if truncated {
        return Err(capped_output_error(8_000_000));
    }
    Ok(nul_records(&output.stdout)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSummary {
    pub path: String,
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    pub commits: u32,
    pub branches: u32,
    pub last_summary: String,
    pub last_when: String,
}

/// Lightweight facts for the repository list. Missing upstream leaves ahead and behind at zero.
pub fn repository_summary(repo: &Path) -> Result<RepoSummary, Error> {
    let branch =
        String::from_utf8_lossy(&run(repo, &["rev-parse", "--abbrev-ref", "HEAD"])?.stdout)
            .trim()
            .to_string();
    let commits = parse_count(&run(repo, &["rev-list", "--count", "HEAD"])?.stdout);
    let branches = run(repo, &["branch", "--list"])
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count() as u32
        })
        .unwrap_or(0);
    let (ahead, behind) = run_output(
        repo,
        &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
    )
    .ok()
    .filter(|output| output.status.success())
    .map(|output| {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut parts = text.split_whitespace();
        (
            parse_count(parts.next().unwrap_or("0").as_bytes()),
            parse_count(parts.next().unwrap_or("0").as_bytes()),
        )
    })
    .unwrap_or((0, 0));
    let last = run(repo, &["log", "-1", "--format=%s%x09%ar"]).ok();
    let last_text = last
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default();
    let (last_summary, last_when) = last_text
        .split_once('\t')
        .unwrap_or((last_text.as_str(), ""));
    Ok(RepoSummary {
        path: repo.display().to_string(),
        branch,
        ahead,
        behind,
        commits,
        branches,
        last_summary: last_summary.to_string(),
        last_when: last_when.to_string(),
    })
}

fn parse_count(bytes: &[u8]) -> u32 {
    String::from_utf8_lossy(bytes).trim().parse().unwrap_or(0)
}

/// Files that would conflict if HEAD were rebased onto `onto`. An empty list means a clean replay.
pub fn rebase_conflicts(repo: &Path, onto: &str) -> Result<Vec<String>, Error> {
    let preview = crate::flow::preview(repo, onto, true, &[])?;
    if !preview.detail.is_empty() && !(preview.detail == "conditional-after-conflict-or-limit" && preview.steps.iter().any(|step| step.state == "conflict")) {
        return Err(Error::Git(preview.detail));
    }
    Ok(preview.steps.into_iter().flat_map(|step| step.files).collect())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LfsLockRow {
    pub path: String,
    pub owner: String,
}

/// True when `git lfs` runs. Checked once per process.
pub fn lfs_available(repo: &Path) -> bool {
    *LFS_INSTALLED.get_or_init(|| {
        run_output(repo, &["lfs", "version"])
            .map(|output| output.status.success())
            .unwrap_or(false)
    })
}

/// Locked LFS paths. An unavailable `git lfs` is reported as not available rather than a failure.
pub fn lfs_locks(repo: &Path) -> Result<(bool, Vec<LfsLockRow>), Error> {
    if !lfs_available(repo) {
        return Ok((false, Vec::new()));
    }
    let output = run_output(repo, &["lfs", "locks"])?;
    if !output.status.success() {
        return Ok((true, Vec::new()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let rows = text
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.to_ascii_lowercase().starts_with("path"))
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let path = parts.next()?.to_string();
            let owner = parts.next().unwrap_or("").to_string();
            Some(LfsLockRow { path, owner })
        })
        .collect();
    Ok((true, rows))
}

/// Paths from `paths` that ignore rules exclude. Tracked files are never reported. Paths are relative to the work tree.
pub fn ignored_paths(repo: &Path, paths: &[String]) -> Vec<String> {
    if paths.is_empty() {
        return Vec::new();
    }
    // Fresh stacks see index and all ignore-rule changes without a long-lived cache.
    // Keep porcelain as a fallback for repositories gitoxide cannot read.
    if let Some(ignored) = ignored_paths_native(repo, paths) {
        return ignored;
    }
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_bytes());
        input.push(0);
    }
    let Ok(output) = run_stdin_output(repo, &["check-ignore", "-z", "--stdin"], &input) else {
        return Vec::new();
    };
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect()
}

fn ignored_paths_native(path: &Path, paths: &[String]) -> Option<Vec<String>> {
    let repo = crate::open_repo(path).ok()?;
    // gitoxide 0.73 builds info/exclude from git_dir rather than common_dir.
    if repo.git_dir() != repo.common_dir() { return None; }
    let index = repo.index_or_empty().ok()?;
    let ignore_case = repo.config_snapshot().boolean("core.ignorecase").unwrap_or(false);
    let mut icase = None;
    let mut excludes = repo.excludes(&index, None, Default::default()).ok()?;
    let mut ignored = Vec::new();
    for path in paths {
        if index.entry_by_path(gix::bstr::BStr::new(path.as_bytes())).is_some() {
            continue;
        }
        let mode = std::fs::symlink_metadata(repo.workdir().unwrap_or_else(|| repo.git_dir()).join(path)).is_ok_and(|meta| meta.is_dir())
            .then_some(gix::index::entry::Mode::DIR);
        if excludes.at_path(path, mode).ok()?.is_excluded() {
            if ignore_case && index.entry_by_path_icase(gix::bstr::BStr::new(path.as_bytes()), true, icase.get_or_insert_with(|| index.prepare_icase_backing())).is_some() { continue; }
            ignored.push(path.clone());
        }
    }
    Some(ignored)
}

/// Gitlinks named in `.gitmodules`. `git submodule status` also describes each commit, which costs
/// about half a second on Windows, so the index and each checkout are read directly instead.
fn submodules(repo: &Path) -> Result<Vec<SubmoduleRow>, Error> {
    submodules_with_config(repo).map(|(rows, _)| rows)
}

pub(crate) fn submodules_with_config(
    repo: &Path,
) -> Result<(Vec<SubmoduleRow>, BTreeMap<String, crate::submodule::ModuleConfig>), Error> {
    use crate::submodule::{config_key, module_config, ModuleConfig};

    let opened = crate::open_repo(repo)?;
    let index = opened.index_or_empty().map_err(|error| Error::Git(error.to_string()))?;
    let mut links = BTreeMap::<String, [Option<String>; 4]>::new();
    for entry in index.entries() {
        if entry.mode == gix::index::entry::Mode::COMMIT {
            let path = entry.path(&index).to_string();
            links.entry(path).or_default()[entry.stage_raw() as usize] = Some(entry.id.to_string());
        }
    }
    if links.is_empty() {
        return Ok((Vec::new(), BTreeMap::new()));
    }
    let (config, parse_error) = if repo.join(".gitmodules").is_file() {
        match module_config(repo, &["--file", ".gitmodules"]) {
            Ok(config) => (config, None),
            Err(error) => (BTreeMap::new(), Some(error.to_string())),
        }
    } else {
        (BTreeMap::new(), None)
    };
    let parent_branch = crate::current_branch(repo)?.unwrap_or_default();
    let mut rows = Vec::with_capacity(links.len());
    for (path, [staged, base, ours, theirs]) in links {
        let conflict = [base, ours, theirs];
        let conflict = conflict.iter().any(Option::is_some).then_some(conflict);
        let recorded = staged.unwrap_or_default();
        let checkout = crate::cli::check_path(&path).ok().map(|path| repo.join(path));
        let present = checkout.as_ref().is_some_and(|path| path.join(".git").symlink_metadata().is_ok());
        let head = checkout.filter(|_| present).and_then(|checkout| checked_out(&checkout));
        let ready = head.is_some();
        let (branch, id) = head.unwrap_or_default();
        let module = config.get(&path);
        let configured = module.map_or("", |module: &ModuleConfig| module.branch.as_str());
        let inherits_branch = configured == ".";
        let configured_branch = if inherits_branch { parent_branch.clone() } else { configured.into() };
        let config_error = if parse_error.is_some() {
            parse_error.clone()
        } else if module.is_none_or(|module| module.url.is_empty()) {
            Some("Missing path or URL in .gitmodules / .gitmodules 缺少对应路径或 URL".into())
        } else {
            None
        };
        rows.push(SubmoduleRow {
            config_key: config_key(module, &parent_branch),
            path,
            id,
            recorded,
            conflict,
            branch,
            configured_branch,
            inherits_branch,
            ready,
            broken_checkout: present && !ready,
            config_error,
        });
    }
    Ok((rows, config))
}

fn checked_out(dir: &Path) -> Option<(String, String)> {
    if let Some(head) = head_from_files(dir) {
        return Some(head);
    }
    git_dir_of(dir)?.is_dir().then_some(())?;
    let repo = gix::open(dir).ok()?;
    let branch = repo
        .head()
        .ok()?
        .referent_name()
        .map(|name| name.shorten().to_string())
        .unwrap_or_default();
    let id = repo.head_id().ok()?.to_string();
    Some((branch, id))
}

/// Branch and commit of `HEAD`, read without opening the whole repository. Submodule refs are
/// small, and doing this for every gitlink on each refs refresh was the dominant cost.
fn head_from_files(dir: &Path) -> Option<(String, String)> {
    let git_dir = git_dir_of(dir)?;
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    let (branch, candidate) = match head.strip_prefix("ref:") {
        Some(name) => {
            let name = name.trim();
            (
                name.strip_prefix("refs/heads/").unwrap_or_default().to_string(),
                read_ref(&git_dir, name)?,
            )
        }
        None => (String::new(), head.to_string()),
    };
    let id = candidate.split_whitespace().next().unwrap_or("");
    crate::submodule::valid_oid(id).then(|| (branch, id.to_string()))
}

pub(crate) fn git_dir_of(dir: &Path) -> Option<PathBuf> {
    let dot = dir.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let line = text.lines().find(|line| !line.trim().is_empty())?;
    let rest = line.trim().strip_prefix("gitdir:")?.trim();
    if rest.is_empty() { return None; }
    let path = PathBuf::from(rest);
    Some(if path.is_absolute() {
        path
    } else {
        dir.join(path)
    })
}

fn read_ref(git_dir: &Path, name: &str) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(git_dir.join(name)) {
        return Some(text);
    }
    let common = std::fs::read_to_string(git_dir.join("commondir"))
        .ok()
        .map(|text| {
            let path = PathBuf::from(text.trim());
            if path.is_absolute() {
                path
            } else {
                git_dir.join(path)
            }
        })
        .unwrap_or_else(|| git_dir.to_path_buf());
    if let Ok(text) = std::fs::read_to_string(common.join(name)) {
        return Some(text);
    }
    let packed = std::fs::read_to_string(common.join("packed-refs")).ok()?;
    packed
        .lines()
        .filter(|line| !line.starts_with(['#', '^']))
        .find_map(|line| {
            let (id, path) = line.split_once(' ')?;
            (path.trim() == name).then(|| id.to_string())
        })
}

fn parse_track(text: &str) -> (u32, u32) {
    let mut ahead = 0;
    let mut behind = 0;
    for part in text.trim().trim_matches(['[', ']']).split(',') {
        let part = part.trim();
        if let Some(number) = part.strip_prefix("ahead ") {
            ahead = number.parse().unwrap_or(0);
        } else if let Some(number) = part.strip_prefix("behind ") {
            behind = number.parse().unwrap_or(0);
        }
    }
    (ahead, behind)
}

fn parse_decoration(text: &str) -> Vec<String> {
    const MAX_REFS: usize = 32;
    const MAX_REF_CHARS: usize = 120;
    let mut names: Vec<String> = Vec::new();
    for item in text
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
    {
        // `origin/HEAD -> origin/main` and bare `origin/HEAD` alias a remote
        // branch that is already decorated on the same commit.
        let source = item
            .split_once("->")
            .or_else(|| item.split_once('→'))
            .map(|(source, _)| source.trim())
            .unwrap_or(item);
        if source != "HEAD" && source.ends_with("/HEAD") {
            continue;
        }
        let name = clean_ref(item);
        if name.is_empty() || name == "HEAD" || name.ends_with("/HEAD") {
            continue;
        }
        if !names.iter().any(|seen| seen == name) {
            names.push(name.to_string());
        }
        if names.len() >= MAX_REFS {
            break;
        }
    }
    names
        .into_iter()
        .map(|item| {
            if item.chars().count() <= MAX_REF_CHARS {
                item
            } else {
                let mut short: String = item.chars().take(MAX_REF_CHARS).collect();
                short.push('…');
                short
            }
        })
        .collect()
}

fn clean_ref(item: &str) -> &str {
    let item = item.strip_prefix("tag:").map(str::trim).unwrap_or(item);
    if let Some((_, name)) = item.split_once("->") {
        name.trim()
    } else if let Some((_, name)) = item.split_once('→') {
        name.trim()
    } else {
        item
    }
}

fn assign_lanes(commits: &mut [CommitRow]) {
    use std::collections::{BTreeSet, HashMap};

    /// Lane slots with an index by commit id and the set of free slots, so each
    /// lookup stays cheap on histories with tens of thousands of commits.
    #[derive(Default)]
    struct Lanes {
        slots: Vec<Option<String>>,
        by_id: HashMap<String, BTreeSet<usize>>,
        free: BTreeSet<usize>,
    }

    impl Lanes {
        fn set(&mut self, lane: usize, value: Option<String>) {
            if let Some(old) = self.slots[lane].take() {
                if let Some(lanes) = self.by_id.get_mut(&old) {
                    lanes.remove(&lane);
                    if lanes.is_empty() {
                        self.by_id.remove(&old);
                    }
                }
            }
            match &value {
                Some(id) => {
                    self.free.remove(&lane);
                    self.by_id.entry(id.clone()).or_default().insert(lane);
                }
                None => {
                    self.free.insert(lane);
                }
            }
            self.slots[lane] = value;
        }

        /// Put `id` in the lowest free slot, or in a new one.
        fn place(&mut self, id: &str) -> usize {
            let lane = match self.free.iter().next().copied() {
                Some(free) => free,
                None => {
                    self.slots.push(None);
                    self.slots.len() - 1
                }
            };
            self.set(lane, Some(id.to_string()));
            lane
        }
    }

    let mut lanes = Lanes::default();
    for commit in commits.iter_mut() {
        let found = lanes
            .by_id
            .get(commit.id.as_str())
            .and_then(|set| set.iter().next().copied());
        let lane = match found {
            Some(lane) => lane,
            None => lanes.place(&commit.id),
        };
        commit.lane = lane as u32;
        match commit.parents.first() {
            Some(parent) => lanes.set(lane, Some(parent.clone())),
            None => lanes.set(lane, None),
        }
        for parent in commit.parents.iter().skip(1) {
            lanes.place(parent);
        }
    }
}

#[cfg(test)]
mod locate_tests {
    use super::*;
    use std::fs;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn git(path: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?} {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn grows_the_page_until_the_old_branch_is_in_it() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("awegit-locate-{nanos}"));
        fs::create_dir_all(&path).unwrap();
        git(&path, &["init", "-b", "main"]);
        git(&path, &["config", "user.name", "Test"]);
        git(&path, &["config", "user.email", "t@e.com"]);
        git(&path, &["config", "commit.gpgsign", "false"]);
        git(&path, &["config", "core.hooksPath", ".git/no-hooks"]);
        git(&path, &["commit", "--allow-empty", "-m", "base"]);
        git(&path, &["branch", "buried"]);
        let buried = String::from_utf8_lossy(
            &Command::new("git")
                .current_dir(&path)
                .args(["rev-parse", "buried"])
                .output()
                .unwrap()
                .stdout,
        )
        .trim()
        .to_string();
        for i in 0..24 {
            git(
                &path,
                &["commit", "--allow-empty", "-m", &format!("feat: later {i}")],
            );
        }
        let found = locate_ref_from(&path, "buried", false, 8).unwrap();
        let _ = fs::remove_dir_all(&path);
        assert_eq!(found.id, buried);
        assert!(found.commits.len() > 8, "{}", found.commits.len());
        assert!(found.commits.iter().any(|commit| commit.id == buried));
    }
}
