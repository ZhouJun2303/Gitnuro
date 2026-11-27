//! Conservative fetch-first pulls. Unusual pull policies stay with native Git.

use std::{collections::HashMap, path::Path};

/// Small metadata snapshot for deciding whether the UI needs refs/history again.
/// It deliberately contains no worktree status and is never logged or serialized.
#[derive(PartialEq, Eq)]
pub struct RefreshState {
    head: String,
    refs: HashMap<gix::refs::FullName, gix::refs::Target>,
    config: String,
    metadata: Vec<(String, Option<Vec<u8>>)>,
}

impl RefreshState {
    /// HEAD moved, so the work tree, index, and history changed too.
    pub fn head(&self) -> &str {
        &self.head
    }
}

fn head_state(repo: &gix::Repository) -> Option<String> {
    let head = repo.head().ok()?;
    Some(format!("{:?}:{}", head.referent_name(), head.id()?))
}

pub fn current_head(path: &Path) -> Option<String> {
    head_state(&crate::open_repo(path).ok()?)
}

pub fn refresh_state(path: &Path) -> Option<RefreshState> {
    let repo = crate::open_repo(path).ok()?;
    // Submodule HEADs can change without moving parent refs.
    if path.join(".gitmodules").try_exists().ok()? { return None; }
    let head = head_state(&repo)?;
    let mut refs = HashMap::new();
    for reference in repo.references().ok()?.all().ok()? {
        let reference = reference.ok()?.detach();
        refs.insert(reference.name, reference.target);
    }
    let read = |file: &Path| -> Option<Option<Vec<u8>>> {
        match std::fs::read(file) {
            Ok(bytes) => Some(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(None),
            Err(_) => None,
        }
    };
    let mut metadata = Vec::new();
    for name in ["awegit", "gitnuro"] { metadata.push((name.into(), read(&repo.git_dir().join(name))?)); }
    // Stash entries are reflog records: dropping a duplicate can leave refs/stash
    // at the same commit while changing the list the UI must display.
    metadata.push(("stash-reflog".into(), read(&repo.common_dir().join("logs/refs/stash"))?));
    match std::fs::read_dir(repo.common_dir().join("worktrees")) {
        Ok(entries) => for entry in entries {
            let entry = entry.ok()?;
            for name in ["HEAD", "gitdir", "commondir", "locked", "config.worktree"] {
                metadata.push((format!("{}/{name}", entry.file_name().to_string_lossy()), read(&entry.path().join(name))?));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(_) => return None,
    }
    metadata.sort_by(|left, right| left.0.cmp(&right.0));
    Some(RefreshState { head, refs, config: repo.config_snapshot().to_string(), metadata })
}

pub(crate) fn has_replacements(repo: &gix::Repository) -> Option<bool> {
    Some(repo.references().ok()?.prefixed("refs/replace/").ok()?.next().transpose().ok()?.is_some())
}

pub(crate) struct Prepared {
    pub head: String,
    branch: String,
    pub remote: String,
    pub remote_branch: String,
    config: String,
}

pub(crate) fn prepare(path: &Path, explicit: Option<(&str, &str)>) -> Option<Prepared> {
    let repo = crate::open_repo(path).ok()?;
    // Native pull also coordinates recursive submodule updates and shallow history.
    if repo.git_dir() != repo.common_dir() || repo.is_shallow() { return None; }
    let index = repo.index_or_empty().ok()?;
    if index.entries().iter().any(|entry| entry.mode == gix::index::entry::Mode::COMMIT) { return None; }
    let head_ref = repo.head().ok()?;
    let branch = head_ref.referent_name()?.as_bstr().to_string();
    let name = branch.strip_prefix("refs/heads/")?;
    let head = head_ref.id()?.detach();
    let config = repo.config_snapshot();
    // An implicit fetch-all may apply another remote's refspec to local HEAD.
    // Native pull coordinates the corresponding worktree update under protection.
    if config.boolean("fetch.all").unwrap_or(false) { return None; }
    let remote = config.string(format!("branch.{name}.remote"))?.to_string();
    if remote == "." || crate::cli::check_name(&remote).is_err() { return None; }
    let merges = config.strings(format!("branch.{name}.merge"))?;
    if merges.len() != 1 { return None; }
    let merge = merges[0].to_string();
    let remote_branch = merge.strip_prefix("refs/heads/")?.to_string();
    crate::cli::check_name(&remote_branch).ok()?;
    if explicit.is_some_and(|(given_remote, given_branch)| given_remote != remote || given_branch != remote_branch) { return None; }
    let specs = config.strings(format!("remote.{remote}.fetch"))?;
    let expected = format!("+refs/heads/*:refs/remotes/{remote}/*");
    if specs.len() != 1 || specs[0].as_ref() != gix::bstr::BStr::new(expected.as_bytes()) { return None; }
    let mut tracking = repo.find_reference(format!("refs/remotes/{remote}/{remote_branch}").as_str()).ok()?;
    let tracking = tracking.peel_to_id_in_place().ok()?.detach();
    // Do not bypass signature checks, no-ff merges, strategies, or recursive policies.
    for key in ["pull.ff", "merge.ff"] {
        if config.string(key).is_some() && config.boolean(key) != Some(true)
            && !(key == "pull.ff" && config.string(key)?.as_ref() == gix::bstr::BStr::new(b"only")) { return None; }
    }
    if config.boolean("submodule.recurse").unwrap_or(false) { return None; }
    for key in [format!("branch.{name}.mergeOptions"), "pull.twohead".into(), "pull.octopus".into(), "merge.verifySignatures".into()] {
        if config.string(key).is_some() { return None; }
    }
    if path.join(".gitmodules").exists() || repo.git_dir().join("info/grafts").exists() { return None; }
    if has_replacements(&repo)? || !first_parent_contains(&repo, head, tracking) { return None; }
    Some(Prepared { head: head.to_string(), branch, remote, remote_branch, config: config.to_string() })
}

/// Fast-forward from a recently fetched tracking ref, including when there is
/// one incoming commit. Let native Git handle more involved ancestry.
fn first_parent_contains(repo: &gix::Repository, ancestor: gix::ObjectId, mut tip: gix::ObjectId) -> bool {
    for _ in 0..64 {
        if tip == ancestor { return true; }
        let Some(parent) = repo.find_commit(tip).ok().and_then(|commit| commit.parent_ids().next().map(|id| id.detach())) else { break };
        tip = parent;
    }
    false
}

impl Prepared {
    pub fn target(&self, path: &Path) -> Option<(String, bool)> {
        let repo = crate::open_repo(path).ok()?;
        if repo.config_snapshot().to_string() != self.config { return None; }
        let head = repo.head().ok()?;
        if head.referent_name()?.as_bstr().to_string() != self.branch || head.id()?.to_string() != self.head { return None; }
        // Only this fetch's single merge candidate counts; stale tracking refs do not.
        let text = std::fs::read_to_string(repo.git_dir().join("FETCH_HEAD")).ok()?;
        let targets: Vec<_> = text.lines().filter_map(|line| {
            let mut fields = line.splitn(3, '\t');
            let oid = fields.next()?;
            (fields.next()? == "").then_some(oid)
        }).collect();
        if targets.len() != 1 { return None; }
        let oid = gix::hash::ObjectId::from_hex(targets[0].as_bytes()).ok()?;
        repo.find_commit(oid).ok()?;
        let forward = !repo.is_shallow() && !repo.git_dir().join("info/grafts").exists() && !has_replacements(&repo)?
            && first_parent_contains(&repo, head.id()?.detach(), oid);
        Some((oid.to_string(), forward))
    }
}
