//! Installed external tools and imports from Fork's settings.
//!
//! A built-in Fork type is kept only when the file on disk is that program.
//! A path that is missing, or a Beyond Compare entry that points at another executable, is dropped.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalTool {
    pub name: String,
    pub path: String,
    pub args: String,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalTools {
    pub merge: Vec<ExternalTool>,
    pub diff: Vec<ExternalTool>,
}

/// An installed tool with arguments for each supported mode (empty means unsupported).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommonTool {
    pub name: String,
    pub path: String,
    pub diff_args: String,
    pub merge_args: String,
}

/// A text editor present on this machine, used to seed the editor list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorTool {
    pub name: String,
    pub path: String,
    pub args: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentLaunch {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub args: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub env: String,
}

enum EnvironmentValue<'a> {
    Literal(&'a str),
    Reference(&'a str),
}

fn environment_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

impl AgentLaunch {
    fn arguments(&self) -> impl Iterator<Item = &str> {
        self.args.lines().filter(|arg| !arg.trim().is_empty())
    }

    fn environment(&self) -> Result<BTreeMap<&str, EnvironmentValue<'_>>, String> {
        self.env.lines().filter(|line| !line.trim().is_empty()).map(|line| {
            let (name, value) = line.split_once('=').ok_or("agent-launch-environment")?;
            let name = name.trim();
            if !environment_name(name) || name.to_ascii_uppercase().starts_with("AWEGIT_") || value.contains('\0') {
                return Err("agent-launch-environment".into());
            }
            let value = match value.strip_prefix("${").and_then(|value| value.strip_suffix('}')) {
                Some(reference) if environment_name(reference) => EnvironmentValue::Reference(reference),
                Some(_) => return Err("agent-launch-environment".into()),
                None => EnvironmentValue::Literal(value),
            };
            Ok((name, value))
        }).collect()
    }

    fn resolved_environment(&self) -> Result<Vec<(&str, OsString)>, String> {
        self.environment()?.into_iter().map(|(name, value)| {
            let value = match value {
                EnvironmentValue::Literal(value) => OsString::from(value),
                EnvironmentValue::Reference(reference) => std::env::var_os(reference)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| format!("agent-launch-variable:{reference}"))?,
            };
            Ok((name, value))
        }).collect()
    }
}

/// A terminal CLI entry. The label is shown in Preferences and the launch
/// menu; `path` is a command on PATH or an absolute executable path, and an
/// empty path launches the name itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalCli {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    #[serde(default)]
    pub path: String,
    #[serde(flatten)]
    pub launch: AgentLaunch,
}

struct TerminalCliPreset {
    id: &'static str,
    name: &'static str,
    command: &'static str,
}

/// Mainstream agent CLIs offered on a fresh install. The id stays stable
/// across label and command edits, so detection results follow renames.
/// CC Switch's terminal tools come first; commands AweGit already offered stay after them.
const TERMINAL_CLI_PRESETS: &[TerminalCliPreset] = &[
    TerminalCliPreset { id: "claude", name: "Claude Code", command: "claude" },
    TerminalCliPreset { id: "codex", name: "OpenAI Codex", command: "codex" },
    TerminalCliPreset { id: "gemini", name: "Gemini CLI", command: "gemini" },
    TerminalCliPreset { id: "grok", name: "Grok Build", command: "grok" },
    TerminalCliPreset { id: "opencode", name: "OpenCode", command: "opencode" },
    TerminalCliPreset { id: "openclaw", name: "OpenClaw", command: "openclaw" },
    TerminalCliPreset { id: "hermes", name: "Hermes", command: "hermes" },
    TerminalCliPreset { id: "pi", name: "Pi", command: "pi" },
    TerminalCliPreset { id: "mcode", name: "MiniMax Code", command: "mcode" },
    TerminalCliPreset { id: "kimi", name: "Kimi Code", command: "kimi" },
    TerminalCliPreset { id: "dsh", name: "DeepSeek Harness", command: "dsh" },
    TerminalCliPreset { id: "agy", name: "Antigravity CLI", command: "agy" },
    TerminalCliPreset { id: "omp", name: "Oh My Pi", command: "omp" },
    TerminalCliPreset { id: "copilot", name: "GitHub Copilot CLI", command: "copilot" },
    TerminalCliPreset { id: "codebuddy", name: "CodeBuddy", command: "codebuddy" },
    TerminalCliPreset { id: "cursor-agent", name: "Cursor Agent", command: "cursor-agent" },
    TerminalCliPreset { id: "qwen", name: "Qwen Code", command: "qwen" },
    TerminalCliPreset { id: "aider", name: "Aider", command: "aider" },
    TerminalCliPreset { id: "crush", name: "Crush", command: "crush" },
    TerminalCliPreset { id: "goose", name: "Goose", command: "goose" },
    TerminalCliPreset { id: "amp", name: "Amp", command: "amp" },
    TerminalCliPreset { id: "droid", name: "Factory Droid", command: "droid" },
    TerminalCliPreset { id: "auggie", name: "Auggie", command: "auggie" },
    TerminalCliPreset { id: "iflow", name: "iFlow CLI", command: "iflow" },
];

pub fn default_terminal_clis() -> Vec<TerminalCli> {
    TERMINAL_CLI_PRESETS
        .iter()
        .map(|preset| TerminalCli { id: preset.id.into(), name: preset.name.into(), disabled: false, path: preset.command.into(), launch: AgentLaunch::default() })
        .collect()
}

/// Settings used to store the bare names of detected CLIs. Those files migrate
/// to the full preset list: the field now means "configured", so an old
/// detection result cannot be carried over.
pub fn terminal_clis_from_json(value: Value) -> Vec<TerminalCli> {
    let Value::Array(items) = value else {
        return default_terminal_clis();
    };
    let mut clis = Vec::new();
    for item in items {
        let Ok(cli) = serde_json::from_value::<TerminalCli>(item) else {
            return default_terminal_clis();
        };
        if !cli.id.trim().is_empty() {
            clis.push(cli);
        }
    }
    clis
}

/// One-shot for settings written before schema 3. A non-empty list gains any
/// preset that is missing, and an untouched preset label picks up the current
/// name. An explicit empty list stays empty.
pub fn adopt_terminal_cli_presets(clis: &mut Vec<TerminalCli>) {
    if clis.is_empty() {
        return;
    }
    const RENAMES: &[(&str, &str, &str, &str)] = &[
        ("grok", "Grok CLI", "grok", "Grok Build"),
        ("kimi", "Kimi CLI", "kimi", "Kimi Code"),
        ("copilot", "GitHub Copilot", "copilot", "GitHub Copilot CLI"),
    ];
    for cli in clis.iter_mut() {
        let Some((_, old_name, command, new_name)) = RENAMES.iter().copied().find(|(id, _, _, _)| *id == cli.id) else {
            continue;
        };
        if cli.name == old_name && cli.path.trim() == command {
            cli.name = new_name.into();
        }
    }
    for preset in TERMINAL_CLI_PRESETS {
        if clis.iter().any(|cli| cli.id == preset.id) {
            continue;
        }
        clis.push(TerminalCli { id: preset.id.into(), name: preset.name.into(), disabled: false, path: preset.command.into(), launch: AgentLaunch::default() });
    }
}

impl TerminalCli {
    fn command(&self) -> &str {
        let path = self.path.trim();
        if path.is_empty() { self.name.trim() } else { path }
    }

    fn resolve(&self, paths: &[PathBuf]) -> Option<PathBuf> {
        let command = self.command();
        if command.is_empty() {
            return None;
        }
        let direct = Path::new(command);
        if direct.is_absolute() || command.contains(['/', '\\']) {
            return launcher_file(&std::path::absolute(direct).ok()?);
        }
        paths.iter().filter(|dir| dir.is_absolute()).find_map(|dir| launcher_file(&dir.join(command)))
    }

    fn tool_id(&self) -> &str {
        if TERMINAL_CLI_PRESETS.iter().any(|preset| preset.id == self.id) {
            return &self.id;
        }
        let stem = Path::new(self.command()).file_stem().and_then(|name| name.to_str()).unwrap_or("");
        TERMINAL_CLI_PRESETS.iter().find(|preset| preset.command.eq_ignore_ascii_case(stem))
            .map_or(&self.id, |preset| preset.id)
    }
}

/// A file that can be started from a terminal, trying the Windows launcher
/// extensions when the command has none.
fn launcher_file(path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if path.extension().is_none() {
            for extension in ["exe", "cmd", "bat"] {
                let candidate = path.with_extension(extension);
                if executable_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    executable_file(path).then(|| path.to_path_buf())
}

fn executable_file(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

fn terminal_cli_paths() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            paths.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let profile = PathBuf::from(profile);
            paths.push(profile.join(".local").join("bin"));
            paths.push(profile.join(".grok").join("bin"));
        }
    }
    #[cfg(unix)]
    {
        if let Some(home) = std::env::var_os("HOME") {
            paths.push(PathBuf::from(home).join(".local/bin"));
        }
        paths.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(target_os = "macos")]
    paths.push(PathBuf::from("/opt/homebrew/bin"));
    paths
}

/// Resolved executable per CLI id. Empty when nothing was found.
pub fn detected_terminal_clis(clis: &[TerminalCli]) -> BTreeMap<String, String> {
    let paths = terminal_cli_paths();
    clis.iter()
        .filter_map(|cli| cli.resolve(&paths).map(|path| (cli.id.clone(), path.display().to_string())))
        .collect()
}

/// Git Bash is part of a full Git for Windows install, not MinGit or WSL.
#[cfg(windows)]
pub fn git_bash_path() -> Option<String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let from_path = std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute() && dir.join("git.exe").is_file())
        .filter_map(|dir| dir.parent().map(Path::to_path_buf));
    let installs = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .into_iter().filter_map(std::env::var_os).map(PathBuf::from)
        .flat_map(|root| [root.join("Git"), root.join("Programs/Git")]);
    from_path.chain(installs).find_map(|root| existing_file(root.join("bin").join("bash.exe")))
}

/// Told to the agent as an argument. ASCII, with no cmd metacharacters, so it never needs quoting tricks.
/// The caller prompt stays in the brief file and is not part of this text.
const CONFLICT_AGENT_RULES: &str = "Stage only verified resolutions. Leave uncertain paths unmerged. Do not commit, push, reset, abort, skip or continue the operation.";

const TERMINAL_START: &str = r#"start "" "%AWEGIT_TERMINAL_SHELL%" /D /E:ON /V:OFF /S /K "%AWEGIT_TERMINAL_COMMAND%""#;
const TERMINAL_SHELL: &str = r#"pushd "%AWEGIT_TERMINAL_PROJECT%" && "%AWEGIT_TERMINAL_CLI%""#;
const CONFLICT_SHELL_SUFFIX: &str = r#" "%AWEGIT_CONFLICT_ASK%""#;

struct TerminalLaunchPlan {
    raw_arg: &'static str,
    shell: String,
    flags: &'static str,
    ask: String,
}

fn terminal_launch_plan(cli_id: &str, brief: Option<&Path>) -> TerminalLaunchPlan {
    let mut shell = String::from(TERMINAL_SHELL);
    let (flags, ask) = if let Some(brief) = brief {
        let flags = conflict_cli_flags(cli_id);
        // cmd /K can leave an empty environment variable reference in the command line.
        if !flags.is_empty() {
            shell.push(' ');
            shell.push_str(flags);
        }
        shell.push_str(CONFLICT_SHELL_SUFFIX);
        let location = if cfg!(windows) && !cmd_safe_prompt_path(brief) {
            "named by the environment variable AWEGIT_CONFLICT_BRIEF".to_string()
        } else {
            format!("at {}", brief.display())
        };
        let ask = format!("Read and follow the complete conflict tasks in the Markdown file {location}. {CONFLICT_AGENT_RULES}");
        (flags, ask)
    } else {
        ("", String::new())
    };
    TerminalLaunchPlan { raw_arg: TERMINAL_START, shell, flags, ask }
}

/// Options for a CLI that receives a conflict brief reference as a prompt.
fn conflict_cli_flags(id: &str) -> &'static str {
    match id {
        "claude" => "--permission-mode acceptEdits",
        _ => "",
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn process_args_from_plan(plan: &TerminalLaunchPlan) -> Vec<String> {
    let mut args: Vec<String> = plan.flags.split_whitespace().map(str::to_string).collect();
    if !plan.ask.is_empty() {
        args.push(plan.ask.clone());
    }
    args
}

#[cfg(windows)]
fn windows_cmd() -> std::io::Result<PathBuf> {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join(r"System32\cmd.exe"))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "SystemRoot is missing"))
}

#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

#[cfg(windows)]
fn windows_terminal_at(tool: &Path, repo: &Path, brief: Option<&Path>, plan: &TerminalLaunchPlan, environment: &[(&str, OsString)]) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;

    let shell = windows_cmd()?;
    let mut command = Command::new(&shell);
    // START allocates the console. The inner cmd expands the project and tool paths once.
    command.args(["/D", "/E:ON", "/V:OFF", "/C"])
        .raw_arg(plan.raw_arg)
        .envs(environment.iter().map(|(name, value)| (*name, value)))
        .env("AWEGIT_TERMINAL_SHELL", &shell)
        .env("AWEGIT_TERMINAL_COMMAND", &plan.shell)
        .env("AWEGIT_TERMINAL_PROJECT", repo)
        .env("AWEGIT_TERMINAL_CLI", tool);
    if let Some(brief) = brief {
        command.env("AWEGIT_CONFLICT_BRIEF", brief)
            .env("AWEGIT_CONFLICT_ASK", &plan.ask);
    }
    command.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .current_dir(shell.parent().unwrap());
    awegit_git::hide_console(&mut command);
    awegit_git::add_git_fallback(&mut command);
    let status = command.status()?;
    if !status.success() {
        return Err(std::io::Error::other(format!("cmd.exe {status}")));
    }
    Ok(())
}

#[cfg(windows)]
fn quote_cmd_argument(arg: &str, batch: bool) -> String {
    let mut quoted = String::from("\"");
    let mut backslashes = 0;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
            continue;
        }
        if ch == '"' {
            backslashes = backslashes * 2 + 1;
        }
        quoted.extend(std::iter::repeat_n('\\', backslashes));
        quoted.push(ch);
        backslashes = 0;
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes * 2));
    quoted.push('"');

    // cmd strips one layer of carets. A batch shim forwarding %* parses it again.
    let mut escaped = String::new();
    for ch in quoted.chars() {
        if matches!(ch, '"' | ' ' | '\t' | '(' | ')' | '%' | '!' | '^' | '<' | '>' | '&' | '|' | ',' | ';' | '=') {
            escaped.push_str(if batch { "^^^" } else { "^" });
        }
        escaped.push(ch);
    }
    escaped
}

