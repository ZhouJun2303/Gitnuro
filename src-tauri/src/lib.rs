mod accounts;
mod ai;
mod avatars;
mod changes;
#[cfg(test)]
mod command_acl;
mod development;
mod excel;
mod forge;
mod fonts;
mod flow_window;
mod flows;
mod http;
mod lab;
mod perf;
mod reads;
mod repo_inspection;
mod revision_copy;
mod scans;
mod secrets;
mod settings;
mod status_cache;
mod settings_merge;
mod tasks;
mod tools;
mod updates;
#[cfg(windows)]
mod system_http;

pub use lab::run_lab;

use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{Emitter, Manager};

static FAKE_IGNORE: AtomicBool = AtomicBool::new(true);
static FAKE_IGNORE_KNOWN: AtomicBool = AtomicBool::new(false);
static SETTINGS_LANE: OnceLock<Sender<Job>> = OnceLock::new();
static WATCH_RECOVERIES: AtomicU64 = AtomicU64::new(0);

const GATE_KEEP: usize = 24;
const GATE_IDLE_SECS: u64 = 15 * 60;

struct GateSlot {
    gate: Arc<RepoGate>,
    used: Instant,
}

fn repo_gates() -> &'static Mutex<HashMap<String, GateSlot>> {
    static GATES: OnceLock<Mutex<HashMap<String, GateSlot>>> = OnceLock::new();
    GATES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Drop an idle gate only when the map is over the cap and nothing else holds it.
fn idle_for_reap(age_secs: u64, strong: usize, len: usize) -> bool {
    len > GATE_KEEP && age_secs >= GATE_IDLE_SECS && strong == 1
}

struct CachedFacts {
    stamp: String,
    full: bool,
    facts: awegit_git::RepoFacts,
}

fn facts_cache() -> &'static Mutex<HashMap<String, CachedFacts>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedFacts>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

const WATCH_QUIET: Duration = Duration::from_millis(300);
const WATCH_MAX_WAIT: Duration = Duration::from_secs(2);
const WATCH_BATCH: usize = 2_000;
const STATUS_PATH_LIMIT: usize = 512;

type Job = Box<dyn FnOnce() + Send>;

struct WatchSlot {
    watcher: Mutex<Option<RecommendedWatcher>>,
    alive: Arc<AtomicBool>,
}

struct RepoWatch(Mutex<HashMap<PathBuf, Arc<WatchSlot>>>);

/// What a batch of file events changed. `refs` means branches, `HEAD`, or an operation in progress.
#[derive(Clone, serde::Serialize)]
struct RepoChange {
    refs: bool,
    path: String,
    revision: u64,
    paths: Option<Vec<String>>,
}

/// Transfer percent for one repository. The shell shows it only while that repository is open.
#[derive(Clone, serde::Serialize)]
struct GitProgress {
    path: String,
    percent: u8,
}

/// One repository's writes run in the order they were asked for. Other repositories do not wait.
struct RepoGate {
    inner: Mutex<RepoTicket>,
    cv: Condvar,
}

struct RepoTicket {
    next: u64,
    serving: u64,
}

struct RepoTurn {
    gate: Arc<RepoGate>,
    repo: PathBuf,
    notify: bool,
}

impl Drop for RepoTurn {
    fn drop(&mut self) {
        if self.notify {
            changes::changed(&self.repo);
        }
        let mut guard = self.gate.inner.lock().unwrap_or_else(|err| err.into_inner());
        guard.serving = guard.serving.saturating_add(1);
        self.gate.cv.notify_all();
    }
}

fn repo_turn(repo: &Path) -> RepoTurn {
    repo_turn_with(repo, true)
}

/// Serialize a repository read with index-writing operations without emitting a
/// file-change event when the read completes. Git status can refresh index data,
/// so it must use the same gate as commit and staging.
fn repo_read_turn(repo: &Path) -> RepoTurn {
    repo_turn_with(repo, false)
}

fn repo_turn_with(repo: &Path, notify: bool) -> RepoTurn {
    let _phase = perf::phase("write-queue");
    let key = awegit_git::common_repo_key(repo);
    let gate = {
        let mut map = repo_gates().lock().unwrap_or_else(|err| err.into_inner());
        let now = Instant::now();
        let slot = map.entry(key).or_insert_with(|| GateSlot {
            gate: Arc::new(RepoGate {
                inner: Mutex::new(RepoTicket { next: 0, serving: 0 }),
                cv: Condvar::new(),
            }),
            used: now,
        });
        slot.used = now;
        let gate = Arc::clone(&slot.gate);
        let len = map.len();
        if len > GATE_KEEP {
            map.retain(|_, slot| !idle_for_reap(slot.used.elapsed().as_secs(), Arc::strong_count(&slot.gate), len));
        }
        gate
    };
    let ticket = {
        let mut guard = gate.inner.lock().unwrap_or_else(|err| err.into_inner());
        let ticket = guard.next;
        guard.next = guard.next.saturating_add(1);
        ticket
    };
    let mut guard = gate.inner.lock().unwrap_or_else(|err| err.into_inner());
    while guard.serving != ticket {
        guard = gate.cv.wait(guard).unwrap_or_else(|err| err.into_inner());
    }
    drop(guard);
    if notify {
        changes::changed(repo);
    }
    RepoTurn { gate, repo: repo.to_path_buf(), notify }
}

fn report_path(given: Option<String>, repo: &Path) -> PathBuf {
    match given {
        Some(path) if !path.trim().is_empty() => PathBuf::from(path),
        _ => repo.to_path_buf(),
    }
}

/// Commands never run on the main thread, which also drives the window and webview input.
/// Settings keep their call order. Writes run together, and each repository keeps its own order.
fn dispatch(command: &str, job: Job) {
    let lane = match command {
        "load_settings" | "save_settings" | "save_window_bounds" | "settings_path" | "import_fork_settings" | "set_passphrase" | "read_ssh_config" | "write_ssh_config"
        | "log_client" => Some((&SETTINGS_LANE, "awegit-settings")),
        _ => None,
    };
    let Some((slot, name)) = lane else {
        tauri::async_runtime::spawn_blocking(job);
        return;
    };
    let sender = settings_sender(slot, name);
    if let Err(mpsc::SendError(job)) = sender.send(job) {
        tauri::async_runtime::spawn_blocking(job);
    }
}

fn settings_sender(slot: &'static OnceLock<Sender<Job>>, name: &'static str) -> &'static Sender<Job> {
    slot.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
            for job in receiver {
                job();
            }
        });
        sender
    })
}

/// Run a job after the settings already queued, then wait for its result.
///
/// The sync finds credentials slowly and must not hold up every settings write
/// meanwhile; it saves through this only once it knows what it found.
fn on_settings_lane<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (sender, receiver) = mpsc::channel();
    let run: Job = Box::new(move || {
        let _ = sender.send(job());
    });
    if let Err(mpsc::SendError(run)) = settings_sender(&SETTINGS_LANE, "awegit-settings").send(run) {
        run();
    }
    receiver.recv().map_err(|_| "设置队列已停止".to_string())
}

fn git_cmd(dir: &Path) -> Option<PathBuf> {
    let cmd = dir.join("git").join("cmd");
    if cmd.join("git.exe").is_file() || cmd.join("git").is_file() {
        Some(cmd)
    } else {
        None
    }
}

fn prefer_bundled_git() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(parent) = exe.parent() else { return };
    if let Some(cmd) = git_cmd(parent).or_else(|| git_cmd(&parent.join("resources"))) {
        awegit_git::use_bundled_git(&cmd);
    }
}

fn repo_from(path: Option<String>) -> Result<PathBuf, String> {
    let start = match path {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => {
            if lab::lab_guarded() {
                return Err("lab command needs a repository path".into());
            }
            std::env::current_dir().map_err(|error| error.to_string())?
        }
    };
    if !start.exists() {
        return Err(format!("could not open repository at {}: missing", start.display()));
    }
    let found = awegit_git::discover(&start).unwrap_or_else(|| start.clone());
    lab::ensure_lab_path(&start)?;
    lab::ensure_lab_path(&found)?;
    awegit_git::timing_repository(&found);
    Ok(found)
}

fn read_status(repo: &Path) -> Result<awegit_git::StatusSnapshot, String> {
    read_status_paths(repo, None)
}

fn read_status_paths(repo: &Path, paths: Option<&[String]>) -> Result<awegit_git::StatusSnapshot, String> {
    tasks::verifying();
    let _phase = perf::phase(if paths.is_some() { "status.paths" } else { "status.full" });
    let revision = changes::revision(repo);
    let mut status = match paths {
        Some(paths) => awegit_git::status_paths_with(repo, use_fakeignore(), paths),
        None => awegit_git::status_with(repo, use_fakeignore()),
    }.map_err(|error| error.to_string())?;
    status.revision = revision;
    // A full read can vouch for the index. Path-limited reads must not replace that fingerprint.
    if paths.is_none() {
        let _fingerprint = perf::phase("status.fingerprint");
        if let Ok(fingerprint) = awegit_git::status_fingerprint(repo) {
            status.fingerprint = Some(fingerprint.clone());
            status_cache::remember(repo, &status, &fingerprint);
        }
    }
    Ok(status)
}

fn use_fakeignore() -> bool {
    if FAKE_IGNORE_KNOWN.load(Ordering::Acquire) {
        return FAKE_IGNORE.load(Ordering::Relaxed);
    }
    let enabled = settings::load().map(|values| values.fake_ignore).unwrap_or(true);
    remember_fakeignore(enabled);
    enabled
}

fn remember_fakeignore(enabled: bool) {
    FAKE_IGNORE.store(enabled, Ordering::Relaxed);
    FAKE_IGNORE_KNOWN.store(true, Ordering::Release);
}

fn net_options() -> http::NetOptions {
    settings::load().map(|values| http::NetOptions::from_settings(&values)).unwrap_or_else(|_| http::NetOptions::direct())
}

fn apply_session() {
    configure_session(&settings::load().unwrap_or_default());
}

fn configure_session(values: &settings::Settings) {
    awegit_git::configure(awegit_git::Session {
        proxy: http::compose_proxy(values),
        author_name: values.author_name.trim().to_string(),
        author_email: values.author_email.trim().to_string(),
        ssl_verify: values.ssl_verify,
        ssl_ca: values.ssl_ca_file.trim().to_string(),
        sign_commits: values.sign_commits,
        autostash_include_untracked: values.autostash_include_untracked,
        ask_user: String::new(),
    });
}

fn write_then_status(path: Option<String>, write: impl FnOnce(&Path) -> Result<(), awegit_git::Error>) -> Result<awegit_git::StatusSnapshot, String> {
    write_kind_then_status(path, "stage", write)
}

fn write_kind_then_status(path: Option<String>, kind: &str, write: impl FnOnce(&Path) -> Result<(), awegit_git::Error>) -> Result<awegit_git::StatusSnapshot, String> {
    write_kind_then_status_paths(path, kind, write, None).map(|(status, _)| status)
}

fn write_kind_then_status_paths(path: Option<String>, kind: &str, write: impl FnOnce(&Path) -> Result<(), awegit_git::Error>, paths: Option<Vec<String>>) -> Result<(awegit_git::StatusSnapshot, Option<Vec<String>>), String> {
    let given = path.clone();
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    tasks::validate_intent(&repo)?;
    apply_session();
    let report = report_path(given, &repo);
    let flow = flows::begin_kind(&repo, kind, None);
    let paths = paths.filter(|_| flow.is_none() && !awegit_git::flow::has_pending_restore(&repo));
    let action = || awegit_git::with_operation_repo(&report, || {
        write(&repo)?;
        awegit_git::flow::restore_pending(&repo)
    });
    let result = if let Some(flow) = &flow { awegit_git::flow::observe(flow.observer(), action) } else { action() };
    if let Some(flow) = flow { flow.finish(result.as_ref().map(|_| ()).map_err(ToString::to_string), kind); }
    result.map_err(|error| error.to_string())?;
    Ok((read_status_paths(&repo, paths.as_deref())?, paths))
}

#[tauri::command]
fn status_probe(state: tauri::State<'_, RepoWatch>, path: Option<String>) -> Result<status_cache::StatusProbe, String> {
    let repo = repo_from(path)?;
    status_cache::probe(&repo, watcher_alive(&state, &repo))
}

#[tauri::command]
fn load_status_cache(path: Option<String>) -> Result<Option<status_cache::StoredStatus>, String> {
    let repo = repo_from(path)?;
    Ok(status_cache::load(&repo))
}

fn watcher_alive(state: &RepoWatch, repo: &Path) -> bool {
    let key = watch_key(repo);
    state
        .0
        .try_lock()
        .ok()
        .and_then(|slots| slots.get(&key).map(|slot| slot.alive.load(Ordering::Acquire)))
        .unwrap_or(false)
}

#[tauri::command]
fn workspace_status(path: Option<String>) -> Result<awegit_git::StatusSnapshot, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    let revision = changes::revision(&repo);
    let status = reads::shared(format!("status:{}:{revision}:{}", awegit_git::repo_key(&repo), use_fakeignore()), || {
        let _turn = repo_read_turn(&repo);
        read_status(&repo)
    })?;
    flows::reconcile(&repo);
    Ok(status)
}

#[tauri::command]
fn workspace_status_paths(path: Option<String>, files: Vec<String>) -> Result<ChangeReport, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    if files.is_empty() || files.len() > STATUS_PATH_LIMIT || files.iter().any(|file| awegit_git::check_path(file).is_err()) {
        let status = {
            let _turn = repo_read_turn(&repo);
            read_status(&repo)?
        };
        flows::reconcile(&repo);
        return Ok(ChangeReport { status, log: String::new(), status_paths: None });
    }
    let _turn = repo_read_turn(&repo);
    let status = read_status_paths(&repo, Some(&files))?;
    Ok(ChangeReport { status, log: String::new(), status_paths: Some(files) })
}

#[tauri::command]
fn staged_sizes(path: Option<String>, files: Vec<String>) -> Result<Vec<awegit_git::StagedFileSize>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::staged_sizes(&repo, &files).map_err(|error| error.to_string())
}

#[tauri::command]
fn stage_all(path: Option<String>) -> Result<awegit_git::StatusSnapshot, String> {
    stage_all_selection(path, None)
}

fn stage_all_selection(path: Option<String>, files: Option<Vec<String>>) -> Result<awegit_git::StatusSnapshot, String> {
    let peel = use_fakeignore();
    write_then_status(path, |repo| {
        match files {
            Some(files) if peel => awegit_git::stage_paths_peeling_fakeignored(repo, &files)?,
            Some(files) => awegit_git::stage_paths(repo, &files)?,
            None => awegit_git::stage_all(repo)?,
        }
        if peel {
            awegit_git::unstage_fakeignored(repo)?;
        }
        Ok(())
    })
}

#[tauri::command]
fn unstage_all(path: Option<String>) -> Result<awegit_git::StatusSnapshot, String> {
    write_then_status(path, awegit_git::unstage_all)
}

#[tauri::command]
fn stage_path(path: Option<String>, file: String, files: Option<Vec<String>>, filtered: Option<bool>, incremental: Option<bool>) -> Result<ChangeReport, String> {
    stage_selection_report(path, file, files, filtered, false, incremental.unwrap_or(false))
}

#[tauri::command]
fn unstage_path(path: Option<String>, file: String, files: Option<Vec<String>>, filtered: Option<bool>, incremental: Option<bool>) -> Result<ChangeReport, String> {
    stage_selection_report(path, file, files, filtered, true, incremental.unwrap_or(false))
}

fn stage_selection_report(path: Option<String>, file: String, files: Option<Vec<String>>, filtered: Option<bool>, unstage: bool, incremental: bool) -> Result<ChangeReport, String> {
    let paths = incremental.then(|| files.as_deref().unwrap_or(std::slice::from_ref(&file)).to_vec())
        .filter(|paths| paths.len() <= 512);
    let (result, log) = awegit_git::capture_output(|| {
        write_kind_then_status_paths(path, "stage", |repo| stage_selection(repo, file, files, filtered.unwrap_or(true), unstage), paths)
    });
    let log = perf::redact(&log);
    let (status, status_paths) = result.map_err(|error| if log.is_empty() { error } else { format!("{error}\n\n{log}") })?;
    Ok(ChangeReport { status, log, status_paths })
}

/// A whole-folder gesture can use one pathspec. A filtered view or fake-ignore
/// rules must keep the exact visible selection instead, including when empty.
fn stage_selection(repo: &Path, file: String, files: Option<Vec<String>>, filtered: bool, unstage: bool) -> Result<(), awegit_git::Error> {
    let paths = match files {
        None => vec![file],
        Some(files) => {
            let directory = file.replace('\\', "/");
            let prefix = format!("{}/", directory.trim_end_matches('/'));
            let complete = files.len() > 40 && !filtered
                && (!use_fakeignore() || !repo.join(".fakeignore").try_exists().unwrap_or(true))
                && files.iter().all(|path| path.replace('\\', "/").starts_with(&prefix));
            if complete { awegit_git::compact_directory_paths(repo, &file, files)? } else { files }
        }
    };
    if unstage { awegit_git::unstage_paths(repo, &paths) } else { awegit_git::stage_paths(repo, &paths) }
}

#[tauri::command]
fn commit_changes(
    path: Option<String>,
    summary: String,
    description: String,
    amend: bool,
    sign_off: Option<bool>,
    skip_hooks: Option<bool>,
) -> Result<ChangeReport, String> {
    let repo = repo_from(path.clone())?;
    let preferences = settings::load().ok();
    let sign_off = sign_off.unwrap_or_else(|| {
        awegit_git::repo_sign_off_enabled(&repo)
            .unwrap_or_else(|| preferences.as_ref().is_some_and(|values| values.sign_off))
    });
    let sign_off_format = if sign_off {
        let local = awegit_git::repo_sign_off_format(&repo);
        if local.trim().is_empty() {
            preferences.as_ref().map(|values| values.sign_off_format.clone()).unwrap_or_default()
        } else {
            local
        }
    } else {
        String::new()
    };
    let peel = use_fakeignore();
    let skip_hooks = skip_hooks.unwrap_or(false);
    let types = preferences
        .map(|values| {
            values
                .commit_types
                .into_iter()
                .map(|item| item.name)
                .filter(|name| !name.trim().is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let (result, log) = awegit_git::capture_output(|| {
        write_kind_then_status(path, "commit", |repo| {
            if peel {
                awegit_git::unstage_fakeignored(repo)?;
            }
            awegit_git::commit(
                repo,
                awegit_git::CommitRequest {
                    summary,
                    description,
                    amend,
                    sign_off,
                    sign_off_format,
                    skip_hooks,
                    convention: !skip_hooks,
                    types,
                },
            )
        })
    });
    Ok(ChangeReport { status: result?, log, status_paths: None })
}

#[tauri::command]
fn file_diff(path: Option<String>, file: String, staged: bool, unified: Option<u32>, ignore_space: Option<bool>, load: Option<bool>) -> Result<DiffReport, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_file_writes(&repo);
    let diff = awegit_git::file_diff_with(&repo, &file, staged, unified.unwrap_or(3), ignore_space.unwrap_or(false), load.unwrap_or(false)).map_err(|error| error.to_string())?;
    Ok(DiffReport { version: tasks::diff_version(&diff), diff })
}

#[derive(serde::Serialize)]
struct DiffReport {
    #[serde(flatten)]
    diff: awegit_git::FileDiff,
    version: String,
}

#[tauri::command]
fn operation_tasks(after: Option<u64>, session: Option<String>) -> tasks::TaskFeed { tasks::feed(after, session.as_deref()) }

#[tauri::command]
fn cancel_task(id: String) -> Result<Option<tasks::Snapshot>, String> {
    tasks::cancel(&id)?;
    Ok(tasks::snapshot(&id))
}

#[tauri::command]
fn commit_log(
    path: Option<String>,
    limit: Option<usize>,
    all: Option<bool>,
    order: Option<String>,
    revs: Option<Vec<String>>,
    offset: Option<usize>,
    default_branch: Option<bool>,
    defer_remote_state: Option<bool>,
) -> Result<Vec<awegit_git::CommitRow>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    let limit = limit.unwrap_or(500);
    let topo = order.as_deref() == Some("topo");
    let revision = changes::revision(&repo);
    let default_branch = default_branch.unwrap_or(false);
    let defer_remote_state = defer_remote_state.unwrap_or(false) && limit <= 500
        && offset.unwrap_or(0) == 0 && all.unwrap_or(true) && revs.as_ref().is_none_or(Vec::is_empty);
    let key = format!("log:{}:{revision}:{limit}:{topo}:{all:?}:{revs:?}:{offset:?}:{default_branch}:{defer_remote_state}", awegit_git::repo_key(&repo));
    reads::shared(key, || {
        let mut revisions = revs.unwrap_or_default();
        if default_branch && revisions.is_empty() {
            revisions = awegit_git::current_branch_log_revisions(&repo).map_err(|error| error.to_string())?;
        }
        if defer_remote_state {
            return awegit_git::initial_commit_log(&repo, limit, &revisions, topo).map_err(|error| error.to_string());
        }
        awegit_git::commit_log_page_with_revision(&repo, limit, all.unwrap_or(true), &revisions, topo, offset.unwrap_or(0), Some(revision)).map_err(|error| error.to_string())
    })
}

#[tauri::command]
fn commit_remote_marks(path: Option<String>, ids: Vec<String>, default_branch: bool) -> Result<awegit_git::CommitRemoteMarks, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    let revision = changes::revision(&repo);
    let revisions = if default_branch {
        awegit_git::current_branch_log_revisions(&repo).map_err(|error| error.to_string())?
    } else {
        Vec::new()
    };
    Ok(awegit_git::commit_remote_marks(&repo, &revisions, ids, revision))
}

