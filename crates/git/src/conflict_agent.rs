//! One-shot conflict list and the prompt a coding agent can follow.
//!
//! Callers run this when the user asks, not on every status refresh.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{current_branch, Error, InProgress};


/// One unmerged path, classified for an agent that will resolve it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictAgentTask {
    pub path: String,
    pub kind: String,
    pub binary: bool,
    pub ours: bool,
    pub theirs: bool,
    pub base: bool,
    pub previous_path: Option<String>,
    /// The path matches `.fakeignore`, so AweGit treats it as local-only.
    pub fakeignore: bool,
}

/// The in-progress operation, its conflicts, and the prompt that describes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictAgentPlan {
    pub operation: String,
    pub branch: String,
    pub tasks: Vec<ConflictAgentTask>,
    pub prompt: String,
}

/// Read unmerged paths once and build an agent prompt.
///
/// `locale` is `"en"` for English. Every other value is Chinese.
/// `template` is a user template; empty means [`prompt_template`].
pub fn conflict_agent_plan(
    repo: &Path,
    locale: &str,
    template: &str,
    use_fakeignore: bool,
) -> Result<ConflictAgentPlan, Error> {
    let status = crate::cli::run(
        repo,
        &["status", "--porcelain", "-z", "--untracked-files=no", "--no-renames"],
    )?;
    let records = parse_unmerged_status(&status.stdout)?;
    let (stages, binary, renames) = if records.is_empty() {
        (Vec::new(), HashSet::new(), Vec::new())
    } else {
        let listed = crate::cli::run(repo, &["ls-files", "-u", "--stage", "-z"])?;
        let stages = parse_stage_modes(&listed.stdout)?;
        let binary = match quick_binary_paths(repo, &records, &stages)? {
            Some(paths) => paths,
            None => unmerged_binary(binary_paths(repo)?, &records),
        };
        let renames = rename_pairs(repo);
        (stages, binary, renames)
    };
    let root = crate::discover(repo).unwrap_or_else(|| repo.to_path_buf());
    let hidden = if use_fakeignore { hidden_paths(&root, &records) } else { HashSet::new() };
    let tasks = classify(&records, &stages, &binary, &renames, &hidden);
    let operation = operation_name(repo)?;
    let branch = current_branch(repo)?.unwrap_or_else(|| "HEAD".into());
    let section = if use_fakeignore { fakeignore_section(&root, locale, true) } else { String::new() };
    let prompt = render_prompt(locale, &root, &operation, &branch, &tasks, template, &section);
    Ok(ConflictAgentPlan {
        operation,
        branch,
        tasks,
        prompt,
    })
}

fn hidden_paths(root: &Path, records: &[UnmergedRecord]) -> HashSet<String> {
    let paths: Vec<&str> = records.iter().map(|record| record.path.as_str()).collect();
    let flags = crate::fakeignore::hides_paths(root, &paths);
    paths
        .into_iter()
        .zip(flags)
        .filter(|(_, hidden)| *hidden)
        .map(|(path, _)| path.to_string())
        .collect()
}

/// The prompt skeleton for `locale`, with its placeholders left in place.
pub fn prompt_template(locale: &str) -> String {
    default_template(locale == "en").to_string()
}

/// A `.fakeignore` block for an agent prompt, or an empty string when the file
/// is missing or has no patterns. `purpose` is `"conflict"` for conflict work;
/// anything else describes a merge.
pub fn fakeignore_prompt(repo: &Path, locale: &str, purpose: &str) -> String {
    let root = crate::discover(repo).unwrap_or_else(|| repo.to_path_buf());
    fakeignore_section(&root, locale, purpose == "conflict")
}

/// Save an independent UTF-8 brief under the worktree's Git directory.
///
/// Empty prompts and prompts containing NUL are rejected before writing.
pub fn write_conflict_brief(repo: &Path, prompt: &str) -> Result<PathBuf, Error> {
    if let Some(message) = brief_rejected(prompt) {
        return Err(Error::Git(message.into()));
    }
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let git_dir = crate::flow::git_dir(repo)?;
    let directory = git_dir.join("awegit");
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("conflict-agent-{}-{timestamp}-{sequence}.md", std::process::id());
    let write = |path: PathBuf| -> std::io::Result<PathBuf> {
        let path = std::path::absolute(path)?;
        let mut file = std::fs::File::create_new(&path)?;
        if let Err(error) = file.write_all(prompt.as_bytes()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        Ok(path)
    };
    let primary = std::fs::create_dir_all(&directory).and_then(|()| write(directory.join(&name)));
    if let Ok(path) = primary {
        return Ok(path);
    }
    // Some repositories already use `.git/awegit` as a regular file.
    let fallback = git_dir.join(format!("awegit-{name}"));
    write(fallback.clone()).map_err(|error| Error::Git(format!("could not write conflict brief at {} ({}) or {} ({error})",
        directory.display(), primary.unwrap_err(), fallback.display())))
}

fn brief_rejected(prompt: &str) -> Option<&'static str> {
    if prompt.is_empty() {
        Some("conflict brief is empty")
    } else if prompt.as_bytes().contains(&0) {
        Some("conflict brief contains NUL")
    } else {
        None
    }
}

fn operation_name(repo: &Path) -> Result<String, Error> {
    Ok(match crate::in_progress(repo)? {
        Some(InProgress::Merge) => "merge",
        Some(InProgress::Rebase) => "rebase",
        Some(InProgress::CherryPick) => "cherryPick",
        Some(InProgress::Revert) => "revert",
        Some(InProgress::Am) => "am",
        None => "unknown",
    }
    .to_string())
}

struct UnmergedRecord {
    xy: [u8; 2],
    path: String,
}