#[cfg(windows)]
fn windows_grok_terminal_command(
    tool: &Path,
    repo: &Path,
    launch: &AgentLaunch,
    prompt: Option<&str>,
    prompt_file: Option<(&str, &Path)>,
) -> Result<Command, String> {
    use std::os::windows::process::CommandExt;

    let shell = windows_cmd().map_err(|error| error.to_string())?;
    let args = launch.arguments().chain(prompt)
        .map(|arg| quote_cmd_argument(arg, is_batch_launcher(tool)))
        .collect::<Vec<_>>().join(" ");
    let mut line = TERMINAL_SHELL.to_string();
    let mut command = Command::new(&shell);
    if !args.is_empty() {
        line.push_str(" %AWEGIT_TERMINAL_ARGS%");
        command.env("AWEGIT_TERMINAL_ARGS", args);
    }
    command.args(["/D", "/S", "/E:ON", "/V:OFF", "/K"])
        .raw_arg(format!(r#""{line}""#))
        .envs(launch.resolved_environment()?)
        .env("AWEGIT_TERMINAL_PROJECT", repo)
        .env("AWEGIT_TERMINAL_CLI", tool)
        .current_dir(shell.parent().unwrap())
        .creation_flags(CREATE_NEW_CONSOLE);
    awegit_git::add_git_fallback(&mut command);
    if let Some((name, file)) = prompt_file {
        command.env(name, file);
    }
    Ok(command)
}

fn launch_terminal_cli(cli: &TerminalCli, repo: &Path, brief: Option<&Path>) -> Result<(), String> {
    let tool = cli.resolve(&terminal_cli_paths()).ok_or_else(|| "terminal-cli-missing".to_string())?;
    if let (Some(file), Some(flag)) = (brief, prompt_file_flag(cli.tool_id())) {
        return launch_terminal_cli_file(cli, &tool, repo, file, flag, flag == "--message-file");
    }
    let plan = terminal_launch_plan(cli.tool_id(), brief);
    #[cfg(windows)]
    {
        if cli.tool_id() == "grok" {
            windows_grok_terminal_command(&tool, repo, &cli.launch, brief.map(|_| plan.ask.as_str()), brief.map(|file| ("AWEGIT_CONFLICT_BRIEF", file)))?
                .spawn().map_err(|error| error.to_string())?;
            return Ok(());
        }
        if cli.launch.arguments().next().is_none() {
            let environment = cli.launch.resolved_environment()?;
            windows_terminal_at(&tool, repo, brief, &plan, &environment).map_err(|error| error.to_string())?;
        } else {
            windows_configured_terminal(Command::new(&tool), repo, &cli.launch, process_args_from_plan(&plan), brief.map(|path| ("AWEGIT_CONFLICT_BRIEF", path)))?;
        }
    }
    #[cfg(not(windows))]
    {
        let command = terminal_shell(&tool, repo, &cli.launch, brief)?;
        let args = process_args_from_plan(&plan);
        open_terminal_shell(repo, append_shell_args(command, args.iter().map(String::as_str)))?;
    }
    Ok(())
}

#[cfg(windows)]
fn windows_configured_terminal(
    mut command: Command,
    repo: &Path,
    launch: &AgentLaunch,
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
    prompt_file: Option<(&str, &Path)>,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    command.current_dir(repo)
        .args(launch.arguments())
        .args(args)
        .envs(launch.resolved_environment()?)
        .creation_flags(CREATE_NEW_CONSOLE);
    awegit_git::add_git_fallback(&mut command);
    if let Some((name, file)) = prompt_file {
        command.env(name, file);
    }
    command.spawn().map_err(|error| error.to_string())?;
    Ok(())
}

pub fn open_terminal_cli(cli: &TerminalCli, repo: &Path, prompt: Option<&str>) -> Result<(), String> {
    if let Some(prompt) = prompt.filter(|text| !text.trim().is_empty()) {
        let tool = cli.resolve(&terminal_cli_paths()).ok_or_else(|| "terminal-cli-missing".to_string())?;
        return launch_terminal_cli_prompt(cli, &tool, repo, prompt);
    }
    launch_terminal_cli(cli, repo, None)
}

/// File flag for a CLI that reads the prompt from a path. Every other id,
/// including unknown ones, takes the prompt as one positional argument.
pub fn prompt_file_flag(id: &str) -> Option<&'static str> {
    match id {
        "aider" => Some("--message-file"),
        _ => None,
    }
}

fn unique_tool_path(dir: &Path, prefix: &str, extension: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    dir.join(format!("{prefix}-{}-{nanos}-{n}.{extension}", std::process::id()))
}

fn unique_ai_merge_path(prefix: &str, extension: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("awegit-ai-merge");
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(unique_tool_path(&dir, prefix, extension))
}

pub(crate) fn agent_test_directory() -> Result<PathBuf, String> {
    let root = std::path::absolute(std::env::temp_dir()).map_err(|error| error.to_string())?;
    let actual_root = root.canonicalize().map_err(|error| error.to_string())?;
    if awegit_git::discover(actual_root).is_some() {
        return Err("The system temporary directory is inside a Git repository.".into());
    }
    let directory = unique_tool_path(&root, "awegit-agent-test", "dir");
    std::fs::create_dir(&directory).map_err(|error| error.to_string())?;
    Ok(directory)
}

fn write_prompt_file(prompt: &str) -> Result<PathBuf, String> {
    let path = unique_ai_merge_path("prompt", "md")?;
    std::fs::write(&path, prompt.as_bytes()).map_err(|error| error.to_string())?;
    Ok(path)
}

fn prompt_file_instruction(path: &Path) -> String {
    format!("Read and follow the complete instructions in the Markdown file at {} before making changes.", path.display())
}

fn cmd_safe_prompt_path(path: &Path) -> bool {
    !path.to_string_lossy().contains(['%', '!', '^', '"', '\r', '\n'])
}

fn batch_prompt_file_instruction(path: &Path) -> String {
    if !cmd_safe_prompt_path(path) {
        return "Read and follow the complete instructions in the Markdown file named by AWEGIT_PROMPT_FILE before making changes.".into();
    }
    prompt_file_instruction(path)
}

fn fits_prompt_argument(prompt: &str, launch: &AgentLaunch) -> bool {
    // Leave room for executable paths and quoting on Windows.
    let profile_size: usize = launch.arguments().map(str::len).sum();
    prompt.len().saturating_add(profile_size) <= 4_000
}

#[cfg(windows)]
fn windows_grok_prompt_command(tool: &Path, repo: &Path, launch: &AgentLaunch, prompt: &str) -> Result<Command, String> {
    // Grok's --prompt-file starts a single turn. Its TUI takes one positional prompt.
    if !prompt.contains(['\r', '\n']) && fits_prompt_argument(prompt, launch) {
        return windows_grok_terminal_command(tool, repo, launch, Some(prompt), None);
    }
    let file = write_prompt_file(prompt)?;
    windows_grok_terminal_command(tool, repo, launch, Some(&prompt_file_instruction(&file)), Some(("AWEGIT_PROMPT_FILE", &file)))
}

fn is_batch_launcher(tool: &Path) -> bool {
    cfg!(windows) && tool.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
        ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat")
    })
}

#[cfg(windows)]
fn windows_npm_prompt_command(shim: &Path) -> Option<Command> {
    // Use npm's entry point directly so its batch trampoline cannot truncate
    // a prompt. Leave customized wrappers on the file-based launch path.
    const NPM_START: &str = "@ECHO off\nGOTO start\n:find_dp0\nSET dp0=%~dp0\nEXIT /b\n:start\nSETLOCAL\nCALL :find_dp0\n";
    const NODE_SETUP: &str = r#"IF EXIST "%dp0%\node.exe" (
  SET "_prog=%dp0%\node.exe"
) ELSE (
  SET "_prog=node"
  SET PATHEXT=%PATHEXT:;.JS;=;%
)"#;
    const NODE_RUN: &str = r#"endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%""#;

    let dir = shim.parent()?;
    let target = match shim.file_stem()?.to_str()?.to_ascii_lowercase().as_str() {
        "claude" => r"node_modules\@anthropic-ai\claude-code\bin\claude.exe",
        "codex" => r"node_modules\@openai\codex\bin\codex.js",
        _ => return None,
    };
    if shim.metadata().ok()?.len() > 4_096 {
        return None;
    }
    let contents = std::fs::read_to_string(shim).ok()?.replace("\r\n", "\n");
    let body = contents.strip_prefix(NPM_START)?.trim();
    let forwarded = format!(r#""%dp0%\{target}""#);
    let (prefix, suffix) = body.split_once(&forwarded)?;
    if suffix.trim() != "%*" {
        return None;
    }
    let entry = dir.join(target);
    if !entry.is_file() {
        return None;
    }
    if target.ends_with(".exe") && prefix.trim().is_empty() {
        return Some(Command::new(entry));
    }
    let Some(setup) = prefix.trim_end().strip_suffix(NODE_RUN) else { return None };
    if !target.ends_with(".js") || setup.trim() != NODE_SETUP {
        return None;
    }
    let local_node = dir.join("node.exe");
    let node = executable_file(&local_node).then_some(local_node).or_else(|| {
        terminal_cli_paths().iter().filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("node.exe")).find(|path| executable_file(path))
    })?;
    let mut command = Command::new(node);
    command.arg(entry);
    Some(command)
}

fn launch_terminal_cli_prompt(cli: &TerminalCli, tool: &Path, repo: &Path, prompt: &str) -> Result<(), String> {
    if prompt.contains('\0') {
        return Err("Agent prompt contains NUL.".into());
    }
    if let Some(flag) = prompt_file_flag(cli.tool_id()) {
        return launch_terminal_cli_file(cli, tool, repo, &write_prompt_file(prompt)?, flag, false);
    }
    #[cfg(windows)]
    {
        if cli.tool_id() == "grok" {
            windows_grok_prompt_command(tool, repo, &cli.launch, prompt)?.spawn().map_err(|error| error.to_string())?;
            return Ok(());
        }
        let batch = is_batch_launcher(tool);
        let npm = if batch { windows_npm_prompt_command(tool) } else { None };
        let plain_batch_prompt = !prompt.contains(['"', '\r', '\n', '%', '!', '^', '<', '>', '&', '|', '(', ')']);
        let inline = (!batch || npm.is_some() || plain_batch_prompt) && fits_prompt_argument(prompt, &cli.launch);
        let command = npm.unwrap_or_else(|| Command::new(tool));
        if inline {
            return windows_configured_terminal(command, repo, &cli.launch, [prompt], None);
        }
        let file = write_prompt_file(prompt)?;
        let instruction = if is_batch_launcher(Path::new(command.get_program())) {
            batch_prompt_file_instruction(&file)
        } else {
            prompt_file_instruction(&file)
        };
        windows_configured_terminal(command, repo, &cli.launch, [instruction], Some(("AWEGIT_PROMPT_FILE", &file)))
    }
    #[cfg(not(windows))]
    {
        let command = terminal_shell(tool, repo, &cli.launch, None)?;
        let file = write_prompt_file(prompt)?;
        let command = if fits_prompt_argument(prompt, &cli.launch) {
            terminal_prompt_shell(command, &file)
        } else {
            append_shell_args(command, [prompt_file_instruction(&file)])
        };
        open_terminal_shell(repo, command)
    }
}

fn launch_terminal_cli_file(cli: &TerminalCli, tool: &Path, repo: &Path, file: &Path, flag: &str, conflict: bool) -> Result<(), String> {
    let mut args = Vec::<OsString>::new();
    if conflict {
        // Aider commits edits by default even when the task asks for staging only.
        args.extend(["--yes", "--no-auto-commits", "--no-dirty-commits"].map(OsString::from));
    }
    if is_batch_launcher(tool) && !cmd_safe_prompt_path(file) {
        if flag == "--message-file" {
            args.push("--message".into());
        }
        args.push(batch_prompt_file_instruction(file).into());
    } else {
        args.push(flag.into());
        args.push(file.into());
    }
    #[cfg(windows)]
    return windows_configured_terminal(Command::new(tool), repo, &cli.launch, args, Some(("AWEGIT_PROMPT_FILE", file)));
    #[cfg(not(windows))]
    {
        let command = terminal_shell(tool, repo, &cli.launch, None)?;
        open_terminal_shell(repo, append_shell_args(command, args.iter().map(|arg| arg.to_string_lossy())))
    }
}

/// `cd` and `exec` for macOS Terminal and Linux `bash -lc`. The prompt stays in the file.
#[cfg(any(test, not(windows)))]
fn shell_single_quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('\'');
    for ch in text.chars() {
        if ch == '\'' {
            quoted.push_str("'\"'\"'");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

#[cfg(any(test, not(windows)))]
fn append_shell_args(mut command: String, args: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    for arg in args {
        command.push(' ');
        command.push_str(&shell_single_quote(arg.as_ref()));
    }
    command
}

#[cfg(any(test, not(windows)))]
fn terminal_shell(tool: &Path, repo: &Path, launch: &AgentLaunch, brief: Option<&Path>) -> Result<String, String> {
    let mut command = format!("cd -- {} && ", shell_single_quote(&repo.to_string_lossy()));
    let environment = launch.environment()?;
    if !environment.is_empty() || brief.is_some() {
        command.push_str("export");
        for (name, value) in environment {
            let value = match value {
                EnvironmentValue::Literal(value) => shell_single_quote(value),
                // Read secrets in the terminal's shell, after it loads its environment.
                EnvironmentValue::Reference(name) => format!("\"${{{name}:?Missing environment variable {name}}}\""),
            };
            command.push_str(&format!(" {name}={value}"));
        }
        if let Some(brief) = brief {
            command.push_str(&format!(" AWEGIT_CONFLICT_BRIEF={}", shell_single_quote(&brief.to_string_lossy())));
        }
        command.push_str(" && ");
    }
    command.push_str(&format!("exec {}", shell_single_quote(&tool.to_string_lossy())));
    Ok(append_shell_args(command, launch.arguments()))
}

#[cfg(any(test, not(windows)))]
fn terminal_prompt_shell(command: String, prompt_file: &Path) -> String {
    // A sentinel keeps the command substitution from dropping trailing newlines.
    let file = shell_single_quote(&prompt_file.to_string_lossy());
    format!("awegit_prompt=$(/bin/cat {file} && printf .) && {command} \"${{awegit_prompt%.}}\"")
}

#[cfg(target_os = "macos")]
fn open_terminal_shell(_repo: &Path, line: String) -> Result<(), String> {
    let output = Command::new("/usr/bin/osascript")
        .args([
            "-e", "on run argv",
            "-e", "tell application \"Terminal\"",
            "-e", "do script (item 1 of argv)",
            "-e", "activate",
            "-e", "end tell",
            "-e", "end run",
        ])
        .arg(line)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn open_terminal_shell(repo: &Path, line: String) -> Result<(), String> {
    Command::new("x-terminal-emulator")
        .args(["-e", "bash", "-lc"])
        .arg(line)
        .current_dir(repo)
        .spawn()
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// One agent desktop app. `url` is a template; `{path}` is the repository directory.
/// A `scheme://file/{path}` template keeps slashes and the drive colon.
/// Any other template percent-encodes the native path for a query value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDesktop {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(flatten)]
    pub launch: AgentLaunch,
}

struct AgentProbe {
    id: &'static str,
    name: &'static str,
    url: &'static str,
    /// Extra protocol names. The template's own scheme is always checked.
    schemes: &'static [&'static str],
    appx: &'static [&'static str],
    /// Root kind, then path parts. `abs` is one absolute path.
    files: &'static [&'static [&'static str]],
}

const CODEX_DESKTOP_URL: &str = "codex://threads/new?path={path}";

const AGENT_DESKTOP_PROBES: &[AgentProbe] = &[
    AgentProbe {
        id: "claude-desktop", name: "Claude Desktop", url: "claude://code/new?folder={path}",
        schemes: &["claude"], appx: &["Claude"],
        files: &[&["local", "AnthropicClaude", "claude.exe"], &["abs", "/Applications/Claude.app"]],
    },
    AgentProbe {
        id: "codex-desktop", name: "Codex Desktop", url: CODEX_DESKTOP_URL,
        schemes: &["codex"], appx: &["OpenAI.Codex"],
        files: &[&["local", "Programs", "Codex", "Codex.exe"], &["programs", "Codex", "Codex.exe"], &["abs", "/Applications/Codex.app"]],
    },
    AgentProbe {
        id: "workbuddy", name: "WorkBuddy", url: "workbuddy://file/{path}",
        schemes: &["workbuddy"], appx: &[],
        files: &[
            &["local", "Programs", "WorkBuddy", "WorkBuddy.exe"],
            &["local", "WorkBuddy", "WorkBuddy.exe"],
            &["programs", "WorkBuddy", "WorkBuddy.exe"],
            &["abs", "/Applications/WorkBuddy.app"],
        ],
    },
    AgentProbe {
        id: "workbuddy-ai", name: "WorkBuddy AI", url: "workbuddy-ai://file/{path}",
        schemes: &["workbuddy-ai"], appx: &[],
        files: &[
            &["local", "Programs", "WorkBuddy AI", "WorkBuddyAI.exe"],
            &["local", "Programs", "WorkBuddy", "WorkBuddyAI.exe"],
            &["programs", "WorkBuddy AI", "WorkBuddyAI.exe"],
            &["abs", "/Applications/WorkBuddy AI.app"],
        ],
    },
    AgentProbe {
        id: "cursor", name: "Cursor", url: "cursor://file/{path}",
        schemes: &["cursor"], appx: &[],
        files: &[
            &["local", "Programs", "cursor", "Cursor.exe"],
            &["local", "Programs", "Cursor", "Cursor.exe"],
            &["programs", "Cursor", "Cursor.exe"],
            &["abs", "/Applications/Cursor.app"],
        ],
    },
    AgentProbe {
        id: "trae", name: "Trae", url: "trae://file/{path}",
        schemes: &["trae"], appx: &[],
        files: &[&["local", "Programs", "Trae", "Trae.exe"], &["programs", "Trae", "Trae.exe"], &["abs", "/Applications/Trae.app"]],
    },
    AgentProbe {
        id: "trae-cn", name: "Trae CN", url: "trae-cn://file/{path}",
        schemes: &["trae-cn"], appx: &[],
        files: &[&["local", "Programs", "Trae CN", "Trae CN.exe"], &["programs", "Trae CN", "Trae CN.exe"]],
    },
    AgentProbe {
        id: "kiro", name: "Kiro", url: "kiro://file/{path}",
        schemes: &["kiro"], appx: &[],
        files: &[&["local", "Programs", "Kiro", "Kiro.exe"], &["programs", "Kiro", "Kiro.exe"], &["abs", "/Applications/Kiro.app"]],
    },
    AgentProbe {
        id: "antigravity", name: "Antigravity", url: "antigravity://file/{path}",
        schemes: &["antigravity"], appx: &[],
        files: &[
            &["local", "Programs", "antigravity", "Antigravity.exe"],
            &["local", "Programs", "Antigravity", "Antigravity.exe"],
            &["programs", "Antigravity", "Antigravity.exe"],
            &["abs", "/Applications/Antigravity.app"],
        ],
    },
    AgentProbe {
        id: "qoder", name: "Qoder", url: "qoder://file/{path}",
        schemes: &["qoder"], appx: &[],
        files: &[
            &["local", "Programs", "Qoder", "Qoder.exe"],
            &["local", "Programs", "qoder", "Qoder.exe"],
            &["programs", "Qoder", "Qoder.exe"],
            &["abs", "/Applications/Qoder.app"],
        ],
    },
    AgentProbe {
        id: "windsurf", name: "Windsurf", url: "windsurf://file/{path}",
        schemes: &["windsurf"], appx: &[],
        files: &[
            &["local", "Programs", "Windsurf", "Windsurf.exe"],
            &["programs", "Windsurf", "Windsurf.exe"],
            &["abs", "/Applications/Windsurf.app"],
        ],
    },
    AgentProbe {
        id: "zed", name: "Zed", url: "zed://file/{path}",
        schemes: &["zed"], appx: &[],
        files: &[&["local", "Programs", "Zed", "Zed.exe"], &["programs", "Zed", "Zed.exe"], &["abs", "/Applications/Zed.app"]],
    },
    AgentProbe {
        id: "codebuddy", name: "CodeBuddy", url: "codebuddy://file/{path}",
        schemes: &["codebuddy"], appx: &[],
        files: &[&["local", "Programs", "CodeBuddy", "CodeBuddy.exe"], &["programs", "CodeBuddy", "CodeBuddy.exe"], &["abs", "/Applications/CodeBuddy.app"]],
    },
    AgentProbe {
        id: "codebuddy-cn", name: "CodeBuddy CN", url: "codebuddycn://file/{path}",
        schemes: &["codebuddycn"], appx: &[],
        files: &[&["local", "Programs", "CodeBuddy CN", "CodeBuddy CN.exe"], &["programs", "CodeBuddy CN", "CodeBuddy CN.exe"]],
    },
    AgentProbe {
        id: "lingma", name: "Lingma", url: "lingma://file/{path}",
        schemes: &["lingma"], appx: &[],
        files: &[&["local", "Programs", "Lingma", "Lingma.exe"], &["programs", "Lingma", "Lingma.exe"]],
    },
];

pub fn default_agent_desktops() -> Vec<AgentDesktop> {
    AGENT_DESKTOP_PROBES
        .iter()
        .map(|probe| AgentDesktop {
            id: probe.id.into(), name: probe.name.into(), disabled: false, url: probe.url.into(), path: String::new(), launch: AgentLaunch::default(),
        })
        .collect()
}

fn probe_for(id: &str) -> Option<&'static AgentProbe> {
    AGENT_DESKTOP_PROBES.iter().find(|probe| probe.id == id)
}

fn scheme_of(url: &str) -> Option<String> {
    let (scheme, _) = url.trim().split_once("://")?;
    if scheme.is_empty() || !scheme.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'-' || byte == b'.') {
        return None;
    }
    Some(scheme.to_ascii_lowercase())
}