#[tauri::command]
fn commit_detail(path: Option<String>, id: String) -> Result<awegit_git::CommitDetail, String> {
    let repo = repo_from(path)?;
    awegit_git::commit_detail(&repo, &id).map_err(|error| error.to_string())
}

#[tauri::command]
fn locate_ref(path: Option<String>, name: String, order: Option<String>) -> Result<awegit_git::LocatedRef, String> {
    let repo = repo_from(path)?;
    let topo = order.as_deref() == Some("topo");
    awegit_git::locate_ref(&repo, &name, topo).map_err(|error| error.to_string())
}

#[tauri::command]
fn repository_refs(path: Option<String>) -> Result<awegit_git::RefSnapshot, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    let revision = changes::revision(&repo);
    reads::shared(format!("refs:{}:{revision}", awegit_git::repo_key(&repo)), || {
        let mut refs = awegit_git::repository_refs(&repo).map_err(|error| error.to_string())?;
        refs.revision = revision;
        Ok(refs)
    })
}

#[tauri::command]
fn submodule_remote_status(path: Option<String>, submodule: Option<String>) -> Result<Vec<awegit_git::SubmoduleRemoteRow>, String> {
    let repo = repo_from(path)?;
    apply_session();
    let _https = accounts::install_submodule_https(&repo);
    awegit_git::submodule_remote_status(&repo, submodule.as_deref()).map_err(|error| error.to_string())
}

#[tauri::command]
fn linked_worktree_paths(paths: Vec<String>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|path| {
            let Ok(repo) = repo_from(Some(path.clone())) else {
                return false;
            };
            awegit_git::worktree::is_linked(&repo).unwrap_or(false)
        })
        .collect()
}

#[tauri::command]
async fn worktree_statuses(
    path: Option<String>,
    targets: Vec<String>,
) -> Result<std::collections::BTreeMap<String, awegit_git::worktree::CheckoutStatus>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let repo = repo_from(path)?;
        let common = awegit_git::worktree::common_dir(&repo).map_err(|error| error.to_string())?;
        lab::ensure_lab_path(&common)?;
        let key = awegit_git::repo_key(&common);
        Ok(targets.into_iter().filter_map(|target| {
            let path = Path::new(&target);
            lab::ensure_lab_path(path).ok()?;
            let status = reads::shared(format!("worktree-status:{key}:{}", awegit_git::repo_key(path)), || {
                awegit_git::worktree::checkout_status(path, &common).map_err(|error| error.to_string())
            }).ok()?;
            Some((target, status))
        }).collect())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn worktree_integrations(
    path: Option<String>,
    base: String,
    heads: Vec<String>,
) -> Result<std::collections::BTreeMap<String, awegit_git::worktree::WorktreeIntegration>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let repo = repo_from(path)?;
        let common = awegit_git::worktree::common_dir(&repo).map_err(|error| error.to_string())?;
        lab::ensure_lab_path(&common)?;
        let key = awegit_git::repo_key(&common);
        Ok(heads.into_iter().filter_map(|head| {
            let state = reads::shared(format!("worktree-integration:{key}:{base}:{head}"), || {
                awegit_git::worktree::integration(&repo, &base, &head).map_err(|error| error.to_string())
            }).ok()?;
            Some((head, state))
        }).collect())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn worktree_details(path: Option<String>, target: String) -> Result<awegit_git::worktree::WorktreeDetails, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    ensure_worktree_lab_repo(&repo)?;
    let target_path = awegit_git::worktree::destination(&repo, &target).map_err(|error| error.to_string())?;
    lab::ensure_lab_path(&target_path)?;
    awegit_git::worktree::details(&repo, &target).map_err(|error| error.to_string())
}

#[tauri::command]
fn worktree_compare(path: Option<String>, head: String, base: String) -> Result<awegit_git::worktree::WorktreeComparison, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::worktree::compare(&repo, &head, &base).map_err(|error| error.to_string())
}

#[tauri::command]
fn worktree_prune_preview(path: Option<String>) -> Result<awegit_git::worktree::WorktreePrunePreview, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    ensure_worktree_lab_repo(&repo)?;
    awegit_git::worktree::prune_preview(&repo).map_err(|error| error.to_string())
}

fn ensure_worktree_lab_repo(repo: &Path) -> Result<(), String> {
    if lab::lab_guarded() {
        let common = awegit_git::worktree::common_dir(repo).map_err(|error| error.to_string())?;
        lab::ensure_lab_path(&common)?;
    }
    Ok(())
}

#[tauri::command]
fn commit_files(path: Option<String>, id: String) -> Result<Vec<awegit_git::FileChange>, String> {
    let repo = repo_from(path)?;
    awegit_git::commit_files(&repo, &id).map_err(|error| error.to_string())
}

#[tauri::command]
fn show_commit_file(path: Option<String>, id: String, file: String, unified: Option<u32>, ignore_space: Option<bool>) -> Result<awegit_git::FileDiff, String> {
    let repo = repo_from(path)?;
    awegit_git::show_commit_file_with(&repo, &id, &file, unified.unwrap_or(3), ignore_space.unwrap_or(false)).map_err(|error| error.to_string())
}

#[tauri::command]
fn in_progress(path: Option<String>) -> Result<Option<awegit_git::InProgress>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::in_progress(&repo).map_err(|error| error.to_string())
}

#[tauri::command]
fn remote_refspecs(path: Option<String>, name: String) -> Result<awegit_git::remote::Refspecs, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::remote::refspecs(&repo, &name).map_err(|error| error.to_string())
}

#[tauri::command]
fn file_history(path: Option<String>, file: String, limit: Option<usize>, offset: Option<usize>) -> Result<Vec<awegit_git::CommitRow>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    let revision = changes::revision(&repo);
    awegit_git::file_history_page_with_revision(&repo, &file, limit.unwrap_or(200), offset.unwrap_or(0), Some(revision)).map_err(|error| error.to_string())
}

#[tauri::command]
fn blame_file(path: Option<String>, file: String, start: Option<usize>, end: Option<usize>, version: Option<String>) -> Result<Vec<awegit_git::BlameLine>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    let valid = || -> Result<(), String> {
        if let Some(version) = &version {
            if awegit_git::blame_source(&repo, &file).map_err(|error| error.to_string())?.version != *version {
                return Err("Blame source changed. Reload the file. / 文件已变化，请重新加载。".into());
            }
        }
        Ok(())
    };
    valid()?;
    let lines = awegit_git::blame_file_range(&repo, &file, start.zip(end)).map_err(|error| error.to_string())?;
    valid()?;
    Ok(lines)
}

#[tauri::command]
fn blame_source(path: Option<String>, file: String) -> Result<awegit_git::BlameSource, String> {
    let repo = repo_from(path)?; tasks::wait_for_writes(&repo);
    awegit_git::blame_source(&repo, &file).map_err(|error| error.to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MutationReport {
    #[serde(flatten)]
    status: Option<awegit_git::StatusSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status_paths: Option<Vec<String>>,
    refresh_areas: Vec<&'static str>,
    #[serde(skip_serializing_if = "String::is_empty")]
    output: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    log: String,
    outcome: String,
    error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    stale_lock: Option<awegit_git::StaleIndexLock>,
    flow: Option<flows::Summary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_scope: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    worktree_path: Option<String>,
    revision: u64,
}

#[derive(serde::Serialize)]
struct ChangeReport {
    #[serde(flatten)]
    status: awegit_git::StatusSnapshot,
    #[serde(skip_serializing_if = "String::is_empty")]
    log: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "statusPaths")]
    status_paths: Option<Vec<String>>,
}

#[tauri::command]
fn mutate(path: Option<String>, request: awegit_git::Mutation, retry_stash: Option<bool>) -> Result<MutationReport, String> {
    let given = path.clone();
    let creation = matches!(&request, awegit_git::Mutation::Clone { .. } | awegit_git::Mutation::Init { .. });
    let repo = match &request {
        awegit_git::Mutation::Clone { destination, .. } | awegit_git::Mutation::Init { destination } => {
            let target = Path::new(destination);
            lab::ensure_lab_path(target)?;
            target.ancestors().skip(1).find(|path| path.is_dir()).unwrap_or(Path::new(".")).to_path_buf()
        }
        _ => repo_from(path)?,
    };
    let next = match &request {
        awegit_git::Mutation::Clone { destination, .. } | awegit_git::Mutation::Init { destination } => {
            PathBuf::from(destination)
        }
        _ => repo.clone(),
    };
    let _turn = repo_turn(&next);
    tasks::validate_intent(&repo)?;
    if let awegit_git::Mutation::ImportPatch { source: awegit_git::patch::Source::File(file), .. } = &request {
        lab::ensure_lab_path(Path::new(file))?;
    }
    use awegit_git::Mutation::{AddWorktree, MergeWorktree, MoveWorktree, PruneWorktrees, RemoveWorktree, RepairWorktree, SetWorktreeLock};
    if matches!(&request, AddWorktree { .. } | MoveWorktree { .. } | PruneWorktrees { .. } |
        RemoveWorktree { .. } | RepairWorktree { .. } | SetWorktreeLock { .. } | MergeWorktree { .. }) {
        ensure_worktree_lab_repo(&repo)?;
    }
    let worktree_target = |path: &str| -> Result<PathBuf, String> {
        let target = awegit_git::worktree::destination(&repo, path).map_err(|error| error.to_string())?;
        lab::ensure_lab_path(&target)?;
        Ok(target)
    };
    let worktree_path = match &request {
        AddWorktree { path, .. } => Some(worktree_target(path)?),
        MoveWorktree { path, to } => {
            worktree_target(path)?;
            worktree_target(to)?;
            let target = awegit_git::worktree::move_destination(&repo, path, to).map_err(|error| error.to_string())?;
            lab::ensure_lab_path(&target)?;
            Some(target)
        }
        RemoveWorktree { path, .. } | SetWorktreeLock { path, .. } | RepairWorktree { path: Some(path) } | MergeWorktree { path, .. } => {
            worktree_target(path)?;
            None
        }
        RepairWorktree { path: None } if lab::lab_guarded() => {
            for row in awegit_git::worktree::list(&repo).map_err(|error| error.to_string())? {
                lab::ensure_lab_path(Path::new(&row.path))?;
            }
            None
        }
        _ => None,
    };
    let killer_push = matches!(&request,
        awegit_git::Mutation::Push { killer_push: true, .. } | awegit_git::Mutation::PushRef { killer_push: true, remote_ref: None, .. });
    let mut refresh_areas = request.refresh_areas().to_vec();
    let (result, log) = awegit_git::capture_output(|| -> Result<MutationReport, String> {
        development::check_delete(&repo, &request)?;
        let action_name = action_label(&request);
        let values = settings::load().unwrap_or_default();
        configure_session(&values);
        let _https = accounts::install_https(&repo, &request, &values);
        record_action(&request, &values);
        let before_refs = matches!(action_name,
            "fetch" | "pull" | "pullRef" | "push" | "pushRef" | "checkout" | "checkoutRemote"
            | "merge" | "rebase" | "rebaseInteractive" | "reset" | "cherryPick" | "revert"
            | "stash" | "stashPop" | "stashApply" | "stashDrop" | "stashPaths"
        ).then(|| {
            let _phase = perf::phase("refs-before-write");
            awegit_git::pull_refresh_state(&repo)
        }).flatten();
        let before_head = killer_push.then(|| before_refs.as_ref().map(|state| state.head().to_string())
            .or_else(|| awegit_git::current_head(&repo))).flatten();
        let excel_session = if values.excel_auto_save_on_pull
            && matches!(action_name, "pull" | "pullRef") {
            excel::prepare(&repo)?
        } else {
            None
        };
        let flow = {
            let _phase = perf::phase("flow-begin");
            flows::begin(&repo, &request)
        };
        let stage_paths = match &request {
            awegit_git::Mutation::StagePaths { files, .. }
                if files.len() <= 512 && flow.is_none() && !awegit_git::flow::has_pending_restore(&repo) => Some(files.clone()),
            _ => None,
        };
        let report = if creation { next.clone() } else { report_path(given, &repo) };
        let action = || awegit_git::with_operation_repo(&report, || {
            let _phase = perf::phase("perform");
            let output = if retry_stash.unwrap_or(false) { awegit_git::perform_stashed(&repo, request)? } else { awegit_git::perform(&repo, request)? };
            if matches!(action_name, "resolve" | "resolvePaths" | "stagePaths" | "stageHunk" | "stageLine" | "stageLines") {
                awegit_git::flow::restore_pending(&repo)?;
            }
            Ok::<_, awegit_git::Error>(output)
        });
        let result = if let Some(flow) = &flow {
            awegit_git::flow::observe(flow.observer(), action)
        } else {
            action()
        };
        if matches!(action_name, "pull" | "pullRef" | "push" | "pushRef" | "pushRefs") {
            tasks::verifying();
        }
        let excel_restore_error = excel_session.as_ref().and_then(|session| excel::restore(session).err());
        // Killer recovery integrated remote history in a push, so the work tree,
        // index, and history changed with HEAD. A plain push never moves HEAD.
        if killer_push && result.is_ok() && before_head.as_deref().is_some_and(|head|
            awegit_git::current_head(&repo).as_deref() != Some(head)) {
            refresh_areas = vec!["worktree", "index", "refs", "history", "flow"];
        }
        // A killed Git process can leave index.lock behind and make the write fail
        // without a usable stderr. Report the file so the UI can offer to remove it.
        // The error path also covers locks created inside a submodule's git dir.
        let stale_lock = result.as_ref().err().and_then(|error| {
            awegit_git::stale_index_lock_for_error(&next, &error.to_string())
        });
        let flow = flow.map(|flow| { let _phase = perf::phase("flow-finish"); flow.finish(result.as_ref().map(|_| ()).map_err(ToString::to_string), action_name) });
        let status_paths = if result.is_ok() { stage_paths } else { None };
        // A paused clone has HEAD but no index. Reading it as a worktree
        // would report every file in the repository as a staged deletion.
        let status = if action_name == "clone" && result.is_err() {
            None
        } else if result.is_err() || refresh_areas.iter().any(|area| matches!(*area, "worktree" | "index" | "flow")) {
            match awegit_git::without_cancellation(|| read_status_paths(&next, status_paths.as_deref())) {
                Ok(status) => Some(status),
                Err(_) if result.is_err() => None,
                Err(error) => return Err(error),
            }
        } else { None };
        let refresh_scope = if result.is_ok() && before_refs.is_some() {
            let _phase = perf::phase("refs-after-write");
            (before_refs == awegit_git::pull_refresh_state(&repo)).then_some("status")
        } else { None };
        let conflict_capable = matches!(action_name, "pull" | "pullRef" | "merge" | "rebase" | "rebaseInteractive" | "revert" | "cherryPick"
            | "checkout" | "checkoutRemote" | "stashPop" | "stashApply" | "stashBranch" | "continue" | "skip" | "abort" | "gitFlowFinish" | "importPatch");
        let conflicted = conflict_capable && status.as_ref().is_some_and(|status| status.staged.iter().chain(&status.unstaged).any(|file| file.kind == awegit_git::ChangeKind::Conflict));
        let outcome = if conflicted { "conflict" } else if result.is_err() { "failed" } else { "completed" }.to_string();
        let error = result.as_ref().err().map(ToString::to_string).unwrap_or_default();
        let worktree_path = worktree_path.filter(|_| result.is_ok()).as_deref().map(awegit_git::worktree::display_path);
        let mut output = result.unwrap_or_default();
        if let Some(error) = excel_restore_error {
            if !output.trim().is_empty() {
                output.push_str("\n\n");
            }
            output.push_str(&format!("Excel reopen warning: {error}"));
        }
        Ok(MutationReport {
            status,
            status_paths,
            refresh_areas,
            output,
            log: String::new(),
            outcome,
            error,
            stale_lock,
            flow,
            refresh_scope,
            worktree_path,
            revision: changes::revision(&next),
        })
    });
    let log = perf::redact(&log);
    let mut report = result.map_err(|error| if log.is_empty() { error } else { format!("{error}\n\n{log}") })?;
    report.log = log;
    Ok(report)
}

#[tauri::command]
fn operation_flow(path: Option<String>, id: Option<String>) -> Result<Option<flows::Snapshot>, String> {
    flows::snapshot(&repo_from(path)?, id)
}

#[tauri::command]
fn operation_history(path: Option<String>, offset: Option<usize>, limit: Option<usize>) -> Result<Vec<flows::Summary>, String> {
    flows::history(&repo_from(path)?, offset.unwrap_or(0), limit.unwrap_or(25))
}

fn record_action(request: &awegit_git::Mutation, values: &settings::Settings) {
    let directory = values.log_directory.trim();
    if directory.is_empty() {
        return;
    }
    let label = action_label(request);
    let detail = action_detail(request);
    let _ = std::fs::create_dir_all(directory);
    let path = PathBuf::from(directory).join("awegit.log");
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let line = if detail.is_empty() {
        format!("{unix}\t{label}\n")
    } else {
        format!("{unix}\t{label}\t{detail}\n")
    };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = file.write_all(line.as_bytes());
    }
}

fn action_label(request: &awegit_git::Mutation) -> &'static str {
    match request {
        awegit_git::Mutation::Fetch { .. } => "fetch",
        awegit_git::Mutation::Pull { .. } => "pull",
        awegit_git::Mutation::Push { .. } => "push",
        awegit_git::Mutation::Stash { .. } => "stash",
        awegit_git::Mutation::StashPop { .. } => "stashPop",
        awegit_git::Mutation::StashApply { .. } => "stashApply",
        awegit_git::Mutation::StashDrop { .. } => "stashDrop",
        awegit_git::Mutation::StashRename { .. } => "stashRename",
        awegit_git::Mutation::StashBranch { .. } => "stashBranch",
        awegit_git::Mutation::StashPatch { .. } => "stashPatch",
        awegit_git::Mutation::StashPaths { .. } => "stashPaths",
        awegit_git::Mutation::Checkout { .. } => "checkout",
        awegit_git::Mutation::CreateBranch { .. } => "createBranch",
        awegit_git::Mutation::DeleteBranch { .. } => "deleteBranch",
        awegit_git::Mutation::Merge { .. } | awegit_git::Mutation::MergeWorktree { .. } => "merge",
        awegit_git::Mutation::Rebase { .. } => "rebase",
        awegit_git::Mutation::RebaseInteractive { .. } => "rebaseInteractive",
        awegit_git::Mutation::Abort => "abort",
        awegit_git::Mutation::Continue { .. } => "continue",
        awegit_git::Mutation::Skip => "skip",
        awegit_git::Mutation::Reset { .. } => "reset",
        awegit_git::Mutation::CherryPick { .. } => "cherryPick",
        awegit_git::Mutation::Revert { .. } => "revert",
        awegit_git::Mutation::Reword { .. } => "reword",
        awegit_git::Mutation::Tag { .. } => "tag",
        awegit_git::Mutation::DeleteTag { .. } => "deleteTag",
        awegit_git::Mutation::DeleteRemoteTag { .. } => "deleteRemoteTag",
        awegit_git::Mutation::RestoreFile { .. } => "restoreFile",
        awegit_git::Mutation::Bisect { .. } => "bisect",
        awegit_git::Mutation::WriteGitignore { .. } => "writeGitignore",
        awegit_git::Mutation::AppendIgnore { .. } => "appendIgnore",
        awegit_git::Mutation::WriteMailmap { .. } => "writeMailmap",
        awegit_git::Mutation::StageHunk { .. } => "stageHunk",
        awegit_git::Mutation::StageLine { .. } => "stageLine",
        awegit_git::Mutation::StageLines { .. } => "stageLines",
        awegit_git::Mutation::StagePaths { .. } => "stagePaths",
        awegit_git::Mutation::DiscardHunk { .. } => "discardHunk",
        awegit_git::Mutation::DiscardLine { .. } => "discardLine",
        awegit_git::Mutation::DiscardLines { .. } => "discardLines",
        awegit_git::Mutation::Resolve { .. } => "resolve",
        awegit_git::Mutation::ResolveExcel { .. } => "resolveExcel",
        awegit_git::Mutation::ResolvePaths { .. } => "resolvePaths",
        awegit_git::Mutation::RenameBranch { .. } => "renameBranch",
        awegit_git::Mutation::SetUpstream { .. } => "setUpstream",
        awegit_git::Mutation::DeleteRemoteBranch { .. } => "deleteRemoteBranch",
        awegit_git::Mutation::CheckoutRemote { .. } => "checkoutRemote",
        awegit_git::Mutation::PushRef { .. } => "pushRef",
        awegit_git::Mutation::PushRefs { .. } => "pushRefs",
        awegit_git::Mutation::PullRef { .. } => "pullRef",
        awegit_git::Mutation::Discard { .. } | awegit_git::Mutation::DiscardPaths { .. } | awegit_git::Mutation::DiscardStaged { .. } => "discard",
        awegit_git::Mutation::DiscardUnstaged { .. } => "discardUnstaged",
        awegit_git::Mutation::Delete { .. } => "delete",
        awegit_git::Mutation::DeletePaths { .. } => "deletePaths",
        awegit_git::Mutation::ApplyPatch { .. } => "applyPatch",
        awegit_git::Mutation::ImportPatch { .. } => "importPatch",
        awegit_git::Mutation::AddRemote { .. } => "addRemote",
        awegit_git::Mutation::RemoveRemote { .. } => "removeRemote",
        awegit_git::Mutation::SetRemoteUrl { .. } => "setRemoteUrl",
        awegit_git::Mutation::SetRemoteRefspecs { .. } => "setRemoteRefspecs",
        awegit_git::Mutation::AddWorktree { .. } => "addWorktree",
        awegit_git::Mutation::RemoveWorktree { .. } => "removeWorktree",
        awegit_git::Mutation::SetWorktreeLock { .. } => "setWorktreeLock",
        awegit_git::Mutation::MoveWorktree { .. } => "moveWorktree",
        awegit_git::Mutation::RepairWorktree { .. } => "repairWorktree",
        awegit_git::Mutation::PruneWorktrees { .. } => "pruneWorktrees",
        awegit_git::Mutation::SubmoduleUpdate => "submoduleUpdate",
        awegit_git::Mutation::SubmoduleUpdatePath { .. } => "submoduleUpdatePath",
        awegit_git::Mutation::SubmoduleAdd { .. } => "submoduleAdd",
        awegit_git::Mutation::SubmoduleInit { .. } => "submoduleInit",
        awegit_git::Mutation::SubmoduleSync { .. } => "submoduleSync",
        awegit_git::Mutation::SubmoduleRemove { .. } => "submoduleRemove",
        awegit_git::Mutation::GitFlowInit { .. } => "gitFlowInit",
        awegit_git::Mutation::GitFlowStart { .. } => "gitFlowStart",
        awegit_git::Mutation::GitFlowFinish { .. } => "gitFlowFinish",
        awegit_git::Mutation::Squash { .. } => "squash",
        awegit_git::Mutation::Clone { .. } => "clone",
        awegit_git::Mutation::Init { .. } => "init",
        awegit_git::Mutation::LfsPull => "lfsPull",
        awegit_git::Mutation::LfsPush => "lfsPush",
        awegit_git::Mutation::LfsLock { .. } => "lfsLock",
        awegit_git::Mutation::LfsUnlock { .. } => "lfsUnlock",
        awegit_git::Mutation::SetHidden { .. } => "setHidden",
        awegit_git::Mutation::SetExpanded { .. } => "setExpanded",
        awegit_git::Mutation::SetSignOff { .. } => "setSignOff",
        awegit_git::Mutation::Custom { .. } => "custom",
    }
}