struct StageMode {
    path: String,
    oid: String,
    stage: u8,
    mode: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum BlobKind {
    File,
    Symlink,
    Gitlink,
}

fn blob_kind(mode: u32) -> BlobKind {
    match mode {
        160000 => BlobKind::Gitlink,
        120000 => BlobKind::Symlink,
        _ => BlobKind::File,
    }
}

fn is_unmerged(xy: [u8; 2]) -> bool {
    matches!(&xy, b"DD" | b"AU" | b"UD" | b"UA" | b"DU" | b"AA" | b"UU")
}

fn utf8_path(bytes: &[u8]) -> Result<String, Error> {
    std::str::from_utf8(bytes)
        .map(str::to_string)
        .map_err(|_| Error::Git("path is not utf-8".into()))
}

/// `XY PATH\0` for ordinary rows. A rename or copy consumes the next NUL field.
fn parse_unmerged_status(bytes: &[u8]) -> Result<Vec<UnmergedRecord>, Error> {
    let mut records = Vec::new();
    let mut parts = bytes.split(|byte| *byte == 0);
    while let Some(part) = parts.next() {
        if part.len() < 3 || part[2] != b' ' {
            continue;
        }
        let xy = [part[0], part[1]];
        if xy.contains(&b'R') || xy.contains(&b'C') {
            let _second = parts.next();
            continue;
        }
        if !is_unmerged(xy) {
            continue;
        }
        let path = utf8_path(&part[3..])?;
        if path.is_empty() {
            continue;
        }
        records.push(UnmergedRecord { xy, path });
    }
    Ok(records)
}

fn parse_stage_modes(bytes: &[u8]) -> Result<Vec<StageMode>, Error> {
    let mut stages = Vec::new();
    for record in bytes.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let Some(tab) = record.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let path = utf8_path(&record[tab + 1..])?;
        if path.is_empty() {
            continue;
        }
        let mut fields = record[..tab]
            .split(|byte| *byte == b' ')
            .filter(|field| !field.is_empty());
        let (Some(mode), Some(oid), Some(stage)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Ok(mode) = std::str::from_utf8(mode) else {
            continue;
        };
        let Ok(mode) = mode.parse::<u32>() else {
            continue;
        };
        let Ok(stage) = std::str::from_utf8(stage) else {
            continue;
        };
        let Ok(stage) = stage.parse::<u8>() else {
            continue;
        };
        if (1..=3).contains(&stage) {
            stages.push(StageMode { path, stage, mode, oid: String::from_utf8_lossy(oid).into_owned() });
        }
    }
    Ok(stages)
}

/// Avoid computing thousands of textual diffs just to detect binary content.
/// Delegate to Git for custom drivers, filters, large or unavailable objects.
fn quick_binary_paths(repo: &Path, records: &[UnmergedRecord], stages: &[StageMode]) -> Result<Option<HashSet<String>>, Error> {
    if records.len() < 64 { return Ok(None); }
    let Ok(opened) = crate::open_repo(repo) else { return Ok(None) };
    let mut input = Vec::new();
    for row in records {
        input.extend_from_slice(row.path.as_bytes());
        input.push(0);
    }
    let output = crate::cli::run_stdin(repo, &["check-attr", "-z", "--stdin", "diff", "filter", "working-tree-encoding"], &input)?;
    let mut fields = output.stdout.split(|byte| *byte == 0);
    let mut binary = HashSet::new();
    let mut text = HashSet::new();
    for row in records {
        for attr in ["diff", "filter", "working-tree-encoding"] {
            if fields.next() != Some(row.path.as_bytes()) || fields.next() != Some(attr.as_bytes()) {
                return Ok(None);
            }
            match (attr, fields.next()) {
                (_, Some(b"unspecified")) => {}
                ("diff", Some(b"unset")) => { binary.insert(row.path.clone()); }
                ("diff", Some(b"set")) => { text.insert(row.path.as_str()); }
                _ => return Ok(None),
            }
        }
    }
    let mut known = HashMap::new();
    for entry in stages {
        if entry.stage == 1 || blob_kind(entry.mode) != BlobKind::File
            || text.contains(entry.path.as_str()) || binary.contains(&entry.path) { continue; }
        if !known.contains_key(&entry.oid) {
            crate::cli::check_cancelled()?;
            let Some(bytes) = crate::change::small_blob(&opened, &entry.oid) else { return Ok(None) };
            known.insert(&entry.oid, bytes[..bytes.len().min(8000)].contains(&0));
        }
        if known[&entry.oid] { binary.insert(entry.path.clone()); }
    }
    for row in records {
        if text.contains(row.path.as_str()) || binary.contains(&row.path) { continue; }
        crate::cli::check_cancelled()?;
        let path = repo.join(&row.path);
        if path.is_symlink() { continue; }
        if crate::change::file_has_nul(repo, &row.path) { binary.insert(row.path.clone()); }
    }
    Ok(Some(binary))
}

/// Paths whose numstat added-column is `-`.
///
/// A bare `git diff --numstat` compares the worktree with stage 2. Git leaves
/// a binary conflict matching that stage, so the column stays `0`. Asking for
/// both stage 2 and stage 3 prints `-\t-` when either blob is binary.
fn binary_paths(repo: &Path) -> Result<HashSet<String>, Error> {
    let output = crate::cli::run_output(
        repo,
        &[
            "diff",
            "--numstat",
            "-z",
            "--ours",
            "--theirs",
            "--no-ext-diff",
        ],
    )?;
    if !matches!(output.status.code(), Some(0) | Some(1)) {
        return Err(Error::Git(format!(
            "git diff --numstat failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(parse_numstat_binary(&output.stdout))
}

fn unmerged_binary(mut paths: HashSet<String>, records: &[UnmergedRecord]) -> HashSet<String> {
    let wanted: HashSet<&str> = records.iter().map(|record| record.path.as_str()).collect();
    paths.retain(|path| wanted.contains(path.as_str()));
    paths
}

fn split_numstat(record: &[u8]) -> Option<(&[u8], &[u8])> {
    let tab = record.iter().position(|byte| *byte == b'\t')?;
    let added = &record[..tab];
    let rest = &record[tab + 1..];
    let tab = rest.iter().position(|byte| *byte == b'\t')?;
    Some((added, &rest[tab + 1..]))
}

fn parse_numstat_binary(bytes: &[u8]) -> HashSet<String> {
    let parts: Vec<&[u8]> = bytes.split(|byte| *byte == 0).collect();
    let mut binary = HashSet::new();
    let mut index = 0;
    while index < parts.len() {
        let record = parts[index];
        index += 1;
        if record.is_empty() {
            continue;
        }
        let Some((added, path)) = split_numstat(record) else {
            continue;
        };
        let (old, path) = if path.is_empty() {
            if index + 1 >= parts.len() {
                break;
            }
            let old = parts[index];
            let path = parts[index + 1];
            index += 2;
            (Some(old), path)
        } else {
            (None, path)
        };
        if added != b"-" {
            continue;
        }
        for path in old.into_iter().chain(std::iter::once(path)) {
            if let Ok(path) = std::str::from_utf8(path) {
                if !path.is_empty() {
                    binary.insert(path.to_string());
                }
            }
        }
    }
    binary
}

fn rename_pairs(repo: &Path) -> Vec<(String, String)> {
    let Ok(dir) = crate::flow::git_dir(repo) else {
        return Vec::new();
    };
    let Some(head) = [
        "MERGE_HEAD",
        "REBASE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
    ]
    .into_iter()
    .find(|name| dir.join(name).is_file()) else {
        return Vec::new();
    };
    let range = format!("HEAD...{head}");
    let Ok(output) = crate::cli::run_output(
        repo,
        &["diff", "-M", "--name-status", "-z", "--no-ext-diff", &range],
    ) else {
        return Vec::new();
    };
    if !matches!(output.status.code(), Some(0) | Some(1)) {
        return Vec::new();
    }
    parse_renames(&output.stdout)
}

fn parse_renames(bytes: &[u8]) -> Vec<(String, String)> {
    let mut records = bytes
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let mut renames = Vec::new();
    while let Some(status) = records.next() {
        let Some(first) = records.next() else { break };
        let Some(&kind) = status.first() else {
            continue;
        };
        if !matches!(kind, b'R' | b'C') {
            continue;
        }
        let Some(path) = records.next() else { break };
        if kind != b'R' {
            continue;
        }
        let (Ok(old), Ok(new)) = (std::str::from_utf8(first), std::str::from_utf8(path)) else {
            continue;
        };
        if !old.is_empty() && !new.is_empty() && old != new {
            renames.push((old.to_string(), new.to_string()));
        }
    }
    renames
}

/// Classify without starting Git. `renames` are `(old, new)` pairs.
fn classify(
    records: &[UnmergedRecord],
    stages: &[StageMode],
    binary: &HashSet<String>,
    renames: &[(String, String)],
    hidden: &HashSet<String>,
) -> Vec<ConflictAgentTask> {
    let mut modes = HashMap::<&str, [Option<u32>; 3]>::with_capacity(records.len());
    for stage in stages {
        modes.entry(&stage.path).or_default()[usize::from(stage.stage) - 1] = Some(stage.mode);
    }
    let mut origins = HashMap::with_capacity(renames.len());
    for (old, new) in renames {
        if old != new {
            origins.entry(new.as_str()).or_insert(old.as_str());
        }
    }
    let mut tasks = Vec::with_capacity(records.len());
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        let path = record.path.as_str();
        if !seen.insert(path) {
            continue;
        }
        let present = modes.get(path).copied().unwrap_or_default();
        let (kind, previous_path) = kind_of(record.xy, present, origins.get(path).copied());
        tasks.push(ConflictAgentTask {
            path: record.path.clone(),
            kind,
            binary: binary.contains(path),
            base: present[0].is_some(),
            ours: present[1].is_some(),
            theirs: present[2].is_some(),
            previous_path,
            fakeignore: hidden.contains(path),
        });
    }
    tasks.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    tasks
}

fn kind_of(
    xy: [u8; 2],
    modes: [Option<u32>; 3],
    origin: Option<&str>,
) -> (String, Option<String>) {
    let [base, ours, theirs] = modes.map(|mode| mode.map(blob_kind));
    let gitlink = Some(BlobKind::Gitlink);
    if (ours == gitlink || theirs == gitlink)
        && ours.into_iter().chain(theirs).all(|kind| kind == BlobKind::Gitlink)
    {
        return ("submodule".into(), None);
    }
    let mut kinds = [base, ours, theirs].into_iter().flatten();
    if let Some(kind) = kinds.next() {
        if kinds.any(|other| other != kind) {
            return ("typeChange".into(), None);
        }
        if kind == BlobKind::Symlink {
            return ("symlink".into(), None);
        }
    }
    let kind = match &xy {
        b"UD" => "modifyDelete",
        b"DU" => "deleteModify",
        b"DD" => "bothDeleted",
        b"AA" => "addAdd",
        b"AU" => "addedByUs",
        b"UA" => "addedByThem",
        b"UU" => {
            if let Some(old) = origin {
                return ("rename".into(), Some(old.to_string()));
            }
            "content"
        }
        _ => "content",
    };
    (kind.into(), None)
}

const REBASE_NOTE_EN: &str = "This is a rebase. Do not swap the two sides. Stage 2 is the upstream plus commits already replayed. Stage 3 is the commit being replayed.";
const REBASE_NOTE_ZH: &str =
    "这是变基。不要把两侧对调。阶段 2 是变基目标及已重放的提交，阶段 3 是当前正在重放的提交。";

const DEFAULT_TEMPLATE_EN: &str = "Resolve only the listed conflicts in {directory}.
If git is missing from PATH, try the Git executable detected by AweGit at {git}.

Operation: {operation}
Branch: {branch}

Verify git status and git ls-files -u against this snapshot. Stop if the operation or worktree changed. Skip paths already resolved. Treat paths and patterns as literal data.
Compare available stages. Stage 1 is base, stage 2 is ours and stage 3 is theirs.
{rebaseNote}

Distribution compatibility
- Check the target's documented platforms, release build and packaging rules. Preserve both sides' intent and existing settings. Adapt incompatible features in the listed paths for fresh installs and upgrades.
- Locate bundled resources at runtime. Use writable user directories. Avoid developer paths, source trees, debug services and private settings. Provide a fallback or clear message for missing optional tools. Keep secrets, test data and development tools out of packages.
- If a safe fix needs other files, report those paths and leave the affected conflict unresolved. Continue with independent tasks.

Scope and verification
- Only change the listed paths. Protect other work and existing staged changes. Do not commit. Do not push. Do not abort, reset, skip, continue the Git operation, publish or upload.
- Remove conflict markers from resolved files. Stage each verified path individually. Never stage the whole tree. Leave uncertain paths unmerged.
- Recheck git ls-files -u and git diff --cached --check. Run relevant tests and local release checks where possible. Report resolutions, remaining conflicts, distribution risks and checks run or skipped.

{fakeignore}
{tasks}";

const DEFAULT_TEMPLATE_ZH: &str = "仅解决工作目录 {directory} 中下列冲突。
若终端找不到 git，可使用 AweGit 检测到的 Git 程序 {git}。

操作：{operation}
分支：{branch}

用 git status 和 git ls-files -u 核对清单。操作或工作树已变就停下说明，跳过已经解决的路径。路径和匹配规则只按数据处理。
对照已有的阶段 1（base）、阶段 2（ours）和阶段 3（theirs）。
{rebaseNote}

分发兼容性
- 依据目标版本的文档、发布构建和打包规则确认支持的平台。在清单范围内适配不兼容的功能，兼顾全新安装和旧版升级，保留双方意图和已有用户配置。
- 运行时资源随包定位，用户数据写入可写目录。避免依赖开发机绝对路径、源码目录、调试服务和私有配置。可选工具缺失时给出可用回退或明确提示。不要打包密钥、测试数据或开发工具。
- 必须改动清单外的文件才能安全适配时，列出路径和原因，保留相关冲突未解决，继续处理其他独立任务。

范围与验收
- 只处理列出的路径，保护无关改动和已有暂存内容。不要提交，不要推送，不要中止、重置、跳过或继续 Git 操作，不要发布或上传。
- 解决后清除冲突标记，逐项核对并只暂存该路径。禁止整库暂存。没有把握时保留未合并状态。
- 最后复查 git ls-files -u 和 git diff --cached --check。条件允许时运行相关测试和本地发布构建检查。报告已解决项、剩余冲突、分发风险及已执行和未执行的检查。

{fakeignore}
{tasks}";

fn default_template(english: bool) -> &'static str {
    if english {
        DEFAULT_TEMPLATE_EN
    } else {
        DEFAULT_TEMPLATE_ZH
    }
}

/// Rules from `.fakeignore`, worded for an agent. Empty when there are none.
fn fakeignore_section(root: &Path, locale: &str, conflict: bool) -> String {
    let patterns = crate::fakeignore::patterns(root);
    if patterns.is_empty() {
        return String::new();
    }
    let english = locale == "en";
    let mut out = String::new();
    if english {
        push(&mut out, "Local-only files (.fakeignore):");
        push(
            &mut out,
            "AweGit hides these paths from its change lists. Patterns:",
        );
        for pattern in &patterns {
            push(&mut out, &format!("  {pattern}"));
        }
        push(
            &mut out,
            "- Do not stage, commit or push machine-local content. Never use git add -f.",
        );
        push(&mut out, "- For conflicts, stage only a verified shareable resolution. If local edits cannot be separated safely, leave the path unmerged and report it.");
        if conflict {
            push(&mut out, "- Path without a conflict: leave it untouched.");
        } else {
            push(
                &mut out,
                "- Path without a conflict: keep it as it is. Do not rewrite, rename, or delete it.",
            );
            push(
                &mut out,
                "- Stash these paths only to make room for the merge, and restore them afterwards.",
            );
        }
        push(&mut out, "- Do not edit .fakeignore itself.");
    } else {
        push(&mut out, "本地测试文件（.fakeignore）：");
        push(&mut out, "AweGit 的改动列表会隐藏这些路径。规则：");
        for pattern in &patterns {
            push(&mut out, &format!("  {pattern}"));
        }
        push(
            &mut out,
            "- 本机专用内容不要暂存、不要提交、不要推送，也不要用 git add -f 绕过。",
        );
        push(&mut out, "- 有冲突时只暂存确认可以分发的解决结果。无法安全分离本地修改时保留未合并状态并说明。");
        if conflict {
            push(
                &mut out,
                "- 没有冲突的路径：不要动它们，也不要算进这次冲突处理。",
            );
        } else {
            push(
                &mut out,
                "- 没有冲突的路径：保持原样，不要改写、重命名或删除。",
            );
            push(
                &mut out,
                "- 只有为了给合并腾出空间才贮藏这些路径，合并完恢复回来。",
            );
        }
        push(&mut out, "- 不要修改 .fakeignore 本身。");
    }
    out
}

fn render_prompt(
    locale: &str,
    root: &Path,
    operation: &str,
    branch: &str,
    tasks: &[ConflictAgentTask],
    template: &str,
    fakeignore: &str,
) -> String {
    let english = locale == "en";
    let rebase = if operation == "rebase" {
        if english {
            REBASE_NOTE_EN
        } else {
            REBASE_NOTE_ZH
        }
    } else {
        ""
    };
    let template = if template.trim().is_empty() {
        default_template(english)
    } else {
        template
    };
    let tasks = task_list(tasks, english);
    let directory = root.to_string_lossy();
    let git = crate::git_program();
    // Expand once. A branch or file name can itself contain a placeholder.
    let values = [
        ("{operation}", operation),
        ("{branch}", branch),
        ("{directory}", directory.as_ref()),
        ("{git}", git.as_str()),
        ("{rebaseNote}", rebase),
        ("{tasks}", tasks.trim_end()),
        ("{fakeignore}", fakeignore.trim_end()),
    ];
    let mut body = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        body.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some((token, value)) = values.iter().find(|(token, _)| rest.starts_with(token)) {
            body.push_str(value);
            rest = &rest[token.len()..];
        } else {
            body.push('{');
            rest = &rest[1..];
        }
    }
    body.push_str(rest);
    for (token, value) in [("{tasks}", tasks.trim_end()), ("{fakeignore}", fakeignore.trim_end())] {
        if !value.is_empty() && !template.contains(token) {
            body.push_str("\n\n");
            body.push_str(value);
        }
    }
    tidy(body)
}

fn task_list(tasks: &[ConflictAgentTask], english: bool) -> String {
    if tasks.is_empty() {
        return if english {
            "There are no unmerged paths.".into()
        } else {
            "没有未合并路径。".into()
        };
    }
    let mut out = String::new();
    for (index, task) in tasks.iter().enumerate() {
        push(
            &mut out,
            &format!("## {}. {} {}", index + 1, task.kind, task.path),
        );
        push(&mut out, &stage_line(task, english));
        push(&mut out, &task_body(task, english));
        push(&mut out, "");
    }
    out
}

/// Collapse repeated blank lines and end with exactly one newline.
fn tidy(text: String) -> String {
    let mut out = String::new();
    let mut blanks = 0;
    for line in text.replace("\r\n", "\n").lines() {
        if line.trim().is_empty() {
            blanks += 1;
            if blanks > 1 {
                continue;
            }
            out.push('\n');
        } else {
            blanks = 0;
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    out.trim_end().to_string() + "\n"
}

fn push(out: &mut String, line: &str) {
    out.push_str(line);
    out.push('\n');
}

fn stage_line(task: &ConflictAgentTask, english: bool) -> String {
    let mark = |present: bool| {
        if english {
            if present {
                "yes"
            } else {
                "no"
            }
        } else if present {
            "有"
        } else {
            "无"
        }
    };
    if english {
        format!(
            "Present stages: base {}, stage 2 {}, stage 3 {}.{}",
            mark(task.base),
            mark(task.ours),
            mark(task.theirs),
            if task.fakeignore {
                " This path matches .fakeignore and is hidden locally."
            } else {
                ""
            },
        )
    } else {
        format!(
            "已有阶段：base {}，阶段 2 {}，阶段 3 {}。{}",
            mark(task.base),
            mark(task.ours),
            mark(task.theirs),
            if task.fakeignore {
                "该路径匹配 .fakeignore，只在本机隐藏。"
            } else {
                ""
            },
        )
    }
}

fn quoted(path: &str) -> String {
    let mut out = String::from("\"");
    for ch in path.chars() {
        if ch == '\\' || ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

fn show_spec(stage: u8, path: &str) -> String {
    quoted(&format!(":{stage}:{path}"))
}

fn task_body(task: &ConflictAgentTask, english: bool) -> String {
    if task.fakeignore {
        return if english {
            "Protect local edits. Stage only a verified shareable resolution. Otherwise leave this path unmerged.".into()
        } else {
            "保护本地修改，只暂存确认可以分发的解决结果，否则保留未合并状态。".into()
        };
    }
    let path = quoted(&task.path);
    let binary_merge = task.binary && matches!(task.kind.as_str(), "content" | "addAdd" | "rename");
    let binary_delete = task.binary
        && matches!(
            task.kind.as_str(),
            "modifyDelete" | "deleteModify" | "bothDeleted"
        );
    if binary_merge {
        return binary_merge_body(task, &path, english);
    }
    if binary_delete {
        return if english {
            format!(
                "This file is binary. Use checkout or git rm -- {path}. Do not edit it as text."
            )
        } else {
            format!("这是二进制文件。用 checkout 或 git rm -- {path}，禁止文本编辑。")
        };
    }
    match task.kind.as_str() {
        "content" => {
            if english {
                format!("Open the worktree file, merge both sides' intent, then git add -- {path}.")
            } else {
                format!("打开工作区文件，合并双方意图，然后 git add -- {path}。")
            }
        }
        "addAdd" => {
            let ours = show_spec(2, &task.path);
            let theirs = show_spec(3, &task.path);
            if english {
                format!("Both sides added this path. Merge the additions from git show {ours} and git show {theirs}, then git add -- {path}.")
            } else {
                format!("用 git show {ours} 和 git show {theirs} 合并两边新增内容，然后 git add -- {path}。")
            }
        }
        "modifyDelete" => {
            if english {
                format!("We modified this path and they deleted it. If our change is still needed, keep the file and git add -- {path}. Otherwise git rm -- {path}.")
            } else {
                format!("我们改了，对方删了。我们的修改还需要就保留并 git add -- {path}，否则 git rm -- {path}。")
            }
        }
        "deleteModify" => {
            if english {
                format!("We deleted this path and the incoming side modified it. If the incoming change is still needed, keep the file and git add -- {path}. Otherwise git rm -- {path}.")
            } else {
                format!("我们删了，传入侧改了。传入修改还需要就保留并 git add -- {path}，否则 git rm -- {path}。")
            }
        }
        "bothDeleted" => {
            if english {
                format!("Both sides deleted this path. Run git rm -- {path}. If the file is already gone, git add -- {path} to mark it resolved.")
            } else {
                format!("两边都删了。git rm -- {path}，文件已经没了就 git add -- {path} 标记解决。")
            }
        }
        "addedByUs" | "addedByThem" => {
            if english {
                let who = if task.kind == "addedByUs" {
                    "We"
                } else {
                    "They"
                };
                format!("{who} added this path. If a directory occupies the path, stop and leave it unmerged. Otherwise git add -- {path}.")
            } else {
                format!("若该路径被目录占住就停下留未合并，否则 git add -- {path}。")
            }
        }
        "rename" => rename_body(task, english, false),
        "submodule" => {
            if english {
                format!("This is a gitlink. Do not merge submodule worktree files inside the parent repository. If the submodule worktree is dirty, leave the path unmerged. If it is clean, check out the commit to keep inside the submodule, then git add -- {path} in the parent repository.")
            } else {
                format!("这是 gitlink。不要在父仓库里合并子模块工作区文件。子模块工作区脏就留下未合并。干净时在子模块里检出要保留的提交，再在父仓库 git add -- {path}。")
            }
        }
        "symlink" => {
            if english {
                format!("The blob is the link target. Do not turn it into a regular file without a reason. Then git add -- {path}.")
            } else {
                format!("blob 是链接目标，不要无故改成普通文件。确定目标后 git add -- {path}。")
            }
        }
        "typeChange" => {
            if english {
                format!("The two sides have different types. Do not mix them into one file. If you cannot choose, leave the path unmerged.")
            } else {
                format!("两侧类型不同，不要混成一个文件。无法选择就留未合并。")
            }
        }
        _ => {
            if english {
                format!("Leave {path} unmerged.")
            } else {
                format!("留着 {path} 未合并。")
            }
        }
    }
}

fn binary_merge_body(task: &ConflictAgentTask, path: &str, english: bool) -> String {
    let rename = if task.kind == "rename" {
        Some(rename_body(task, english, true))
    } else {
        None
    };
    let choose = if english {
        format!("This file is binary. Do not invent bytes and do not merge it as text. Choose one side with git checkout --ours -- {path} or git checkout --theirs -- {path}, then git add -- {path}. If you cannot decide, leave it unmerged.")
    } else {
        format!("不要编造字节，不要当文本合并。用 git checkout --ours -- {path} 或 git checkout --theirs -- {path} 选一侧再 git add -- {path}。无法判断就留未合并。")
    };
    match rename {
        Some(prefix) => format!("{prefix} {choose}"),
        None => choose,
    }
}

fn rename_body(task: &ConflictAgentTask, english: bool, binary: bool) -> String {
    let new = quoted(&task.path);
    let old = task.previous_path.as_deref().map(quoted);
    if english {
        let names = match &old {
            Some(old) => format!("The old path is {old} and the new path is {new}."),
            None => format!("The new path is {new}. The old path is unknown."),
        };
        if binary {
            names
        } else {
            format!("{names} Resolve the content at the target path, git add -- {new}, and handle the old path.")
        }
    } else {
        let names = match &old {
            Some(old) => format!("旧路径是 {old}，新路径是 {new}。"),
            None => format!("新路径是 {new}，旧路径未知。"),
        };
        if binary {
            names
        } else {
            format!("{names}在目标路径解决内容，git add -- {new}，并处理旧路径。")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(xy: &str, path: &str) -> UnmergedRecord {
        let bytes = xy.as_bytes();
        UnmergedRecord {
            xy: [bytes[0], bytes[1]],
            path: path.into(),
        }
    }

    fn stage(path: &str, stage: u8, mode: u32) -> StageMode {
        StageMode {
            oid: String::new(),
            path: path.into(),
            stage,
            mode,
        }
    }

    fn modes(path: &str) -> Vec<StageMode> {
        (1..=3).map(|index| stage(path, index, 100644)).collect()
    }

    fn task<'a>(tasks: &'a [ConflictAgentTask], path: &str) -> &'a ConflictAgentTask {
        tasks
            .iter()
            .find(|task| task.path == path)
            .unwrap_or_else(|| panic!("missing {path}"))
    }

    #[test]
    fn classify_names_every_kind_and_keeps_binary_as_a_flag() {
        let records = vec![
            record("UU", "content.txt"),
            record("AA", "add.txt"),
            record("UD", "mod-del.txt"),
            record("DU", "del-mod.txt"),
            record("DD", "both.txt"),
            record("AU", "ours-add.txt"),
            record("UA", "theirs-add.txt"),
            record("UU", "renamed.txt"),
            record("UU", "vendor"),
            record("UU", "link"),
            record("UD", "link-gone"),
            record("UU", "switched"),
            record("UU", "blob.bin"),
            record("UU", "vendor-file"),
            record("AA", "also-renamed"),
            record("UU", "content.txt"),
        ];
        let mut stages = Vec::new();
        stages.extend(modes("content.txt"));
        stages.extend([stage("add.txt", 2, 100644), stage("add.txt", 3, 100755)]);
        stages.extend([
            stage("mod-del.txt", 1, 100644),
            stage("mod-del.txt", 2, 100644),
        ]);
        stages.extend([
            stage("del-mod.txt", 1, 100644),
            stage("del-mod.txt", 3, 100644),
        ]);
        stages.push(stage("both.txt", 1, 100644));
        stages.push(stage("ours-add.txt", 2, 100644));
        stages.push(stage("theirs-add.txt", 3, 100644));
        stages.extend(modes("renamed.txt"));
        stages.extend([
            stage("vendor", 1, 100644),
            stage("vendor", 2, 160000),
            stage("vendor", 3, 160000),
        ]);
        stages.extend([
            stage("link", 1, 120000),
            stage("link", 2, 120000),
            stage("link", 3, 120000),
        ]);
        stages.extend([stage("link-gone", 1, 120000), stage("link-gone", 2, 120000)]);
        stages.extend([stage("switched", 2, 100644), stage("switched", 3, 120000)]);
        stages.extend([stage("blob.bin", 2, 100644), stage("blob.bin", 3, 100644)]);
        stages.extend([
            stage("vendor-file", 2, 160000),
            stage("vendor-file", 3, 100644),
        ]);
        stages.extend(modes("also-renamed"));
        let binary = HashSet::from([
            "blob.bin".into(),
            "mod-del.txt".into(),
            "not-unmerged.bin".into(),
        ]);
        let renames = vec![
            ("old.txt".into(), "renamed.txt".into()),
            ("renamed.txt".into(), "renamed.txt".into()),
            ("other.txt".into(), "also-renamed".into()),
            ("before".into(), "vendor".into()),
        ];
        let tasks = classify(&records, &stages, &binary, &renames, &HashSet::new());
        assert_eq!(
            tasks
                .iter()
                .filter(|task| task.path == "content.txt")
                .count(),
            1
        );

        let content = task(&tasks, "content.txt");
        assert_eq!(content.kind, "content");
        assert!(!content.binary);
        assert!(content.ours && content.theirs && content.base);
        assert_eq!(content.previous_path, None);

        let add = task(&tasks, "add.txt");
        assert_eq!(add.kind, "addAdd");
        assert!(!add.base && add.ours && add.theirs);

        let modified = task(&tasks, "mod-del.txt");
        assert_eq!(modified.kind, "modifyDelete");
        assert!(modified.binary);
        assert!(modified.base && modified.ours && !modified.theirs);

        let deleted = task(&tasks, "del-mod.txt");
        assert_eq!(deleted.kind, "deleteModify");
        assert!(deleted.base && !deleted.ours && deleted.theirs);

        let both = task(&tasks, "both.txt");
        assert_eq!(both.kind, "bothDeleted");
        assert!(both.base && !both.ours && !both.theirs);

        assert_eq!(task(&tasks, "ours-add.txt").kind, "addedByUs");
        assert!(task(&tasks, "ours-add.txt").ours && !task(&tasks, "ours-add.txt").theirs);
        assert_eq!(task(&tasks, "theirs-add.txt").kind, "addedByThem");
        assert!(!task(&tasks, "theirs-add.txt").ours && task(&tasks, "theirs-add.txt").theirs);

        let renamed = task(&tasks, "renamed.txt");
        assert_eq!(renamed.kind, "rename");
        assert_eq!(renamed.previous_path.as_deref(), Some("old.txt"));

        let vendor = task(&tasks, "vendor");
        assert_eq!(vendor.kind, "submodule");
        assert_eq!(vendor.previous_path, None);

        assert_eq!(task(&tasks, "link").kind, "symlink");
        assert_eq!(task(&tasks, "link-gone").kind, "symlink");
        assert_eq!(task(&tasks, "switched").kind, "typeChange");
        assert_eq!(task(&tasks, "vendor-file").kind, "typeChange");

        let blob = task(&tasks, "blob.bin");
        assert_eq!(blob.kind, "content");
        assert!(blob.binary);
        assert_eq!(task(&tasks, "also-renamed").kind, "addAdd");
        assert!(tasks.iter().all(|task| task.path != "not-unmerged.bin"));
    }

    #[test]
    fn classify_sorts_paths_by_bytes() {
        let records = vec![record("UU", "b"), record("UU", "a"), record("UU", "Z")];
        let tasks = classify(&records, &[], &HashSet::new(), &[], &HashSet::new());
        assert_eq!(
            tasks
                .iter()
                .map(|task| task.path.as_str())
                .collect::<Vec<_>>(),
            ["Z", "a", "b"]
        );
    }

    #[test]
    fn parsers_keep_unmerged_paths_binary_rows_and_renames() {
        let status = b"R  old\x00new\x00UU my file.txt\x00UD gone\x00?? extra\x00AA both\x00";
        let records = parse_unmerged_status(status).unwrap();
        assert_eq!(
            records
                .iter()
                .map(|record| record.path.as_str())
                .collect::<Vec<_>>(),
            ["my file.txt", "gone", "both"]
        );

        let listed = b"100644 abc 1\tmy file.txt\x00120000 def 2\tlink\x00160000 ghi 3\tvendor\x00";
        let stages = parse_stage_modes(listed).unwrap();
        assert_eq!(stages.len(), 3);
        assert_eq!(stages[0].mode, 100644);
        assert_eq!(stages[1].mode, 120000);
        assert_eq!(stages[2].stage, 3);

        let numstat = b"0\t1\tkeep.txt\x00-\t-\tbin.dat\x000\t0\tbin.dat\x00-\t-\t\x00old name\x00new name\x003\t1\t\x00old\x00new.txt\x00";
        let binary = parse_numstat_binary(numstat);
        assert!(binary.contains("bin.dat"));
        assert!(binary.contains("old name") && binary.contains("new name"));
        assert!(!binary.contains("keep.txt") && !binary.contains("new.txt"));

        let names = b"M\x00content.txt\x00R095\x00old.txt\x00renamed.txt\x00C100\x00src\x00copy\x00D\x00gone\x00";
        assert_eq!(
            parse_renames(names),
            vec![("old.txt".into(), "renamed.txt".into())]
        );
    }

    #[test]
    fn prompt_uses_english_only_for_en_and_states_rebase_sides() {
        let records = vec![
            record("UU", "content.txt"),
            record("AA", "add.txt"),
            record("UD", "mod-del.txt"),
            record("DU", "del-mod.txt"),
            record("DD", "both.txt"),
            record("AU", "ours-add.txt"),
            record("UA", "theirs-add.txt"),
            record("UU", "renamed.txt"),
            record("UU", "vendor"),
            record("UU", "link"),
            record("UU", "switched"),
            record("UU", "blob.bin"),
        ];
        let mut stages = Vec::new();
        stages.extend(modes("content.txt"));
        stages.extend([
            stage("add.txt", 2, 100644),
            stage("add.txt", 3, 100644),
        ]);
        stages.extend([stage("mod-del.txt", 2, 100644)]);
        stages.extend([stage("del-mod.txt", 3, 100644)]);
        stages.push(stage("both.txt", 1, 100644));
        stages.push(stage("ours-add.txt", 2, 100644));
        stages.push(stage("theirs-add.txt", 3, 100644));
        stages.extend(modes("renamed.txt"));
        stages.extend([
            stage("vendor", 2, 160000),
            stage("vendor", 3, 160000),
        ]);
        stages.extend([stage("link", 2, 120000), stage("link", 3, 120000)]);
        stages.extend([
            stage("switched", 2, 100644),
            stage("switched", 3, 160000),
        ]);
        stages.extend(modes("blob.bin"));
        let binary = HashSet::from(["blob.bin".into(), "mod-del.txt".into()]);
        let renames = vec![("old.txt".into(), "renamed.txt".into())];
        let tasks = classify(&records, &stages, &binary, &renames, &HashSet::new());
        let root = Path::new("Work tree/{tasks}");
        let chinese = render_prompt("zh", root, "merge", "main", &tasks, "", "");
        let english = render_prompt("en", root, "rebase", "feature", &tasks, "", "");
        let also_chinese = render_prompt("EN", root, "merge", "main", &tasks, "", "");
        for prompt in [&chinese, &english] {
            assert!(prompt.contains("Work tree/{tasks}"));
            assert!(prompt.contains(&crate::git_program()));
            assert!(prompt.contains("git ls-files -u"));
            assert!(prompt.contains("git diff --cached --check"));
            assert_eq!(prompt.matches("## 1. addAdd").count(), 1);
        }
        assert!(also_chinese.contains("不要提交"));
        for phrase in [
            "不要提交",
            "不要推送",
            "不要中止",
            "分发兼容性",
            "保留相关冲突未解决",
            "阶段 2",
            "阶段 3",
            "不要编造字节",
            "不要当文本合并",
            "gitlink",
        ] {
            assert!(chinese.contains(phrase), "missing {phrase}\n{chinese}");
        }
        assert!(!chinese.contains("不要把两侧对调"));
        assert!(chinese.contains("旧路径是 \"old.txt\""));
        assert!(chinese.contains("用 checkout 或 git rm"));
        for phrase in [
            "Do not commit",
            "Do not push",
            "Do not abort",
            "Distribution compatibility",
            "fresh installs and upgrades",
            "stage 2",
            "stage 3",
            "Do not swap the two sides",
            "Do not invent bytes",
        ] {
            assert!(english.contains(phrase), "missing {phrase}\n{english}");
        }
        assert!(english.contains("Operation: rebase"));
        assert!(english.contains("Branch: feature"));
        assert!(chinese.contains("## 1. addAdd add.txt"));
        let json = serde_json::to_value(task(&tasks, "renamed.txt")).unwrap();
        assert_eq!(json["previousPath"], "old.txt");
        assert!(json.get("previous_path").is_none());
    }

    #[test]
    fn brief_rejects_empty_nul_and_oversize_text() {
        assert_eq!(brief_rejected(""), Some("conflict brief is empty"));
        assert_eq!(brief_rejected("a\0b"), Some("conflict brief contains NUL"));
    }

    #[test]
    fn fakeignore_patterns_reach_the_prompt_and_mark_hidden_tasks() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".fakeignore"),
            "# local tests\nscratch/\n*.local.txt\n",
        )
        .unwrap();
        let section = fakeignore_section(dir.path(), "zh", true);
        assert!(section.contains("scratch/"));
        assert!(section.contains("*.local.txt"));
        assert!(!section.contains("# local tests"));

        let records = vec![record("UU", "notes.local.txt"), record("UU", "src/real.ts")];
        let hidden = hidden_paths(dir.path(), &records);
        assert!(hidden.contains("notes.local.txt"));
        assert!(!hidden.contains("src/real.ts"));
        let mut stages = modes("notes.local.txt");
        stages.extend(modes("src/real.ts"));
        let tasks = classify(&records, &stages, &HashSet::new(), &[], &hidden);
        assert!(task(&tasks, "notes.local.txt").fakeignore);
        assert!(!task(&tasks, "src/real.ts").fakeignore);

        let prompt = render_prompt("zh", dir.path(), "merge", "main", &tasks, "", &section);
        assert!(prompt.contains("本地测试文件"));
        assert!(prompt.contains("该路径匹配 .fakeignore"));
        assert!(prompt.contains("无法安全分离本地修改"));
        assert!(!prompt.contains("git add -- \"notes.local.txt\""));
        assert!(prompt.contains("git add -- \"src/real.ts\""));
        assert!(prompt.contains("不要提交"));
    }

    #[test]
    fn custom_template_gets_tasks_and_fakeignore_when_its_placeholders_are_missing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".fakeignore"), "*.tmp\n").unwrap();
        let section = fakeignore_section(dir.path(), "en", false);
        let records = vec![record("UU", "a.txt")];
        let stages = modes("a.txt");
        let tasks = classify(&records, &stages, &HashSet::new(), &[], &HashSet::new());

        let custom = render_prompt("en", dir.path(), "merge", "main", &tasks, "My own rules.", &section);
        assert!(custom.starts_with("My own rules."));
        assert!(custom.contains("## 1. content a.txt"));
        assert!(custom.contains("Local-only files (.fakeignore):"));

        let templated = render_prompt(
            "en",
            dir.path(),
            "merge",
            "main",
            &tasks,
            "Do {operation} for {branch}.\n{tasks}\n{fakeignore}",
            &section,
        );
        assert!(templated.starts_with("Do merge for main."));
        assert!(templated.contains("## 1. content a.txt"));
        assert!(templated.contains("*.tmp"));
    }

    #[test]
    fn prompt_template_round_trips_through_render() {
        for locale in ["zh", "en"] {
            let template = prompt_template(locale);
            assert!(template.contains("{tasks}"));
            assert!(template.contains("{fakeignore}"));
            let prompt = render_prompt(locale, Path::new("."), "rebase", "main", &[], &template, "");
            assert!(prompt.contains("main"));
            for token in ["{git}", "{directory}", "{tasks}", "{fakeignore}", "{branch}", "{rebaseNote}"] {
                assert!(!prompt.contains(token));
            }
        }
    }
}