fn encode_bytes(text: &str, keep: &[u8]) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') || keep.contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Build the launch URL. File-style templates keep `/` and `:`. Query templates encode the native path.
pub fn agent_desktop_url(template: &str, folder: &Path) -> Result<String, String> {
    if !template.contains("{path}") {
        return Err("agent-desktop-url".into());
    }
    let native = folder.to_string_lossy();
    let replacement = if template.contains("://file/{path}") || template.contains("://file{path}") {
        encode_bytes(&native.replace('\\', "/"), b"/:")
    } else {
        encode_bytes(&native, b"")
    };
    Ok(template.replace("{path}", &replacement))
}

/// Protocol registration and install paths gathered once per scan.
#[derive(Debug, Default)]
pub struct AgentEvidence {
    /// Scheme to the handler executable. An empty value means the protocol exists without a readable exe.
    pub schemes: BTreeMap<String, String>,
    /// Package name to its executable or install directory.
    pub appx: BTreeMap<String, String>,
    pub files: BTreeSet<String>,
}

fn probe_file_path(parts: &[&str]) -> Option<PathBuf> {
    let (kind, rest) = parts.split_first()?;
    let mut path = match *kind {
        "local" => std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?,
        "programs" => std::env::var_os("ProgramFiles").map(PathBuf::from)?,
        "programs86" => std::env::var_os("ProgramFiles(x86)").map(PathBuf::from)?,
        "abs" => PathBuf::new(),
        _ => return None,
    };
    for part in rest {
        path.push(part);
    }
    Some(path)
}

fn probe_files(probe: &AgentProbe) -> Vec<String> {
    let known = probe.files.iter().filter_map(|parts| probe_file_path(parts).map(|path| path.display().to_string()));
    #[cfg(windows)]
    if probe.id == "cursor" {
        return known.chain(terminal_cli_paths().iter().filter_map(|dir| {
            cursor_exe_from_cli_dir(dir).map(|path| path.display().to_string())
        })).collect();
    }
    known.collect()
}

#[cfg(windows)]
fn cursor_exe_from_cli_dir(dir: &Path) -> Option<PathBuf> {
    if !dir.is_absolute() || !dir.join("cursor.cmd").is_file() {
        return None;
    }
    let mut install = dir;
    for component in ["bin", "app", "resources"] {
        if !install.file_name()?.eq_ignore_ascii_case(component) {
            return None;
        }
        install = install.parent()?;
    }
    Some(install.join("Cursor.exe"))
}

fn is_cursor_executable(path: &Path) -> bool {
    cfg!(windows) && path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Cursor.exe"))
}

fn cursor_protocol_executable<'a>(app: &AgentDesktop, handler: &'a str) -> Option<&'a Path> {
    let path = Path::new(handler);
    (app.url.trim() == "cursor://file/{path}" && path.is_absolute() && is_cursor_executable(path)).then_some(path)
}

fn configured_desktop_path(app: &AgentDesktop) -> Option<PathBuf> {
    let path = Path::new(app.path.trim());
    if !path.is_absolute() {
        return None;
    }
    #[cfg(target_os = "macos")]
    if path.extension().is_some_and(|extension| extension == "app") && path.is_dir() {
        return Some(path.to_path_buf());
    }
    launcher_file(path)
}

/// `url:` means open the template. A bare path means start that executable with the directory.
pub fn classify_agent_desktop(app: &AgentDesktop, evidence: &AgentEvidence) -> Option<String> {
    if !app.path.trim().is_empty() {
        return configured_desktop_path(app).map(|path| path.to_string_lossy().into_owned());
    }
    let scheme = scheme_of(&app.url)?;
    let registered = evidence.schemes.get(&scheme).filter(|_| app.url.contains("{path}"));
    if let Some(exe) = registered.filter(|exe| !exe.is_empty()) {
        if cursor_protocol_executable(app, exe).is_some() {
            return Some(exe.clone());
        }
        return Some(format!("url:{exe}"));
    }
    let probe = probe_for(&app.id).filter(|probe| probe.schemes.contains(&scheme.as_str()));
    if let Some(probe) = probe {
        if app.url.contains("{path}") {
            if let Some((_, installed)) = evidence.appx.iter().find(|(name, _)| {
                probe.appx.iter().any(|wanted| name.eq_ignore_ascii_case(wanted))
            }) {
                return Some(if installed.is_empty() { format!("url:{scheme}://") } else { format!("url:{installed}") });
            }
        }
        probe_files(probe).into_iter().find(|path| evidence.files.iter().any(|found| found.eq_ignore_ascii_case(path)))
    } else {
        registered.map(|_| format!("url:{scheme}://"))
    }
}

pub fn classify_agent_desktops(apps: &[AgentDesktop], evidence: &AgentEvidence) -> BTreeMap<String, String> {
    apps.iter().filter_map(|app| classify_agent_desktop(app, evidence).map(|found| (app.id.clone(), found))).collect()
}

#[cfg(windows)]
fn executable_from_command(command: &str) -> String {
    let command = command.trim();
    if command.is_empty() {
        return String::new();
    }
    let token = if let Some(rest) = command.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").to_string()
    } else {
        // Registry handlers may leave the path unquoted even if it contains spaces.
        command.split_whitespace().next().filter(|token| Path::new(token).is_file())
            .or_else(|| command.to_ascii_lowercase().find(".exe").and_then(|end| command.get(..end + 4)))
            .unwrap_or("").to_string()
    };
    let path = Path::new(&token);
    if !path.is_absolute() || !path.is_file() {
        String::new()
    } else {
        token
    }
}

#[cfg(windows)]
fn collect_agent_evidence(apps: &[AgentDesktop]) -> Result<AgentEvidence, String> {
    use std::os::windows::process::CommandExt;
    let mut schemes = BTreeSet::<String>::new();
    let mut appx = BTreeSet::<String>::new();
    let mut files = BTreeSet::<String>::new();
    for app in apps {
        if !app.path.trim().is_empty() {
            continue;
        }
        if let Some(scheme) = scheme_of(&app.url) {
            schemes.insert(scheme);
        }
        if let Some(probe) = probe_for(&app.id) {
            for scheme in probe.schemes {
                schemes.insert((*scheme).into());
            }
            for name in probe.appx {
                appx.insert((*name).into());
            }
            for file in probe_files(probe) {
                files.insert(file);
            }
        }
    }
    if schemes.is_empty() && appx.is_empty() && files.is_empty() {
        return Ok(AgentEvidence::default());
    }
    let payload = serde_json::json!({
        "schemes": schemes.into_iter().collect::<Vec<_>>(),
        "appx": appx.into_iter().collect::<Vec<_>>(),
        "files": files.iter().cloned().collect::<Vec<_>>(),
    });
    const SCRIPT: &str = r#"
        $ErrorActionPreference = 'Stop'
        [Console]::OutputEncoding = [Text.UTF8Encoding]::new()
        $payload = $env:AWEGIT_AGENT_SCAN | ConvertFrom-Json
        $schemesOut = @{}
        foreach ($scheme in @($payload.schemes)) {
            if ([string]::IsNullOrWhiteSpace($scheme)) { continue }
            $key = "Registry::HKEY_CLASSES_ROOT\$scheme"
            $choice = "HKCU:\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\$scheme\UserChoice"
            $progId = (Get-ItemProperty -LiteralPath $choice -Name ProgId -ErrorAction SilentlyContinue).ProgId
            if ($progId) { $key = "Registry::HKEY_CLASSES_ROOT\$progId" }
            $item = Get-Item -LiteralPath $key -ErrorAction SilentlyContinue
            if (-not $item -or (-not $progId -and $item.GetValueNames() -notcontains 'URL Protocol')) { continue }
            $cmd = ''
            $open = Join-Path $key 'shell\open\command'
            if (Test-Path -LiteralPath $open) {
                $item = Get-Item -LiteralPath $open
                $value = $item.GetValue('')
                if ($value) { $cmd = [string]$value }
            }
            $schemesOut[$scheme] = $cmd
        }
        $appxOut = @{}
        foreach ($name in @($payload.appx)) {
            if ([string]::IsNullOrWhiteSpace($name)) { continue }
            $pkg = Get-AppxPackage -Name $name -ErrorAction SilentlyContinue | Select-Object -First 1
            if (-not $pkg) { continue }
            $path = [string]$pkg.InstallLocation
            $manifest = Get-AppxPackageManifest -Package $pkg.PackageFullName -ErrorAction SilentlyContinue
            if ($manifest -and $path) {
                foreach ($app in @($manifest.Package.Applications.Application)) {
                    $protocols = @($app.Extensions.Extension.Protocol | ForEach-Object { $_.Name })
                    if (-not ($protocols | Where-Object { $payload.schemes -contains $_ })) { continue }
                    if ($app.Executable) { $path = Join-Path $path $app.Executable }
                    break
                }
            }
            $appxOut[$pkg.Name] = $path
        }
        $filesOut = New-Object System.Collections.Generic.List[string]
        foreach ($file in @($payload.files)) {
            if ($file -and (Test-Path -LiteralPath $file)) { [void]$filesOut.Add([string]$file) }
        }
        [pscustomobject]@{ schemes = $schemesOut; appx = $appxOut; files = @($filesOut) } | ConvertTo-Json -Compress -Depth 5
    "#;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("AWEGIT_AGENT_SCAN", payload.to_string())
        .creation_flags(0x08000000)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() { format!("powershell {}", output.status) } else { detail });
    }
    #[derive(Deserialize)]
    struct Scan {
        #[serde(default)]
        schemes: BTreeMap<String, String>,
        #[serde(default)]
        appx: BTreeMap<String, String>,
        #[serde(default)]
        files: Vec<String>,
    }
    let scan: Scan = serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    let mut evidence = AgentEvidence { appx: scan.appx, files: files.into_iter().filter(|file| scan.files.iter().any(|found| found.eq_ignore_ascii_case(file))).collect(), schemes: BTreeMap::new() };
    for (scheme, command) in scan.schemes {
        evidence.schemes.insert(scheme, executable_from_command(&command));
    }
    Ok(evidence)
}

#[cfg(not(windows))]
fn collect_agent_evidence(apps: &[AgentDesktop]) -> Result<AgentEvidence, String> {
    let mut evidence = AgentEvidence::default();
    for app in apps {
        if !app.path.trim().is_empty() {
            continue;
        }
        let Some(probe) = probe_for(&app.id) else { continue };
        for file in probe_files(probe) {
            let path = Path::new(&file);
            if path.is_file() || path.is_dir() {
                evidence.files.insert(file);
            }
        }
    }
    Ok(evidence)
}

pub fn detected_agent_desktops(apps: &[AgentDesktop]) -> Result<BTreeMap<String, String>, String> {
    let evidence = collect_agent_evidence(apps)?;
    Ok(classify_agent_desktops(apps, &evidence))
}

fn open_desktop_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("powershell.exe");
        awegit_git::add_git_fallback(&mut command);
        let output = command.args(["-NoProfile", "-NonInteractive", "-Command", "Start-Process -FilePath $env:AWEGIT_AGENT_URL"])
            .env("AWEGIT_AGENT_URL", url)
            .creation_flags(0x08000000)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if detail.is_empty() { "agent-desktop-missing".into() } else { detail });
        }
    }
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("/usr/bin/open").arg(url).status().map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("agent-desktop-missing".into());
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Command::new("xdg-open").arg(url).spawn().map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn desktop_prompt_url(url: &str, text: &str, file: &Path, limit: usize) -> Option<String> {
    let parameter = if url.starts_with("claude://code/new?") {
        "q"
    } else if url.starts_with("codex://threads/new?") {
        "prompt"
    } else {
        return None;
    };
    let prefix = format!("{url}&{parameter}=");
    prefill_url(&prefix, text, file, limit, |value| encode_bytes(value, b""))
}

fn prefill_url(prefix: &str, text: &str, file: &Path, limit: usize, encode: impl Fn(&str) -> String) -> Option<String> {
    if text.len() <= limit {
        let inline = format!("{prefix}{}", encode(text));
        if inline.len() <= limit {
            return Some(inline);
        }
    }
    let reference = format!("{prefix}{}", encode(&prompt_file_instruction(file)));
    (reference.len() <= limit).then_some(reference)
}

fn cursor_draft_urls(folder: &Path, text: &str, file: &Path) -> Result<Option<[String; 2]>, String> {
    // Cursor routes prompt links by workspace name. A uniquely named workspace also
    // distinguishes linked worktrees with the same directory name.
    let workspace = unique_ai_merge_path("awegit-cursor", "code-workspace")?;
    let name = workspace.file_stem().ok_or("agent-desktop-missing")?.to_string_lossy();
    let prefix = format!("cursor://anysphere.cursor-deeplink/prompt?workspace={}&text=", encode_bytes(&name, b""));
    // Cursor's URI parser decodes the query before the extension decodes each value.
    let Some(draft) = prefill_url(&prefix, text, file, 8_000, |value| {
        encode_bytes(&encode_bytes(value, b""), b"")
    }) else {
        return Ok(None);
    };
    let project = agent_desktop_url("cursor://file/{path}?windowId=_blank", &workspace)?;
    let contents = serde_json::json!({ "folders": [{ "path": folder }] });
    std::fs::write(&workspace, contents.to_string()).map_err(|error| error.to_string())?;
    Ok(Some([project, draft]))
}