/// Names, paths, and verbs only. Passwords, command text, and patch bodies stay out.
fn action_detail(request: &awegit_git::Mutation) -> String {
    use awegit_git::Mutation;
    let text = match request {
        Mutation::Fetch { remote, prune, tags } => join([opt(remote), flag("prune", *prune), flag("tags", *tags)]),
        Mutation::Pull { rebase, autostash } => join([flag("rebase", *rebase), flag("autostash", *autostash)]),
        Mutation::Push { remote, set_upstream, tags, force_with_lease, force, .. } => {
            join([opt(remote), flag("setUpstream", *set_upstream), flag("tags", *tags), flag("forceWithLease", *force_with_lease), flag("force", *force)])
        }
        Mutation::Stash { message, include_untracked } => join([bytes("message", message), flag("untracked", *include_untracked)]),
        Mutation::StashPop { name } => scrub(name),
        Mutation::StashApply { name } | Mutation::StashDrop { name } | Mutation::StashPatch { name } => scrub(name),
        Mutation::StashRename { name, message } => join([scrub(name), bytes("message", message)]),
        Mutation::StashBranch { name, branch } => join([scrub(name), scrub(branch)]),
        Mutation::StashPaths { files, message, include_untracked } => {
            join([files.iter().cloned().map(|file| scrub(&file)).collect::<Vec<_>>().join(","), bytes("message", message), flag("untracked", *include_untracked)])
        }
        Mutation::Checkout { name } => scrub(name),
        Mutation::DeleteBranch { name, force } => join([scrub(name), flag("force", *force)]),
        Mutation::CreateBranch { name, start } => join([scrub(name), opt(start)]),
        Mutation::Merge { name, squash, no_ff, autostash, summary, description } => {
            join([scrub(name), flag("squash", *squash), flag("noFf", *no_ff), flag("autostash", *autostash), bytes("summary", summary), bytes("description", description)])
        }
        Mutation::MergeWorktree { path, head, into, no_ff, summary } => {
            join([scrub(path), scrub(head), scrub(into), flag("noFf", *no_ff), bytes("summary", summary)])
        }
        Mutation::Rebase { onto, autostash } => join([scrub(onto), flag("autostash", *autostash)]),
        Mutation::RebaseInteractive { onto, drop, steps, autostash, update_refs } => {
            join([scrub(onto), format!("drop={}", drop.len()), format!("steps={}", steps.len()), flag("autostash", *autostash), flag("updateRefs", *update_refs)])
        }
        Mutation::Reset { rev, mode } => join([scrub(rev), format!("{mode:?}")]),
        Mutation::CherryPick { rev, revs, record } => {
            let sources = if revs.is_empty() { scrub(rev) } else { revs.iter().map(|rev| scrub(rev)).collect::<Vec<_>>().join(" ") };
            join([sources, flag("record", *record)])
        }
        Mutation::Revert { rev, no_commit, message } => join([scrub(rev), flag("noCommit", *no_commit), bytes("message", message)]),
        Mutation::Reword { rev, summary } => join([scrub(rev), bytes("summary", summary)]),
        Mutation::Tag { name, rev, message } => join([scrub(name), scrub(rev), bytes("message", message)]),
        Mutation::DeleteTag { name } | Mutation::RemoveRemote { name } => scrub(name),
        Mutation::DeleteRemoteTag { remote, name } => join([scrub(remote), scrub(name)]),
        Mutation::RestoreFile { rev, file } => join([scrub(rev), scrub(file)]),
        Mutation::Bisect { verb, rev } => join([scrub(verb), scrub(rev)]),
        Mutation::WriteGitignore { text } | Mutation::WriteMailmap { text } => format!("bytes={}", text.len()),
        Mutation::AppendIgnore { file, files, fake, directory } => {
            let names = if files.is_empty() {
                scrub(file)
            } else {
                files.iter().map(|item| scrub(item)).collect::<Vec<_>>().join(",")
            };
            join([names, flag("fake", *fake), flag("directory", *directory)])
        }
        Mutation::StageHunk { file, index, unstage, .. } => join([scrub(file), format!("hunk={index}"), flag("unstage", *unstage)]),
        Mutation::StageLine { file, unstage, .. } => join([scrub(file), flag("unstage", *unstage)]),
        Mutation::StageLines { file, lines, unstage } => join([scrub(file), format!("lines={}", lines.len()), flag("unstage", *unstage)]),
        Mutation::StagePaths { files, unstage } => join([files.iter().cloned().map(|file| scrub(&file)).collect::<Vec<_>>().join(","), flag("unstage", *unstage)]),
        Mutation::DiscardHunk { file, index, .. } => join([scrub(file), format!("hunk={index}")]),
        Mutation::DiscardLine { file, .. } | Mutation::Discard { file } | Mutation::Delete { file } => scrub(file),
        Mutation::DiscardLines { file, lines } => join([scrub(file), format!("lines={}", lines.len())]),
        Mutation::DiscardPaths { files } | Mutation::DiscardStaged { files } | Mutation::DiscardUnstaged { files } => format!("files={}", files.len()),
        Mutation::DeletePaths { files } => format!("files={}", files.len()),
        Mutation::Resolve { file, side, text } => join([scrub(file), scrub(side), format!("bytes={}", text.len())]),
        Mutation::ResolveExcel { file, edits, .. } => join([scrub(file), format!("edits={}", edits.len())]),
        Mutation::ResolvePaths { files, side } => join([format!("files={}", files.len()), scrub(side)]),
        Mutation::RenameBranch { name, to } => join([scrub(name), scrub(to)]),
        Mutation::SetUpstream { branch, upstream } => join([scrub(branch), scrub(upstream)]),
        Mutation::DeleteRemoteBranch { remote, branch }
        | Mutation::CheckoutRemote { remote, branch }
        | Mutation::PullRef { remote, branch, .. } => join([scrub(remote), scrub(branch)]),
        Mutation::PushRef { remote, branch, remote_ref, remote_branch, .. } => {
            join([scrub(remote), scrub(branch), scrub(remote_ref.as_deref().unwrap_or(remote_branch))])
        }
        Mutation::PushRefs { remote, names, .. } => format!("{} refs={}", scrub(remote), names.len()),
        Mutation::ApplyPatch { patch } => format!("bytes={}", patch.len()),
        Mutation::ImportPatch { source, create_commits } => match source {
            awegit_git::patch::Source::Text(patch) => format!("bytes={} create_commits={create_commits}", patch.len()),
            awegit_git::patch::Source::File(file) => format!("{} create_commits={create_commits}", scrub(file)),
        },
        Mutation::AddRemote { name, url } | Mutation::SetRemoteUrl { name, url } => join([scrub(name), public_url(url)]),
        Mutation::SetRemoteRefspecs { name, .. } => scrub(name),
        Mutation::AddWorktree { path, branch, .. } => join([scrub(path), scrub(branch)]),
        Mutation::RemoveWorktree { path, .. } | Mutation::SetWorktreeLock { path, .. } => scrub(path),
        Mutation::MoveWorktree { path, to } => join([scrub(path), scrub(to)]),
        Mutation::RepairWorktree { path } => path.as_deref().map(scrub).unwrap_or_default(),
        Mutation::PruneWorktrees { .. } => String::new(),
        Mutation::SubmoduleAdd { url, path } => join([scrub(path), public_url(url)]),
        Mutation::SubmoduleInit { path } | Mutation::SubmoduleUpdatePath { path } | Mutation::SubmoduleSync { path } | Mutation::SubmoduleRemove { path } => scrub(path),
        Mutation::GitFlowStart { name, kind } | Mutation::GitFlowFinish { name, kind } => join([scrub(name), scrub(kind)]),
        Mutation::GitFlowInit { master, develop, feature, release, hotfix, support } => {
            join([scrub(master), scrub(develop), scrub(feature), scrub(release), scrub(hotfix), scrub(support)])
        }
        Mutation::Squash { from, to, summary } => join([scrub(from), scrub(to), bytes("summary", summary)]),
        Mutation::Clone { url, destination, .. } => join([public_url(url), scrub(destination)]),
        Mutation::Init { destination } => scrub(destination),
        Mutation::SetHidden { names } | Mutation::SetExpanded { names } => names.iter().cloned().map(|name| scrub(&name)).collect::<Vec<_>>().join(","),
        Mutation::SetSignOff { enabled, .. } => flag("enabled", *enabled),
        Mutation::Continue { message } => bytes("message", message),
        Mutation::Custom { .. } => String::new(),
        Mutation::LfsLock { path } | Mutation::LfsUnlock { path } => scrub(path),
        Mutation::Abort | Mutation::Skip | Mutation::SubmoduleUpdate | Mutation::LfsPull | Mutation::LfsPush => String::new(),
    };
    text.replace(['\n', '\r', '\t', '\0'], " ")
}

fn join(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

fn scrub(value: &str) -> String {
    value.replace(['\n', '\r', '\t', '\0'], " ")
}

fn opt(value: &Option<String>) -> String {
    value.as_deref().map(scrub).unwrap_or_default()
}

fn flag(name: &str, on: bool) -> String {
    if on { name.to_string() } else { String::new() }
}

fn bytes(name: &str, value: &str) -> String {
    if value.is_empty() { String::new() } else { format!("{name}Bytes={}", value.len()) }
}

fn public_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return scrub(url.split_once('@').map(|(_, host)| host).unwrap_or(url));
    };
    let host = rest.split_once('@').map(|(_, host)| host).unwrap_or(rest);
    scrub(&format!("{scheme}://{host}"))
}

#[tauri::command]
fn load_settings() -> Result<settings::Settings, String> {
    let values = settings::load()?;
    remember_fakeignore(values.fake_ignore);
    Ok(values)
}

#[tauri::command]
fn font_data(id: String) -> Result<Option<String>, String> {
    fonts::data(&id, false, "")
}

#[tauri::command]
fn download_font(id: String, request_id: String) -> Result<Option<String>, String> {
    http::with_net(net_options(), || fonts::data(&id, true, &request_id))
}

#[tauri::command]
fn download_google_font(name: String, request_id: String) -> Result<fonts::GoogleDownload, String> {
    http::with_net(net_options(), || fonts::download_google(&name, &request_id))
}

#[tauri::command]
fn recognize_google_font(name: String) -> Result<fonts::FontMatch, String> {
    http::with_net(net_options(), || fonts::recognize_google(&name))
}

#[tauri::command]
fn font_download_progress(request_id: String) -> Option<fonts::FontProgress> {
    fonts::progress(&request_id)
}

#[tauri::command]
fn font_cache_info() -> Result<fonts::CacheInfo, String> {
    fonts::cache_info()
}

#[tauri::command]
fn open_font_folder() -> Result<(), String> {
    let dir = fonts::cache_dir()?;
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(program).arg(&dir).spawn().map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
fn save_settings(mut values: settings::Settings, fields: Option<Vec<String>>, before: Option<serde_json::Value>) -> Result<settings::Settings, String> {
    if let Some(fields) = fields {
        let mut current = serde_json::to_value(settings::load()?).map_err(|error| error.to_string())?;
        let edited = serde_json::to_value(&values).map_err(|error| error.to_string())?;
        for field in fields {
            if let Some(value) = edited.get(&field) {
                current[&field] = match before.as_ref().and_then(|base| base.get(&field)) {
                    Some(base) if field == "workspaces" => settings_merge::apply_workspaces(&current[&field], base, value),
                    Some(base) => settings_merge::apply(&current[&field], base, value),
                    None => value.clone(),
                };
            }
        }
        values = serde_json::from_value(current).map_err(|error| error.to_string())?;
    }
    values.recovery_notice.clear();
    values.flow_history_days = values.flow_history_days.clamp(1, 90);
    settings::save(&values)?;
    remember_fakeignore(values.fake_ignore);
    std::thread::spawn(flows::cleanup_known);
    Ok(values)
}

#[tauri::command]
fn save_window_bounds(width: u32, height: u32, x: i32, y: i32) -> Result<(), String> {
    settings::save_window_bounds(width, height, x, y)
}

#[tauri::command]
fn settings_path() -> Result<String, String> {
    Ok(settings::path()?.display().to_string())
}

#[tauri::command]
fn import_fork_settings(path: Option<String>) -> Result<settings::ForkImport, String> {
    let chosen = path.filter(|item| !item.trim().is_empty());
    let file = match chosen {
        Some(path) => PathBuf::from(path),
        None => tools::fork_settings_file().ok_or_else(|| "fork-settings-missing".to_string())?,
    };
    let imported = settings::import_fork_at(&file)?;
    remember_fakeignore(imported.settings.fake_ignore);
    Ok(imported)
}

#[tauri::command]
fn external_tools() -> tools::ExternalTools {
    tools::installed()
}

#[tauri::command]
async fn common_tools() -> Result<Vec<tools::CommonTool>, String> {
    tauri::async_runtime::spawn_blocking(tools::common_tools).await.map_err(|error| error.to_string())
}

#[tauri::command]
async fn detect_terminal_clis(clis: Vec<tools::TerminalCli>) -> Result<std::collections::BTreeMap<String, String>, String> {
    tauri::async_runtime::spawn_blocking(move || tools::detected_terminal_clis(&clis)).await.map_err(|error| error.to_string())
}

#[tauri::command]
fn terminal_cli_presets() -> Vec<tools::TerminalCli> {
    tools::default_terminal_clis()
}

#[tauri::command]
async fn detect_agent_desktops(apps: Vec<tools::AgentDesktop>) -> Result<std::collections::BTreeMap<String, String>, String> {
    tauri::async_runtime::spawn_blocking(move || tools::detected_agent_desktops(&apps)).await.map_err(|error| error.to_string())?
}

#[tauri::command]
fn agent_desktop_presets() -> Vec<tools::AgentDesktop> {
    tools::default_agent_desktops()
}

#[tauri::command]
async fn editor_tools() -> Result<Vec<tools::EditorTool>, String> {
    tauri::async_runtime::spawn_blocking(tools::editor_tools).await.map_err(|error| error.to_string())
}

#[tauri::command]
fn program_exists(path: String) -> bool {
    tools::program_exists(&path)
}

#[tauri::command]
async fn watch_repository(app: tauri::AppHandle, path: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RepoWatch>();
        arm_repository_watch(app.clone(), &state, path)
    }).await.map_err(|error| error.to_string())?
}

fn arm_repository_watch(app: tauri::AppHandle, state: &RepoWatch, path: Option<String>) -> Result<(), String> {
    let repo = repo_from(path)?;
    let resume_repo = repo.clone();
    std::thread::spawn(move || flows::resume(&resume_repo));
    let key = watch_key(&repo);
    let mut slots = state.0.lock().map_err(|_| "watcher lock".to_string())?;
    // Opening another tab of the same repository must not rebuild the recursive watch.
    if let Some(existing) = slots.get(&key) {
        if existing.alive.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Some(stale) = slots.remove(&key) {
            if let Ok(mut watcher) = stale.watcher.lock() {
                watcher.take();
            }
        }
    }
    if slots.len() >= 8 {
        let stale = slots.keys().find(|item| item.as_path() != key.as_path()).cloned();
        if let Some(stale) = stale {
            if let Some(previous) = slots.remove(&stale) {
                if let Ok(mut watcher) = previous.watcher.lock() {
                    watcher.take();
                }
            }
        }
    }
    let (mut watcher, receiver, roots) = repository_watcher(&repo)?;
    let started = Instant::now();
    let mut watched = WatchSet::default();
    register_repository_watches(&mut watcher, &roots, &mut watched)?;
    perf::write(
        "INFO",
        "watch",
        &format!(
            "armed watches={} recursive={} recoveries={} {}ms",
            watched.exact.len(),
            watched.recursive.len(),
            WATCH_RECOVERIES.load(Ordering::Relaxed),
            started.elapsed().as_millis()
        ),
    );
    // Opening already decided whether to scan the work tree. Emitting a full
    // refresh here starts a second scan and cancels the history read.
    let shared = Arc::new(WatchSlot {
        watcher: Mutex::new(Some(watcher)),
        alive: Arc::new(AtomicBool::new(true)),
    });
    let thread_slot = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("awegit-watch".into())
        .spawn(move || {
            settle_changes(&repo, roots, receiver, watched, thread_slot, |change| {
                let _ = app.emit("repo-changed", change);
            });
        })
        .map_err(|error| error.to_string())?;
    slots.insert(key, shared);
    Ok(())
}

fn repository_watcher(repo: &Path) -> Result<(RecommendedWatcher, Receiver<(u64, Event)>, WatchRoots), String> {
    let (sender, receiver) = mpsc::channel();
    let event_repo = repo.to_path_buf();
    let roots = WatchRoots::new(repo);
    let event_roots = roots.clone();
    let watcher = notify::recommended_watcher(move |result: Result<Event, notify::Error>| {
        match result {
            Ok(mut event) if !matches!(event.kind, notify::EventKind::Access(_)) => {
                event.paths.retain(|path| watch_relevant(&event_roots, path, event.kind));
                if event.need_rescan() || !event.paths.is_empty() {
                    let revision = changes::changed(&event_repo);
                    let _ = sender.send((revision, event));
                }
            }
            Err(_) => {
                let revision = changes::changed(&event_repo);
                let _ = sender.send((revision, Event::new(notify::EventKind::Other).set_flag(notify::event::Flag::Rescan)));
            }
            _ => {}
        }
    })
    .map_err(|error| error.to_string())?;
    Ok((watcher, receiver, roots))
}

fn register_repository_watches(watcher: &mut RecommendedWatcher, roots: &WatchRoots, watched: &mut WatchSet) -> Result<(), String> {
    for dir in [&roots.git, &roots.common].into_iter().flatten() {
        watch_git_metadata(watcher, dir, watched);
    }
    if roots.git.as_ref() != Some(&roots.worktree) {
        watch_worktree(watcher, &roots.worktree, watched)?;
        watch_tracked_directories(watcher, &roots.worktree, watched);
    }
    watch_submodule_metadata(watcher, &roots.worktree, watched);
    Ok(())
}

fn watch_tracked_directories(watcher: &mut RecommendedWatcher, repo: &Path, watched: &mut WatchSet) {
    let tracked = awegit_git::tracked_directories(repo, 4_000);
    if tracked.capped {
        perf::write("WARN", "watch", "tracked directories capped at 4000");
    }
    for dir in tracked.paths {
        if watched.covers(&dir) || !dir.is_dir() { continue; }
        if let Err(error) = watch_one(watcher, &dir, RecursiveMode::NonRecursive, watched) {
            perf::write("WARN", "watch", &error);
        }
    }
}

/// Watch initialized submodules through the parent repository's watcher. Their gitdirs live
/// below `.git/modules`, so the normal superproject metadata watch does not reach them.
fn watch_submodule_metadata(watcher: &mut RecommendedWatcher, repo: &Path, watched: &mut WatchSet) {
    for checkout in submodule_worktrees(repo) {
        if !checkout.is_dir() { continue; }
        if let Some(git) = git_metadata_dir(&checkout) {
            watch_git_metadata(watcher, &git, watched);
            watch_tracked_directories(watcher, &checkout, watched);
        }
    }
}

fn submodule_worktrees(repo: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(repo.join(".gitmodules")) else { return Vec::new() };
    let mut paths = text.lines().filter_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        if key.trim() != "path" { return None; }
        let path = value.trim().trim_matches('"');
        safe_submodule_path(path).then(|| repo.join(path))
    }).collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    paths
}

fn safe_submodule_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && !Path::new(path).is_absolute()
        && !path.split(['/', '\\']).any(|part| part.is_empty() || part == "." || part == "..")
}

fn submodule_watch_needs_rearm(repo: &Path, relative: &str, path: &Path) -> bool {
    if relative == ".gitmodules" { return true; }
    if relative.ends_with("/.git") && submodule_relative(&submodule_worktrees(repo), path).as_deref() == Some(".git") {
        return true;
    }
    let Some(inner) = relative.strip_prefix(".git/modules") else { return false };
    if inner.is_empty() { return true; }
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    path.is_dir() && !matches!(name, "refs" | "logs" | "objects" | "info" | "hooks" | "worktrees")
}

/// Directories that are huge or rewrite themselves. A recursive watch of the work tree
/// would include them, and on Windows that stalls the process while the watch is armed.
fn heavy_dir(name: &str) -> bool {
    const NAMES: &[&str] = &[
        ".git",
        "node_modules",
        "target",
        "dist",
        "dist-ssr",
        ".turbo",
        ".svelte-kit",
        ".next",
        ".pnpm-store",
        ".rust-analyzer",
        "storybook-static",
        "playwright-report",
        "coverage",
        ".direnv",
        "vendor",
        "out",
        "build",
    ];
    NAMES.iter().any(|item| name.eq_ignore_ascii_case(item)) || awegit_git::codex_scratch_name(name)
}

fn skipped_path(path: &Path) -> bool {
    path.components().any(|component| match component {
        std::path::Component::Normal(name) => heavy_dir(&name.to_string_lossy()),
        _ => false,
    })
}

fn normalize_watch_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text.as_ref()))
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

fn watch_key(path: &Path) -> PathBuf {
    let normal = normalize_watch_path(path);
    #[cfg(windows)]
    {
        PathBuf::from(normal.to_string_lossy().to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        normal
    }
}

#[derive(Default)]
struct WatchSet {
    exact: HashMap<PathBuf, PathBuf>,
    recursive: HashSet<PathBuf>,
}

impl WatchSet {
    fn covers(&self, path: &Path) -> bool {
        let key = watch_key(path);
        self.exact.contains_key(&key) || key.ancestors().any(|dir| self.recursive.contains(dir))
    }

    fn remove_where(&mut self, watcher: &mut RecommendedWatcher, removed: impl Fn(&Path) -> bool) -> bool {
        let before = self.exact.len();
        self.exact.retain(|dir, path| {
            if !removed(dir) { return true; }
            let _ = watcher.unwatch(path);
            self.recursive.remove(dir);
            false
        });
        before != self.exact.len()
    }
}

struct WatchNode {
    parent: Option<usize>,
    path: PathBuf,
    children: Vec<usize>,
    heavy: bool,
}

/// Work-tree directories, without entering `node_modules`, `target`, and the other heavy names.
fn scan_worktree(root: &Path) -> Vec<WatchNode> {
    let mut nodes = vec![WatchNode {
        parent: None,
        path: root.to_path_buf(),
        children: Vec::new(),
        heavy: false,
    }];
    let mut stack = vec![0usize];
    while let Some(index) = stack.pop() {
        let path = nodes[index].path.clone();
        let entries = match std::fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(_) => {
                nodes[index].heavy = true;
                continue;
            }
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if !kind.is_dir() || kind.is_symlink() {
                continue;
            }
            if heavy_dir(&entry.file_name().to_string_lossy()) {
                nodes[index].heavy = true;
                continue;
            }
            let child = nodes.len();
            nodes.push(WatchNode {
                parent: Some(index),
                path: entry.path(),
                children: Vec::new(),
                heavy: false,
            });
            nodes[index].children.push(child);
            stack.push(child);
        }
    }
    for index in (0..nodes.len()).rev() {
        if nodes[index].heavy {
            if let Some(parent) = nodes[index].parent {
                nodes[parent].heavy = true;
            }
        }
    }
    nodes
}

#[cfg(test)]
fn watch_modes(nodes: &[WatchNode], index: usize, out: &mut Vec<(PathBuf, bool)>) {
    let recursive = !nodes[index].heavy;
    out.push((nodes[index].path.clone(), recursive));
    if !recursive {
        for child in nodes[index].children.clone() {
            watch_modes(nodes, child, out);
        }
    }
}

fn watch_one(watcher: &mut RecommendedWatcher, path: &Path, mode: RecursiveMode, set: &mut WatchSet) -> Result<(), String> {
    let key = watch_key(path);
    if set.exact.contains_key(&key) {
        return Ok(());
    }
    watcher.watch(path, mode).map_err(|error| format!("{}: {error}", path.display()))?;
    if mode == RecursiveMode::Recursive {
        set.recursive.insert(key.clone());
    }
    set.exact.insert(key, path.to_path_buf());
    Ok(())
}

fn place_watches(watcher: &mut RecommendedWatcher, nodes: &[WatchNode], index: usize, set: &mut WatchSet) -> Result<(), String> {
    let node = &nodes[index];
    if !node.heavy {
        return watch_one(watcher, &node.path, RecursiveMode::Recursive, set);
    }
    watch_one(watcher, &node.path, RecursiveMode::NonRecursive, set)?;
    for &child in &node.children {
        if let Err(error) = place_watches(watcher, nodes, child, set) {
            perf::write("WARN", "watch", &error);
        }
    }
    Ok(())
}

fn watch_worktree(watcher: &mut RecommendedWatcher, root: &Path, set: &mut WatchSet) -> Result<(), String> {
    let nodes = scan_worktree(root);
    place_watches(watcher, &nodes, 0, set)
}

fn git_metadata_dir(repo: &Path) -> Option<PathBuf> {
    let git = repo.join(".git");
    if git.is_dir() {
        return Some(lexical_clean(&git));
    }
    if !git.is_file() && repo.join("HEAD").is_file() && repo.join("objects").is_dir() {
        return Some(lexical_clean(repo));
    }
    let text = std::fs::read_to_string(&git).ok()?;
    let line = text.lines().find(|line| !line.trim().is_empty())?;
    let rest = line.trim().strip_prefix("gitdir:")?.trim();
    if rest.is_empty() {
        return None;
    }
    let path = PathBuf::from(rest);
    let full = lexical_clean(&if path.is_absolute() { path } else { repo.join(path) });
    full.is_dir().then_some(full)
}

/// Collapse `.` and `..` without asking the filesystem.
///
/// A submodule gitfile says `gitdir: ../../.git/modules/<name>`. Events for
/// `FETCH_HEAD` arrive on that relative path. Leaving the `..` in place makes
/// the path look like a worktree file that then fails the repository check.
fn lexical_clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in normalize_watch_path(path).components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => match out.components().next_back() {
                Some(std::path::Component::Normal(_)) => {
                    out.pop();
                }
                _ => out.push(".."),
            },
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn watch_git_metadata(watcher: &mut RecommendedWatcher, git: &Path, set: &mut WatchSet) {
    if let Err(error) = watch_one(watcher, git, RecursiveMode::NonRecursive, set) {
        perf::write("WARN", "watch", &error);
    }
    for name in ["refs", "logs", "worktrees", "info"] {
        let path = git.join(name);
        if path.is_dir() {
            if let Err(error) = watch_one(watcher, &path, RecursiveMode::Recursive, set) {
                perf::write("WARN", "watch", &error);
            }
        }
    }
}

fn directory_to_watch(path: &Path) -> Option<PathBuf> {
    let path = normalize_watch_path(path);
    if path.is_dir() {
        Some(path)
    } else {
        path.parent().map(Path::to_path_buf)
    }
}

fn update_directory_watches(watcher: &mut RecommendedWatcher, roots: &WatchRoots, paths: &[PathBuf], replaced: &HashSet<PathBuf>, set: &mut WatchSet) -> bool {
    let root = watch_key(&roots.worktree);
    let bare = roots.git.as_ref() == Some(&roots.worktree);
    let replaced: HashSet<_> = replaced.iter().map(|path| watch_key(path)).filter(|key| *key != root).collect();
    let removed = !replaced.is_empty() && set.remove_where(watcher, |dir| dir.ancestors().any(|parent| replaced.contains(parent)));
    if bare { return false; }
    let mut rearm_tracked = false;
    for path in paths {
        let Some(dir) = directory_to_watch(path) else { continue };
        let key = watch_key(&dir);
        let Ok(relative) = key.strip_prefix(&root) else { continue };
        if set.covers(&dir) || !dir.is_dir() {
            continue;
        }
        if skipped_path(relative) {
            rearm_tracked |= key == watch_key(path) && !relative.starts_with(".git");
            continue;
        }
        if let Err(error) = watch_worktree(watcher, &dir, set) {
            perf::write("WARN", "watch", &error);
        }
    }
    if rearm_tracked {
        let before = set.exact.len();
        watch_tracked_directories(watcher, &roots.worktree, set);
        return removed || before != set.exact.len();
    }
    removed
}

fn add_watch_event(event: Event, paths: &mut HashSet<PathBuf>, replaced: &mut HashSet<PathBuf>) -> bool {
    let rescan = event.need_rescan();
    if matches!(event.kind, notify::EventKind::Remove(_) | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))) {
        replaced.extend(event.paths.iter().cloned());
    }
    paths.extend(event.paths);
    rescan
}

/// Waits for a quiet gap, then reports the batch once. Ends when the watcher is replaced.
fn settle_changes(
    repo: &Path,
    roots: WatchRoots,
    receiver: Receiver<(u64, Event)>,
    mut watched: WatchSet,
    slot: Arc<WatchSlot>,
    emit: impl Fn(RepoChange),
) {
    'watch: while let Ok((mut revision, event)) = receiver.recv() {
        let mut unique = HashSet::new();
        let mut replaced = HashSet::new();
        let started = Instant::now();
        let mut rescan = add_watch_event(event, &mut unique, &mut replaced);
        while !rescan && unique.len() < WATCH_BATCH && started.elapsed() < WATCH_MAX_WAIT {
            match receiver.recv_timeout(WATCH_QUIET.min(WATCH_MAX_WAIT.saturating_sub(started.elapsed()))) {
                Ok((next, event)) => {
                    revision = revision.max(next);
                    rescan = add_watch_event(event, &mut unique, &mut replaced);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break 'watch,
            }
        }
        let overflow = rescan || unique.len() >= WATCH_BATCH;
        let paths: Vec<_> = unique.into_iter().collect();
        let mut rearm_submodules = false;
        let mut rearm_git = false;
        let mut rearm_tracked = false;
        for path in &paths {
            let Some(relative) = roots.relative(path) else { continue };
            rearm_submodules |= submodule_watch_needs_rearm(repo, &relative, path);
            match relative.as_str() {
                ".git/refs" | ".git/logs" | ".git/worktrees" | ".git/info" => rearm_git = true,
                ".git/index" => rearm_tracked = true,
                ".git" => { rearm_git = true; rearm_tracked = true; }
                _ => {}
            }
        }
        let mut directories_changed = false;
        if let Ok(mut guard) = slot.watcher.lock() {
            if let Some(watcher) = guard.as_mut() {
                if rescan {
                    watched.remove_where(watcher, |_| true);
                    if let Err(error) = register_repository_watches(watcher, &roots, &mut watched) {
                        perf::write("WARN", "watch", &error);
                    }
                } else {
                    directories_changed = update_directory_watches(watcher, &roots, &paths, &replaced, &mut watched);
                    if rearm_tracked { watch_tracked_directories(watcher, repo, &mut watched); }
                    if rearm_submodules { watch_submodule_metadata(watcher, repo, &mut watched); }
                    if rearm_git {
                        for dir in [&roots.git, &roots.common].into_iter().flatten() {
                            watch_git_metadata(watcher, dir, &mut watched);
                        }
                    }
                }
            }
        }
        if overflow {
            // The dropped events may have included refs; a full refresh is the safe answer.
            let recoveries = WATCH_RECOVERIES.fetch_add(1, Ordering::Relaxed) + 1;
            perf::write("INFO", "watch", &format!("repo-changed refs=true paths=overflow recoveries={recoveries}"));
            flows::reconcile(repo);
            emit(RepoChange { refs: true, path: repo.display().to_string(), revision, paths: None });
            continue;
        }
        let change = classify_changes(repo, &roots, &paths);
        let mut change = match change {
            Some(mut change) if directories_changed => { change.paths = None; change }
            Some(change) => change,
            None if directories_changed => RepoChange { refs: false, path: repo.display().to_string(), revision, paths: None },
            None => continue,
        };
        change.revision = revision;
        flows::reconcile(repo);
        perf::write("INFO", "watch", &format!("repo-changed refs={} paths={}", change.refs, paths.len()));
        emit(change);
    }
    slot.alive.store(false, Ordering::Release);
}

/// `None` when every path is Git bookkeeping the UI does not show, or matched by ignore rules.
fn classify_changes(repo: &Path, roots: &WatchRoots, paths: &[PathBuf]) -> Option<RepoChange> {
    let mut status = false;
    let mut files = Vec::new();
    let mut submodules = None;
    let event = |refs, paths| RepoChange { refs, path: repo.display().to_string(), revision: changes::revision(repo), paths };
    for path in paths {
        let Some(relative) = roots.relative(path) else { continue };
        if relative.is_empty() {
            continue;
        }
        if matches!(relative.as_str(), ".git" | ".gitmodules") {
            return Some(event(true, None));
        }
        if let Some(inner) = relative.strip_prefix(".git/") {
            if inner.ends_with(".lock") { continue; }
            match inner.split('/').next().unwrap_or("") {
                "index" => {
                    if !submodules.get_or_insert_with(|| submodule_worktrees(repo)).is_empty() {
                        return Some(event(true, None));
                    }
                    status = true;
                }
                "info" if matches!(inner, "info" | "info/exclude" | "info/attributes") => status = true,
                "info" => {}
                "modules" if module_metadata_relevant(inner) => {
                    return Some(event(true, None));
                }
                "objects" | "modules" | "lfs" | "logs" | "FETCH_HEAD" | "COMMIT_EDITMSG" | "awegit" | "awegit-flow" | "gitnuro" | "fsmonitor--daemon"
                    if inner != "logs/refs/stash" => {}
                _ => return Some(event(true, None)),
            }
            continue;
        }
        if let Some(relative) = submodule_relative(submodules.get_or_insert_with(|| submodule_worktrees(repo)), path) {
            if relative == ".git" {
                return Some(event(true, None));
            }
            if let Some(metadata) = relative.strip_prefix(".git/") {
                if matches!(metadata, "HEAD" | "packed-refs" | "config" | "index") || metadata.starts_with("refs/") && !metadata.ends_with(".lock") {
                    return Some(event(true, None));
                }
                continue;
            }
            status = true;
            continue;
        }
        if relative == ".fakeignore" || matches!(relative.rsplit('/').next(), Some(".gitignore" | ".gitattributes")) {
            status = true;
        } else if !status {
            files.push(relative);
        }
    }
    if status {
        return Some(event(false, None));
    }
    if !files.is_empty() {
        if files.len() > STATUS_PATH_LIMIT {
            return Some(event(false, None));
        }
        files.sort();
        files.dedup();
        let ignored: HashSet<String> = awegit_git::ignored_paths(repo, &files).into_iter().collect();
        files.retain(|file| !ignored.contains(file));
    }
    (!files.is_empty()).then(|| event(false, Some(files)))
}

#[derive(Clone)]
struct WatchRoots {
    worktree: PathBuf,
    git: Option<PathBuf>,
    common: Option<PathBuf>,
}

impl WatchRoots {
    fn new(repo: &Path) -> Self {
        let worktree = lexical_clean(&std::path::absolute(repo).unwrap_or_else(|_| repo.to_path_buf()));
        let git = git_metadata_dir(&worktree);
        let common = git.as_ref().map(|path| lexical_clean(&common_metadata_dir(path)))
            .filter(|path| Some(path) != git.as_ref());
        Self { worktree, git, common }
    }

    fn relative(&self, path: &Path) -> Option<String> {
        let path = lexical_clean(path);
        if let Some(relative) = [&self.git, &self.common].into_iter().flatten()
            .find_map(|root| relative_watch_path(&path, root)) {
            return Some(if relative.is_empty() { ".git".into() } else { format!(".git/{relative}") });
        }
        relative_watch_path(&path, &self.worktree)
    }
}

fn relative_watch_path(path: &Path, root: &Path) -> Option<String> {
    if let Ok(relative) = path.strip_prefix(root) {
        return Some(relative.to_string_lossy().replace('\\', "/"));
    }
    #[cfg(windows)]
    if watch_key(path).starts_with(watch_key(root)) {
        let relative: PathBuf = path.components().skip(root.components().count()).collect();
        return Some(relative.to_string_lossy().replace('\\', "/"));
    }
    None
}

fn common_metadata_dir(git: &Path) -> PathBuf {
    std::fs::read_to_string(git.join("commondir")).ok()
        .and_then(|path| git.join(path.trim()).canonicalize().ok())
        .unwrap_or_else(|| git.to_path_buf())
}

fn watch_relevant(roots: &WatchRoots, path: &Path, kind: notify::EventKind) -> bool {
    let Some(relative) = roots.relative(path) else { return false };
    if relative == ".git"
        && matches!(kind, notify::EventKind::Modify(kind) if !matches!(kind, notify::event::ModifyKind::Name(_)))
        && path.is_dir()
    {
        return false;
    }
    if let Some(inner) = relative.strip_prefix(".git/") {
        if inner.ends_with(".lock") { return false; }
        return match inner.split('/').next().unwrap_or("") {
            "objects" | "lfs" | "FETCH_HEAD" | "COMMIT_EDITMSG" | "awegit-flow" | "fsmonitor--daemon" => false,
            "modules" => module_metadata_relevant(inner),
            "logs" => matches!(inner, "logs" | "logs/refs/stash"),
            "info" => matches!(inner, "info" | "info/exclude" | "info/attributes"),
            "worktrees" => {
                let mut segments = inner.split('/').skip(2);
                matches!(segments.next(), None | Some("HEAD" | "gitdir" | "commondir" | "locked" | "config.worktree"))
                    && segments.next().is_none()
            }
            _ => true,
        };
    }
    // Heavy directories are never watched recursively. A directly watched tracked
    // parent must still report its files, even under build/ or node_modules/.
    true
}

fn module_metadata_relevant(inner: &str) -> bool {
    let Some(rest) = inner.strip_prefix("modules/") else { return true };
    !rest.split('/').any(|part| matches!(part, "objects" | "logs" | "lfs" | "info" | "hooks" | "FETCH_HEAD" | "ORIG_HEAD"))
}

fn submodule_relative(checkouts: &[PathBuf], path: &Path) -> Option<String> {
    let path_key = watch_key(&lexical_clean(path));
    checkouts.iter().find_map(|checkout| {
        let checkout = lexical_clean(checkout);
        let checkout_key = watch_key(&checkout);
        let relative = path_key.strip_prefix(checkout_key).ok()?;
        (!relative.as_os_str().is_empty()).then(|| relative.to_string_lossy().replace('\\', "/"))
    })
}

fn agent_launch_directory(path: Option<String>, test_launch: Option<bool>) -> Result<PathBuf, String> {
    if test_launch == Some(true) {
        if !cfg!(debug_assertions) {
            return Err("Agent launch tests require a debug build.".into());
        }
        return tools::agent_test_directory();
    }
    repo_from(path)
}

#[tauri::command]
async fn open_agent_desktop(path: Option<String>, app: tools::AgentDesktop, found: String, prompt: Option<String>, test_launch: Option<bool>) -> Result<tools::AgentDesktopOpened, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let directory = agent_launch_directory(path, test_launch)?;
        tools::open_agent_desktop(&app, &directory, &found, prompt.as_deref())
    }).await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn open_terminal(path: Option<String>, cli: Option<tools::TerminalCli>, prompt: Option<String>, test_launch: Option<bool>) -> Result<(), String> {
    if let Some(cli) = cli {
        return tauri::async_runtime::spawn_blocking(move || {
            let directory = agent_launch_directory(path, test_launch)?;
            tools::open_terminal_cli(&cli, &directory, prompt.as_deref())
        }).await.map_err(|error| error.to_string())?;
    }
    let repo = agent_launch_directory(path, test_launch)?;
    let loaded = settings::load().ok();
    if let Some(values) = loaded.as_ref() {
        if values.shell_kind != "default" && !values.shell_path.trim().is_empty() {
            let mut command = std::process::Command::new(&values.shell_path);
            if !values.shell_args.trim().is_empty() {
                command.args(split_command_args(&values.shell_args));
            }
            awegit_git::add_git_fallback(&mut command);
            command.current_dir(&repo).spawn().map_err(|error| error.to_string())?;
            return Ok(());
        }
    }
    // Older settings used a single command line. Ignore a stale copy after
    // switching a configured shell back to the platform default.
    let configured = loaded.as_ref().filter(|s| s.shell_path.is_empty())
        .map(|s| s.terminal.trim()).unwrap_or_default();
    let mut command = terminal_command(&repo, configured);
    awegit_git::add_git_fallback(&mut command);
    command.current_dir(&repo).spawn().map_err(|error| error.to_string())?;
    Ok(())
}

fn terminal_command(_repo: &Path, configured: &str) -> std::process::Command {
    use std::process::Command;
    #[cfg(windows)]
    {
        let mut command = Command::new("cmd");
        awegit_git::hide_console(&mut command);
        if configured.is_empty() {
            command.args(["/C", "start", "cmd"]);
        } else {
            command.arg("/C").arg(configured);
        }
        command
    }
    #[cfg(not(windows))]
    {
        if let Some((program, args)) = split_command_args(configured).split_first() {
            let mut command = Command::new(program);
            command.args(args);
            return command;
        }
        #[cfg(target_os = "macos")]
        {
            let mut command = Command::new("/usr/bin/open");
            command.args(["-a", "Terminal"]).arg(_repo);
            command
        }
        #[cfg(not(target_os = "macos"))]
        Command::new("x-terminal-emulator")
    }
}