fn is_codex_desktop_executable(exe: &Path) -> bool {
    cfg!(windows) && exe.file_name().is_some_and(|name| {
        name.eq_ignore_ascii_case("ChatGPT.exe") ||
            (name.eq_ignore_ascii_case("Codex.exe") && !exe.parent().and_then(Path::file_name)
                .is_some_and(|parent| parent.eq_ignore_ascii_case("resources")))
    })
}

fn agent_executable_command(exe: &Path, folder: &Path, prompt: Option<(&str, &Path)>, launch: &AgentLaunch) -> Result<(Command, bool), String> {
    let mut command = Command::new(exe);
    command.envs(launch.resolved_environment()?);
    awegit_git::add_git_fallback(&mut command);
    let cursor = is_cursor_executable(exe);
    if cursor {
        command.arg("--classic");
        // Replace the usual open-folder arguments with a workspace and its draft link.
        if launch.arguments().all(|arg| matches!(arg, "--classic" | "--new-window" | "-n" | "{path}")) {
            if let Some((text, file)) = prompt {
                if let Some(urls) = cursor_draft_urls(folder, text, file)? {
                    command.args(["--open-url", "--"]).args(urls);
                    command.current_dir(folder).env("AWEGIT_PROMPT_FILE", file);
                    return Ok((command, true));
                }
            }
            if !launch.arguments().any(|arg| matches!(arg, "--new-window" | "-n")) {
                command.arg("--new-window");
            }
        }
    }
    let mut includes_folder = false;
    let mut includes_prompt = false;
    for arg in launch.arguments() {
        if cursor && arg == "--classic" {
            continue;
        }
        let takes_prompt = arg.contains("{prompt}") || arg.contains("{promptFile}");
        if takes_prompt && prompt.is_none() {
            continue;
        }
        includes_folder |= arg.contains("{path}");
        includes_prompt |= takes_prompt;
        let mut expanded = String::new();
        for part in arg.split_inclusive('}') {
            match (part.rsplit_once('{'), prompt) {
                (Some((prefix, "path}")), _) => {
                    expanded.push_str(prefix);
                    expanded.push_str(&folder.to_string_lossy());
                }
                (Some((prefix, "promptFile}")), Some((_, file))) => {
                    expanded.push_str(prefix);
                    expanded.push_str(&file.to_string_lossy());
                }
                (Some((prefix, "prompt}")), Some((text, file))) => {
                    expanded.push_str(prefix);
                    if fits_prompt_argument(text, launch) && !is_batch_launcher(exe) {
                        expanded.push_str(text);
                    } else {
                        expanded.push_str(&prompt_file_instruction(file));
                    }
                }
                _ => expanded.push_str(part),
            }
        }
        command.arg(expanded);
    }
    // Codex uses the link for both the project and the draft. A second positional
    // path can open another draft, and the bundled resources/codex.exe is the CLI.
    let codex_draft = if !includes_prompt && is_codex_desktop_executable(exe) {
        let url = agent_desktop_url(CODEX_DESKTOP_URL, folder)?;
        prompt.and_then(|(text, file)| desktop_prompt_url(&url, text, file, 12_000))
    } else {
        None
    };
    let prefilled = includes_prompt || codex_draft.is_some();
    if let Some(url) = codex_draft {
        command.arg(url);
    } else if !includes_folder {
        command.arg(folder);
    }
    if let Some((_, file)) = prompt {
        command.current_dir(folder).env("AWEGIT_PROMPT_FILE", file);
        if !prefilled && !cursor && !is_codex_desktop_executable(exe) {
            command.arg(file);
        }
    }
    Ok((command, prefilled))
}

fn spawn_agent_executable(exe: &Path, folder: &Path, prompt: Option<(&str, &Path)>, launch: &AgentLaunch) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    if prompt.is_none() && launch.args.is_empty() && launch.env.is_empty() {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-a").arg(exe).arg(folder);
        let status = command.status().map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("agent-desktop-missing".into());
        }
        return Ok(false);
    }
    #[cfg(target_os = "macos")]
    let executable = if exe.is_dir() { app_bundle_executable(exe)? } else { exe.to_path_buf() };
    #[cfg(not(target_os = "macos"))]
    let executable = exe;

    #[cfg(target_os = "macos")]
    let executable = executable.as_path();
    let (mut command, prefilled) = agent_executable_command(executable, folder, prompt, launch)?;
    #[cfg(windows)]
    {
        use std::process::Stdio;
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        awegit_git::hide_console(&mut command);
    }
    command.spawn().map_err(|_| "agent-desktop-missing".to_string())?;
    Ok(prefilled)
}

#[cfg(target_os = "macos")]
fn app_bundle_executable(bundle: &Path) -> Result<PathBuf, String> {
    let output = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleExecutable"])
        .arg(bundle.join("Contents/Info.plist"))
        .output().map_err(|_| "agent-desktop-missing")?;
    let name = String::from_utf8_lossy(&output.stdout);
    let name = name.trim();
    if !output.status.success() || name.is_empty() || name.contains('/') || matches!(name, "." | "..") {
        return Err("agent-desktop-missing".into());
    }
    Ok(bundle.join("Contents/MacOS").join(name))
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDesktopOpened {
    pub prefilled: bool,
    pub prompt_file: Option<String>,
}

/// Open one detected desktop on `folder`. `found` comes from the last scan.
pub fn open_agent_desktop(app: &AgentDesktop, folder: &Path, found: &str, prompt: Option<&str>) -> Result<AgentDesktopOpened, String> {
    if prompt.is_some_and(|text| text.contains('\0')) {
        return Err("Agent prompt contains NUL.".into());
    }
    let file = prompt.map(write_prompt_file).transpose()?;
    let prefilled = open_agent_desktop_with(app, folder, found, prompt.zip(file.as_deref()))?;
    Ok(AgentDesktopOpened { prefilled, prompt_file: file.map(|path| path.display().to_string()) })
}

fn open_agent_desktop_with(app: &AgentDesktop, folder: &Path, found: &str, prompt: Option<(&str, &Path)>) -> Result<bool, String> {
    if !folder.is_dir() {
        return Err("agent-desktop-missing".into());
    }
    if !app.path.trim().is_empty() {
        let exe = configured_desktop_path(app).ok_or("agent-desktop-missing")?;
        return spawn_agent_executable(&exe, folder, prompt, &app.launch);
    }
    let found = found.trim();
    if found.is_empty() {
        return Err("agent-desktop-missing".into());
    }
    if let Some(handler) = found.strip_prefix("url:") {
        // Older detection results store Cursor.exe as a protocol handler.
        if let Some(exe) = cursor_protocol_executable(app, handler).filter(|exe| exe.is_file()) {
            return spawn_agent_executable(exe, folder, prompt, &AgentLaunch::default());
        }
        let exe = Path::new(handler);
        if prompt.is_some() && app.url.trim() == CODEX_DESKTOP_URL && exe.is_absolute() &&
            is_codex_desktop_executable(exe) && exe.is_file()
        {
            if let Ok(true) = spawn_agent_executable(exe, folder, prompt, &AgentLaunch::default()) {
                return Ok(true);
            }
        }
        let url = agent_desktop_url(&app.url, folder)?;
        let prefill = prompt.and_then(|(text, file)| desktop_prompt_url(&url, text, file, 1_800));
        open_desktop_url(prefill.as_deref().unwrap_or(&url))?;
        return Ok(prefill.is_some());
    }
    let exe = Path::new(found);
    if !exe.is_file() && !exe.is_dir() {
        return Err("agent-desktop-missing".into());
    }
    spawn_agent_executable(exe, folder, prompt, &AgentLaunch::default())
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictAgentOpened {
    pub brief_path: String,
    pub opened: String,
    pub paste_required: bool,
}

pub(crate) fn conflict_brief_path(repo: &Path, prompt: &str) -> Result<PathBuf, String> {
    awegit_git::write_conflict_brief(repo, prompt).map_err(|error| error.to_string())
}

fn opened_conflict_agent(brief: &Path, opened: String, paste_required: bool) -> ConflictAgentOpened {
    ConflictAgentOpened {
        brief_path: brief.display().to_string(),
        opened,
        paste_required,
    }
}

/// Save the reviewed brief before handing off to the selected agent.
pub fn launch_conflict_agent(
    repo: &Path,
    prompt: &str,
    kind: &str,
    cli: Option<&TerminalCli>,
    app: Option<&AgentDesktop>,
    found: Option<&str>,
) -> Result<ConflictAgentOpened, String> {
    match kind {
        "cli" => {
            let cli = cli.ok_or_else(|| "A CLI entry is required to launch a conflict agent.".to_string())?;
            let brief = conflict_brief_path(repo, prompt)?;
            launch_terminal_cli(cli, repo, Some(&brief))?;
            Ok(opened_conflict_agent(&brief, cli.name.clone(), false))
        }
        "desktop" => {
            let app = app.ok_or_else(|| "A desktop app is required to launch a conflict agent.".to_string())?;
            let found = found.map(str::trim).filter(|value| !value.is_empty()).ok_or_else(|| {
                "A detected desktop target is required to launch a conflict agent.".to_string()
            })?;
            let brief = conflict_brief_path(repo, prompt)?;
            let prefilled = open_agent_desktop_with(app, repo, found, Some((prompt, &brief)))?;
            Ok(opened_conflict_agent(&brief, app.name.clone(), !prefilled))
        }
        _ => Err("Conflict agent kind must be cli or desktop.".into()),
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Merge,
    Diff,
}

struct RawTool {
    kind_type: String,
    name: String,
    path: String,
    arguments: String,
    primary: bool,
}

pub fn program_exists(path: &str) -> bool {
    let path = path.trim();
    !path.is_empty() && Path::new(path).is_file()
}

pub fn installed() -> ExternalTools {
    let Some(path) = fork_settings_path() else {
        return ExternalTools { merge: Vec::new(), diff: Vec::new() };
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return ExternalTools { merge: Vec::new(), diff: Vec::new() };
    };
    tools_from_fork_json(&text, program_exists)
}

pub fn fork_settings_file() -> Option<std::path::PathBuf> {
    fork_settings_path()
}

/// Tools named in a Fork settings file, including programs that are not installed yet.
pub fn tools_in_fork_text(text: &str) -> ExternalTools {
    tools_from_fork_json(text, |_| true)
}

/// Tools from install folders, PATH and Windows App Paths. No programs are launched.
pub fn common_tools() -> Vec<CommonTool> {
    installed_common_tools(common_presets(), program_exists)
}

fn installed_common_tools(presets: Vec<CommonTool>, exists: impl Fn(&str) -> bool) -> Vec<CommonTool> {
    let mut tools: Vec<CommonTool> = Vec::new();
    for preset in presets {
        if preset.path.trim().is_empty() || !exists(&preset.path) {
            continue;
        }
        if tools.iter().any(|item| item.name.eq_ignore_ascii_case(&preset.name) || same_path(&item.path, &preset.path)) {
            continue;
        }
        tools.push(preset);
    }
    tools
}

fn common_presets() -> Vec<CommonTool> {
    common_presets_with(&registered_programs())
}

fn common_presets_with(registered: &[(String, String)]) -> Vec<CommonTool> {
    let mut rows = Vec::new();
    for preset in COMMON_PRESETS {
        let mut paths = Vec::new();
        for variable in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            let Some(root) = std::env::var_os(variable).map(std::path::PathBuf::from) else { continue };
            for folder in preset.folders {
                for file in preset.executables.iter().filter(|file| file.ends_with(".exe")) {
                    paths.push(root.join(folder).join(file).display().to_string());
                    if variable == "LOCALAPPDATA" {
                        paths.push(root.join("Programs").join(folder).join(file).display().to_string());
                    }
                }
            }
        }
        paths.extend(registered.iter()
            .filter(|(file, _)| preset.executables.iter().any(|exe| file.eq_ignore_ascii_case(exe)))
            .map(|(_, path)| path.clone()));
        if cfg!(target_os = "macos") {
            for app_path in preset.mac_paths {
                paths.push(format!("/Applications/{app_path}"));
                if let Some(home) = std::env::var_os("HOME") {
                    paths.push(Path::new(&home).join("Applications").join(app_path).display().to_string());
                }
            }
            if preset.name == "FileMerge" {
                paths.push("/Library/Developer/CommandLineTools/usr/bin/opendiff".into());
                paths.push("/Applications/Xcode.app/Contents/Developer/usr/bin/opendiff".into());
            }
        }
        paths.extend(preset.executables.iter().map(|file| on_path(file)).filter(|path| !path.is_empty()));
        // `compare.exe` is also shipped by unrelated programs such as ImageMagick.
        rows.extend(paths.into_iter()
            .filter(|path| preset.name != "Araxis Merge" || path.to_ascii_lowercase().contains("araxis"))
            .map(|path| CommonTool {
            name: preset.name.into(), path,
            diff_args: preset.diff_args.into(), merge_args: preset.merge_args.into(),
        }));
    }
    rows
}

struct CommonPreset {
    name: &'static str,
    folders: &'static [&'static str],
    executables: &'static [&'static str],
    mac_paths: &'static [&'static str],
    diff_args: &'static str,
    merge_args: &'static str,
}

const DIFF_ARGS: &str = "\"{left}\" \"{right}\"";
const CODE_DIFF_ARGS: &str = "--wait --diff \"{left}\" \"{right}\"";
const CODE_MERGE_ARGS: &str = "--wait --merge \"{ours}\" \"{theirs}\" \"{base}\" \"{working}\"";
const TORTOISE_DIFF_ARGS: &str = "-base:\"{left}\" -mine:\"{right}\"";
const TORTOISE_MERGE_ARGS: &str = "-base:\"{base}\" -mine:\"{ours}\" -theirs:\"{theirs}\" -merged:\"{working}\"";