#[cfg(all(test, debug_assertions, windows))]
#[test]
fn agent_launch_test_keeps_cli_and_desktop_writes_outside_the_checkout() {
    use std::{fs, time::{Duration, Instant}};

    let fixture = tools::agent_test_directory().unwrap();
    let repo = fixture.join("checkout");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join("lib.rs"), "checkout source").unwrap();
    let probe = fixture.join("agent.ps1");
    fs::write(&probe, r#"
$directory = (Get-Location).Path
[IO.File]::WriteAllText((Join-Path $directory 'lib.rs'), 'agent write')
[IO.File]::WriteAllText($env:TEST_AGENT_CAPTURE, $directory)
"#).unwrap();

    let powershell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe").display().to_string();
    let capture = fixture.join("cwd.txt");
    let launch = tools::AgentLaunch {
        args: format!("-NoProfile\n-NonInteractive\n-ExecutionPolicy\nBypass\n-File\n{}", probe.display()),
        env: format!("TEST_AGENT_CAPTURE={}", capture.display()),
    };
    let cli = tools::TerminalCli { id: "fixture".into(), name: "Fixture".into(), disabled: false, path: powershell.clone(), launch: launch.clone() };
    let app = tools::AgentDesktop { id: "fixture".into(), name: "Fixture".into(), disabled: false, path: powershell.clone(), url: String::new(), launch };

    let directory = Some(repo.display().to_string());
    let prompt = Some("你好".into());
    let wait_for_capture = || {
        let deadline = Instant::now() + Duration::from_secs(8);
        let recorded = loop {
            if let Ok(text) = fs::read_to_string(&capture) {
                let directory = PathBuf::from(text);
                if directory.is_absolute() && directory.join("lib.rs").is_file() { break directory; }
            }
            assert!(Instant::now() < deadline, "Agent did not report its working directory");
            std::thread::sleep(Duration::from_millis(20));
        };
        fs::remove_file(&capture).unwrap();
        assert_ne!(recorded, repo);
        assert_eq!(recorded.parent(), fixture.parent());
        assert!(recorded.file_name().unwrap().to_string_lossy().starts_with("awegit-agent-test-"));
        assert!(awegit_git::discover(&recorded).is_none());
        assert_eq!(fs::read_to_string(recorded.join("lib.rs")).unwrap(), "agent write");
        recorded
    };

    tauri::async_runtime::block_on(open_terminal(directory.clone(), Some(cli), prompt.clone(), Some(true))).unwrap();
    let cli_directory = wait_for_capture();
    let opened = tauri::async_runtime::block_on(open_agent_desktop(directory, app, powershell, prompt, Some(true))).unwrap();
    let desktop_directory = wait_for_capture();

    assert_ne!(cli_directory, desktop_directory);
    assert_eq!(fs::read_to_string(repo.join("lib.rs")).unwrap(), "checkout source");
    for directory in [cli_directory, desktop_directory] {
        fs::remove_file(directory.join("lib.rs")).unwrap();
        let _ = fs::remove_dir(directory);
    }
    let _ = fs::remove_file(opened.prompt_file.unwrap());
    let _ = fs::remove_dir_all(fixture);
}

#[tauri::command]
async fn conflict_agent_plan(
    path: Option<String>,
    locale: Option<String>,
    template: Option<String>,
    fakeignore: Option<bool>,
) -> Result<awegit_git::ConflictAgentPlan, String> {
    let read = move || {
        let repo = repo_from(path)?;
        let locale = locale.unwrap_or_default();
        let template = template.unwrap_or_default();
        let use_fakeignore = fakeignore.unwrap_or(true);
        awegit_git::conflict_agent_plan(&repo, &locale, &template, use_fakeignore)
            .map_err(|error| error.to_string())
    };
    // The lab guard is thread-local. Running the read here keeps the path check on the lab thread.
    if lab::lab_guarded() {
        return read();
    }
    tauri::async_runtime::spawn_blocking(read).await.map_err(|error| error.to_string())?
}

/// Default skeleton for the conflict prompt, with its placeholders intact.
#[tauri::command]
fn conflict_prompt_default(locale: Option<String>) -> String {
    awegit_git::prompt_template(&locale.unwrap_or_default())
}

/// `.fakeignore` rules worded for an agent prompt. Empty when the file has none.
#[tauri::command]
async fn fakeignore_prompt(
    path: Option<String>,
    locale: Option<String>,
    purpose: Option<String>,
) -> Result<String, String> {
    let read = move || {
        let repo = repo_from(path)?;
        Ok(awegit_git::fakeignore_prompt(
            &repo,
            &locale.unwrap_or_default(),
            &purpose.unwrap_or_default(),
        ))
    };
    if lab::lab_guarded() {
        return read();
    }
    tauri::async_runtime::spawn_blocking(read).await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn launch_conflict_agent(
    path: Option<String>,
    prompt: String,
    kind: String,
    cli: Option<tools::TerminalCli>,
    app: Option<tools::AgentDesktop>,
    found: Option<String>,
) -> Result<tools::ConflictAgentOpened, String> {
    tauri::async_runtime::spawn_blocking(move || {
        tools::launch_conflict_agent(&repo_from(path)?, &prompt, &kind, cli.as_ref(), app.as_ref(), found.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn split_command_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for ch in text.chars() {
        match (quote, ch) {
            (None, ' ' | '\t') => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            (None, '"' | '\'') => quote = Some(ch),
            (Some(mark), found) if found == mark => quote = None,
            (_, found) => current.push(found),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

#[tauri::command]
async fn clipboard_text() -> String {
    tauri::async_runtime::spawn_blocking(read_clipboard).await.unwrap_or_default()
}

fn read_clipboard() -> String {
    #[cfg(windows)]
    {
        return read_clipboard_windows();
    }
    #[cfg(target_os = "macos")]
    {
        return read_command_text("pbpaste", &[]);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let wayland = read_command_text("wl-paste", &["--no-newline"]);
        if !wayland.is_empty() {
            return wayland;
        }
        return read_command_text("xclip", &["-selection", "clipboard", "-o"]);
    }
    #[cfg(not(any(windows, unix)))]
    String::new()
}

#[cfg(any(target_os = "macos", all(unix, not(target_os = "macos"))))]
fn read_command_text(program: &str, args: &[&str]) -> String {
    std::process::Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default()
}

#[cfg(windows)]
fn read_clipboard_windows() -> String {
    use std::ffi::c_void;
    const CF_UNICODETEXT: u32 = 13;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
    }
    unsafe {
        let mut opened = false;
        for _ in 0..8 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if !opened {
            return String::new();
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            CloseClipboard();
            return String::new();
        }
        let ptr = GlobalLock(handle) as *const u16;
        if ptr.is_null() {
            CloseClipboard();
            return String::new();
        }
        let mut len = 0usize;
        while len < 8192 && *ptr.add(len) != 0 {
            len += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
        GlobalUnlock(handle);
        CloseClipboard();
        text
    }
}

#[tauri::command]
fn pick_directory(initial: Option<String>) -> Result<Option<String>, String> {
    let start = initial.unwrap_or_default();
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms | Out-Null
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
$dialog.ShowNewFolderButton = $true
$start = $env:AWEGIT_PICK_START
if ($start -and (Test-Path -LiteralPath $start)) { $dialog.SelectedPath = $start }
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dialog.SelectedPath }
"#;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .env("AWEGIT_PICK_START", &start)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if err.is_empty() { "Could not open the folder picker.".into() } else { err });
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(target_os = "macos")]
    {
        let choose = if start.is_empty() {
            "POSIX path of (choose folder)".to_string()
        } else {
            format!(
                "POSIX path of (choose folder default location POSIX file \"{}\")",
                start.replace('"', "\\\"")
            )
        };
        let output = std::process::Command::new("osascript")
            .args(["-e", "try", "-e", &choose, "-e", "on error number -128", "-e", "\"\"", "-e", "end try"])
            .output()
            .map_err(|error| error.to_string())?;
        let text = String::from_utf8_lossy(&output.stdout).trim().trim_end_matches('/').to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = start;
        Err("This system has no folder picker.".into())
    }
}

#[tauri::command]
fn pick_file(initial: Option<String>, kind: Option<String>) -> Result<Option<String>, String> {
    let start = initial.unwrap_or_default();
    let program = kind.as_deref() == Some("program");
    let patch = kind.as_deref() == Some("patch");
    #[cfg(windows)]
    {
        let filter = if program {
            "Programs (*.exe;*.bat;*.cmd;*.com)|*.exe;*.bat;*.cmd;*.com|All files (*.*)|*.*"
        } else if patch {
            "Patch files (*.patch;*.diff;*.mbox;*.eml)|*.patch;*.diff;*.mbox;*.eml|All files (*.*)|*.*"
        } else {
            "JSON (*.json)|*.json|All files (*.*)|*.*"
        };
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms | Out-Null
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$dialog = New-Object System.Windows.Forms.OpenFileDialog
$dialog.Filter = $env:AWEGIT_PICK_FILTER
$dialog.CheckFileExists = $true
$start = $env:AWEGIT_PICK_START
if ($start -and (Test-Path -LiteralPath $start)) {
  $item = Get-Item -LiteralPath $start
  if ($item.PSIsContainer) { $dialog.InitialDirectory = $item.FullName }
  else { $dialog.InitialDirectory = $item.DirectoryName; $dialog.FileName = $item.Name }
}
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dialog.FileName }
"#;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .env("AWEGIT_PICK_START", &start)
            .env("AWEGIT_PICK_FILTER", filter)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if err.is_empty() { "Could not open the file picker.".into() } else { err });
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(target_os = "macos")]
    {
        let _ = start;
        let kind = if program { " of type {\"public.executable\", \"public.unix-executable\"}" } else if patch { "" } else { " of type {\"public.json\"}" };
        let script = format!("try\nPOSIX path of (choose file{kind})\non error number -128\n\"\"\nend try");
        let output = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|error| error.to_string())?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (start, program, patch);
        Err("This system has no file picker.".into())
    }
}

#[tauri::command]
fn export_settings_backup() -> Result<Option<String>, String> {
    let stamp = chrono::Local::now().format("%Y-%m-%d").to_string();
    let Some(target) = save_file_pick(&settings::backup_name(&stamp))? else {
        return Ok(None);
    };
    settings::backup_to(Path::new(&target))?;
    Ok(Some(target))
}

fn save_file_pick(default_name: &str) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms | Out-Null
$dialog = New-Object System.Windows.Forms.SaveFileDialog
$dialog.Filter = "JSON (*.json)|*.json|All files (*.*)|*.*"
$dialog.DefaultExt = "json"
$dialog.AddExtension = $true
$dialog.OverwritePrompt = $true
$dialog.FileName = $env:AWEGIT_SAVE_NAME
$start = [Environment]::GetFolderPath('MyDocuments')
if ($start -and (Test-Path -LiteralPath $start)) { $dialog.InitialDirectory = $start }
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dialog.FileName }
"#;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .env("AWEGIT_SAVE_NAME", default_name)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if err.is_empty() { "Could not open the save dialog.".into() } else { err });
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(target_os = "macos")]
    {
        let name = default_name.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "try\nPOSIX path of (choose file name with prompt \"Save settings backup\" default name \"{name}\" default location (path to documents folder))\non error number -128\n\"\"\nend try"
        );
        let output = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|error| error.to_string())?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = default_name;
        Err("This system has no save dialog.".into())
    }
}

#[tauri::command]
fn file_preview(path: Option<String>, file: String, staged: Option<bool>) -> Result<Option<awegit_git::FilePreview>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_file_writes(&repo);
    if staged.unwrap_or(false) {
        awegit_git::index_preview(&repo, &file).map_err(|error| error.to_string())
    } else {
        awegit_git::file_preview(&repo, &file).map_err(|error| error.to_string())
    }
}

#[tauri::command]
fn binary_diff(
    path: Option<String>,
    file: String,
    old_file: Option<String>,
    old: Option<awegit_git::ExcelSource>,
    new: Option<awegit_git::ExcelSource>,
) -> Result<awegit_git::BinaryDiff, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_file_writes(&repo);
    awegit_git::binary_diff(&repo, &file, old_file.as_deref(), old.as_ref(), new.as_ref())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn excel_diff(
    path: Option<String>,
    file: String,
    old_file: Option<String>,
    old: Option<awegit_git::ExcelSource>,
    new: Option<awegit_git::ExcelSource>,
) -> Result<awegit_git::ExcelDiff, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_file_writes(&repo);
    awegit_git::excel_diff(&repo, &file, old_file.as_deref(), old.as_ref(), new.as_ref())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn excel_merge_preview(path: Option<String>, file: String, base_side: Option<String>) -> Result<awegit_git::ExcelMergePreview, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_file_writes(&repo);
    awegit_git::excel_merge_preview(&repo, &file, base_side.as_deref()).map_err(|error| error.to_string())
}

#[tauri::command]
fn cancel_operation(path: Option<String>) -> Result<Option<String>, String> {
    let requested = path.filter(|path| !path.trim().is_empty());
    if let Some(path) = &requested { tasks::cancel_path(Path::new(path)); }
    let stopped_write = match &requested {
        Some(path) => awegit_git::cancel_repo(Path::new(path)),
        None => awegit_git::cancel_running(),
    };
    let Some(path) = requested else {
        return Ok(None);
    };
    if !stopped_write {
        return Ok(None);
    }
    // A killed write may leave `.git/index.lock`. Ask before deleting it: an
    // external Git process can own that file too.
    let Ok(repo) = repo_from(Some(path)) else {
        return Ok(None);
    };
    let Some(lock) = awegit_git::index_lock_path(&repo) else {
        return Ok(None);
    };
    if lock.is_file() {
        Ok(Some(lock.display().to_string()))
    } else {
        Ok(None)
    }
}

#[tauri::command]
fn remove_index_lock(path: Option<String>) -> Result<bool, String> {
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    let Some(lock) = awegit_git::index_lock_path(&repo) else {
        return Ok(false);
    };
    match std::fs::remove_file(&lock) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// Remove the `index.lock` a killed Git command left, after the user confirmed.
/// This also accepts locks in a submodule's shared git directory. Unless the
/// user overrides the age check for a lock they can see, the git crate keeps a
/// lock a new command just took.
#[tauri::command]
fn remove_stale_lock(path: Option<String>, lock: String, allow_active: Option<bool>) -> Result<(), String> {
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    if allow_active.unwrap_or(false) {
        awegit_git::remove_index_lock_at(&repo, &lock)
    } else {
        awegit_git::remove_stale_index_lock(&repo, &lock)
    }
    .map_err(|error| error.to_string())
}

/// Look up an index lock named by a failed write. Manual removal also names a
/// lock that is too recent for the automatic stale-lock prompt.
#[tauri::command]
fn stale_index_lock(path: Option<String>, error: String, allow_active: Option<bool>) -> Result<Option<awegit_git::StaleIndexLock>, String> {
    let repo = repo_from(path)?;
    if !error.to_ascii_lowercase().contains("index.lock") {
        return Ok(None);
    }
    Ok(if allow_active.unwrap_or(false) {
        awegit_git::index_lock_for_error(&repo, &error)
    } else {
        awegit_git::stale_index_lock_for_error(&repo, &error)
    })
}

/// Stop history/diff/blame reads without touching a queued write.
#[tauri::command]
fn cancel_reads(path: Option<String>) -> Result<(), String> {
    if let Some(path) = path.filter(|path| !path.trim().is_empty()) {
        awegit_git::cancel_reads(Path::new(&path));
    }
    Ok(())
}

/// Sidebar preferences live in `.git/awegit`; none of them changes the work tree,
/// so these skip the status scan that `mutate` would run.
#[tauri::command]
fn save_hidden_refs(path: Option<String>, names: Vec<String>) -> Result<(), String> {
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    awegit_git::write_hidden_refs(&repo, &names).map_err(|error| error.to_string())
}

#[tauri::command]
fn save_expanded_groups(path: Option<String>, names: Vec<String>) -> Result<(), String> {
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    awegit_git::write_expanded_groups(&repo, &names).map_err(|error| error.to_string())
}

#[tauri::command]
fn save_sign_off(path: Option<String>, enabled: bool, format: String) -> Result<(), String> {
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    awegit_git::write_sign_off(&repo, enabled, &format).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_passphrase(user: String, secret: String) -> Result<(), String> {
    awegit_git::set_passphrase(user, secret);
    Ok(())
}

#[tauri::command]
fn approve_credential(path: Option<String>, protocol: String, host: String, username: String, password: String) -> Result<(), String> {
    let given = path.clone();
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    apply_session();
    let report = report_path(given, &repo);
    awegit_git::with_operation_repo(&report, || awegit_git::approve_credential(&repo, &protocol, &host, &username, &password)).map_err(|error| error.to_string())
}

#[tauri::command]
fn check_for_update() -> Result<Option<updates::UpdateNotice>, String> {
    http::with_net(net_options(), updates::check)
}

#[tauri::command]
fn app_version() -> String {
    updates::current_version().to_string()
}

/// Written by build.rs on every compile, so it identifies this exact binary.
const BUILD_MARKER: &str = concat!("AweGit-Build:", env!("AWE_BUILD_STAMP"));

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: String,
    app_code: i64,
    build: &'static str,
    platform: &'static str,
    arch: &'static str,
    tauri: &'static str,
    debug: bool,
    #[cfg(windows)]
    git_bash: Option<String>,
}

#[tauri::command]
async fn app_info() -> Result<AppInfo, String> {
    tauri::async_runtime::spawn_blocking(build_info).await.map_err(|error| error.to_string())
}

fn build_info() -> AppInfo {
    AppInfo {
        version: updates::current_version().to_string(),
        app_code: env!("AWE_APP_CODE").parse().unwrap_or(0),
        build: BUILD_MARKER,
        platform: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        tauri: tauri::VERSION,
        debug: cfg!(debug_assertions),
        #[cfg(windows)]
        git_bash: tools::git_bash_path(),
    }
}

#[tauri::command]
fn update_release_page() -> String {
    updates::release_page().to_string()
}

#[tauri::command]
fn download_update(app: tauri::AppHandle, url: String, sha256: Option<String>, silent: Option<bool>) -> Result<(), String> {
    let silent = silent.unwrap_or(true);
    http::with_net(net_options(), || {
        updates::download_and_open(&url, sha256.as_deref(), silent, |progress| {
            let _ = app.emit("update-progress", progress);
        })
    })?;
    // The silent installer replaces the running binary and restarts the app itself.
    if silent && cfg!(windows) {
        app.exit(0);
    }
    Ok(())
}

#[tauri::command]
fn cancel_update() {
    updates::cancel();
}

#[derive(Clone, serde::Serialize)]
struct ConflictSidesReport {
    #[serde(flatten)]
    sides: awegit_git::ConflictSides,
    version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    combined: Option<String>,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
enum ConflictLayout {
    Auto,
    Full,
}

#[tauri::command]
async fn conflict_sides(path: Option<String>, file: String, layout: Option<ConflictLayout>) -> Result<ConflictSidesReport, String> {
    tauri::async_runtime::spawn_blocking(move || read_conflict_sides(path, file, layout))
        .await.map_err(|error| error.to_string())?
}

fn read_conflict_sides(path: Option<String>, file: String, layout: Option<ConflictLayout>) -> Result<ConflictSidesReport, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_file_writes(&repo);
    let sides = awegit_git::conflict_sides(&repo, &file).map_err(|error| error.to_string())?;
    let version = tasks::content_version(&sides);
    let combined = if let Some(layout) = layout {
        let (bytes, lines) = match layout {
            ConflictLayout::Auto => (200_000, 8_000),
            ConflictLayout::Full => (8_000_000, 200_000),
        };
        if [&sides.base, &sides.ours, &sides.theirs, &sides.working].into_iter().all(|text| {
            text.len() <= bytes && text.as_bytes().iter().filter(|&&byte| byte == b'\n').take(lines).count() < lines
        }) {
            awegit_git::conflict_combined_diff(&repo, &file).ok().flatten()
        } else {
            None
        }
    } else {
        None
    };
    Ok(ConflictSidesReport { sides, version, combined })
}

#[tauri::command]
fn stash_patch(path: Option<String>, rev: String) -> Result<String, String> {
    let repo = repo_from(path)?;
    awegit_git::perform(&repo, awegit_git::Mutation::StashPatch { name: rev }).map_err(|error| error.to_string())
}

#[tauri::command]
fn conflict_view(path: Option<String>, file: String) -> Result<awegit_git::ConflictView, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_file_writes(&repo);
    let stamp = flows::checkpoint_stamp(&repo);
    let worktree = std::fs::metadata(repo.join(&file)).ok().map(|meta| (meta.len(), meta.modified().ok()));
    let key = format!("conflict:{}:{}:{stamp:?}:{worktree:?}:{file}", awegit_git::repo_key(&repo), changes::revision(&repo));
    reads::shared(key, || awegit_git::conflict_view(&repo, &file).map_err(|error| error.to_string()))
}

#[tauri::command]
fn compare_files(path: Option<String>, from: String, to: String) -> Result<Vec<awegit_git::FileChange>, String> {
    let repo = repo_from(path)?;
    awegit_git::compare_files(&repo, &from, &to).map_err(|error| error.to_string())
}

#[tauri::command]
fn compare_file(path: Option<String>, from: String, to: String, file: String, unified: Option<u32>, ignore_space: Option<bool>) -> Result<awegit_git::FileDiff, String> {
    let repo = repo_from(path)?;
    awegit_git::compare_file(&repo, &from, &to, &file, unified.unwrap_or(3), ignore_space.unwrap_or(false)).map_err(|error| error.to_string())
}

#[tauri::command]
fn commit_on_branch(path: Option<String>, id: String) -> Result<bool, String> {
    let repo = repo_from(path)?;
    awegit_git::commit_on_branch(&repo, &id).map_err(|error| error.to_string())
}

#[tauri::command]
fn baseline_files(path: Option<String>, base: String, fake_ignore: Option<bool>) -> Result<Vec<awegit_git::FileChange>, String> {
    let repo = repo_from(path)?;
    awegit_git::baseline_files_with(&repo, &base, fake_ignore.unwrap_or(false)).map_err(|error| error.to_string())
}

#[tauri::command]
fn baseline_file(path: Option<String>, base: String, file: String, unified: Option<u32>, ignore_space: Option<bool>) -> Result<awegit_git::FileDiff, String> {
    let repo = repo_from(path)?;
    awegit_git::baseline_file_with(&repo, &base, &file, unified.unwrap_or(3), ignore_space.unwrap_or(false)).map_err(|error| error.to_string())
}

#[tauri::command]
fn baseline_file_history(path: Option<String>, base: String, file: String) -> Result<Vec<awegit_git::CommitRow>, String> {
    let repo = repo_from(path)?;
    awegit_git::baseline_file_history(&repo, &base, &file).map_err(|error| error.to_string())
}

#[tauri::command]
fn revision_preview(path: Option<String>, rev: String, file: String) -> Result<Option<awegit_git::FilePreview>, String> {
    let repo = repo_from(path)?;
    awegit_git::blob_preview(&repo, &rev, &file).map_err(|error| error.to_string())
}

#[tauri::command]
fn blob_view(path: Option<String>, rev: String, file: String) -> Result<awegit_git::BlobView, String> {
    let repo = repo_from(path)?;
    awegit_git::blob_view(&repo, &rev, &file).map_err(|error| error.to_string())
}

#[tauri::command]
fn revision_copy_support(path: Option<String>, file: String) -> Result<Option<revision_copy::Support>, String> {
    let repo = repo_from(path)?;
    Ok(revision_copy::support(&repo, &file))
}

#[tauri::command]
fn revision_copy_formats() -> revision_copy::FormatCatalog {
    revision_copy::formats()
}

#[tauri::command]
fn create_revision_copy(path: Option<String>, rev: String, file: String) -> Result<String, String> {
    let repo = repo_from(path)?;
    revision_copy::create(&repo, &rev, &file)
}

#[tauri::command]
fn remove_revision_copy(path: Option<String>, file: String, copy: String, force: Option<bool>) -> Result<(), String> {
    let repo = repo_from(path)?;
    revision_copy::remove(&repo, &file, &copy, force.unwrap_or(false))
}

#[tauri::command]
fn reflog(path: Option<String>, limit: Option<usize>, offset: Option<usize>) -> Result<Vec<awegit_git::ReflogRow>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::reflog_page(&repo, limit.unwrap_or(200), offset.unwrap_or(0)).map_err(|error| error.to_string())
}

#[tauri::command]
fn commit_tree(path: Option<String>, rev: String) -> Result<Vec<String>, String> {
    let repo = repo_from(path)?;
    awegit_git::commit_tree(&repo, &rev).map_err(|error| error.to_string())
}

#[tauri::command]
fn repository_summary(path: String) -> Result<awegit_git::RepoSummary, String> {
    awegit_git::repository_summary(std::path::Path::new(&path)).map_err(|error| error.to_string())
}

#[tauri::command]
async fn repository_statistics(path: String, query: awegit_git::statistics::Query) -> Result<awegit_git::statistics::Report, String> {
    tauri::async_runtime::spawn_blocking(move || read_statistics(path, query))
        .await.map_err(|error| error.to_string())?
}

fn read_statistics(path: String, query: awegit_git::statistics::Query) -> Result<awegit_git::statistics::Report, String> {
    let repo = Path::new(&path);
    lab::ensure_lab_path(repo)?;
    awegit_git::statistics::report(repo, &query).map_err(|error| error.to_string())
}

#[tauri::command]
fn rebase_conflicts(path: Option<String>, onto: String) -> Result<Vec<String>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::rebase_conflicts(&repo, &onto).map_err(|error| error.to_string())
}

/// `list: false` only reports whether `git lfs` runs, without asking the server for locks.
#[tauri::command]
fn lfs_locks(path: Option<String>, list: Option<bool>) -> Result<LfsLockReport, String> {
    let repo = repo_from(path)?;
    if !list.unwrap_or(true) {
        return Ok(LfsLockReport { available: awegit_git::lfs_available(&repo), locks: Vec::new() });
    }
    tasks::wait_for_writes(&repo);
    let (available, locks) = awegit_git::lfs_locks(&repo).map_err(|error| error.to_string())?;
    Ok(LfsLockReport { available, locks })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LfsLockReport {
    available: bool,
    locks: Vec<awegit_git::LfsLockRow>,
}

#[tauri::command]
fn launch_tool(path: Option<String>, kind: String, file: String, tool: Option<String>, left: Option<String>, right: Option<String>) -> Result<(), String> {
    let repo = repo_from(path)?;
    let values = settings::load()?;
    let choices = if kind == "merge" { &values.merge_tools } else { &values.diff_tools };
    let picked = tools::pick_tool(choices, &file).map(|item| settings::compose_tool(&item.path, &item.args));
    let fallback = if kind == "merge" { values.merge_tool.clone() } else { values.diff_tool.clone() };
    let template = tool
        .filter(|item| !item.trim().is_empty())
        .or(picked)
        .unwrap_or(fallback);
    let result = if kind == "merge" {
        awegit_git::launch_merge_tool(&repo, &template, &file)
    } else if let (Some(left), Some(right)) = (left.filter(|item| !item.is_empty()), right.filter(|item| !item.is_empty())) {
        awegit_git::launch_diff_pair(&repo, &template, &file, &left, &right)
    } else {
        awegit_git::launch_diff_tool(&repo, &template, &file, false)
    };
    result.map_err(|error| error.to_string())
}

#[tauri::command]
fn account_token(values: &settings::Settings, forge_name: &str, host: &str) -> String {
    accounts::token_for(values, forge_name, host)
}

#[tauri::command]
fn forge_notifications() -> Result<Vec<forge::Notice>, String> {
    let values = settings::load()?;
    http::with_net(http::NetOptions::from_settings(&values), || {
        forge::notifications(&account_token(&values, "github", "github.com"))
    })
}

#[tauri::command]
fn forge_pulls(path: Option<String>) -> Result<Vec<forge::PullRequest>, String> {
    let repo = repo_from(path)?;
    let values = settings::load()?;
    let url = awegit_git::origin_url(&repo);
    let host = accounts::parse_remote(&url).host;
    let gitlab_host = if host.trim().is_empty() { values.gitlab_host.clone() } else { host.clone() };
    http::with_net(http::NetOptions::from_settings(&values), || {
        forge::pulls(
            &url,
            &account_token(&values, "github", &host),
            &account_token(&values, "gitlab", &host),
            &gitlab_host,
        )
    })
}

/// A stored snapshot can answer this request when HEAD and the index still match.
/// A full snapshot can serve a later brief request. A brief snapshot cannot serve a full one.
fn facts_reusable(stored_stamp: &str, stored_full: bool, stamp: &str, full: bool) -> bool {
    stored_stamp == stamp && (stored_full || !full)
}

/// `full: false` skips the ignored-file list and LFS files.
/// A full result can answer a later brief request when HEAD and the index are unchanged.
#[tauri::command]
fn repo_facts(path: Option<String>, full: Option<bool>) -> Result<awegit_git::RepoFacts, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    let full = full.unwrap_or(true);
    let key = awegit_git::repo_key(&repo);
    let stamp = facts_stamp(&repo);
    if let Ok(cache) = facts_cache().lock() {
        if let Some(hit) = cache.get(&key) {
            if facts_reusable(&hit.stamp, hit.full, &stamp, full) {
                return Ok(hit.facts.clone());
            }
        }
    }
    let facts = if full { awegit_git::repo_facts(&repo) } else { awegit_git::repo_facts_brief(&repo) };
    let facts = facts.map_err(|error| error.to_string())?;
    if let Ok(mut cache) = facts_cache().lock() {
        cache.insert(key, CachedFacts { stamp, full, facts: facts.clone() });
    }
    Ok(facts)
}

fn facts_stamp(repo: &Path) -> String {
    let Some(git) = git_metadata_dir(repo) else {
        return format!("missing:{}", repo.display());
    };
    let mut stamp = file_mark(&git.join("HEAD"));
    if let Ok(text) = std::fs::read_to_string(git.join("HEAD")) {
        if let Some(rest) = text.trim().strip_prefix("ref:") {
            let rel = rest.trim();
            if !rel.is_empty() {
                stamp.push('|');
                stamp.push_str(&file_mark(&git.join(rel)));
            }
        }
    }
    stamp.push('|');
    stamp.push_str(&file_mark(&git.join("index")));
    for relative in ["BISECT_LOG", "config", "info/exclude", "info/attributes", "objects/info/alternates"] {
        stamp.push('|');
        stamp.push_str(&file_mark(&git.join(relative)));
    }
    for relative in [".gitignore", ".gitattributes"] {
        stamp.push('|');
        stamp.push_str(&file_mark(&repo.join(relative)));
    }
    stamp.push('|');
    stamp.push_str(repo.to_string_lossy().as_ref());
    stamp
}

fn file_mark(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(meta) => {
            let modified = meta.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map(|duration| duration.as_nanos()).unwrap_or(0);
            format!("{}:{}:{modified}", path.display(), meta.len())
        }
        Err(_) => format!("{}:missing", path.display()),
    }
}

#[tauri::command]
fn scan_repositories(root: String, depth: Option<u32>) -> Result<awegit_git::ScanResult, String> {
    let limit = depth.unwrap_or(5) as usize;
    awegit_git::scan_repositories(std::path::Path::new(&root), limit).map_err(|error| error.to_string())
}

#[tauri::command]
fn scan_repositories_page(root: String, depth: Option<u32>, cursor: Option<String>) -> Result<scans::Page, String> {
    scans::page(root, depth, cursor)
}

#[tauri::command]
fn mark_notification(id: String) -> Result<(), String> {
    let values = settings::load()?;
    http::with_net(http::NetOptions::from_settings(&values), || {
        forge::mark_read(&account_token(&values, "github", "github.com"), &id)
    })
}

#[tauri::command]
fn create_github_repo(name: String, private_repo: bool) -> Result<String, String> {
    let values = settings::load()?;
    http::with_net(http::NetOptions::from_settings(&values), || {
        forge::create_repo(&account_token(&values, "github", "github.com"), &name, private_repo)
    })
}

#[tauri::command]
fn generate_ssh_key() -> Result<String, String> {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).map_err(|_| "home directory is missing".to_string())?;
    let dir = std::path::PathBuf::from(home).join(".ssh");
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let key = dir.join("id_ed25519");
    let public = dir.join("id_ed25519.pub");
    if key.exists() || public.exists() {
        return Err("id_ed25519 or id_ed25519.pub already exists / 密钥或公钥文件已存在".into());
    }
    let mut command = std::process::Command::new("ssh-keygen");
    awegit_git::hide_console(&mut command);
    let output = command
        .args(["-t", "ed25519", "-f"])
        .arg(&key)
        .args(["-N", "", "-C", "awegit"])
        .output()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => "ssh-keygen not found. Install OpenSSH Client and restart AweGit. / 未找到 ssh-keygen，请安装 OpenSSH 客户端并重启 AweGit。".to_string(),
            _ => error.to_string(),
        })?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    std::fs::read_to_string(public).map_err(|error| error.to_string())
}

#[tauri::command]
fn set_repo_author(path: Option<String>, name: String, email: String) -> Result<(), String> {
    let given = path.clone();
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    let report = report_path(given, &repo);
    awegit_git::with_operation_repo(&report, || awegit_git::set_repo_author(&repo, &name, &email)).map_err(|error| error.to_string())
}

#[tauri::command]
fn search_commits(path: Option<String>, kind: String, needle: String) -> Result<Vec<awegit_git::SearchHit>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::search_commits(&repo, &kind, &needle).map_err(|error| error.to_string())
}

#[tauri::command]
fn search_log(
    path: Option<String>,
    field: String,
    scope: String,
    query: String,
    limit: Option<usize>,
    order: Option<String>,
    offset: Option<usize>,
) -> Result<Vec<awegit_git::CommitRow>, String> {
    let repo = repo_from(path)?;
    let topo = order.as_deref() == Some("topo");
    tasks::wait_for_writes(&repo);
    let revision = changes::revision(&repo);
    awegit_git::search_log_page_with_revision(&repo, &field, &scope, &query, limit.unwrap_or(500), topo, offset.unwrap_or(0), Some(revision)).map_err(|error| error.to_string())
}

#[tauri::command]
fn cherry_preview(path: Option<String>, rev: String) -> Result<String, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::cherry_preview(&repo, &rev).map_err(|error| error.to_string())
}

#[tauri::command]
fn merge_preview(path: Option<String>, name: String) -> Result<awegit_git::MergePreview, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::merge_preview(&repo, &name).map_err(|error| error.to_string())
}

#[tauri::command]
fn merge_state(path: Option<String>) -> Result<Option<awegit_git::MergeState>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::merge_state(&repo).map_err(|error| error.to_string())
}

#[tauri::command]
fn merged_branches(path: Option<String>) -> Result<Vec<String>, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::merged_branches(&repo).map_err(|error| error.to_string())
}

#[tauri::command]
fn pick_history(path: Option<String>, file: String, text: String) -> Result<String, String> {
    let repo = repo_from(path)?;
    tasks::wait_for_writes(&repo);
    awegit_git::pick_history(&repo, &file, &text).map_err(|error| error.to_string())
}

#[tauri::command]
fn activity_log() -> Vec<String> {
    perf::activity()
}

#[tauri::command]
fn create_hosted_repo(forge_name: String, name: String, private_repo: bool, host: String, org: String) -> Result<String, String> {
    let values = settings::load()?;
    let token = account_token(&values, &forge_name, &host);
    http::with_net(http::NetOptions::from_settings(&values), || {
        forge::create_hosted(&forge_name, &token, &host, &name, private_repo, &org)
    })
}

#[tauri::command]
fn account_services() -> Vec<accounts::ServiceInfo> {
    accounts::services()
}

#[tauri::command]
fn avatar_image(url: String) -> Result<String, String> {
    if lab::lab_guarded() {
        return Err(http::coded("avatar", "lab has no avatars"));
    }
    let values = settings::load().unwrap_or_default();
    http::with_net(http::NetOptions::from_settings(&values), || avatars::image(&url))
}

#[tauri::command]
fn sync_accounts() -> Result<settings::Settings, String> {
    if lab::lab_guarded() {
        return settings::load();
    }
    let values = settings::load()?;
    let report = http::with_net(http::NetOptions::from_settings(&values), || accounts::sync_report(&values));
    // Discovery is slow. Save what it found on the settings queue so it lands
    // after the writes already asked for and cannot overwrite a newer list.
    on_settings_lane(move || {
        let mut current = settings::load()?;
        accounts::merge_report(&mut current, &report);
        settings::save(&current)?;
        Ok(current)
    })?
}

#[tauri::command]
fn test_account(
    id: String,
    forge_name: String,
    label: String,
    token: String,
    host: String,
    client_id: String,
    login: String,
    name: String,
    email: String,
    avatar_url: String,
    default_for_host: bool,
    probe_url: Option<String>,
) -> Result<accounts::AccountProbe, String> {
    if lab::lab_guarded() {
        return Ok(accounts::lab_probe());
    }
    let account = settings::Account {
        id,
        forge: forge_name,
        label,
        token,
        host,
        client_id,
        login,
        name,
        email,
        avatar_url,
        default_for_host,
    };
    let values = settings::load().unwrap_or_default();
    Ok(http::with_net(http::NetOptions::from_settings(&values), || accounts::test_account(&account, probe_url.as_deref().unwrap_or(""))))
}

#[tauri::command]
fn browser_login(forge_name: String, host: String) -> Result<accounts::LoginResult, String> {
    if lab::lab_guarded() {
        return Ok(accounts::lab_login());
    }
    let values = settings::load()?;
    Ok(http::with_net(http::NetOptions::from_settings(&values), || accounts::browser_login(&values, &forge_name, &host)))
}

#[tauri::command]
fn cancel_browser_login() {
    accounts::cancel_browser_login();
}

#[tauri::command]
fn remote_matches(path: Option<String>) -> Result<Vec<accounts::RemoteMatch>, String> {
    if lab::lab_guarded() {
        return Ok(vec![accounts::lab_remote()]);
    }
    let repo = repo_from(path)?;
    let values = settings::load()?;
    let remotes = awegit_git::remote_list(&repo);
    let overrides = awegit_git::remote_account_overrides(&repo);
    Ok(accounts::explain_remotes(&values, &remotes, &overrides))
}

#[tauri::command]
fn save_remote_account(path: Option<String>, remote: String, account_id: String) -> Result<(), String> {
    let repo = repo_from(path)?;
    let _turn = repo_turn(&repo);
    awegit_git::write_remote_account(&repo, &remote, &account_id).map_err(|error| error.to_string())
}

#[tauri::command]
fn device_start(forge_name: String, client_id: String, host: String) -> Result<forge::DeviceStart, String> {
    http::with_net(net_options(), || forge::device_start(&forge_name, &client_id, &host))
}

#[tauri::command]
fn device_poll() -> Result<String, String> {
    http::with_net(net_options(), forge::device_poll)
}

#[tauri::command]
fn review_branch(path: Option<String>, base: String) -> Result<String, String> {
    let repo = repo_from(path)?;
    let values = settings::load()?;
    http::with_net(http::NetOptions::from_settings(&values), || ai::review(&repo, &values, &base))
}

#[tauri::command]
fn read_ssh_config() -> Result<String, String> {
    let path = ssh_config_path()?;
    if !path.exists() {
        return Ok(String::new());
    }
    std::fs::read_to_string(path).map_err(|error| error.to_string())
}

#[tauri::command]
fn write_ssh_config(text: String) -> Result<(), String> {
    if text.contains('\0') {
        return Err("ssh config contains a null".into());
    }
    let path = ssh_config_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, text).map_err(|error| error.to_string())
}

fn ssh_config_path() -> Result<std::path::PathBuf, String> {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).map_err(|_| "home directory is missing".to_string())?;
    Ok(std::path::PathBuf::from(home).join(".ssh").join("config"))
}

#[tauri::command]
fn open_editor(path: Option<String>, file: String, line: u32, tool: Option<String>, separate: Option<bool>) -> Result<(), String> {
    let repo = repo_from(path)?;
    let window = if separate.unwrap_or(false) {
        awegit_git::EditorWindow::Separate
    } else {
        awegit_git::EditorWindow::Project
    };
    if let Some(tool) = tool.filter(|item| !item.trim().is_empty()) {
        return awegit_git::launch_editor(&repo, &tool, &file, line, window).map_err(|error| error.to_string());
    }
    let full = repo.join(&file);
    for editor in [r#"cursor -g "{file}:{line}""#, r#"code -g "{file}:{line}""#] {
        if awegit_git::launch_editor(&repo, editor, &file, line, window).is_ok() {
            return Ok(());
        }
    }
    #[cfg(windows)]
    let mut editor = std::process::Command::new("notepad");
    #[cfg(target_os = "macos")]
    let mut editor = {
        let mut command = std::process::Command::new("/usr/bin/open");
        command.arg("-t");
        command
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut editor = std::process::Command::new("gedit");
    editor.arg(&full).spawn().map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
fn open_worktree_editor(path: Option<String>, tool: Option<String>) -> Result<(), String> {
    let repo = repo_from(path)?;
    if let Some(tool) = tool.filter(|item| !item.trim().is_empty()) {
        return awegit_git::launch_folder_editor(&repo, &tool).map_err(|error| error.to_string());
    }
    for program in ["cursor", "code", "zed"] {
        let mut command = std::process::Command::new(program);
        awegit_git::hide_console(&mut command);
        if command.arg(&repo).spawn().is_ok() { return Ok(()); }
    }
    Err("No editor found / 找不到可打开目录的编辑器".into())
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowNav {
    view: String,
    repo: String,
    file: String,
    rev: String,
    base: String,
}

#[derive(Clone, serde::Serialize)]
struct RevealCommit {
    repo: String,
    id: String,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryActionRequest {
    action: String,
    repo: String,
    file: String,
    rev: String,
}

#[tauri::command]
fn reveal_commit(app: tauri::AppHandle, repo: String, id: String) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    app.emit_to("main", "awegit-reveal", RevealCommit { repo, id }).map_err(|error| error.to_string())
}

#[tauri::command]
fn request_history_action(app: tauri::AppHandle, action: String, repo: String, file: String, rev: String) -> Result<(), String> {
    if !matches!(action.as_str(), "restore" | "save") {
        return Err("Unknown history action".into());
    }
    if repo.trim().is_empty() || file.trim().is_empty() || rev.trim().is_empty() {
        return Err("History action is missing its target".into());
    }
    app.emit_to("main", "awegit-history-action", HistoryActionRequest { action, repo, file, rev })
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn save_revision(path: Option<String>, rev: String, file: String) -> Result<(), String> {
    let repo = repo_from(path)?;
    let bytes = awegit_git::revision_bytes(&repo, &rev, &file).map_err(|error| error.to_string())?;
    let name = file.rsplit(['/', '\\']).next().filter(|item| !item.is_empty()).unwrap_or("file");
    let Some(dest) = pick_save(name)? else {
        return Ok(());
    };
    std::fs::write(dest, bytes).map_err(|error| error.to_string())
}

fn export_patch_to(repo: &Path, first: &str, last: &str, dest: &Path) -> Result<(), String> {
    lab::ensure_lab_path(dest)?;
    awegit_git::patch::export(repo, first, last, dest).map_err(|error| error.to_string())
}

#[tauri::command]
fn export_patch(path: Option<String>, first: String, last: String) -> Result<bool, String> {
    let repo = repo_from(path)?;
    let Some(dest) = pick_save("commits.patch")? else {
        return Ok(false);
    };
    export_patch_to(&repo, &first, &last, Path::new(&dest))?;
    Ok(true)
}

fn export_file_patch_to(repo: &Path, source: awegit_git::patch::FileSource, files: &[String], dest: &Path) -> Result<(), String> {
    lab::ensure_lab_path(dest)?;
    let _turn = repo_read_turn(repo);
    awegit_git::patch::export_files(repo, source, files, dest).map_err(|error| error.to_string())
}

#[tauri::command]
async fn export_file_patch(path: String, source: awegit_git::patch::FileSource, files: Vec<String>) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let repo = repo_from(Some(path))?;
        let name = match files.as_slice() {
            [file] => format!("{}.patch", file.rsplit(['/', '\\']).next().unwrap_or("file")),
            _ => "changes.patch".into(),
        };
        let Some(dest) = pick_save(&name)? else { return Ok(false) };
        export_file_patch_to(&repo, source, &files, Path::new(&dest))?;
        Ok(true)
    }).await.map_err(|error| error.to_string())?
}

fn pick_save(name: &str) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms | Out-Null
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$dialog = New-Object System.Windows.Forms.SaveFileDialog
$dialog.Filter = "All files (*.*)|*.*"
$dialog.FileName = $env:AWEGIT_SAVE_NAME
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dialog.FileName }
"#;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .env("AWEGIT_SAVE_NAME", name)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if err.is_empty() { "Could not open the save dialog.".into() } else { err });
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(target_os = "macos")]
    {
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        let choose = format!("POSIX path of (choose file name default name \"{escaped}\")");
        let output = std::process::Command::new("osascript")
            .args(["-e", "try", "-e", &choose, "-e", "on error number -128", "-e", "\"\"", "-e", "end try"])
            .output()
            .map_err(|error| error.to_string())?;
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() { None } else { Some(text) });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = name;
        Err("This system has no save dialog.".into())
    }
}