const COMMON_PRESETS: &[CommonPreset] = &[
    CommonPreset {
        name: "Beyond Compare", folders: &["Beyond Compare 5", "Beyond Compare 4", "Beyond Compare 3"],
        executables: &["BComp.exe", "BCompare.exe", "bcomp", "bcompare"],
        mac_paths: &["Beyond Compare.app/Contents/MacOS/bcomp"],
        diff_args: DIFF_ARGS, merge_args: "\"{ours}\" \"{theirs}\" \"{base}\" \"{working}\"",
    },
    CommonPreset {
        name: "WinMerge", folders: &["WinMerge"], executables: &["WinMergeU.exe", "WinMerge.exe"], mac_paths: &[],
        diff_args: DIFF_ARGS, merge_args: "-e -u -o \"{working}\" \"{ours}\" \"{base}\" \"{theirs}\"",
    },
    CommonPreset {
        name: "Araxis Merge", folders: &["Araxis\\Araxis Merge", "Araxis Merge"],
        executables: &["Compare.exe", "Merge.exe", "araxis"], mac_paths: &["Araxis Merge.app/Contents/Utilities/compare"],
        diff_args: "-wait \"{left}\" \"{right}\"", merge_args: "-wait -merge -3 -a1 \"{ours}\" \"{base}\" \"{theirs}\" \"{working}\"",
    },
    CommonPreset {
        name: "KDiff3", folders: &["KDiff3"], executables: &["kdiff3.exe", "kdiff3"],
        mac_paths: &["kdiff3.app/Contents/MacOS/kdiff3", "KDiff3.app/Contents/MacOS/kdiff3"],
        diff_args: DIFF_ARGS, merge_args: "\"{base}\" \"{ours}\" \"{theirs}\" -o \"{working}\"",
    },
    CommonPreset {
        name: "Meld", folders: &["Meld"], executables: &["Meld.exe", "meld"], mac_paths: &["Meld.app/Contents/MacOS/Meld"],
        diff_args: DIFF_ARGS, merge_args: "\"{ours}\" \"{base}\" \"{theirs}\" -o \"{working}\"",
    },
    CommonPreset {
        name: "P4Merge", folders: &["Perforce", "Perforce\\P4Merge"], executables: &["p4merge.exe", "p4merge"],
        mac_paths: &["p4merge.app/Contents/MacOS/p4merge"],
        diff_args: DIFF_ARGS, merge_args: "\"{base}\" \"{ours}\" \"{theirs}\" \"{working}\"",
    },
    CommonPreset {
        name: "DiffMerge", folders: &["SourceGear\\Common\\DiffMerge", "SourceGear\\DiffMerge", "DiffMerge"],
        executables: &["sgdm.exe", "DiffMerge.exe", "diffmerge"], mac_paths: &["DiffMerge.app/Contents/MacOS/DiffMerge"],
        diff_args: DIFF_ARGS, merge_args: "--merge --result=\"{working}\" \"{ours}\" \"{base}\" \"{theirs}\"",
    },
    CommonPreset {
        name: "TortoiseGitMerge", folders: &["TortoiseGit\\bin"], executables: &["TortoiseGitMerge.exe"], mac_paths: &[],
        diff_args: TORTOISE_DIFF_ARGS, merge_args: TORTOISE_MERGE_ARGS,
    },
    CommonPreset {
        name: "TortoiseMerge", folders: &["TortoiseSVN\\bin"], executables: &["TortoiseMerge.exe"], mac_paths: &[],
        diff_args: TORTOISE_DIFF_ARGS, merge_args: TORTOISE_MERGE_ARGS,
    },
    CommonPreset {
        name: "Code Compare", folders: &["Devart\\Code Compare"], executables: &["CodeCompare.exe"], mac_paths: &[],
        diff_args: DIFF_ARGS, merge_args: "",
    },
    CommonPreset {
        name: "Code Merge", folders: &["Devart\\Code Compare"], executables: &["CodeMerge.exe"], mac_paths: &[],
        diff_args: "", merge_args: "-MF=\"{ours}\" -BF=\"{base}\" -TF=\"{theirs}\" -RF=\"{working}\"",
    },
    CommonPreset {
        name: "VS Code", folders: &["Microsoft VS Code"], executables: &["Code.exe", "code.cmd", "code"],
        mac_paths: &["Visual Studio Code.app/Contents/Resources/app/bin/code"],
        diff_args: CODE_DIFF_ARGS, merge_args: CODE_MERGE_ARGS,
    },
    CommonPreset {
        name: "VS Code Insiders", folders: &["Microsoft VS Code Insiders"], executables: &["Code - Insiders.exe", "code-insiders.cmd", "code-insiders"],
        mac_paths: &["Visual Studio Code - Insiders.app/Contents/Resources/app/bin/code-insiders"],
        diff_args: CODE_DIFF_ARGS, merge_args: CODE_MERGE_ARGS,
    },
    CommonPreset {
        name: "Cursor", folders: &["cursor"], executables: &["Cursor.exe", "cursor.cmd", "cursor"],
        mac_paths: &["Cursor.app/Contents/Resources/app/bin/cursor"], diff_args: CODE_DIFF_ARGS, merge_args: CODE_MERGE_ARGS,
    },
    CommonPreset {
        name: "Windsurf", folders: &["Windsurf"], executables: &["Windsurf.exe", "windsurf.cmd", "windsurf"],
        mac_paths: &["Windsurf.app/Contents/Resources/app/bin/windsurf"], diff_args: CODE_DIFF_ARGS, merge_args: CODE_MERGE_ARGS,
    },
    CommonPreset {
        name: "VSCodium", folders: &["VSCodium"], executables: &["VSCodium.exe", "codium.cmd", "codium"],
        mac_paths: &["VSCodium.app/Contents/Resources/app/bin/codium"], diff_args: CODE_DIFF_ARGS, merge_args: CODE_MERGE_ARGS,
    },
    CommonPreset {
        name: "FileMerge", folders: &[], executables: &["opendiff"], mac_paths: &[],
        diff_args: DIFF_ARGS, merge_args: "\"{ours}\" \"{theirs}\" -ancestor \"{base}\" -merge \"{working}\"",
    },
    CommonPreset {
        name: "Kaleidoscope", folders: &[], executables: &["ksdiff"], mac_paths: &["Kaleidoscope.app/Contents/MacOS/ksdiff"],
        diff_args: "--wait \"{left}\" \"{right}\"", merge_args: "--wait --merge --output \"{working}\" --base \"{base}\" \"{ours}\" \"{theirs}\"",
    },
];

#[cfg(windows)]
fn registered_programs() -> Vec<(String, String)> {
    use std::os::windows::process::CommandExt;
    // Registry APIs preserve Unicode paths and expand REG_EXPAND_SZ values.
    // Query both views without changing the registry or starting any detected tool.
    const SCRIPT: &str = r#"
        [Console]::OutputEncoding = [Text.UTF8Encoding]::new()
        $found = [Collections.Generic.List[object]]::new()
        foreach ($hive in @('CurrentUser', 'LocalMachine')) {
            foreach ($view in @('Registry64', 'Registry32')) {
                $root = $null; $apps = $null
                try {
                    $root = [Microsoft.Win32.RegistryKey]::OpenBaseKey($hive, $view)
                    $apps = $root.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\App Paths')
                    if ($null -eq $apps) { continue }
                    foreach ($name in $apps.GetSubKeyNames()) {
                        if (!$name.EndsWith('.exe', [StringComparison]::OrdinalIgnoreCase)) { continue }
                        $app = $null
                        try {
                            $app = $apps.OpenSubKey($name)
                            if ($null -eq $app) { continue }
                            $path = $app.GetValue('')
                            if ($path -is [string] -and $path) { $found.Add(@($name, $path.Trim('"'))) }
                        } catch {} finally { if ($null -ne $app) { $app.Dispose() } }
                    }
                } catch {} finally {
                    if ($null -ne $apps) { $apps.Dispose() }
                    if ($null -ne $root) { $root.Dispose() }
                }
            }
        }
        ConvertTo-Json -InputObject @($found.ToArray()) -Depth 3 -Compress
    "#;
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .creation_flags(0x08000000).output().ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice(&output.stdout).ok())
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn registered_programs() -> Vec<(String, String)> { Vec::new() }

/// Editors installed on this machine, newest names first. Only programs present on disk are returned.
pub fn editor_tools() -> Vec<EditorTool> {
    let mut tools: Vec<EditorTool> = Vec::new();
    for preset in editor_presets() {
        if preset.path.trim().is_empty() || !program_exists(&preset.path) {
            continue;
        }
        if tools.iter().any(|item| item.name.eq_ignore_ascii_case(&preset.name)) {
            continue;
        }
        tools.push(preset);
    }
    tools
}