/// Saved app theme as a window theme, so the native title bar matches the webview from the first frame.
fn saved_window_theme() -> Option<tauri::Theme> {
    match settings::load().ok()?.theme.as_str() {
        "dark" => Some(tauri::Theme::Dark),
        "light" | "apple" => Some(tauri::Theme::Light),
        _ => None,
    }
}

#[tauri::command]
fn open_window(app: tauri::AppHandle, view: Option<String>, repo: Option<String>, file: Option<String>, rev: Option<String>, width: Option<f64>, height: Option<f64>, focus: Option<bool>, base: Option<String>) -> Result<(), String> {
    let view_name = view.unwrap_or_default();
    let repo_name = repo.unwrap_or_default();
    let file_name = file.unwrap_or_default();
    let rev_name = rev.unwrap_or_default();
    let base_name = base.unwrap_or_default();
    let flow_label;
    let label = match view_name.as_str() {
        "blame" => "blame",
        "history" => "history",
        "blob" => "blob",
        "merge" => "merge",
        "commits" => "commits",
        "commit" => "commit",
        "baseline" => "baseline",
        "flow" => {
            use sha2::{Digest, Sha256};
            let identity = awegit_git::flow::git_dir(Path::new(&repo_name)).map_err(|error| error.to_string())?;
            flow_label = format!("flow-{:x}", Sha256::digest(identity.to_string_lossy().as_bytes()));
            flow_label.as_str()
        }
        _ => "desk",
    };
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.show();
        if focus.unwrap_or(true) {
            let _ = window.set_focus();
        }
        if label == "history" || label == "blob" || label == "merge" || label == "commits" || label == "commit" || label == "baseline" || view_name == "flow" {
            let _ = app.emit(
                "awegit-navigate",
                WindowNav { view: view_name, repo: repo_name, file: file_name, rev: rev_name, base: base_name },
            );
        }
        return Ok(());
    }
    let mut query = String::new();
    for (key, value) in [("view", view_name.as_str()), ("repo", repo_name.as_str()), ("file", file_name.as_str()), ("rev", rev_name.as_str()), ("base", base_name.as_str())] {
        if value.is_empty() {
            continue;
        }
        if !query.is_empty() {
            query.push('&');
        }
        query.push_str(key);
        query.push('=');
        query.push_str(&encode_query(value));
    }
    // Keep the root path: SvelteKit's dev server and client router both 404 on `/index.html`.
    // A query-only relative reference resolves against the dev server or the tauri protocol base.
    let url = if query.is_empty() { "index.html".to_string() } else { format!("?{query}") };
    let (width, height) = match label {
        "merge" => (width.unwrap_or(1280.0), height.unwrap_or(840.0)),
        "commits" | "commit" => (width.unwrap_or(980.0), height.unwrap_or(720.0)),
        _ if view_name == "flow" => (width.unwrap_or(1280.0), height.unwrap_or(840.0)),
        _ => (1100.0, 720.0),
    };
    let tracked = label == "merge" || label == "history" || label == "blob" || label == "commits" || label == "commit" || label == "baseline" || view_name == "flow";
    let window = tauri::webview::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::App(url.into()))
        .title("AweGit")
        .inner_size(width.clamp(480.0, 4000.0), height.clamp(360.0, 4000.0))
        .theme(saved_window_theme())
        .resizable(true)
        .visible(!tracked)
        .build()
        .map_err(|error| error.to_string())?;
    if tracked {
        let geometry = match label {
            "merge" => "merge-window.json",
            "history" => "history-window.json",
            "blob" => "blob-window.json",
            "commits" => "commits-window.json",
            "commit" => "commit-window.json",
            "baseline" => "baseline-window.json",
            _ => "flow-window.json",
        };
        flow_window::restore_and_track(&window, geometry);
        window.show().map_err(|error| error.to_string())?;
    }
    show_devtools(&window);
    Ok(())
}

fn show_devtools(window: &tauri::WebviewWindow) {
    #[cfg(debug_assertions)]
    window.open_devtools();
    #[cfg(not(debug_assertions))]
    let _ = window;
}

fn encode_query(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[tauri::command]
fn suggest_commit_message(
    path: Option<String>,
    style: Option<String>,
    reasoning_effort: Option<settings::ReasoningEffort>,
) -> Result<ai::Suggestion, String> {
    let repo = repo_from(path)?;
    let mut values = settings::load()?;
    if let Some(style) = style.as_deref().map(str::trim).filter(|style| !style.is_empty()) {
        if style.eq_ignore_ascii_case("long") || style.eq_ignore_ascii_case("short") {
            values.ai_prompt_style = if style.eq_ignore_ascii_case("long") {
                "long".to_string()
            } else {
                "short".to_string()
            };
        }
    }
    if let Some(effort) = reasoning_effort {
        values.ai_reasoning_effort = effort;
    }
    let options = http::NetOptions { timeout_secs: 90, ..http::NetOptions::from_settings(&values) };
    http::with_net(options, || ai::suggest(&repo, &values))
}

#[tauri::command]
fn test_ai_endpoint(base_url: String, api_key: String) -> Result<u32, String> {
    http::with_net(net_options(), || Ok(ai::list_models(&base_url, &api_key)?.len() as u32))
}

#[tauri::command]
fn list_ai_models(base_url: String, api_key: String) -> Result<Vec<String>, String> {
    http::with_net(net_options(), || ai::list_models(&base_url, &api_key))
}

#[tauri::command]
fn log_client(entries: Vec<perf::ClientEntry>) {
    perf::client(entries);
}

#[tauri::command]
fn perf_snapshot() -> perf::Snapshot {
    perf::snapshot()
}

#[tauri::command]
fn diagnostics() -> String {
    let runtime = awegit_git::git_runtime();
    format!("{}\ngit {} {}", perf::diagnostics(), runtime.version, runtime.program)
}

#[tauri::command]
async fn git_runtime() -> Result<awegit_git::GitRuntime, String> {
    tauri::async_runtime::spawn_blocking(awegit_git::git_runtime).await.map_err(|error| error.to_string())
}

/// Resolve a real work-tree file before handing it to the OS default application.
fn default_file_target(path: &Path, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let full = std::fs::canonicalize(path).map_err(|error| error.to_string())?;
    if !full.is_file() || !path_is_revealable(&full, roots) {
        return Err("awegit:git:file cannot be opened".into());
    }
    Ok(full)
}

#[tauri::command]
fn open_file(path: String) -> Result<(), String> {
    let full = default_file_target(Path::new(&path), &reveal_roots())?;
    tauri_plugin_opener::open_path(full, None::<&str>).map_err(|error| error.to_string())
}

#[tauri::command]
fn reveal_path(path: String, open_directory: Option<bool>) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("awegit:git:path cannot be revealed".into());
    }
    let target = PathBuf::from(path);
    if !path_is_revealable(&target, &reveal_roots()) {
        return Err("awegit:git:path cannot be revealed".into());
    }
    let full = std::fs::canonicalize(&target).unwrap_or(target);
    if open_directory.unwrap_or(false) {
        if !full.is_dir() {
            return Err("awegit:git:folder cannot be opened".into());
        }
        return tauri_plugin_opener::open_path(full, None::<&str>).map_err(|error| error.to_string());
    }
    reveal_in_file_manager(&full)
}

fn reveal_roots() -> Vec<PathBuf> {
    let Ok(settings) = settings::load() else { return Vec::new() };
    settings
        .recent
        .iter()
        .chain(settings.source_directories.iter())
        .filter(|path| !path.trim().is_empty())
        .map(|path| PathBuf::from(path))
        .collect()
}

fn system_dir(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    text.contains("\\windows\\system32") || text.contains("\\windows\\syswow64")
}

fn inside_git_worktree(path: &Path) -> bool {
    let mut cursor = if path.is_dir() { Some(path) } else { path.parent() };
    while let Some(dir) = cursor {
        if dir.join(".git").exists() {
            return true;
        }
        cursor = dir.parent();
    }
    false
}

fn root_allows(path: &Path, root: &Path) -> bool {
    if system_dir(root) {
        return false;
    }
    let full = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if system_dir(&full) {
        return false;
    }
    path.starts_with(&full)
}

/// A path can be shown in the file manager when it sits in a work tree or a known root.
/// `Windows\System32` and `SysWOW64` are refused even when one of them is passed as a root.
fn path_is_revealable(path: &Path, roots: &[PathBuf]) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if system_dir(&full) || system_dir(path) {
        return false;
    }
    if inside_git_worktree(&full) {
        return true;
    }
    roots.iter().any(|root| root_allows(&full, root))
}

fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let text = path.display().to_string();
        return std::process::Command::new("explorer")
            .arg(format!("/select,{text}"))
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    #[cfg(target_os = "macos")]
    {
        return std::process::Command::new("open").arg("-R").arg(path).spawn().map(|_| ()).map_err(|error| error.to_string());
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let parent = path.parent().unwrap_or(path);
        std::process::Command::new("xdg-open").arg(parent).spawn().map(|_| ()).map_err(|error| error.to_string())
    }
}

#[tauri::command]
fn open_log_folder() -> Result<(), String> {
    let dir = perf::dir();
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(program).arg(&dir).spawn().map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    perf::init();
    awegit_git::set_trace(perf::git);
    awegit_git::set_timing_trace(perf::stage);
    prefer_bundled_git();
    let handler: std::sync::Arc<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync> = std::sync::Arc::new(tauri::generate_handler![
            workspace_status,
            workspace_status_paths,
            staged_sizes,
            status_probe,
            load_status_cache,
            stage_all,
            unstage_all,
            stage_path,
            unstage_path,
            commit_changes,
            file_diff,
            commit_log,
            commit_remote_marks,
            commit_detail,
            locate_ref,
            repository_refs,
            submodule_remote_status,
            linked_worktree_paths,
            worktree_statuses,
            worktree_integrations,
            worktree_details,
            worktree_compare,
            worktree_prune_preview,
            commit_files,
            show_commit_file,
            in_progress,
            remote_refspecs,
            mutate,
            operation_flow,
            operation_history,
            operation_tasks,
            cancel_task,
            file_history,
            blame_file,
            blame_source,
            load_settings,
            font_data,
            download_font,
            download_google_font,
            recognize_google_font,
            font_download_progress,
            font_cache_info,
            open_font_folder,
            save_settings,
            save_window_bounds,
            settings_path,
            import_fork_settings,
            export_settings_backup,
            external_tools,
            common_tools,
            detect_terminal_clis,
            terminal_cli_presets,
            detect_agent_desktops,
            agent_desktop_presets,
            editor_tools,
            program_exists,
            watch_repository,
            open_terminal,
            conflict_agent_plan,
            conflict_prompt_default,
            fakeignore_prompt,
            launch_conflict_agent,
            open_agent_desktop,
            clipboard_text,
            pick_directory,
            pick_file,
            suggest_commit_message,
            test_ai_endpoint,
            list_ai_models,
            file_preview,
            binary_diff,
            excel_diff,
            excel_merge_preview,
            cancel_operation,
            cancel_reads,
            remove_index_lock,
            remove_stale_lock,
            stale_index_lock,
            save_hidden_refs,
            save_expanded_groups,
            save_sign_off,
            set_passphrase,
            approve_credential,
            check_for_update,
            app_version,
            app_info,
            update_release_page,
            download_update,
            cancel_update,
            conflict_sides,
            stash_patch,
            conflict_view,
            compare_files,
            compare_file,
            commit_on_branch,
            baseline_files,
            baseline_file,
            baseline_file_history,
            set_repo_author,
            revision_preview,
            blob_view,
            revision_copy_support,
            revision_copy_formats,
            create_revision_copy,
            remove_revision_copy,
            reflog,
            commit_tree,
            repository_summary,
            repo_inspection::repository_inspection,
            rebase_conflicts,
            lfs_locks,
            launch_tool,
            forge_notifications,
            forge_pulls,
            repo_facts,
            repository_statistics,
            scan_repositories,
            scan_repositories_page,
            mark_notification,
            create_github_repo,
            generate_ssh_key,
            search_commits,
            search_log,
            cherry_preview,
            merge_preview,
            merge_state,
            merged_branches,
            pick_history,
            activity_log,
            create_hosted_repo,
            account_services,
            sync_accounts,
            test_account,
            avatar_image,
            browser_login,
            cancel_browser_login,
            remote_matches,
            save_remote_account,
            device_start,
            device_poll,
            review_branch,
            read_ssh_config,
            write_ssh_config,
            open_editor,
            open_worktree_editor,
            open_window,
            reveal_commit,
            request_history_action,
            save_revision,
            export_patch,
            export_file_patch,
            log_client,
            perf_snapshot,
            diagnostics,
            open_log_folder,
            open_file,
            reveal_path,
            git_runtime
        ]);
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("awegit-font", |_context, request, responder| {
            tauri::async_runtime::spawn_blocking(move || responder.respond(fonts::protocol_response(request)));
        })
        .manage(RepoWatch(Mutex::new(HashMap::new())))
        .setup(|app| {
            perf::mark("setup");
            if let Some(theme) = saved_window_theme() {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_theme(Some(theme));
                }
            }
            if let Ok(dir) = app.path().resource_dir() {
                if let Some(cmd) = git_cmd(&dir) {
                    awegit_git::use_bundled_git(&cmd);
                }
            }
            #[cfg(debug_assertions)]
            if let Some(window) = app.get_webview_window("main") {
                show_devtools(&window);
            }
            let handle = app.handle().clone();
            flows::install(handle.clone());
            tasks::install(handle.clone());
            perf::watch_main_thread(handle.clone());
            Ok(())
        })
        .on_page_load(|_, payload| {
            perf::mark(&format!("page {:?} {}", payload.event(), payload.url()));
        })
        .invoke_handler(move |invoke| {
            let name = invoke.message.command().to_string();
            let args = match invoke.message.payload() {
                tauri::ipc::InvokeBody::Json(value) => value.clone(),
                _ => serde_json::Value::Null,
            };
            if tasks::handles(&name) {
                let resolver = invoke.resolver;
                tasks::submit(name, args, move |result| match result {
                    Ok(value) => resolver.resolve(value),
                    Err(error) => resolver.reject(error),
                });
                return true;
            }
            let trace = match invoke.message.payload() {
                tauri::ipc::InvokeBody::Json(value) => value.get("__perf").and_then(serde_json::Value::as_str).map(str::to_string),
                _ => None,
            };
            let handler = handler.clone();
            let resolver = invoke.resolver.clone();
            dispatch(&name.clone(), Box::new(move || {
                let _span = (!matches!(name.as_str(), "log_client" | "perf_snapshot")).then(|| perf::command_with_id(&name, trace.as_deref()));
                match std::panic::catch_unwind(AssertUnwindSafe(|| handler(invoke))) {
                    Ok(true) => {}
                    Ok(false) => resolver.reject(format!("Command {name} not found")),
                    Err(_) => resolver.reject(format!("{name} stopped unexpectedly")),
                }
            }));
            true
        })
        .build(tauri::generate_context!())
        .expect("error while building AweGit")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                perf::summary();
            }
        });
}

#[cfg(test)]
mod build_stamp_tests {
    #[test]
    fn default_terminal_uses_platform_launcher() {
        let repo = std::path::Path::new("Test repo/中文");
        let command = super::terminal_command(repo, "");
        #[cfg(windows)]
        assert_eq!(command.get_program(), "cmd");
        #[cfg(target_os = "macos")]
        {
            assert_eq!(command.get_program(), "/usr/bin/open");
            assert_eq!(command.get_args().last().unwrap(), repo.as_os_str());
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        assert_eq!(command.get_program(), "x-terminal-emulator");
    }

    #[test]
    fn app_info_reports_the_compiled_build() {
        let info = super::build_info();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.app_code, env!("AWE_APP_CODE").parse().unwrap_or(0));
        assert_eq!(info.build, super::BUILD_MARKER);
        assert_eq!(info.platform, std::env::consts::OS);
        assert_eq!(info.tauri, tauri::VERSION);
    }

    #[test]
    fn build_marker_is_a_fixed_utc_timestamp() {
        let stamp = super::BUILD_MARKER
            .strip_prefix("AweGit-Build:")
            .expect("build marker prefix");
        assert_eq!(stamp.len(), 20, "unexpected build stamp {stamp}");
        assert!(stamp[0..4].parse::<u32>().unwrap() >= 2020, "unexpected build stamp {stamp}");
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[7..8], "-");
        assert_eq!(&stamp[10..11], "T");
        assert_eq!(&stamp[13..14], ":");
        assert_eq!(&stamp[16..17], ":");
        assert_eq!(&stamp[19..20], "Z");
        for (start, end) in [(5, 7), (8, 10), (11, 13), (14, 16), (17, 19)] {
            assert!(stamp[start..end].chars().all(|c| c.is_ascii_digit()), "unexpected build stamp {stamp}");
        }
    }
}

#[cfg(test)]
mod watch_plan_tests {
    use super::{heavy_dir, scan_worktree, watch_modes, RepoChange, WatchRoots};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn watch_relevant(repo: &Path, path: &Path) -> bool {
        super::watch_relevant(&WatchRoots::new(repo), path, notify::EventKind::Any)
    }

    fn classify_changes(repo: &Path, paths: &[PathBuf]) -> Option<RepoChange> {
        super::classify_changes(repo, &WatchRoots::new(repo), paths)
    }

    #[test]
    fn heavy_names_skip_dependency_directories() {
        assert!(heavy_dir("node_modules"));
        assert!(heavy_dir("Node_Modules"));
        assert!(heavy_dir("target"));
        assert!(!heavy_dir("src"));
        assert!(!heavy_dir("crates"));
    }

    #[test]
    fn watch_classification_keeps_worktree_locks_and_linked_metadata() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
            .join(".lab/watch-tests").join(format!("{nanos}"));
        let worktree = root.join("linked");
        let common = root.join("common");
        let git = common.join("worktrees/linked");
        fs::create_dir_all(&worktree).unwrap();
        fs::create_dir_all(&git).unwrap();
        fs::write(worktree.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
        fs::write(git.join("commondir"), "../..\n").unwrap();
        assert!(watch_relevant(&worktree, &worktree.join("package.lock")));
        assert!(!watch_relevant(&worktree, &git.join("index.lock")));
        assert!(!watch_relevant(&worktree, &git.join("awegit-flow/flow.json")));
        assert!(!watch_relevant(&worktree, &common.join("objects/ab/cd")));
        assert!(classify_changes(&worktree, &[git.join("index")]).is_some_and(|change| !change.refs));
        assert!(classify_changes(&worktree, &[common.join("refs/heads/main")]).is_some_and(|change| change.refs));
        let other = common.join("worktrees/other");
        for name in ["HEAD", "gitdir", "locked"] {
            let path = other.join(name);
            assert!(watch_relevant(&worktree, &path));
            assert!(classify_changes(&worktree, &[path]).is_some_and(|change| change.refs));
        }
        assert!(!watch_relevant(&worktree, &other.join("index")));
        assert!(classify_changes(&worktree, &[worktree.join(".git")]).is_some_and(|change| change.refs));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn worktree_rules_and_large_batches_request_full_status() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
            .join(".lab/watch-tests").join(format!("rules-{nanos}"));
        fs::create_dir_all(root.join(".git/info")).unwrap();
        for file in [".fakeignore", "nested/.gitignore", "nested/.gitattributes", ".git/info/exclude", ".git/info/attributes"] {
            let path = root.join(file);
            assert!(watch_relevant(&root, &path));
            let change = classify_changes(&root, &[path, root.join("note.txt")]).unwrap();
            assert!(!change.refs && change.paths.is_none(), "{file}");
        }
        assert!(!watch_relevant(&root, &root.join(".git/info/refs")));
        let many: Vec<_> = (0..=super::STATUS_PATH_LIMIT).map(|index| root.join(format!("new/file-{index}"))).collect();
        assert!(classify_changes(&root, &many).is_some_and(|change| !change.refs && change.paths.is_none()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn submodule_gitdir_fetch_head_is_metadata_not_a_worktree_path() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
            .join(".lab/watch-tests").join(format!("submodule-{nanos}"));
        let submodule = root.join("Packages/HlwdFramework");
        let gitdir = root.join(".git/modules/Packages/HlwdFramework");
        fs::create_dir_all(&gitdir).unwrap();
        fs::create_dir_all(&submodule).unwrap();
        fs::write(submodule.join(".git"), "gitdir: ../../.git/modules/Packages/HlwdFramework\n").unwrap();
        fs::write(root.join(".gitmodules"), "[submodule \"framework\"]\n\tpath = Packages/HlwdFramework\n").unwrap();
        fs::write(gitdir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(submodule.join("note.txt"), "note\n").unwrap();
        let escaped = |name: &str| submodule.join(format!("../../.git/modules/Packages/HlwdFramework/{name}"));
        assert!(!watch_relevant(&submodule, &escaped("FETCH_HEAD")));
        assert!(classify_changes(&submodule, &[escaped("FETCH_HEAD")]).is_none());
        assert!(!watch_relevant(&submodule, &escaped("index.lock")));
        assert!(classify_changes(&submodule, &[escaped("index")]).is_some_and(|change| !change.refs && change.paths.is_none()));
        assert!(classify_changes(&root, &[escaped("FETCH_HEAD")]).is_none());
        assert!(classify_changes(&submodule, &[submodule.join("note.txt")]).is_some_and(|change| change.paths.as_deref() == Some(&["note.txt".into()][..])));
        assert!(watch_relevant(&root, &escaped("HEAD")));
        assert!(classify_changes(&root, &[escaped("HEAD")]).is_some_and(|change| change.refs && change.paths.is_none()));
        for events in [
            [submodule.join("note.txt"), escaped("HEAD")],
            [escaped("HEAD"), submodule.join("note.txt")],
        ] {
            assert!(classify_changes(&root, &events).is_some_and(|change| change.refs && change.paths.is_none()));
        }
        assert!(classify_changes(&root, &[root.join(".git/index")]).is_some_and(|change| change.refs));
        assert!(!watch_relevant(&root, &escaped("logs/HEAD")));
        assert!(classify_changes(&root, &[submodule.join("note.txt")]).is_some_and(|change| !change.refs && change.paths.is_none()));
        assert!(classify_changes(&root, &[submodule.join(".git")]).is_some_and(|change| change.refs && change.paths.is_none()));
        assert!(super::submodule_watch_needs_rearm(&root, "Packages/HlwdFramework/.git", &submodule.join(".git")));
        assert!(classify_changes(&root, &[root.join(".gitmodules")]).is_some_and(|change| change.refs && change.paths.is_none()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn watch_filters_keep_tracked_files_inside_ignored_build_directories() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
            .join(".lab/watch-tests").join(format!("tracked-{nanos}"));
        fs::create_dir_all(root.join("build")).unwrap();
        fs::write(root.join("global-config"), "").unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git").current_dir(&root).args(args)
                .env("GIT_CONFIG_GLOBAL", root.join("global-config")).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        };
        git(&["init", "-b", "main"]);
        fs::write(root.join(".gitignore"), "build/\n").unwrap();
        fs::write(root.join("build/tracked.txt"), "tracked\n").unwrap();
        fs::write(root.join("build/ignored.txt"), "ignored\n").unwrap();
        git(&["add", "-f", "build/tracked.txt"]);
        assert!(watch_relevant(&root, &root.join("build/tracked.txt")));
        assert!(classify_changes(&root, &[root.join("build/tracked.txt")]).is_some_and(|change| !change.refs));
        assert!(classify_changes(&root, &[root.join("build/ignored.txt")]).is_none());
        assert!(awegit_git::tracked_directories(&root, 10).paths.contains(&root.join("build")));
        let mut watcher = notify::recommended_watcher(|_: Result<notify::Event, notify::Error>| {}).unwrap();
        let mut watched = super::WatchSet::default();
        super::watch_tracked_directories(&mut watcher, &root, &mut watched);
        assert!(watched.covers(&root.join("build")));
        drop(watcher);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn worktree_plan_does_not_watch_node_modules() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or(0);
        let root = std::env::temp_dir().join(format!("awegit-watch-{nanos}"));
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("node_modules").join("left-pad")).unwrap();
        fs::create_dir_all(root.join("src").join("lib")).unwrap();
        fs::write(root.join("src").join("lib").join("main.ts"), "export {}\n").unwrap();
        fs::create_dir_all(root.join("apps").join("web").join("node_modules").join("pkg")).unwrap();
        fs::create_dir_all(root.join("apps").join("web").join("src")).unwrap();
        let nodes = scan_worktree(&root);
        let mut modes = Vec::new();
        watch_modes(&nodes, 0, &mut modes);
        let joined = modes
            .iter()
            .map(|(path, recursive)| format!("{} {}", path.display(), if *recursive { "recursive" } else { "flat" }))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("flat"), "{joined}");
        assert!(!joined.to_ascii_lowercase().contains("node_modules"), "{joined}");
        assert!(modes.iter().any(|(path, recursive)| *recursive && path.ends_with("src") && path.components().any(|part| part.as_os_str() == "src") && !path.ends_with("web")), "{joined}");
        let web_src = modes.iter().find(|(path, _)| path.ends_with(std::path::Path::new("apps").join("web").join("src")));
        assert!(web_src.is_some_and(|(_, recursive)| *recursive), "{joined}");
        let apps = modes.iter().find(|(path, _)| path.ends_with("apps") && !path.ends_with("web"));
        assert!(apps.is_some_and(|(_, recursive)| !*recursive), "{joined}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn repository_watcher_reports_nested_changes_and_replaced_directories() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("awegit-watch-events-{nanos}"));
        fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
        fs::create_dir_all(root.join(".git/objects")).unwrap();
        fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        exercise_repository_watcher(&root, "untracked");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "large watcher benchmark; set AWEGIT_PERF_MANIFEST"]
    fn seeded_repository_watch_timings() {
        let manifest = std::env::var_os("AWEGIT_PERF_MANIFEST").expect("manifest required");
        let value: serde_json::Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
        let root = PathBuf::from(value["workspace"].as_str().unwrap()).canonicalize().unwrap();
        let lab = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join(".lab/performance").canonicalize().unwrap();
        assert!(root.starts_with(lab));
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        exercise_repository_watcher(&root, &format!("watch-probe-{nanos}"));
    }

    fn exercise_repository_watcher(root: &Path, name: &str) {
        use std::time::Instant;

        let tree = root.join(name);
        let deep = tree.join("middle/leaf");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("existing.txt"), "before\n").unwrap();

        let watcher = TestWatcher::new(root);
        fs::write(tree.join("watch-ready"), "ready\n").unwrap();
        watcher.wait_for("initial notification", |_| true);

        let started = Instant::now();
        fs::write(deep.join("existing.txt"), "after\n").unwrap();
        let edited = watcher.wait_for_path(&format!("{name}/middle/leaf/existing.txt"));
        let edit_ms = started.elapsed().as_millis();
        fs::write(tree.join("middle/new.txt"), "new\n").unwrap();
        assert!(watcher.wait_for_path(&format!("{name}/middle/new.txt")) > edited);

        fs::remove_dir_all(&tree).unwrap();
        watcher.wait_for("removed directory", |change| !change.refs && change.paths.is_none());
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("recreated.txt"), "new\n").unwrap();
        watcher.wait_for_path(name);
        fs::write(deep.join("recreated.txt"), "changed\n").unwrap();
        watcher.wait_for_path(&format!("{name}/middle/leaf/recreated.txt"));

        println!("Watch registration {} ms, file edit to notification {edit_ms} ms", watcher.armed_ms);
        drop(watcher);
        fs::remove_dir_all(tree).unwrap();
    }

    struct TestWatcher {
        receiver: super::Receiver<RepoChange>,
        slot: std::sync::Arc<super::WatchSlot>,
        worker: Option<std::thread::JoinHandle<()>>,
        armed_ms: u128,
    }

    impl TestWatcher {
        fn new(root: &Path) -> Self {
            let started = super::Instant::now();
            let (mut watcher, events, roots) = super::repository_watcher(root).unwrap();
            let mut watched = super::WatchSet::default();
            super::register_repository_watches(&mut watcher, &roots, &mut watched).unwrap();
            let armed_ms = started.elapsed().as_millis();
            let (sender, receiver) = std::sync::mpsc::channel();
            let slot = std::sync::Arc::new(super::WatchSlot {
                watcher: std::sync::Mutex::new(Some(watcher)),
                alive: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            });
            let worker = {
                let root = root.to_path_buf();
                let slot = slot.clone();
                std::thread::spawn(move || {
                    super::settle_changes(&root, roots, events, watched, slot, |change| {
                        let _ = sender.send(change);
                    });
                })
            };
            Self { receiver, slot, worker: Some(worker), armed_ms }
        }

        fn wait_for(&self, expected: &str, matches: impl Fn(&RepoChange) -> bool) -> u64 {
            let deadline = super::Instant::now() + super::Duration::from_secs(5);
            let mut last = None;
            loop {
                let change = self.receiver.recv_timeout(deadline.saturating_duration_since(super::Instant::now()))
                    .unwrap_or_else(|error| panic!("no notification for {expected}: {error}, last change {last:?}"));
                if matches(&change) { return change.revision; }
                last = Some((change.revision, change.paths));
            }
        }

        fn wait_for_path(&self, path: &str) -> u64 {
            self.wait_for(path, |change| change.paths.as_ref().is_some_and(|paths| paths.iter().any(|item| item == path)))
        }
    }

    impl Drop for TestWatcher {
        fn drop(&mut self) {
            self.slot.watcher.lock().unwrap().take();
            let _ = self.worker.take().unwrap().join();
        }
    }

    #[test]
    fn watcher_reattaches_tracked_paths_below_a_recreated_build_directory() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
            .join(".lab/watch-tests").join(format!("build-{nanos}"));
        let dir = root.join("build/nested");
        fs::create_dir_all(&dir).unwrap();
        let tracked = dir.join("tracked.txt");
        fs::write(&tracked, "before\n").unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git").current_dir(&root).args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", root.join("global-config"))
                .output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        };
        git(&["init", "-b", "main"]);
        // A gitignore file normally accompanies a build directory.
        fs::write(root.join(".gitignore"), "build/\n").unwrap();
        git(&["add", "-f", "build/nested/tracked.txt"]);
        assert!(awegit_git::tracked_directories(&root, 10).paths.contains(&dir));

        let watcher = TestWatcher::new(&root);
        fs::write(root.join("watch-ready"), "ready\n").unwrap();
        watcher.wait_for("initial notification", |change| !change.refs);
        fs::write(&tracked, "first edit\n").unwrap();
        watcher.wait_for_path("build/nested/tracked.txt");
        fs::remove_dir_all(root.join("build")).unwrap();
        watcher.wait_for("removed build directory", |change| !change.refs && change.paths.is_none());
        fs::create_dir_all(&dir).unwrap();
        fs::write(&tracked, "recreated\n").unwrap();
        watcher.wait_for("recreated build directory", |change| !change.refs && change.paths.is_none());
        fs::write(&tracked, "second edit\n").unwrap();
        watcher.wait_for_path("build/nested/tracked.txt");
        drop(watcher);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn watcher_reports_shared_refs_to_linked_and_bare_repositories() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("awegit-watch-linked-{nanos}"));
        let bare = root.join("bare.git");
        let linked = root.join("linked");
        let git = bare.join("worktrees/linked");
        fs::create_dir_all(bare.join("refs/heads")).unwrap();
        fs::create_dir_all(bare.join("objects")).unwrap();
        fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::create_dir_all(&git).unwrap();
        fs::write(git.join("commondir"), "../..\n").unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/topic\n").unwrap();
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();

        let bare_watch = TestWatcher::new(&bare);
        let linked_watch = TestWatcher::new(&linked);
        fs::write(bare.join("refs/heads/main"), "1111111111111111111111111111111111111111\n").unwrap();
        let is_refs = |change: &RepoChange| change.refs && change.paths.is_none();
        let bare_refs = bare_watch.wait_for("bare refs", is_refs);
        let linked_refs = linked_watch.wait_for("shared refs", is_refs);
        fs::remove_dir_all(bare.join("refs")).unwrap();
        assert!(bare_watch.wait_for("removed bare refs", is_refs) > bare_refs);
        assert!(linked_watch.wait_for("removed shared refs", is_refs) > linked_refs);
        fs::create_dir_all(bare.join("refs/heads")).unwrap();
        let bare_recreated = bare_watch.wait_for("recreated bare refs", is_refs);
        let linked_recreated = linked_watch.wait_for("recreated shared refs", is_refs);
        fs::write(bare.join("refs/heads/main"), "2222222222222222222222222222222222222222\n").unwrap();
        assert!(bare_watch.wait_for("bare ref after recreation", is_refs) > bare_recreated);
        assert!(linked_watch.wait_for("shared ref after recreation", is_refs) > linked_recreated);
        drop((bare_watch, linked_watch));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn idle_gates_reap_only_when_the_map_is_large() {
        assert!(!super::idle_for_reap(16 * 60, 1, 24));
        assert!(super::idle_for_reap(15 * 60, 1, 25));
        assert!(!super::idle_for_reap(15 * 60, 2, 25));
        assert!(!super::idle_for_reap(14 * 60, 1, 25));
    }

    #[test]
    fn facts_cache_reuses_a_full_snapshot_until_head_or_the_index_changes() {
        assert!(super::facts_reusable("stamp", true, "stamp", false));
        assert!(super::facts_reusable("stamp", true, "stamp", true));
        assert!(super::facts_reusable("stamp", false, "stamp", false));
        assert!(!super::facts_reusable("stamp", false, "stamp", true));
        assert!(!super::facts_reusable("stamp", true, "moved", false));

        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or(0);
        let root = std::env::temp_dir().join(format!("awegit-facts-{nanos}"));
        let git = root.join(".git");
        fs::create_dir_all(git.join("refs").join("heads")).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("refs").join("heads").join("main"), "abc\n").unwrap();
        fs::write(git.join("index"), b"v1").unwrap();
        let path = root.display().to_string();
        let repo = PathBuf::from(&path);
        let key = awegit_git::repo_key(&repo);
        let stamp = super::facts_stamp(&repo);
        fs::write(root.join("note.txt"), "worktree").unwrap();
        assert_eq!(super::facts_stamp(&repo), stamp, "a worktree file does not invalidate facts");

        let marker = "cached-full-marker";
        let facts = awegit_git::RepoFacts {
            ignored: Vec::new(),
            bisect_active: true,
            bisect_log: marker.into(),
            template: String::new(),
            head_message: String::new(),
            lfs: String::new(),
        };
        super::facts_cache().lock().unwrap().insert(key.clone(), super::CachedFacts { stamp: stamp.clone(), full: true, facts: facts.clone() });
        let brief = super::repo_facts(Some(path.clone()), Some(false)).unwrap();
        assert_eq!(brief.bisect_log, marker);
        assert!(brief.bisect_active);

        super::facts_cache().lock().unwrap().insert(key.clone(), super::CachedFacts { stamp: stamp.clone(), full: false, facts });
        let full = super::repo_facts(Some(path.clone()), Some(true)).unwrap();
        assert_ne!(full.bisect_log, marker, "a brief snapshot must not answer a full request");

        fs::write(git.join("BISECT_LOG"), b"git bisect start\n").unwrap();
        assert_ne!(super::facts_stamp(&repo), stamp);
        fs::remove_file(git.join("BISECT_LOG")).unwrap();
        assert_eq!(super::facts_stamp(&repo), stamp);

        fs::write(git.join("index"), b"v1-changed").unwrap();
        assert_ne!(super::facts_stamp(&repo), stamp);
        let missed = super::repo_facts(Some(path), Some(false)).unwrap();
        assert_ne!(missed.bisect_log, marker, "a new index must miss the cache");
        super::facts_cache().lock().unwrap().remove(&key);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn system_directories_are_not_revealable() {
        let path = Path::new(r"C:\Windows\System32\cmd.exe");
        let roots = vec![PathBuf::from(r"C:\Windows\System32"), PathBuf::from(r"C:\Windows\SysWOW64")];
        assert!(!super::path_is_revealable(path, &roots));
    }

    #[test]
    fn a_work_tree_or_source_root_can_be_revealed() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or(0);
        let root = std::env::temp_dir().join(format!("awegit-reveal-{nanos}"));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src").join("note.txt"), "x").unwrap();
        let note = root.join("src").join("note.txt");
        assert!(!super::path_is_revealable(&note, &[]));
        assert!(super::path_is_revealable(&note, &[root.clone()]));
        fs::create_dir_all(root.join(".git")).unwrap();
        assert!(super::path_is_revealable(&note, &[]));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn default_file_targets_accept_any_extension_and_preserve_the_path() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or(0);
        let root = std::env::temp_dir().join(format!("awegit-open-file-{nanos}"));
        fs::create_dir_all(root.join(".git")).unwrap();
        for name in ["预算 & 2026 (修订).xlsx", "note.txt", "image.png", "custom.unknown"] {
            let file = root.join(name);
            fs::write(&file, "test").unwrap();
            assert_eq!(super::default_file_target(&file, &[]).unwrap(), fs::canonicalize(&file).unwrap());
        }
        assert!(super::default_file_target(&root, &[]).is_err());
        assert!(super::default_file_target(&root.join("missing.txt"), &[]).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn default_file_targets_require_a_worktree_or_known_root() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or(0);
        let root = std::env::temp_dir().join(format!("awegit-open-root-{nanos}"));
        fs::create_dir_all(&root).unwrap();
        let file = root.join("note.txt");
        fs::write(&file, "test").unwrap();
        assert!(super::default_file_target(&file, &[]).is_err());
        assert!(super::default_file_target(&file, &[root.clone()]).is_ok());
        assert!(super::default_file_target(&file, &[root.join("other")]).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn operation_observer_has_only_read_permissions() {
        let observer: serde_json::Value = serde_json::from_str(include_str!("../capabilities/flows.json")).unwrap();
        let defaults: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert_eq!(observer["windows"], serde_json::json!(["flow-*"]));
        for permission in observer["permissions"].as_array().unwrap() {
            assert!(matches!(permission.as_str().unwrap(), "core:default" | "core:window:allow-close" | "allow-operation-flow" | "allow-operation-history" | "allow-load-settings" | "allow-font-data" | "allow-font-cache-info" | "allow-save-settings" | "allow-log-client"));
        }
        for window in defaults["windows"].as_array().unwrap() {
            assert!(matches!(window.as_str().unwrap(), "main" | "desk" | "merge"));
        }
    }

    #[test]
    fn viewer_windows_cannot_run_writes() {
        let viewers = include_str!("../capabilities/viewers.json");
        let defaults = include_str!("../capabilities/default.json");
        for name in [
            "allow-mutate",
            "allow-open-terminal",
            "allow-write-ssh-config",
            "allow-download-update",
            "allow-download-font",
            "allow-download-google-font",
            "allow-recognize-google-font",
            "allow-open-font-folder",
            "allow-generate-ssh-key",
            "allow-set-passphrase",
            "allow-approve-credential",
            "allow-create-hosted-repo",
            "allow-create-github-repo",
            "allow-device-start",
            "allow-device-poll",
            "allow-import-fork-settings",
            "allow-launch-tool",
            "allow-save-revision",
            "allow-export-patch",
            "allow-open-path",
            "opener:allow-reveal-item-in-dir",
        ] {
            assert!(!viewers.contains(name), "{name} is granted to a viewer window");
        }
        assert!(viewers.contains("allow-stage-all"));
        assert!(viewers.contains("allow-reveal-path"));
        assert!(viewers.contains("allow-open-file"));
        assert!(viewers.contains("allow-open-editor"));
        assert!(defaults.contains("allow-open-file"));
        assert!(defaults.contains("allow-export-patch"));
        assert!(defaults.contains("allow-remote-refspecs"));
        assert!(viewers.contains("allow-git-runtime"));
        assert!(!viewers.contains("**"));
        assert!(!defaults.contains("**"));
        assert!(!defaults.contains("allow-open-path"));
        assert!(!defaults.contains("opener:allow-reveal-item-in-dir"));
    }

    #[test]
    fn revision_copies_are_only_allowed_in_history_windows() {
        let history: serde_json::Value = serde_json::from_str(include_str!("../capabilities/history-copy.json")).unwrap();
        let main: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert_eq!(history["windows"], serde_json::json!(["history"]));
        assert!(main["permissions"].as_array().unwrap().contains(&serde_json::json!("allow-revision-copy-formats")));
        assert_eq!(history["permissions"], serde_json::json!([
            "allow-revision-copy-support", "allow-create-revision-copy", "allow-remove-revision-copy", "allow-request-history-action"
        ]));
        for other in [
            include_str!("../capabilities/default.json"),
            include_str!("../capabilities/viewers.json"),
            include_str!("../capabilities/flows.json"),
        ] {
            let capability: serde_json::Value = serde_json::from_str(other).unwrap();
            for permission in capability["permissions"].as_array().unwrap() {
                assert_ne!(permission.as_str(), Some("allow-revision-copy-support"));
                assert_ne!(permission.as_str(), Some("allow-create-revision-copy"));
                assert_ne!(permission.as_str(), Some("allow-remove-revision-copy"));
                assert_ne!(permission.as_str(), Some("allow-request-history-action"));
            }
        }
    }
}

#[cfg(test)]
mod clone_failure_tests {
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn a_failed_clone_keeps_the_git_error() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
            .join(".lab/clone-tests").join(format!("{nanos}"));
        std::fs::create_dir_all(&root).unwrap();
        let destination = root.join("autodrill_proto");
        let source = root.join("missing.git").display().to_string().replace('\\', "/");
        let request = awegit_git::Mutation::Clone {
            url: format!("file:///{source}"),
            destination: destination.display().to_string(),
            large_repo: false,
        };
        let report = super::mutate(Some(root.display().to_string()), request, None)
            .expect("a failed clone reports instead of erroring out");
        assert_eq!(report.outcome, "failed");
        assert!(report.error.contains("does not appear to be a git repository"), "{}", report.error);
        assert!(!report.error.contains("could not open repository"), "{}", report.error);
        assert!(report.status.is_none(), "a failed clone must not read status from the missing destination");
        let _ = std::fs::remove_dir_all(&root);
    }
}