fn editor_presets() -> Vec<EditorTool> {
    let local = |folder: &str, file: &str| {
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|base| Path::new(&base).join(folder).join(file).display().to_string())
            .unwrap_or_default()
    };
    let program = |folder: &str, file: &str| {
        std::env::var("ProgramFiles")
            .ok()
            .map(|base| Path::new(&base).join(folder).join(file).display().to_string())
            .unwrap_or_default()
    };
    let program_x86 = |folder: &str, file: &str| {
        std::env::var("ProgramFiles(x86)")
            .ok()
            .map(|base| Path::new(&base).join(folder).join(file).display().to_string())
            .unwrap_or_default()
    };
    let goto = "-g \"{file}:{line}\"";
    let mut rows = vec![
        EditorTool {
            name: "Visual Studio Code".into(),
            path: local("Programs\\Microsoft VS Code", "Code.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Visual Studio Code".into(),
            path: program("Microsoft VS Code", "Code.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Visual Studio Code".into(),
            path: on_path("code.cmd"),
            args: goto.into(),
        },
        EditorTool {
            name: "Visual Studio Code".into(),
            path: on_path("code.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "VS Code Insiders".into(),
            path: local("Programs\\Microsoft VS Code Insiders", "Code - Insiders.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Cursor".into(),
            path: local("Programs\\cursor", "Cursor.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Cursor".into(),
            path: local("Programs\\Cursor", "Cursor.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Cursor".into(),
            path: local("Programs\\cursor\\resources\\app\\bin", "cursor.cmd"),
            args: goto.into(),
        },
        EditorTool {
            name: "Cursor".into(),
            path: program("Cursor", "Cursor.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Cursor".into(),
            path: on_path("cursor.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Cursor".into(),
            path: on_path("cursor.cmd"),
            args: goto.into(),
        },
        EditorTool {
            name: "Windsurf".into(),
            path: local("Programs\\Windsurf", "Windsurf.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Windsurf".into(),
            path: program("Windsurf", "Windsurf.exe"),
            args: goto.into(),
        },
        EditorTool {
            name: "Windsurf".into(),
            path: on_path("windsurf.cmd"),
            args: goto.into(),
        },
        EditorTool {
            name: "Sublime Text".into(),
            path: program("Sublime Text", "sublime_text.exe"),
            args: "\"{file}:{line}\"".into(),
        },
        EditorTool {
            name: "Sublime Text".into(),
            path: program_x86("Sublime Text", "sublime_text.exe"),
            args: "\"{file}:{line}\"".into(),
        },
        EditorTool {
            name: "Notepad++".into(),
            path: program("Notepad++", "notepad++.exe"),
            args: "-n{line} \"{file}\"".into(),
        },
        EditorTool {
            name: "Notepad++".into(),
            path: program_x86("Notepad++", "notepad++.exe"),
            args: "-n{line} \"{file}\"".into(),
        },
        EditorTool {
            name: "Zed".into(),
            path: local("Programs\\Zed", "Zed.exe"),
            args: "\"{file}:{line}\"".into(),
        },
        EditorTool {
            name: "Zed".into(),
            path: program("Zed", "Zed.exe"),
            args: "\"{file}:{line}\"".into(),
        },
        EditorTool {
            name: "Zed".into(),
            path: on_path("zed.exe"),
            args: "\"{file}:{line}\"".into(),
        },
    ];
    #[cfg(not(windows))]
    rows.extend(common_presets_with(&[]).into_iter()
        .filter(|tool| tool.diff_args == CODE_DIFF_ARGS)
        .map(|tool| EditorTool { name: tool.name, path: tool.path, args: goto.into() }));
    rows.extend(rider_paths().into_iter().map(|path| EditorTool {
        name: "Rider".into(),
        path,
        args: "--line {line} \"{file}\"".into(),
    }));
    rows
}

/// Rider lives under versioned folders, so its launcher is found by scanning.
/// Toolbox-managed installs come first, then the standalone installer and PATH.
fn rider_paths() -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if let Some(base) = std::env::var("LOCALAPPDATA").ok().map(std::path::PathBuf::from) {
        let toolbox = base.join("JetBrains").join("Toolbox");
        found.extend(installed_under(&toolbox.join("apps").join("Rider"), "rider64.exe"));
        found.extend(existing_file(base.join("Programs").join("Rider").join("bin").join("rider64.exe")));
        found.extend(existing_file(toolbox.join("scripts").join("rider.cmd")));
    }
    for env in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var(env).ok().map(std::path::PathBuf::from) {
            found.extend(installed_under(&base.join("JetBrains"), "rider64.exe"));
        }
    }
    for launcher in ["rider64.exe", "rider.cmd"] {
        found.extend(existing_file(std::path::PathBuf::from(on_path(launcher))));
    }
    let mut unique: Vec<String> = Vec::new();
    for path in found {
        if !unique.iter().any(|item| same_path(item, &path)) {
            unique.push(path);
        }
    }
    unique
}

fn existing_file(path: std::path::PathBuf) -> Option<String> {
    path.is_file().then(|| path.display().to_string())
}

/// Launchers at `<root>\<folder>\bin\<file>` and, for Toolbox, one folder
/// deeper at `<root>\<channel>\<version>\bin\<file>`. Newest folder first.
fn installed_under(root: &Path, file: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut hits: Vec<(Vec<u32>, String)> = Vec::new();
    for entry in entries.flatten() {
        let folder = entry.path();
        if !folder.is_dir() {
            continue;
        }
        let direct = folder.join("bin").join(file);
        if direct.is_file() {
            hits.push((version_key(&folder.file_name().unwrap_or_default().to_string_lossy()), direct.display().to_string()));
            continue;
        }
        let Ok(versions) = std::fs::read_dir(&folder) else {
            continue;
        };
        for version in versions.flatten() {
            let nested = version.path().join("bin").join(file);
            if version.path().is_dir() && nested.is_file() {
                hits.push((version_key(&version.file_name().to_string_lossy()), nested.display().to_string()));
            }
        }
    }
    hits.sort_by(|left, right| right.0.cmp(&left.0));
    hits.into_iter().map(|(_, path)| path).collect()
}

/// `2024.3` outranks `2023.2`; a channel folder such as `ch-0` keeps its number.
fn version_key(name: &str) -> Vec<u32> {
    name.split(|value: char| !value.is_ascii_digit())
        .filter_map(|part| part.parse::<u32>().ok())
        .collect()
}

fn on_path(file: &str) -> String {
    let Some(paths) = std::env::var_os("PATH") else {
        return String::new();
    };
    std::env::split_paths(&paths)
        .map(|folder| folder.join(file))
        .find(|candidate| candidate.is_file())
        .map(|candidate| candidate.display().to_string())
        .unwrap_or_default()
}

pub fn normalize_extension(value: &str) -> String {
    let text = value.trim();
    if text == "*" {
        return "*".into();
    }
    let text = text.strip_prefix("*.").unwrap_or(text);
    text.trim_start_matches('.').to_ascii_lowercase()
}

fn tool_is_generic(tool: &crate::settings::ToolRecord) -> bool {
    tool.fallback || tool.extensions.is_empty() || tool.extensions.iter().all(|item| normalize_extension(item) == "*")
}

fn tool_matches(tool: &crate::settings::ToolRecord, file: &str) -> bool {
    let leaf = Path::new(file).file_name().and_then(|name| name.to_str()).unwrap_or(file).to_ascii_lowercase();
    tool.extensions.iter().any(|item| {
        let value = normalize_extension(item);
        value == "*" || (!value.is_empty() && (leaf == value || leaf.ends_with(&format!(".{value}"))))
    })
}

/// The first tool for this file: an exact extension match wins, then the
/// fallback tool, then an all-files tool, then the top of the list.
pub fn pick_tool<'a>(tools: &'a [crate::settings::ToolRecord], file: &str) -> Option<&'a crate::settings::ToolRecord> {
    tools
        .iter()
        .find(|tool| tool_matches(tool, file))
        .or_else(|| tools.iter().find(|tool| tool.fallback))
        .or_else(|| tools.iter().find(|tool| tool_is_generic(tool)))
        .or_else(|| tools.first())
}

fn fork_settings_path() -> Option<std::path::PathBuf> {
    let base = std::env::var("LOCALAPPDATA").ok()?;
    Some(Path::new(&base).join("Fork").join("settings.json"))
}

fn tools_from_fork_json(text: &str, exists: impl Fn(&str) -> bool) -> ExternalTools {
    let Ok(json) = serde_json::from_str::<Value>(text) else {
        return ExternalTools { merge: Vec::new(), diff: Vec::new() };
    };
    ExternalTools {
        merge: collect(&json, Kind::Merge, "ExternalMergeTools", "MergeTool", &exists),
        diff: collect(&json, Kind::Diff, "ExternalDiffTools", "ExternalDiffTool", &exists),
    }
}

fn collect(json: &Value, kind: Kind, list_key: &str, active_key: &str, exists: &impl Fn(&str) -> bool) -> Vec<ExternalTool> {
    let mut raw = Vec::new();
    if let Some(items) = json.get(list_key).and_then(Value::as_array) {
        for item in items {
            push_tool(&mut raw, item, false, exists);
        }
    }
    if let Some(active) = json.get(active_key).filter(|value| !value.is_null()) {
        let path = text_of(active, &["Path", "ApplicationPath"]);
        push_tool(&mut raw, active, true, exists);
        if exists(path) {
            mark_primary(&mut raw, path);
        }
    }
    raw.iter().filter_map(|item| finish(kind, item)).collect()
}

fn push_tool(list: &mut Vec<RawTool>, value: &Value, primary: bool, exists: &impl Fn(&str) -> bool) {
    let path = text_of(value, &["Path", "ApplicationPath"]).trim().to_string();
    if path.is_empty() || !exists(&path) {
        return;
    }
    let kind_type = text_of(value, &["Type"]).trim().to_string();
    let name = text_of(value, &["Name"]).trim().to_string();
    let arguments = text_of(value, &["Arguments"]).to_string();
    let primary = primary || value.get("IsPrimary").and_then(Value::as_bool).unwrap_or(false);
    if let Some(existing) = list.iter_mut().find(|item| same_path(&item.path, &path)) {
        if existing.arguments.trim().is_empty() && !arguments.trim().is_empty() {
            existing.arguments = arguments;
        }
        if existing.name.is_empty() && !name.is_empty() {
            existing.name = name;
        }
        if existing.kind_type != "Custom" && kind_type == "Custom" {
            existing.kind_type = kind_type;
        }
        if primary {
            existing.primary = true;
        }
        return;
    }
    list.push(RawTool { kind_type, name, path, arguments, primary });
}

fn mark_primary(list: &mut [RawTool], path: &str) {
    if !list.iter().any(|item| same_path(&item.path, path)) {
        return;
    }
    for item in list.iter_mut() {
        item.primary = same_path(&item.path, path);
    }
}

fn finish(kind: Kind, raw: &RawTool) -> Option<ExternalTool> {
    let args = if !raw.arguments.trim().is_empty() {
        translate(kind, &raw.arguments)
    } else if let Some(builtin) = builtin_args(kind, &raw.kind_type, &raw.path) {
        builtin
    } else if raw.kind_type.is_empty() || raw.kind_type == "Custom" {
        String::new()
    } else {
        return None;
    };
    Some(ExternalTool {
        name: tool_name(raw),
        path: raw.path.clone(),
        args,
        primary: raw.primary,
    })
}

fn tool_name(raw: &RawTool) -> String {
    if builtin_matches(&raw.kind_type, &raw.path) {
        if let Some(label) = type_label(&raw.kind_type) {
            return label.to_string();
        }
    }
    if !raw.name.trim().is_empty() {
        return raw.name.trim().to_string();
    }
    Path::new(&raw.path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Tool")
        .to_string()
}

fn text_of<'a>(value: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter().find_map(|key| value.get(*key).and_then(Value::as_str)).unwrap_or("")
}

fn same_path(left: &str, right: &str) -> bool {
    let norm = |value: &str| value.trim().trim_end_matches(['\\', '/']).replace('/', "\\").to_ascii_lowercase();
    !left.trim().is_empty() && norm(left) == norm(right)
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn type_label(kind_type: &str) -> Option<&'static str> {
    match kind_type {
        "BeyondCompare" | "BeyondCompare3" | "BeyondCompare4" | "BeyondCompare5" => Some("Beyond Compare"),
        "AraxisMerge" | "Araxis" => Some("Araxis Merge"),
        "KDiff3" => Some("KDiff3"),
        "Meld" => Some("Meld"),
        "P4Merge" => Some("P4Merge"),
        "WinMerge" => Some("WinMerge"),
        _ => None,
    }
}

fn builtin_matches(kind_type: &str, path: &str) -> bool {
    let file = file_name(path);
    let folder = path.replace('/', "\\").to_ascii_lowercase();
    match kind_type {
        "BeyondCompare" | "BeyondCompare3" | "BeyondCompare4" | "BeyondCompare5" => file == "bcomp.exe" || file == "bcompare.exe",
        "AraxisMerge" | "Araxis" => folder.contains("araxis") && (file == "merge.exe" || file == "compare.exe"),
        "KDiff3" => file == "kdiff3.exe",
        "Meld" => file == "meld.exe",
        "P4Merge" => file == "p4merge.exe",
        "WinMerge" => file == "winmergeu.exe" || file == "winmerge.exe",
        _ => false,
    }
}

fn builtin_args(kind: Kind, kind_type: &str, path: &str) -> Option<String> {
    if !builtin_matches(kind_type, path) {
        return None;
    }
    let args = match kind_type {
        "BeyondCompare" | "BeyondCompare3" | "BeyondCompare4" | "BeyondCompare5" => match kind {
            Kind::Merge => "{ours} {theirs} {base} {working}",
            Kind::Diff => "{left} {right}",
        },
        "AraxisMerge" | "Araxis" => match kind {
            Kind::Merge => "-wait -merge -3 -a1 {ours} {base} {theirs} {working}",
            Kind::Diff => "{left} {right}",
        },
        "KDiff3" => match kind {
            Kind::Merge => "{base} {ours} {theirs} -o {working}",
            Kind::Diff => "{left} {right}",
        },
        "Meld" => match kind {
            Kind::Merge => "{ours} {base} {theirs} -o {working}",
            Kind::Diff => "{left} {right}",
        },
        "P4Merge" => match kind {
            Kind::Merge => "{base} {ours} {theirs} {working}",
            Kind::Diff => "{left} {right}",
        },
        "WinMerge" => match kind {
            Kind::Merge => "-e -ub {ours} {theirs} {working}",
            Kind::Diff => "{left} {right}",
        },
        _ => return None,
    };
    Some(args.to_string())
}

/// Fork uses `$LOCAL` for the old side of a diff and for ours in a merge.
/// Compare arguments are `"$REMOTE" "$LOCAL"`, so the new side stays on the right.
fn translate(kind: Kind, raw: &str) -> String {
    let pairs: &[(&str, &str)] = match kind {
        Kind::Merge => &[("$MERGED", "{working}"), ("$LOCAL", "{ours}"), ("$BASE", "{base}"), ("$REMOTE", "{theirs}")],
        Kind::Diff => &[("$MERGED", "{file}"), ("$LOCAL", "{left}"), ("$BASE", "{base}"), ("$REMOTE", "{right}")],
    };
    let mut text = raw.to_string();
    for (from, to) in pairs {
        text = text.replace(from, to);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{pick_tool, tools_from_fork_json};

    #[test]
    fn conflict_launch_keeps_the_prompt_out_of_the_shell() {
        use super::{conflict_cli_flags, process_args_from_plan, terminal_launch_plan, CONFLICT_AGENT_RULES};

        let prompt = "hostile prompt % & | < > ^ \" must not reach cmd";
        let brief = std::path::Path::new(r"D:\My Git\awegit\conflict-agent.md");
        let claude = terminal_launch_plan("claude", Some(brief));
        assert_eq!(
            claude.shell,
            r#"pushd "%AWEGIT_TERMINAL_PROJECT%" && "%AWEGIT_TERMINAL_CLI%" --permission-mode acceptEdits "%AWEGIT_CONFLICT_ASK%""#
        );
        assert!(claude.shell.contains("AWEGIT_CONFLICT_ASK"));
        assert!(!claude.shell.contains(prompt));
        assert!(!claude.shell.contains("hostile"));
        assert!(!claude.raw_arg.contains(prompt));
        assert!(!claude.raw_arg.contains("AWEGIT_CONFLICT"));
        assert_eq!(claude.raw_arg, r#"start "" "%AWEGIT_TERMINAL_SHELL%" /D /E:ON /V:OFF /S /K "%AWEGIT_TERMINAL_COMMAND%""#);
        assert_eq!(claude.flags, "--permission-mode acceptEdits");
        assert!(claude.ask.contains(brief.to_str().unwrap()));
        assert!(!claude.shell.contains(brief.to_str().unwrap()));
        assert!(!claude.ask.contains("hostile"));

        let plain = terminal_launch_plan("claude", None);
        assert_eq!(plain.shell, r#"pushd "%AWEGIT_TERMINAL_PROJECT%" && "%AWEGIT_TERMINAL_CLI%""#);
        assert!(!plain.shell.contains("AWEGIT_CONFLICT"));
        assert!(plain.flags.is_empty());
        assert!(plain.ask.is_empty());

        assert_eq!(conflict_cli_flags("claude"), "--permission-mode acceptEdits");
        assert_eq!(conflict_cli_flags("grok"), "");
        assert_eq!(conflict_cli_flags("codex"), "");
        assert_eq!(conflict_cli_flags("cursor-agent"), "");
        assert_eq!(conflict_cli_flags("gemini"), "");
        assert_eq!(terminal_launch_plan("grok", Some(brief)).flags, "");
        assert!(!terminal_launch_plan("grok", Some(brief)).shell.contains(prompt));

        assert!(claude.ask.ends_with(CONFLICT_AGENT_RULES));
        assert!(CONFLICT_AGENT_RULES.is_ascii());
        for ch in ['%', '&', '|', '<', '>', '^', '"'] {
            assert!(!CONFLICT_AGENT_RULES.contains(ch), "{ch} in conflict instruction");
        }

        let claude_args = process_args_from_plan(&claude);
        assert_eq!(
            claude_args,
            vec!["--permission-mode".to_string(), "acceptEdits".to_string(), claude.ask.clone()]
        );
        assert!(claude_args.iter().all(|arg| !arg.contains("hostile") && !arg.contains(prompt)));
        assert_eq!(process_args_from_plan(&terminal_launch_plan("grok", Some(brief))), vec![claude.ask]);
        #[cfg(windows)]
        {
            let ask = terminal_launch_plan("grok", Some(std::path::Path::new(r"D:\a%b!\brief.md"))).ask;
            assert!(ask.contains("AWEGIT_CONFLICT_BRIEF") && ask.ends_with(CONFLICT_AGENT_RULES));
            assert!(!ask.contains(['%', '!']));
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_conflict_launch_passes_a_single_codex_prompt() {
        use std::{fs, os::windows::process::CommandExt};

        let repo = super::unique_ai_merge_path("conflict command test", "dir").unwrap();
        fs::create_dir(&repo).unwrap();
        let shim = repo.join("codex.cmd");
        fs::write(&shim, "@echo off\r\necho %*\r\n").unwrap();

        let brief = std::path::Path::new(r"D:\Fixture Repo\.git\awegit-conflict-agent.md");
        let plan = super::terminal_launch_plan("codex", Some(brief));
        let shell = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\cmd.exe");
        // Run the inner command without keeping a console open after the shim exits.
        let output = std::process::Command::new(shell)
            .args(["/D", "/E:ON", "/V:OFF", "/S", "/C"])
            .raw_arg(format!(r#""{}""#, plan.shell))
            .env("AWEGIT_TERMINAL_PROJECT", &repo)
            .env("AWEGIT_TERMINAL_CLI", &shim)
            .env("AWEGIT_CONFLICT_ASK", &plan.ask)
            .env_remove("AWEGIT_CONFLICT_FLAGS")
            .output().unwrap();
        fs::remove_file(shim).unwrap();
        fs::remove_dir(repo).unwrap();

        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), format!(r#""{}""#, plan.ask));
    }

    #[test]
    fn terminal_cli_detection_accepts_commands_paths_and_skips_missing_files() {
        use super::{detected_terminal_clis, TerminalCli};
        use std::fs;

        let directory = std::env::temp_dir().join(format!("awegit-cli detection-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        #[cfg(windows)]
        let launcher = directory.join("my-cli.cmd");
        #[cfg(not(windows))]
        let launcher = directory.join("my-cli");
        fs::write(&launcher, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&launcher, fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(TerminalCli { id: "mine".into(), name: "Mine".into(), disabled: false, path: "my-cli".into(), launch: Default::default() }.resolve(std::slice::from_ref(&directory)), None);
            fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let previous = std::env::var_os("PATH");
        std::env::set_var("PATH", &directory);
        let cli = |id: &str, path: &str| TerminalCli { id: id.into(), name: id.into(), disabled: false, path: path.into(), launch: Default::default() };
        let found = detected_terminal_clis(&[
            cli("mine", "my-cli"),
            cli("missing", "no-such-cli"),
            cli("direct", &launcher.display().to_string()),
            TerminalCli { id: "named".into(), name: "my-cli".into(), disabled: false, path: String::new(), launch: Default::default() },
        ]);
        match previous {
            Some(value) => std::env::set_var("PATH", value),
            None => std::env::remove_var("PATH"),
        }
        assert_eq!(found.get("mine").map(|path| std::path::Path::new(path)), Some(launcher.as_path()));
        assert_eq!(found.get("direct").map(|path| std::path::Path::new(path)), Some(launcher.as_path()));
        assert_eq!(found.get("named").map(|path| std::path::Path::new(path)), Some(launcher.as_path()));
        assert!(!found.contains_key("missing"));
        fs::remove_file(&launcher).unwrap();
        assert!(!detected_terminal_clis(&[cli("mine", "my-cli")]).contains_key("mine"));
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn old_detected_cli_names_upgrade_to_the_preset_list() {
        use super::{default_terminal_clis, terminal_clis_from_json};
        assert_eq!(terminal_clis_from_json(serde_json::json!(["codex", "claude"])), default_terminal_clis());
        assert_eq!(terminal_clis_from_json(serde_json::json!(null)), default_terminal_clis());
        let custom = terminal_clis_from_json(serde_json::json!([
            { "id": "mine", "name": "Mine", "path": "C:/tools/mine.exe" },
        ]));
        assert_eq!(custom, vec![super::TerminalCli { id: "mine".into(), name: "Mine".into(), disabled: false, path: "C:/tools/mine.exe".into(), launch: Default::default() }]);
    }

    #[test]
    fn prompt_file_flag_is_message_file_for_aider() {
        use super::prompt_file_flag;
        assert_eq!(prompt_file_flag("aider"), Some("--message-file"));
        assert_eq!(prompt_file_flag("grok"), None);
        assert_eq!(prompt_file_flag("claude"), None);
        assert_eq!(prompt_file_flag("codex"), None);
        assert_eq!(prompt_file_flag("cursor-agent"), None);
        assert_eq!(prompt_file_flag("gemini"), None);
        assert_eq!(prompt_file_flag("not-a-real-cli"), None);
    }

    #[test]
    fn agent_prompt_file_preserves_complete_utf8_bytes() {
        let prompt = "\u{5408}\u{5e76} fixbug\r\n\nSecond line.\n".repeat(8_000);
        assert!(!super::fits_prompt_argument(&prompt, &Default::default()));
        let file = super::write_prompt_file(&prompt).unwrap();
        let other = super::write_prompt_file(&prompt).unwrap();
        assert_ne!(file, other);
        assert_eq!(std::fs::read(&file).unwrap(), prompt.as_bytes());
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(other).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn positional_prompt_shell_keeps_all_lines_and_trailing_newlines() {
        let prompt = "\u{5408}\u{5e76} fixbug\r\n\nKeep \"quoted\" 'text' & %TEMP%\n\n";
        let file = super::write_prompt_file(prompt).unwrap();
        let command = super::terminal_prompt_shell("exec /usr/bin/printf '%s'".into(), &file);
        let output = std::process::Command::new("sh").args(["-c", &command]).output().unwrap();
        std::fs::remove_file(file).unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, prompt.as_bytes());
    }

    #[test]
    fn claude_desktop_prefills_short_prompts_or_links_to_the_complete_file() {
        let path = std::path::Path::new("a prompt.md");
        let short = "\u{5408}\u{5e76} fixbug\n\n\"last\" & keep\n";
        let url = "claude://code/new?folder=D%3A%5Cwork";
        assert_eq!(super::desktop_prompt_url(url, short, path, 1_800).unwrap(),
            format!("{url}&q=%E5%90%88%E5%B9%B6%20fixbug%0A%0A%22last%22%20%26%20keep%0A"));
        let long = super::desktop_prompt_url(url, &short.repeat(8_000), path, 1_800).unwrap();
        assert!(long.contains("a%20prompt.md"));
        assert!(long.len() <= 1_800);
        assert!(super::desktop_prompt_url("cursor://file/work", short, path, 1_800).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn windows_codex_desktop_opens_a_draft_in_the_selected_checkout() {
        use super::{agent_executable_command, agent_desktop_url, desktop_prompt_url, AgentLaunch, CODEX_DESKTOP_URL};
        use std::path::Path;

        let repo = Path::new(r"D:\My Git\工作树 & fix");
        let file = Path::new(r"D:\My Git\合并任务.md");
        let prompt = "Merge 合并\nKeep \"A\" & B.";
        let url = agent_desktop_url(CODEX_DESKTOP_URL, repo).unwrap();
        assert_eq!(url, "codex://threads/new?path=D%3A%5CMy%20Git%5C%E5%B7%A5%E4%BD%9C%E6%A0%91%20%26%20fix");
        let draft = format!("{url}&prompt=Merge%20%E5%90%88%E5%B9%B6%0AKeep%20%22A%22%20%26%20B.");
        assert_eq!(desktop_prompt_url(&url, prompt, file, 1_800), Some(draft.clone()));
        for name in ["Codex.exe", "ChatGPT.exe"] {
            let exe = Path::new(name);
            let launch = AgentLaunch::default();
            let (command, prefilled) = agent_executable_command(exe, repo, Some((prompt, file)), &launch).unwrap();
            assert!(prefilled);
            assert_eq!(command.get_current_dir(), Some(repo));
            assert_eq!(command.get_args().collect::<Vec<_>>(), [std::ffi::OsStr::new(&draft)]);

            let long = prompt.repeat(1_000);
            let (command, prefilled) = agent_executable_command(exe, repo, Some((&long, file)), &launch).unwrap();
            assert!(prefilled);
            let arg = command.get_args().next().unwrap().to_str().unwrap();
            assert_eq!(arg, format!("{url}&prompt={}", super::encode_bytes(&super::prompt_file_instruction(file), b"")));
            assert_eq!(command.get_args().count(), 1);
        }
        assert!(!super::is_codex_desktop_executable(Path::new(r"D:\Codex\resources\codex.exe")));
    }

    #[cfg(windows)]
    #[test]
    fn windows_npm_agent_launch_uses_the_cli_entry_point() {
        use std::fs;

        let directory = super::unique_ai_merge_path("npm-shim-test", "dir").unwrap();
        let claude = directory.join(r"node_modules\@anthropic-ai\claude-code\bin\claude.exe");
        let codex = directory.join(r"node_modules\@openai\codex\bin\codex.js");
        let node = directory.join("node.exe");
        for entry in [&claude, &codex, &node] {
            fs::create_dir_all(entry.parent().unwrap()).unwrap();
            fs::write(entry, []).unwrap();
        }

        let header = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n";
        let claude_shim = directory.join("claude.cmd");
        let claude_body = r#""%dp0%\node_modules\@anthropic-ai\claude-code\bin\claude.exe"   %*"#;
        fs::write(&claude_shim, format!("{header}{claude_body}\r\n")).unwrap();
        let launch = super::windows_npm_prompt_command(&claude_shim).unwrap();
        assert_eq!(launch.get_program(), claude.as_os_str());
        assert_eq!(launch.get_args().len(), 0);
        fs::write(&claude_shim, format!("{header}rem custom wrapper\r\n{claude_body}\r\n")).unwrap();
        assert!(super::windows_npm_prompt_command(&claude_shim).is_none());

        let codex_shim = directory.join("codex.cmd");
        let codex_body = r#"
IF EXIST "%dp0%\node.exe" (
  SET "_prog=%dp0%\node.exe"
) ELSE (
  SET "_prog=node"
  SET PATHEXT=%PATHEXT:;.JS;=;%
)

endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\@openai\codex\bin\codex.js" %*
"#;
        fs::write(&codex_shim, format!("{header}{codex_body}")).unwrap();
        let launch = super::windows_npm_prompt_command(&codex_shim).unwrap();
        assert_eq!(launch.get_program(), node.as_os_str());
        assert_eq!(launch.get_args().collect::<Vec<_>>(), [codex.as_os_str()]);

        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_agent_launch_preserves_multiline_prompts() {
        use super::{AgentDesktop, AgentLaunch, TerminalCli};
        use std::{fs, path::PathBuf, time::{Duration, Instant}};

        let repo = super::unique_ai_merge_path("launch-test", "dir").unwrap();
        fs::create_dir(&repo).unwrap();
        let script = repo.join("capture arguments.ps1");
        let marker = repo.join("capture.json");
        fs::write(&script, r#"
$ErrorActionPreference = 'Stop'
$output = @{
    argv = [Environment]::GetCommandLineArgs()
    file = $env:AWEGIT_PROMPT_FILE
    cwd = (Get-Location).Path
}
[IO.File]::WriteAllText('capture.tmp', (ConvertTo-Json $output -Compress))
Move-Item -LiteralPath 'capture.tmp' -Destination 'capture.json'
"#).unwrap();
        let capture = || -> serde_json::Value {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                if let Ok(data) = fs::read(&marker) {
                    fs::remove_file(&marker).unwrap();
                    let result: serde_json::Value = serde_json::from_slice(&data).unwrap();
                    assert_eq!(result["cwd"], repo.to_string_lossy().as_ref());
                    return result;
                }
                assert!(Instant::now() < deadline, "agent did not record its arguments");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let powershell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let launch = AgentLaunch {
            args: format!("-NoProfile\n-NonInteractive\n-ExecutionPolicy\nBypass\n-File\n{}", script.display()),
            env: String::new(),
        };
        let native = TerminalCli {
            id: "fixture".into(), name: "Fixture".into(), disabled: false,
            path: powershell.display().to_string(), launch: launch.clone(),
        };
        let short = "合并 fixbug\r\n\n保留字符串 \"value\" & %FIXTURE% ! \\ 最后一行\n";
        super::open_terminal_cli(&native, &repo, Some(short)).unwrap();
        let result = capture();
        assert_eq!(result["argv"].as_array().unwrap().last().unwrap(), short);

        let long = short.repeat(12_000);
        super::open_terminal_cli(&native, &repo, Some(&long)).unwrap();
        let result = capture();
        let file = result["file"].as_str().unwrap();
        assert!(result["argv"].as_array().unwrap().last().unwrap().as_str().unwrap().contains(file));
        assert_eq!(fs::read(file).unwrap(), long.as_bytes());
        fs::remove_file(file).unwrap();

        let aider = TerminalCli { id: "aider".into(), ..native.clone() };
        super::open_terminal_cli(&aider, &repo, Some(&long)).unwrap();
        let result = capture();
        let file = result["file"].as_str().unwrap();
        let args = result["argv"].as_array().unwrap();
        assert_eq!(&args[args.len() - 2..], ["--message-file", file]);
        assert_eq!(fs::read(file).unwrap(), long.as_bytes());
        super::launch_terminal_cli(&aider, &repo, Some(std::path::Path::new(file))).unwrap();
        let result = capture();
        let args = result["argv"].as_array().unwrap();
        assert_eq!(&args[args.len() - 5..], ["--yes", "--no-auto-commits", "--no-dirty-commits", "--message-file", file]);
        fs::remove_file(file).unwrap();

        let shim = repo.join("fixture batch.cmd");
        fs::write(&shim, format!("@echo off\r\n\"{}\" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{}\" %*\r\n", powershell.display(), script.display())).unwrap();
        let batch = TerminalCli { path: shim.display().to_string(), launch: AgentLaunch::default(), ..native };
        super::open_terminal_cli(&batch, &repo, Some("你好")).unwrap();
        let result = capture();
        assert_eq!(result["argv"].as_array().unwrap().last().unwrap(), "你好");
        super::open_terminal_cli(&batch, &repo, Some(short)).unwrap();
        let result = capture();
        let file = result["file"].as_str().unwrap();
        let instruction = result["argv"].as_array().unwrap().last().unwrap().as_str().unwrap();
        assert_eq!(instruction, super::batch_prompt_file_instruction(std::path::Path::new(file)));
        assert_eq!(fs::read(file).unwrap(), short.as_bytes());
        fs::remove_file(file).unwrap();

        let desktop = AgentDesktop {
            id: "fixture".into(), name: "Fixture".into(), disabled: false, url: String::new(),
            path: powershell.display().to_string(), launch: launch.clone(),
        };
        let opened = super::open_agent_desktop(&desktop, &repo, &desktop.path, Some(&long)).unwrap();
        assert!(!opened.prefilled);
        let result = capture();
        let file = result["file"].as_str().unwrap();
        assert_eq!(result["argv"].as_array().unwrap().last().unwrap(), file);
        assert_eq!(opened.prompt_file.as_deref(), Some(file));
        assert_eq!(fs::read(file).unwrap(), long.as_bytes());
        fs::remove_file(file).unwrap();

        let custom = AgentDesktop {
            launch: AgentLaunch { args: format!("{}\n--input={{prompt}}\n{{path}}", launch.args), ..launch },
            ..desktop
        };
        assert!(super::open_agent_desktop(&custom, &repo, &custom.path, Some(short)).unwrap().prefilled);
        let result = capture();
        assert_eq!(result["argv"].as_array().unwrap().iter().rev().nth(1).unwrap(), &format!("--input={short}"));
        fs::remove_file(result["file"].as_str().unwrap()).unwrap();

        let opened = super::open_agent_desktop(&custom, &repo, &custom.path, Some(&long)).unwrap();
        let result = capture();
        let file = opened.prompt_file.as_deref().unwrap();
        assert_eq!(result["file"], file);
        assert_eq!(result["argv"].as_array().unwrap().iter().rev().nth(1).unwrap(), &format!("--input={}", super::prompt_file_instruction(std::path::Path::new(file))));
        assert_eq!(fs::read(file).unwrap(), long.as_bytes());
        fs::remove_file(file).unwrap();
        fs::remove_file(shim).unwrap();
        fs::remove_file(script).unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            match fs::remove_dir(&repo) {
                Ok(()) => break,
                Err(error) if error.raw_os_error() == Some(32) && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!("could not remove the process fixture: {error}"),
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_grok_cmd_preserves_positional_prompts() {
        use super::{terminal_launch_plan, windows_grok_prompt_command, windows_grok_terminal_command, AgentLaunch};
        use std::{fs, os::windows::process::CommandExt, path::Path, process::{Command, Stdio}, time::{Duration, Instant}};

        let directory = super::unique_ai_merge_path("grok-cmd-test", "dir").unwrap();
        let repo = directory.join("project 合并 %TEMP% & !");
        fs::create_dir_all(&repo).unwrap();
        let script = directory.join("capture grok.ps1");
        fs::write(&script, r#"
$output = @{
    argv = [Environment]::GetCommandLineArgs()
    file = $env:AWEGIT_PROMPT_FILE
    brief = $env:AWEGIT_CONFLICT_BRIEF
    cwd = (Get-Location).Path
    endpoint = $env:FIXTURE_GROK_ENDPOINT
}
[IO.File]::WriteAllText('capture.tmp', (ConvertTo-Json $output -Compress))
Move-Item -LiteralPath 'capture.tmp' -Destination 'capture.json'
"#).unwrap();
        let shell = super::windows_cmd().unwrap();
        let powershell = shell.parent().unwrap().join(r"WindowsPowerShell\v1.0\powershell.exe");
        let shim = directory.join("grok wrapper & !.cmd");
        fs::write(&shim, r#"@echo off
"%AWEGIT_TEST_POWERSHELL%" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "%AWEGIT_TEST_SCRIPT%" %*
"#).unwrap();

        let capture = |mut command: Command| -> serde_json::Value {
            assert_eq!(command.get_program(), shell.as_os_str());
            let mut child = command.creation_flags(0x0800_0000)
                .env("AWEGIT_TEST_POWERSHELL", &powershell)
                .env("AWEGIT_TEST_SCRIPT", &script)
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn().unwrap();
            let marker = repo.join("capture.json");
            let deadline = Instant::now() + Duration::from_secs(8);
            let data = loop {
                if let Ok(data) = fs::read(&marker) { break Some(data); }
                if Instant::now() >= deadline || child.try_wait().unwrap().is_some() { break None; }
                std::thread::sleep(Duration::from_millis(20));
            };
            let _ = child.kill();
            child.wait().unwrap();
            let result: serde_json::Value = serde_json::from_slice(&data.expect("Grok fixture did not receive arguments")).unwrap();
            fs::remove_file(marker).unwrap();
            assert_eq!(result["cwd"], repo.to_string_lossy().as_ref());
            assert_eq!(result["endpoint"], "https://test.invalid/v1");
            result
        };

        let profile_arg = r#"配置 "value" =1,2;3 & %TEMP% ! ^ (x) < > | \"#;
        let launcher_args = format!("-NoProfile\n-NonInteractive\n-ExecutionPolicy\nBypass\n-File\n{}", script.display());
        let environment = "FIXTURE_GROK_ENDPOINT=https://test.invalid/v1";
        for (tool, args) in [(&powershell, format!("{launcher_args}\n{profile_arg}")), (&shim, profile_arg.into())] {
            let launch = AgentLaunch { args, env: environment.into() };
            let result = capture(windows_grok_prompt_command(tool, &repo, &launch, "你好").unwrap());
            let argv = result["argv"].as_array().unwrap();
            assert_eq!(&argv[argv.len() - 2..], [profile_arg, "你好"]);
            assert!(result["file"].is_null());

            let prompt = "合并 fixbug\r\n\n保留完整任务\n".repeat(4_000);
            let result = capture(windows_grok_prompt_command(tool, &repo, &launch, &prompt).unwrap());
            let file = Path::new(result["file"].as_str().unwrap());
            let argv = result["argv"].as_array().unwrap();
            let instruction = super::prompt_file_instruction(file);
            assert_eq!(&argv[argv.len() - 2..], [profile_arg, instruction.as_str()]);
            assert_eq!(fs::read(file).unwrap(), prompt.as_bytes());
            fs::remove_file(file).unwrap();

            let brief = repo.join("reviewed conflict.md");
            fs::write(&brief, prompt.as_bytes()).unwrap();
            let plan = terminal_launch_plan("grok", Some(&brief));
            let result = capture(windows_grok_terminal_command(tool, &repo, &launch, Some(&plan.ask), Some(("AWEGIT_CONFLICT_BRIEF", &brief))).unwrap());
            let argv = result["argv"].as_array().unwrap();
            assert_eq!(&argv[argv.len() - 2..], [profile_arg, plan.ask.as_str()]);
            assert_eq!(result["brief"], brief.to_string_lossy().as_ref());
            assert_eq!(fs::read(brief).unwrap(), prompt.as_bytes());
        }
        // The PowerShell grandchild outlives the killed cmd shim and keeps the
        // folder as its working directory until it exits; retry briefly so cleanup
        // does not race that teardown.
        let deadline = Instant::now() + Duration::from_secs(2);
        while fs::remove_dir_all(&directory).is_err() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn agent_desktop_urls_encode_query_paths_and_keep_file_slashes() {
        use super::agent_desktop_url;
        let folder = std::path::Path::new(r"D:\My Git\Gitnuro");
        assert_eq!(
            agent_desktop_url("claude://code/new?folder={path}", folder).unwrap(),
            "claude://code/new?folder=D%3A%5CMy%20Git%5CGitnuro"
        );
        assert_eq!(
            agent_desktop_url("codex://threads/new?path={path}", folder).unwrap(),
            "codex://threads/new?path=D%3A%5CMy%20Git%5CGitnuro"
        );
        assert_eq!(
            agent_desktop_url("cursor://file/{path}", folder).unwrap(),
            "cursor://file/D:/My%20Git/Gitnuro"
        );
        assert_eq!(agent_desktop_url("claude://code/new", folder), Err("agent-desktop-url".into()));
    }

    #[test]
    fn agent_desktop_detection_keeps_a_real_handler_and_drops_an_empty_protocol() {
        use super::{classify_agent_desktop, probe_files, probe_for, AgentDesktop, AgentEvidence};
        let app = |id: &str, url: &str| AgentDesktop {
            id: id.into(), name: id.into(), disabled: false, url: url.into(), path: String::new(), launch: Default::default(),
        };
        let mut evidence = AgentEvidence::default();
        evidence.schemes.insert("claude".into(), String::new());
        evidence.appx.insert("Claude".into(), r"C:\Program Files\WindowsApps\Claude\app\claude.exe".into());
        assert_eq!(
            classify_agent_desktop(&app("claude-desktop", "claude://code/new?folder={path}"), &evidence).as_deref(),
            Some(r"url:C:\Program Files\WindowsApps\Claude\app\claude.exe")
        );
        assert_eq!(classify_agent_desktop(&app("claude-desktop", "personal-claude://new?folder={path}"), &evidence), None);
        evidence.schemes.insert("codex".into(), String::new());
        assert_eq!(classify_agent_desktop(&app("codex-desktop", "codex://threads/new?path={path}"), &evidence), None);
        evidence.schemes.insert("cursor".into(), r"D:\MyExe\cursor\Cursor.exe".into());
        assert_eq!(
            classify_agent_desktop(&app("cursor", "cursor://file/{path}"), &evidence).as_deref(),
            Some(if cfg!(windows) { r"D:\MyExe\cursor\Cursor.exe" } else { r"url:D:\MyExe\cursor\Cursor.exe" })
        );
        let custom = app("mine", "myscheme://open?path={path}");
        assert_eq!(classify_agent_desktop(&custom, &evidence), None);
        evidence.schemes.insert("myscheme".into(), r"C:\Apps\Mine.exe".into());
        assert_eq!(classify_agent_desktop(&custom, &evidence).as_deref(), Some(r"url:C:\Apps\Mine.exe"));

        let file = probe_files(probe_for("workbuddy").unwrap()).into_iter().next().unwrap();
        let mut files = AgentEvidence::default();
        files.files.insert(file.clone());
        assert_eq!(classify_agent_desktop(&app("workbuddy", "workbuddy://file/{path}"), &files).as_deref(), Some(file.as_str()));
        files.schemes.insert("workbuddy".into(), String::new());
        assert_eq!(classify_agent_desktop(&app("workbuddy", "workbuddy://file/{path}"), &files).as_deref(), Some(file.as_str()));
    }

    #[cfg(windows)]
    #[test]
    fn windows_cursor_opens_an_ide_workspace_and_prefills_a_draft() {
        use super::{agent_executable_command, cursor_exe_from_cli_dir, cursor_protocol_executable, AgentDesktop, AgentLaunch};
        use std::{fs, path::Path};

        let install = super::unique_ai_merge_path("cursor-test", "dir").unwrap();
        let bin = install.join(r"resources\app\bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("cursor.cmd"), []).unwrap();
        let exe = install.join("Cursor.exe");
        fs::write(&exe, []).unwrap();
        assert_eq!(cursor_exe_from_cli_dir(&bin).as_ref(), Some(&exe));
        let app = AgentDesktop {
            id: "cursor".into(), name: "Cursor".into(), disabled: false, url: "cursor://file/{path}".into(),
            path: String::new(), launch: AgentLaunch::default(),
        };
        assert_eq!(cursor_protocol_executable(&app, &exe.to_string_lossy()), Some(exe.as_path()));

        let repo = Path::new(r"D:\My Git\合并工作区");
        let file = Path::new(r"D:\My Git\prompt.md");
        let (command, prefilled) = agent_executable_command(&exe, repo, None, &app.launch).unwrap();
        assert_eq!(command.get_args().map(|arg| arg.to_str().unwrap()).collect::<Vec<_>>(),
            ["--classic", "--new-window", repo.to_str().unwrap()]);
        assert!(!prefilled);

        let short = "你好\r\nKeep C++ &option=100% and %20";
        let long = short.repeat(5_000);
        let folder_args = AgentLaunch { args: "--new-window\n{path}".into(), ..AgentLaunch::default() };
        for (text, expected, launch) in [
            (short, short.to_string(), &app.launch),
            (long.as_str(), super::prompt_file_instruction(file), &folder_args),
        ] {
            let (command, prefilled) = agent_executable_command(&exe, repo, Some((text, file)), launch).unwrap();
            assert!(prefilled);
            assert_eq!(command.get_program(), exe.as_os_str());
            assert_eq!(command.get_current_dir(), Some(repo));
            let args = command.get_args().map(|arg| arg.to_str().unwrap()).collect::<Vec<_>>();
            assert_eq!(&args[..3], ["--classic", "--open-url", "--"]);
            assert_eq!(args.len(), 5);

            let project = tauri::Url::parse(args[3]).unwrap();
            assert_eq!(project.host_str(), Some("file"));
            assert_eq!(project.query(), Some("windowId=_blank"));
            let workspace = tauri::Url::parse(&format!("file://{}", project.path())).unwrap().to_file_path().unwrap();
            let contents = fs::read_to_string(&workspace).unwrap();
            assert_eq!(serde_json::from_str::<serde_json::Value>(&contents).unwrap(), serde_json::json!({"folders": [{"path": repo}]}));

            let draft = tauri::Url::parse(args[4]).unwrap();
            assert_eq!(draft.host_str(), Some("anysphere.cursor-deeplink"));
            assert_eq!(draft.path(), "/prompt");
            let query = draft.query_pairs().collect::<std::collections::BTreeMap<_, _>>();
            assert_eq!(query["workspace"], workspace.file_stem().unwrap().to_str().unwrap());
            assert_eq!(query["text"], super::encode_bytes(&expected, b""));
            fs::remove_file(workspace).unwrap();
        }

        let launch = AgentLaunch {
            args: "--new-window\n{path}\n--input={prompt}\n{promptFile}".into(),
            env: String::new(),
        };
        let (command, prefilled) = agent_executable_command(&exe, repo, Some(("你好", file)), &launch).unwrap();
        let args = command.get_args().map(|arg| arg.to_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(args, ["--classic", "--new-window", repo.to_str().unwrap(), "--input=你好", file.to_str().unwrap()]);
        assert!(prefilled);
        fs::remove_dir_all(install).unwrap();
    }

    #[test]
    fn desktop_profiles_launch_the_same_program_with_independent_environment_and_arguments() {
        use super::{classify_agent_desktop, detected_agent_desktops, open_agent_desktop, AgentDesktop, AgentEvidence};
        use std::fs;
        use std::time::{Duration, Instant};

        let repo = std::env::temp_dir().join(format!("awegit agent profiles {}", std::process::id()));
        fs::create_dir_all(&repo).unwrap();
        #[cfg(windows)]
        let launcher = repo.join("agent launcher.cmd");
        #[cfg(unix)]
        let launcher = repo.join("agent launcher");
        #[cfg(windows)]
        fs::write(&launcher, "@echo off\r\n(echo %FIXTURE_ENDPOINT%& echo %FIXTURE_KEY%& echo %~2)>\"%~1\"\r\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(&launcher, "#!/bin/sh\nprintf '%s\\n' \"$FIXTURE_ENDPOINT\" \"$FIXTURE_KEY\" \"$2\" > \"$1\"\n").unwrap();
            fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
        }

        let variants = [("first", "key-a"), ("second", "key-b")];
        let profiles: Vec<AgentDesktop> = variants.iter().map(|(name, key)| {
            let reference = format!("AWE_TEST_KEY_{name}_{}", std::process::id());
            std::env::set_var(&reference, key);
            serde_json::from_value(serde_json::json!({
                "id": name,
                "name": name,
                "path": launcher,
                "args": format!("{{path}}/{name}.txt\n{name} profile"),
                "env": format!("FIXTURE_ENDPOINT=https://{name}.example.invalid/v1\nFIXTURE_KEY=${{{reference}}}"),
            })).unwrap()
        }).collect();
        let found = detected_agent_desktops(&profiles).unwrap();
        for profile in &profiles {
            assert_eq!(std::path::Path::new(&found[&profile.id]), launcher);
            open_agent_desktop(profile, &repo, &found[&profile.id], None).unwrap();
            std::env::remove_var(format!("AWE_TEST_KEY_{}_{}", profile.id, std::process::id()));
        }

        for (name, key) in variants {
            let marker = repo.join(format!("{name}.txt"));
            let deadline = Instant::now() + Duration::from_secs(4);
            let lines = loop {
                if let Ok(text) = fs::read_to_string(&marker) {
                    let lines: Vec<_> = text.lines().map(str::to_owned).collect();
                    if lines.len() == 3 { break lines; }
                }
                assert!(Instant::now() < deadline, "agent did not finish writing {}", marker.display());
                std::thread::sleep(Duration::from_millis(20));
            };
            assert_eq!(lines, [format!("https://{name}.example.invalid/v1"), key.into(), format!("{name} profile")]);
            fs::remove_file(marker).unwrap();
        }

        let mut missing = profiles[0].clone();
        missing.path = repo.join("missing.exe").display().to_string();
        missing.url = "codex://threads/new?path={path}".into();
        let mut evidence = AgentEvidence::default();
        evidence.schemes.insert("codex".into(), launcher.display().to_string());
        assert_eq!(classify_agent_desktop(&missing, &evidence), None);
        assert_eq!(open_agent_desktop(&missing, &repo, "url:codex://", None), Err("agent-desktop-missing".into()));
        fs::remove_file(launcher).unwrap();
        fs::remove_dir(repo).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "opens a console and requires a Windows desktop session"]
    fn windows_terminal_cli_runs_batch_shims_in_the_project_directory() {
        use super::{terminal_launch_plan, windows_terminal_at};
        use std::fs;
        use std::time::{Duration, Instant};

        let directory = std::env::temp_dir().join(format!("awegit CLI launch-{}", std::process::id()));
        let repo = directory.join("project with spaces & %TEMP% !");
        let launcher = directory.join("grok %TEMP% & !.cmd");
        let marker = repo.join("cli-marker.txt");
        let released = repo.join("launcher-returned.txt");
        fs::create_dir_all(&repo).unwrap();
        fs::write(&launcher, concat!(
            "@echo off\r\n",
            "powershell.exe -NoProfile -NonInteractive -Command \"",
            "$deadline = [DateTime]::UtcNow.AddSeconds(5); ",
            "while (-not [IO.File]::Exists('launcher-returned.txt') -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 20 }; ",
            "$attached = -not ([Console]::IsInputRedirected -or [Console]::IsOutputRedirected -or [Console]::IsErrorRedirected); ",
            "[IO.File]::WriteAllText('cli-marker.txt', [string]($attached -and [IO.File]::Exists('launcher-returned.txt')))\"\r\n",
            "popd\r\n",
            "exit\r\n",
        )).unwrap();
        windows_terminal_at(&launcher, &repo, None, &terminal_launch_plan("", None), &[]).unwrap();
        fs::write(&released, "").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let contents = loop {
            if let Ok(text) = fs::read_to_string(&marker) {
                if !text.is_empty() {
                    break text;
                }
            }
            assert!(Instant::now() < deadline, "launcher did not write to {}", repo.display());
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(contents, "True");
        let _ = fs::remove_file(released);
        let _ = fs::remove_file(marker);
        let _ = fs::remove_file(launcher);
        let _ = fs::remove_dir(repo);
        let _ = fs::remove_dir(directory);
    }

    const FORK: &str = r#"{
      "ExternalMergeTools": [
        {
          "Type": "Custom",
          "Name": "ExcelMergeFork",
          "Path": "D:\\MyGit\\ForkExcelMergeTool\\ExcelMergeFork.exe",
          "Arguments": "$LOCAL,$BASE,$REMOTE,$MERGED",
          "IsPrimary": true
        }
      ],
      "MergeTool": {
        "Type": "Custom",
        "ApplicationPath": "D:\\MyGit\\ForkExcelMergeTool\\ExcelMergeFork.exe",
        "Arguments": "$LOCAL,$BASE,$REMOTE,$MERGED"
      },
      "ExternalDiffTools": [
        { "Type": "BeyondCompare", "Path": "D:\\MyExe\\ExcelMerge\\ExcelMergeFork.exe" },
        {
          "Type": "Custom",
          "Name": "ExcelMergeFork",
          "Path": "D:\\MyGit\\ForkExcelMergeTool\\ExcelMergeFork.exe",
          "Arguments": "\"$REMOTE\" \"$LOCAL\""
        }
      ],
      "ExternalDiffTool": {
        "Type": "Custom",
        "ApplicationPath": "D:\\MyGit\\ForkExcelMergeTool\\ExcelMergeFork.exe",
        "Arguments": "\"$REMOTE\" \"$LOCAL\""
      }
    }"#;

    #[test]
    fn official_fork_tools_drop_a_mislabeled_compare_entry() {
        let tools = tools_from_fork_json(FORK, |path| path.ends_with("ExcelMergeFork.exe"));
        assert_eq!(tools.merge.len(), 1);
        assert_eq!(tools.merge[0].name, "ExcelMergeFork");
        assert_eq!(tools.merge[0].args, "{ours},{base},{theirs},{working}");
        assert!(tools.merge[0].primary);
        assert!(tools.merge[0].path.contains("ForkExcelMergeTool"));
        assert_eq!(tools.diff.len(), 1);
        assert_eq!(tools.diff[0].name, "ExcelMergeFork");
        assert_eq!(tools.diff[0].args, "\"{right}\" \"{left}\"");
        assert!(tools.diff[0].primary);
        assert!(tools.diff[0].path.contains("ForkExcelMergeTool"));
    }

    #[test]
    fn missing_programs_are_removed() {
        let tools = tools_from_fork_json(FORK, |_| false);
        assert!(tools.merge.is_empty());
        assert!(tools.diff.is_empty());
    }

    #[test]
    fn beyond_compare_stays_only_when_the_executable_matches() {
        let json = r#"{ "ExternalDiffTools": [ { "Type": "BeyondCompare", "Path": "C:\\Program Files\\Beyond Compare 4\\BComp.exe" } ] }"#;
        let tools = tools_from_fork_json(json, |_| true);
        assert_eq!(tools.diff.len(), 1);
        assert_eq!(tools.diff[0].name, "Beyond Compare");
        assert_eq!(tools.diff[0].args, "{left} {right}");
    }

    #[test]
    fn common_detection_skips_missing_programs_and_prefers_one_launcher_per_tool() {
        use super::{installed_common_tools, CommonTool};
        let preset = |name: &str, path: &str| CommonTool {
            name: name.into(), path: path.into(), diff_args: "{left} {right}".into(), merge_args: String::new(),
        };
        let tools = installed_common_tools(vec![
            preset("Beyond Compare", "missing.exe"),
            preset("Beyond Compare", "C:/Beyond Compare 5/BComp.exe"),
            preset("Beyond Compare", "C:/Beyond Compare 4/BCompare.exe"),
            preset("VS Code", "D:/Portable Code/Code.exe"),
            preset("VS Code", "D:/Portable Code/bin/code.cmd"),
            preset("Another alias", "d:\\portable code\\CODE.EXE"),
            preset("WinMerge", ""),
        ], |path| path != "missing.exe");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].path, "C:/Beyond Compare 5/BComp.exe");
        assert_eq!(tools[1].path, "D:/Portable Code/Code.exe");
    }

    #[test]
    fn common_detection_finds_portable_tools_on_path() {
        use super::common_presets_with;
        let root = std::env::temp_dir().join(format!("awegit-tool-detection-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let program = root.join("WinMergeU.exe");
        std::fs::write(&program, "").unwrap();
        let previous = std::env::var_os("PATH");
        std::env::set_var("PATH", &root);
        let found = common_presets_with(&[]);
        match previous {
            Some(value) => std::env::set_var("PATH", value),
            None => std::env::remove_var("PATH"),
        }
        let _ = std::fs::remove_file(&program);
        let _ = std::fs::remove_dir(root);
        assert!(found.iter().any(|tool| tool.name == "WinMerge" && std::path::Path::new(&tool.path) == program));
    }

    #[test]
    fn common_detection_accepts_registered_tools_in_unicode_custom_folders() {
        use super::{common_presets_with, installed_common_tools};
        let path = "D:\\我的工具\\Beyond Compare\\BComp.exe";
        let tools = installed_common_tools(common_presets_with(&[
            ("bcomp.EXE".into(), path.into()),
            ("Compare.exe".into(), "D:\\ImageMagick\\compare.exe".into()),
        ]), |candidate| candidate == path || candidate == "D:\\ImageMagick\\compare.exe");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "Beyond Compare");
        assert_eq!(tools[0].path, path);
    }

    #[test]
    fn common_tools_keep_three_way_merge_order_and_mode_capabilities() {
        use super::COMMON_PRESETS;
        let args = |name: &str| COMMON_PRESETS.iter().find(|preset| preset.name == name).unwrap();
        assert_eq!(args("WinMerge").merge_args, "-e -u -o \"{working}\" \"{ours}\" \"{base}\" \"{theirs}\"");
        assert_eq!(args("VS Code").merge_args, "--wait --merge \"{ours}\" \"{theirs}\" \"{base}\" \"{working}\"");
        assert_eq!(args("TortoiseGitMerge").diff_args, "-base:\"{left}\" -mine:\"{right}\"");
        assert!(args("Code Compare").merge_args.is_empty());
        assert!(args("Code Merge").diff_args.is_empty());
    }

    #[test]
    fn newer_install_folders_sort_first() {
        use super::version_key;
        let mut keys = vec![version_key("JetBrains Rider 2023.3"), version_key("2024.2.5"), version_key("ch-0")];
        keys.sort_by(|left, right| right.cmp(left));
        assert_eq!(keys[0], vec![2024, 2, 5]);
        assert_eq!(keys[1], vec![2023, 3]);
        assert_eq!(keys[2], vec![0]);
    }

    #[test]
    fn rider_launchers_are_found_in_both_install_layouts() {
        use super::installed_under;
        let root = std::env::temp_dir().join(format!("awegit-rider-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let direct = root.join("JetBrains Rider 2023.3").join("bin");
        let nested = root.join("ch-0").join("2024.2").join("bin");
        std::fs::create_dir_all(&direct).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(direct.join("rider64.exe"), "").unwrap();
        std::fs::write(nested.join("rider64.exe"), "").unwrap();
        let found = installed_under(&root, "rider64.exe");
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found.len(), 2);
        assert!(found[0].contains("2024.2"), "{found:?}");
        assert!(found[1].contains("2023.3"), "{found:?}");
    }

    #[test]
    fn extension_tools_win_over_the_all_files_tool() {
        use crate::settings::ToolRecord;
        let tool = |id: &str, extensions: &[&str]| ToolRecord {
            id: id.into(),
            name: id.into(),
            path: format!("{id}.exe"),
            args: String::new(),
            extensions: extensions.iter().map(|item| (*item).to_string()).collect(),
            fallback: extensions.is_empty(),
        };
        let list = vec![tool("generic", &[]), tool("sheet", &["xlsx"]), tool("sheet2", &["*.XLSX"])];
        assert_eq!(pick_tool(&list, "data/book.xlsx").unwrap().id, "sheet");
        assert_eq!(pick_tool(&list, "src/main.rs").unwrap().id, "generic");
        assert_eq!(pick_tool(&list, "README").unwrap().id, "generic");
        assert_eq!(pick_tool(&[tool("only", &["txt"])], "a.md").unwrap().id, "only");
        let archives = vec![tool("generic", &[]), tool("archive", &["tar.gz"])];
        assert_eq!(pick_tool(&archives, "bundle.tar.gz").unwrap().id, "archive");
    }
}
