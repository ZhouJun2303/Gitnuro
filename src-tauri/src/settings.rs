//! Local settings. This file is created on save and is not the old DataStore.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// On-disk shape of `settings.json`. Bump this when a migration has to rewrite fields.
/// Schema 2 stores terminal CLIs as objects; schema 1 files carried bare names.
/// Schema 3 adds the CC Switch CLIs once to a non-empty list.
pub const SETTINGS_SCHEMA: u32 = 3;

fn schema_current() -> u32 {
    SETTINGS_SCHEMA
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    Low,
    High,
    #[default]
    #[serde(other)]
    Medium,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "schema_current")]
    pub schema: u32,
    /// `recovered-backup` when this load restored `settings.json.bak`;
    /// `reset-corrupt` when the file was unreadable and no backup could be used,
    /// so the damaged file was kept next to it and defaults were written. Not written to disk.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub recovery_notice: String,
    #[serde(default = "theme_default")]
    pub theme: String,
    #[serde(default)]
    pub pull_rebase: bool,
    /// Save and close Excel workbooks inside the repository before a pull, then reopen them.
    #[serde(default = "default_true")]
    pub excel_auto_save_on_pull: bool,
    #[serde(default)]
    pub autostash_include_untracked: bool,
    #[serde(default = "default_true")]
    pub fetch_prune: bool,
    #[serde(default = "split_style")]
    pub diff_style: String,
    #[serde(default)]
    pub proxy: String,
    #[serde(default = "ai_base")]
    pub ai_base_url: String,
    #[serde(default = "ai_model")]
    pub ai_model: String,
    #[serde(default)]
    pub ai_api_key: String,
    #[serde(default)]
    pub terminal: String,
    #[serde(default)]
    pub swap_panes: bool,
    #[serde(default)]
    pub show_entire_file: bool,
    #[serde(default = "compact")]
    pub lines_height: String,
    #[serde(default = "scale_default")]
    pub ui_scale: u32,
    #[serde(default)]
    pub senior_mode: bool,
    #[serde(default)]
    pub ui_font: String,
    #[serde(default)]
    pub code_font: String,
    #[serde(default = "font_weight")]
    pub ui_font_weight: u32,
    #[serde(default = "font_weight")]
    pub code_font_weight: u32,
    #[serde(default = "commit_row_height")]
    pub commit_row_height: u32,
    #[serde(default = "commit_subject_font")]
    pub commit_subject_font_size: u32,
    #[serde(default = "commit_meta_font")]
    pub commit_author_font_size: u32,
    #[serde(default = "commit_meta_font")]
    pub commit_sha_font_size: u32,
    #[serde(default = "commit_time_font")]
    pub commit_time_font_size: u32,
    #[serde(default = "changes_row_height")]
    pub changes_row_height: u32,
    #[serde(default = "changes_font")]
    pub changes_font_size: u32,
    #[serde(default = "changes_meta_font")]
    pub changes_meta_font_size: u32,
    #[serde(default = "changes_indent")]
    pub changes_indent_ch: f32,
    #[serde(default = "detail_body_font")]
    pub detail_body_font_size: u32,
    #[serde(default = "detail_tab_font")]
    pub detail_tab_font_size: u32,
    #[serde(default = "detail_meta_font")]
    pub detail_meta_font_size: u32,
    #[serde(default = "sidebar_font")]
    pub sidebar_font_size: u32,
    #[serde(default = "sidebar_section_font")]
    pub sidebar_section_font_size: u32,
    #[serde(default = "default_true")]
    pub date_relative: bool,
    #[serde(default)]
    pub date_format: String,
    #[serde(default = "default_true")]
    pub date_24h: bool,
    #[serde(default)]
    pub hidden_refs: String,
    #[serde(default)]
    pub author_name: String,
    #[serde(default)]
    pub author_email: String,
    #[serde(default = "default_true")]
    pub ssl_verify: bool,
    #[serde(default)]
    pub ssl_ca_file: String,
    #[serde(default)]
    pub proxy_user: String,
    #[serde(default)]
    pub proxy_password: String,
    /// When true and `proxy_host` is set, that host is used instead of `proxy`.
    #[serde(default)]
    pub proxy_enabled: bool,
    /// `http` or `socks`. Empty means HTTP.
    #[serde(default)]
    pub proxy_type: String,
    #[serde(default)]
    pub proxy_host: String,
    #[serde(default)]
    pub proxy_port: u32,
    #[serde(default)]
    pub sign_commits: bool,
    #[serde(default)]
    pub merge_no_ff: bool,
    #[serde(default)]
    pub clone_directory: String,
    #[serde(default)]
    pub window_x: i32,
    #[serde(default)]
    pub window_y: i32,
    #[serde(default)]
    pub window_width: u32,
    #[serde(default)]
    pub window_height: u32,
    #[serde(default)]
    pub tree_files: bool,
    #[serde(default)]
    pub gravatar: bool,
    #[serde(default)]
    pub sign_off: bool,
    #[serde(default = "sign_off_format")]
    pub sign_off_format: String,
    #[serde(default = "default_true")]
    pub force_with_lease: bool,
    /// A rejected push pulls the remote branch and retries once. Conflicts abort
    /// the pull and keep the local branch and work tree unchanged.
    #[serde(default)]
    pub killer_push: bool,
    #[serde(default = "default_true")]
    pub ai_enabled: bool,
    /// Language of AI commit messages: `zh` or `en`. Chinese is the default.
    #[serde(default = "ai_language_default")]
    pub ai_language: String,
    #[serde(default = "ai_max")]
    pub ai_max_chars: u32,
    #[serde(default)]
    pub ai_prompt: String,
    /// Custom AI merge prompt. Empty uses the built-in template.
    #[serde(default)]
    pub ai_merge_prompt: String,
    /// Custom conflict agent prompt. Empty uses the built-in template.
    #[serde(default)]
    pub conflict_prompt: String,
    /// `short` or `long`. Empty and anything else mean the short prompt.
    #[serde(default = "prompt_style")]
    pub ai_prompt_style: String,
    #[serde(default)]
    pub ai_reasoning_effort: ReasoningEffort,
    #[serde(default)]
    pub ai_temperature: f32,
    #[serde(default)]
    pub log_directory: String,
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default = "recent_workspace_limit")]
    pub recent_workspace_limit: u32,
    #[serde(default)]
    pub recent_repo_pins: Vec<RecentRepoPin>,
    #[serde(default)]
    pub workspaces: Vec<WorkspaceRecord>,
    #[serde(default)]
    pub current_workspace: String,
    #[serde(default)]
    pub commands: Vec<CommandRecord>,
    /// Only customized shortcuts are stored; an empty list disables an action.
    #[serde(default)]
    pub shortcuts: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub flow_master: String,
    #[serde(default = "develop_name")]
    pub flow_develop: String,
    #[serde(default = "feature_prefix")]
    pub flow_feature: String,
    #[serde(default = "release_prefix")]
    pub flow_release: String,
    #[serde(default = "hotfix_prefix")]
    pub flow_hotfix: String,
    #[serde(default = "support_prefix")]
    pub flow_support: String,
    #[serde(default)]
    pub expanded_groups: Vec<String>,
    /// `system`, `zh`, or `en`. Empty is treated as system.
    #[serde(default = "locale_default")]
    pub locale: String,
    #[serde(default)]
    pub diff_tool: String,
    #[serde(default)]
    pub merge_tool: String,
    #[serde(default)]
    pub github_token: String,
    #[serde(default)]
    pub gitlab_token: String,
    #[serde(default)]
    pub gitlab_host: String,
    #[serde(default)]
    pub show_diff_marks: bool,
    #[serde(default = "diff_font")]
    pub diff_font_size: u32,
    #[serde(default)]
    pub disable_syntax_highlight: bool,
    /// `date` or `topo`.
    #[serde(default = "date_sort")]
    pub commit_sort: String,
    #[serde(default)]
    pub fetch_automatically: bool,
    #[serde(default)]
    pub fetch_tags: bool,
    #[serde(default = "default_true")]
    pub tab_indicator: bool,
    #[serde(default)]
    pub update_submodules_on_checkout: bool,
    /// Character used in place of spaces when creating a branch. Empty keeps the space.
    #[serde(default = "dash")]
    pub branch_space: String,
    #[serde(default)]
    pub push_on_commit: bool,
    #[serde(default)]
    pub compact_branch_labels: bool,
    /// How many days of operation failures the command log keeps.
    #[serde(default = "error_days")]
    pub error_log_days: u32,
    /// Completed operation graphs are retained locally for this many days.
    #[serde(default = "flow_days")]
    pub flow_history_days: u32,
    /// Automatically show the read-only operation observer.
    #[serde(default = "default_true")]
    pub flow_auto_open: bool,
    /// Close the operation observer after all conflicts and follow-up steps finish.
    #[serde(default)]
    pub flow_auto_close: bool,
    #[serde(default = "low_limit")]
    pub message_low: u32,
    #[serde(default = "high_limit")]
    pub message_high: u32,
    /// `disable` or `enable`.
    #[serde(default = "spell_off")]
    pub spell_checking: String,
    #[serde(default = "guide_col")]
    pub page_guide: u32,
    #[serde(default = "default_true")]
    pub highlight_issues: bool,
    /// `default` or `custom`.
    #[serde(default = "shell_default")]
    pub shell_kind: String,
    #[serde(default)]
    pub shell_path: String,
    #[serde(default)]
    pub shell_args: String,
    /// Configured terminal CLIs. Older files stored the bare names of detected
    /// CLIs; `terminal_clis_from_value` turns those into the preset list.
    #[serde(default = "crate::tools::default_terminal_clis", deserialize_with = "terminal_clis_from_value")]
    pub terminal_clis: Vec<crate::tools::TerminalCli>,
    /// CLI id to resolved executable path from the last scan. Missing means unchecked.
    #[serde(default)]
    pub terminal_cli_found: Option<BTreeMap<String, String>>,
    /// Agent desktop apps. `{path}` in the URL is the repository directory.
    /// A missing field loads the preset list; an explicit empty list stays empty.
    #[serde(default = "crate::tools::default_agent_desktops")]
    pub agent_desktops: Vec<crate::tools::AgentDesktop>,
    /// App id to the last scan. `url:` opens the template. A bare path is started with the directory.
    /// Missing means unchecked.
    #[serde(default)]
    pub agent_desktop_found: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub diff_tool_name: String,
    #[serde(default)]
    pub diff_tool_path: String,
    #[serde(default)]
    pub diff_tool_args: String,
    #[serde(default)]
    pub merge_tool_name: String,
    #[serde(default)]
    pub merge_tool_path: String,
    #[serde(default)]
    pub merge_tool_args: String,
    /// Ordered external tools. List order is the priority; a tool with no
    /// extensions is the fallback for every file.
    #[serde(default)]
    pub diff_tools: Vec<ToolRecord>,
    #[serde(default)]
    pub merge_tools: Vec<ToolRecord>,
    /// Editors that open a file, optionally at a line.
    #[serde(default)]
    pub editor_tools: Vec<ToolRecord>,
    #[serde(default)]
    pub ignore_space: bool,
    #[serde(default)]
    pub vertical_tabs: bool,
    /// `repository<TAB>branch` pairs pinned in the sidebar.
    #[serde(default)]
    pub pinned_refs: Vec<String>,
    /// Source folders, each with an alias in `group_names`. Choosing one opens the folder picker there.
    #[serde(default)]
    pub source_directories: Vec<String>,
    /// `folder<TAB>label` aliases, such as a source folder named 工作 or 个人.
    #[serde(default)]
    pub group_names: Vec<String>,
    #[serde(default)]
    pub show_whitespace: bool,
    /// `tree`, `list`, or `combined`. Empty follows `tree_files`.
    #[serde(default)]
    pub file_layout: String,
    /// When true, a work-tree `.fakeignore` hides matching changes from the lists.
    /// Patterns use `.gitignore` syntax. Git itself is unchanged.
    #[serde(default = "default_true")]
    pub fake_ignore: bool,
    /// `path<TAB>label` names shown on tabs.
    #[serde(default)]
    pub tab_labels: Vec<String>,
    /// `path<TAB>#rrggbb` colors shown on tabs.
    #[serde(default)]
    pub tab_colors: Vec<String>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub bitbucket_token: String,
    #[serde(default)]
    pub azure_token: String,
    #[serde(default)]
    pub azure_org: String,
    /// OAuth client id for a device-code login. Empty keeps token paste.
    #[serde(default)]
    pub oauth_client_id: String,
    /// Toolbar Fetch opens its options dialog before running. Off runs the same defaults immediately.
    #[serde(default = "default_true")]
    pub fetch_dialogs: bool,
    /// Toolbar Pull opens its options dialog before running. Off runs the same defaults immediately.
    #[serde(default = "default_true")]
    pub pull_dialogs: bool,
    /// Toolbar Push opens its options dialog before running. Off runs the same defaults immediately.
    #[serde(default = "default_true")]
    pub push_dialogs: bool,
    /// Fetch dialog starts with every remote selected.
    #[serde(default)]
    pub fetch_all_remotes: bool,
    /// Push dialog starts with every tag included.
    #[serde(default)]
    pub push_all_tags: bool,
    /// New branches are checked out after they are created.
    #[serde(default = "default_true")]
    pub checkout_after_create: bool,
    /// Stash dialog includes untracked files.
    #[serde(default)]
    pub stash_include_untracked: bool,
    #[serde(default)]
    pub diff_word_wrap: bool,
    /// Unchanged lines kept around each hunk. Zero shows only the changes.
    #[serde(default = "diff_context_default")]
    pub diff_context: u32,
    /// Seconds between local status refreshes. Zero leaves that timer off.
    #[serde(default)]
    pub status_interval: u32,
    #[serde(default = "default_true")]
    pub show_worktrees: bool,
    #[serde(default)]
    pub show_branch_status_labels: bool,
    /// How many commits the history list loads. Load more can still ask for a later page.
    #[serde(default = "max_commits_default")]
    pub max_commits: u32,
    #[serde(default)]
    pub rebase_update_refs: bool,
    /// Applying a stash drops it afterwards. Pop already drops the stash.
    #[serde(default)]
    pub apply_stash_delete: bool,
    #[serde(default)]
    pub push_tag_on_create: bool,
    #[serde(default)]
    pub workspace_show_title: bool,
    /// How deep a source folder is walked when looking for repositories.
    #[serde(default = "scan_depth_default")]
    pub scan_depth: u32,
    /// Last commit-message type chosen in the composer.
    #[serde(default = "commit_type_default")]
    pub commit_type: String,
    /// Types offered by the commit composer. Empty keeps the built-in list.
    #[serde(default)]
    pub commit_types: Vec<CommitTypeRecord>,
    /// Update banner stays hidden for this version until a newer one is published.
    #[serde(default)]
    pub dismissed_update: String,
    /// Install an update without showing the installer window.
    #[serde(default = "default_true")]
    pub silent_install: bool,
    /// `pending` asks a new install to open the feature guide once. Missing on an
    /// existing file means the install predates the guide, so it stays `seen`.
    #[serde(default = "features_intro_seen")]
    pub features_intro: String,
    /// `pending` asks a new install to show the first-run setup once. Missing on
    /// an existing file means the install predates it, so it stays `seen`.
    #[serde(default = "onboarding_seen")]
    pub onboarding: String,
    /// Draw the full conflicted file and every block in the changes pane.
    /// Off by default: a large file stalls the window while that text is split and painted.
    #[serde(default)]
    pub show_conflict_preview: bool,
    /// Focus large Excel merge sheets on conflict columns and a small context region.
    #[serde(default = "default_true")]
    pub excel_merge_focus_mode: bool,
    /// Warn when the staged content of the next commit is larger than this many MiB. Zero turns the warning off.
    #[serde(default = "size_warning_total_default")]
    pub size_warning_total_mb: f32,
    /// Warn when one staged file is larger than this many MiB. Zero turns the warning off.
    #[serde(default = "size_warning_file_default")]
    pub size_warning_file_mb: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitTypeRecord {
    /// Lowercase name before the colon, such as `feat`.
    #[serde(default)]
    pub name: String,
    /// `#rrggbb` swatch used by the picker.
    #[serde(default)]
    pub color: String,
    /// Custom description shown in the picker. Empty keeps the built-in text.
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentRepoPin {
    pub id: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub repositories: Vec<String>,
    #[serde(default)]
    pub open_tabs: Vec<String>,
    #[serde(default)]
    pub selected_tab: u32,
    /// The workspace tabs already include every member repository.
    #[serde(default)]
    pub tabs_seeded: bool,
    /// Count-based width kept in settings. The tab strip fills from the open repositories when its size or count is dirty.
    #[serde(default)]
    pub tab_width: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    /// Arguments after the path. Diff tools use `{left}` `{right}` `{file}`;
    /// merge tools use `{ours}` `{theirs}` `{base}` `{working}` `{file}`;
    /// editors use `{file}` and `{line}`.
    #[serde(default)]
    pub args: String,
    /// Lowercase suffixes without the dot. Empty, or `*`, matches every file.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Used for files that match no explicit extension rule.
    #[serde(default)]
    pub fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandRecord {
    pub id: String,
    pub name: String,
    /// repository, commit, branch, or file.
    pub target: String,
    pub command: String,
    /// One label per line. Each label replaces `${label}` and the first also replaces `${input}`.
    #[serde(default)]
    pub prompt: String,
    /// When false, the command is offered only in `repo`.
    #[serde(default = "default_true")]
    pub shared: bool,
    #[serde(default)]
    pub repo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    /// `github`, `gitlab`, `bitbucket`, `azure`, `gitee`, `gitea`, or another forge id.
    pub forge: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub client_id: String,
    /// Profile login. Empty until a connectivity test or a silent sync fills it.
    #[serde(default)]
    pub login: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub avatar_url: String,
    /// The account HTTPS uses when a remote on this host has no username and no per-repo override.
    #[serde(default)]
    pub default_for_host: bool,
}

fn theme_default() -> String {
    "apple".into()
}
fn default_true() -> bool {
    true
}
fn split_style() -> String {
    "split".into()
}
fn ai_base() -> String {
    "https://api.x.ai/v1".into()
}
fn ai_model() -> String {
    "grok-4.7".into()
}
fn compact() -> String {
    "compact".into()
}
fn scale_default() -> u32 {
    14
}
fn sign_off_format() -> String {
    "Signed-off-by: %user <%email>".into()
}
fn ai_max() -> u32 {
    12_000
}
fn ai_language_default() -> String {
    "zh".into()
}
fn prompt_style() -> String {
    "short".into()
}
fn develop_name() -> String {
    "develop".into()
}
fn feature_prefix() -> String {
    "feature/".into()
}
fn release_prefix() -> String {
    "release/".into()
}
fn hotfix_prefix() -> String {
    "hotfix/".into()
}
fn support_prefix() -> String {
    "support/".into()
}
fn locale_default() -> String {
    "system".into()
}
fn flow_days() -> u32 { 3 }
fn recent_workspace_limit() -> u32 {
    5
}
fn diff_font() -> u32 {
    13
}
fn font_weight() -> u32 { 400 }
fn commit_row_height() -> u32 { 30 }
fn commit_subject_font() -> u32 { 17 }
fn commit_meta_font() -> u32 { 14 }
fn commit_time_font() -> u32 { 15 }
fn changes_row_height() -> u32 { 28 }
fn changes_font() -> u32 { 14 }
fn changes_meta_font() -> u32 { 11 }
fn changes_indent() -> f32 { 0.8 }
fn detail_body_font() -> u32 { 14 }
fn detail_tab_font() -> u32 { 13 }
fn detail_meta_font() -> u32 { 12 }
fn sidebar_font() -> u32 { 20 }
fn sidebar_section_font() -> u32 { 16 }
fn date_sort() -> String {
    "date".into()
}
fn dash() -> String {
    "-".into()
}
fn low_limit() -> u32 {
    50
}
fn error_days() -> u32 {
    7
}
fn high_limit() -> u32 {
    70
}
fn spell_off() -> String {
    "disable".into()
}
fn guide_col() -> u32 {
    72
}
fn shell_default() -> String {
    "default".into()
}
fn diff_context_default() -> u32 {
    3
}
fn max_commits_default() -> u32 {
    500
}
fn scan_depth_default() -> u32 {
    5
}
fn commit_type_default() -> String {
    "feat".into()
}

fn terminal_clis_from_value<'de, D>(deserializer: D) -> Result<Vec<crate::tools::TerminalCli>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(crate::tools::terminal_clis_from_json(value))
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: schema_current(),
            recovery_notice: String::new(),
            theme: theme_default(),
            pull_rebase: false,
            excel_auto_save_on_pull: true,
            autostash_include_untracked: false,
            fetch_prune: true,
            diff_style: split_style(),
            proxy: String::new(),
            ai_base_url: ai_base(),
            ai_model: ai_model(),
            ai_api_key: String::new(),
            terminal: String::new(),
            swap_panes: false,
            show_entire_file: false,
            lines_height: compact(),
            ui_scale: scale_default(),
            senior_mode: false,
            ui_font: String::new(),
            code_font: String::new(),
            ui_font_weight: font_weight(),
            code_font_weight: font_weight(),
            commit_row_height: commit_row_height(),
            commit_subject_font_size: commit_subject_font(),
            commit_author_font_size: commit_meta_font(),
            commit_sha_font_size: commit_meta_font(),
            commit_time_font_size: commit_time_font(),
            changes_row_height: changes_row_height(),
            changes_font_size: changes_font(),
            changes_meta_font_size: changes_meta_font(),
            changes_indent_ch: changes_indent(),
            detail_body_font_size: detail_body_font(),
            detail_tab_font_size: detail_tab_font(),
            detail_meta_font_size: detail_meta_font(),
            sidebar_font_size: sidebar_font(),
            sidebar_section_font_size: sidebar_section_font(),
            date_relative: true,
            date_format: String::new(),
            date_24h: true,
            hidden_refs: String::new(),
            author_name: String::new(),
            author_email: String::new(),
            ssl_verify: true,
            ssl_ca_file: String::new(),
            proxy_user: String::new(),
            proxy_password: String::new(),
            proxy_enabled: false,
            proxy_type: String::new(),
            proxy_host: String::new(),
            proxy_port: 0,
            sign_commits: false,
            merge_no_ff: false,
            clone_directory: String::new(),
            window_x: 0,
            window_y: 0,
            window_width: 0,
            window_height: 0,
            tree_files: false,
            gravatar: false,
            sign_off: false,
            sign_off_format: sign_off_format(),
            force_with_lease: true,
            killer_push: false,
            ai_enabled: true,
            ai_language: ai_language_default(),
            ai_max_chars: ai_max(),
            ai_prompt: String::new(),
            ai_merge_prompt: String::new(),
            conflict_prompt: String::new(),
            ai_prompt_style: prompt_style(),
            ai_reasoning_effort: ReasoningEffort::default(),
            ai_temperature: 0.0,
            log_directory: String::new(),
            recent: Vec::new(),
            recent_workspace_limit: recent_workspace_limit(),
            recent_repo_pins: Vec::new(),
            workspaces: Vec::new(),
            current_workspace: String::new(),
            commands: Vec::new(),
            shortcuts: BTreeMap::new(),
            flow_master: String::new(),
            flow_develop: develop_name(),
            flow_feature: feature_prefix(),
            flow_release: release_prefix(),
            flow_hotfix: hotfix_prefix(),
            flow_support: support_prefix(),
            expanded_groups: Vec::new(),
            locale: locale_default(),
            diff_tool: String::new(),
            merge_tool: String::new(),
            github_token: String::new(),
            gitlab_token: String::new(),
            gitlab_host: String::new(),
            show_diff_marks: false,
            diff_font_size: diff_font(),
            disable_syntax_highlight: false,
            commit_sort: date_sort(),
            fetch_automatically: false,
            fetch_tags: false,
            tab_indicator: true,
            update_submodules_on_checkout: false,
            branch_space: dash(),
            push_on_commit: false,
            compact_branch_labels: false,
            error_log_days: error_days(),
            flow_history_days: flow_days(),
            flow_auto_open: true,
            flow_auto_close: false,
            message_low: low_limit(),
            message_high: high_limit(),
            spell_checking: spell_off(),
            page_guide: guide_col(),
            highlight_issues: true,
            shell_kind: shell_default(),
            shell_path: String::new(),
            shell_args: String::new(),
            terminal_clis: crate::tools::default_terminal_clis(),
            terminal_cli_found: None,
            agent_desktops: crate::tools::default_agent_desktops(),
            agent_desktop_found: None,
            diff_tool_name: String::new(),
            diff_tool_path: String::new(),
            diff_tool_args: String::new(),
            merge_tool_name: String::new(),
            merge_tool_path: String::new(),
            merge_tool_args: String::new(),
            diff_tools: Vec::new(),
            merge_tools: Vec::new(),
            editor_tools: Vec::new(),
            ignore_space: false,
            vertical_tabs: false,
            pinned_refs: Vec::new(),
            source_directories: Vec::new(),
            group_names: Vec::new(),
            show_whitespace: false,
            file_layout: String::new(),
            fake_ignore: true,
            tab_labels: Vec::new(),
            tab_colors: Vec::new(),
            accounts: Vec::new(),
            bitbucket_token: String::new(),
            azure_token: String::new(),
            azure_org: String::new(),
            oauth_client_id: String::new(),
            fetch_dialogs: true,
            pull_dialogs: true,
            push_dialogs: true,
            fetch_all_remotes: false,
            push_all_tags: false,
            checkout_after_create: true,
            stash_include_untracked: false,
            diff_word_wrap: false,
            diff_context: diff_context_default(),
            status_interval: 0,
            show_worktrees: true,
            show_branch_status_labels: false,
            max_commits: max_commits_default(),
            rebase_update_refs: false,
            apply_stash_delete: false,
            push_tag_on_create: false,
            workspace_show_title: false,
            scan_depth: scan_depth_default(),
            commit_type: commit_type_default(),
            commit_types: Vec::new(),
            dismissed_update: String::new(),
            silent_install: true,
            features_intro: features_intro_seen(),
            onboarding: onboarding_seen(),
            show_conflict_preview: false,
            excel_merge_focus_mode: true,
            size_warning_total_mb: size_warning_total_default(),
            size_warning_file_mb: size_warning_file_default(),
        }
    }
}

fn size_warning_total_default() -> f32 {
    10.0
}
fn size_warning_file_default() -> f32 {
    5.0
}

fn features_intro_seen() -> String {
    "seen".into()
}
fn onboarding_seen() -> String {
    "seen".into()
}

pub fn path() -> Result<PathBuf, String> {
    if let Ok(custom) = std::env::var("AWEGIT_SETTINGS") {
        let custom = custom.trim();
        if !custom.is_empty() {
            return Ok(PathBuf::from(custom));
        }
    }
    let base = if cfg!(windows) {
        std::env::var("APPDATA").map_err(|error| error.to_string())?
    } else if cfg!(target_os = "macos") {
        format!(
            "{}/Library/Application Support",
            std::env::var("HOME").map_err(|error| error.to_string())?
        )
    } else {
        std::env::var("XDG_CONFIG_HOME")
            .unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default()))
    };
    Ok(PathBuf::from(base).join("AweGit").join("settings.json"))
}

pub fn load() -> Result<Settings, String> {
    load_at(&path()?)
}

pub fn save(settings: &Settings) -> Result<(), String> {
    save_at(&path()?, settings)
}

/// The suggested name for an exported copy, dated by the caller's stamp.
pub fn backup_name(stamp: &str) -> String {
    format!("awegit-settings-{stamp}.json")
}

/// Copy the settings file to `target`. Secrets already live in the vault and
/// are absent from the on-disk file, so the copy carries preferences only.
pub fn backup_to(target: &Path) -> Result<(), String> {
    let source = path()?;
    if !source.is_file() {
        return Err("settings-missing".into());
    }
    if let Some(parent) = target.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::copy(&source, target).map_err(|error| error.to_string())?;
    Ok(())
}

/// Patch only the window geometry. Window moves happen while a slow sync is
/// running, and they must never write back an older copy of the other fields.
pub fn save_window_bounds(width: u32, height: u32, x: i32, y: i32) -> Result<(), String> {
    let path = path()?;
    let mut values = load_at(&path)?;
    values.window_width = width;
    values.window_height = height;
    values.window_x = x;
    values.window_y = y;
    save_at(&path, &values)
}

enum ReadIssue {
    Corrupt,
    Newer(u64),
    Io(String),
}

struct StoredFile {
    settings: Settings,
    migrated: bool,
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let name = path.file_name().map(|name| {
        let mut owned = name.to_os_string();
        owned.push(suffix);
        owned
    });
    match name {
        Some(name) => path.with_file_name(name),
        None => path.to_path_buf(),
    }
}

/// A temp name only this process can own, so two app instances never truncate each other's write.
fn temp_sibling(path: &Path) -> PathBuf {
    sibling(path, &format!(".tmp-{}-{}", std::process::id(), now_nanos()))
}

fn now_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0)
}

fn remove_on_error(tmp: &Path, error: std::io::Error) -> String {
    let _ = std::fs::remove_file(tmp);
    error.to_string()
}

fn read_stored(path: &Path) -> Result<StoredFile, ReadIssue> {
    let text = std::fs::read_to_string(path).map_err(|error| ReadIssue::Io(error.to_string()))?;
    if text.trim().is_empty() {
        return Err(ReadIssue::Corrupt);
    }
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| ReadIssue::Corrupt)?;
    if !value.is_object() {
        return Err(ReadIssue::Corrupt);
    }
    let schema = value.get("schema").and_then(|item| item.as_u64()).unwrap_or(0);
    if schema > SETTINGS_SCHEMA as u64 {
        return Err(ReadIssue::Newer(schema));
    }
    let mut settings: Settings = serde_json::from_value(value).map_err(|_| ReadIssue::Corrupt)?;
    if schema < 3 {
        crate::tools::adopt_terminal_cli_presets(&mut settings.terminal_clis);
    }
    let migrated = (schema as u32) < SETTINGS_SCHEMA;
    settings.schema = SETTINGS_SCHEMA;
    Ok(StoredFile { settings, migrated })
}

fn load_at(path: &Path) -> Result<Settings, String> {
    if !path.exists() {
        let mut fresh = Settings::default();
        fresh.features_intro = "pending".into();
        fresh.onboarding = "pending".into();
        crate::secrets::fill(&mut fresh)?;
        return Ok(fresh);
    }
    match read_stored(path) {
        Ok(stored) => {
            let mut settings = stored.settings;
            let imported = crate::secrets::import_plaintext(&settings)?;
            crate::secrets::fill(&mut settings)?;
            let mut changed = stored.migrated || imported;
            changed |= repair_imported_tabs(&mut settings);
            changed |= assign_tab_widths(&mut settings);
            if changed {
                save_at(path, &settings)?;
            }
            Ok(settings)
        }
        Err(ReadIssue::Corrupt) => recover_at(path),
        Err(ReadIssue::Newer(schema)) => Err(format!("设置文件由更新的版本写入（schema {schema}），这次没有覆盖。")),
        Err(ReadIssue::Io(message)) => Err(message),
    }
}

fn recover_at(path: &Path) -> Result<Settings, String> {
    let bak = sibling(path, ".bak");
    if !bak.is_file() {
        return reset_corrupt(path);
    }
    match read_stored(&bak) {
        Ok(stored) => {
            let mut settings = stored.settings;
            settings.schema = SETTINGS_SCHEMA;
            let _imported = crate::secrets::import_plaintext(&settings)?;
            crate::secrets::fill(&mut settings)?;
            save_at(path, &settings)?;
            settings.recovery_notice = "recovered-backup".into();
            Ok(settings)
        }
        Err(ReadIssue::Newer(schema)) => Err(format!("设置文件由更新的版本写入（schema {schema}），这次没有覆盖。")),
        Err(ReadIssue::Io(message)) => Err(message),
        Err(ReadIssue::Corrupt) => reset_corrupt(path),
    }
}

/// No usable backup: keep the unreadable file for manual repair and start from defaults.
fn reset_corrupt(path: &Path) -> Result<Settings, String> {
    let mut settings = Settings::default();
    crate::secrets::fill(&mut settings)?;
    let kept = sibling(path, &format!(".corrupt-{}", now_nanos()));
    std::fs::rename(path, &kept)
        .map_err(|error| format!("设置文件已损坏，无法另存为 {}：{error}", kept.display()))?;
    save_at(path, &settings)?;
    settings.recovery_notice = "reset-corrupt".into();
    Ok(settings)
}

fn save_at(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            let existing = value.get("schema").and_then(|item| item.as_u64()).unwrap_or(0);
            if existing > SETTINGS_SCHEMA as u64 {
                return Err(format!("设置文件由更新的版本写入（schema {existing}），这次没有覆盖。"));
            }
        }
    }
    let mut stored = settings.clone();
    stored.recovery_notice.clear();
    stored.schema = SETTINGS_SCHEMA;
    crate::secrets::store_and_clear(&mut stored)?;
    let text = serde_json::to_string_pretty(&stored).map_err(|error| error.to_string())?;
    let tmp = temp_sibling(path);
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)
            .map_err(|error| remove_on_error(&tmp, error))?;
        file.write_all(text.as_bytes()).map_err(|error| remove_on_error(&tmp, error))?;
        file.sync_all().map_err(|error| remove_on_error(&tmp, error))?;
    }
    if read_stored(path).is_ok() {
        copy_durable(path, &sibling(path, ".bak"))?;
    }
    if let Err(error) = replace_file(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    sync_parent(path);
    let _ = copy_durable(path, &sibling(path, ".bak"));
    Ok(())
}

fn copy_durable(from: &Path, to: &Path) -> Result<(), String> {
    let tmp = temp_sibling(to);
    std::fs::copy(from, &tmp).map_err(|error| remove_on_error(&tmp, error))?;
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&tmp) {
        let _ = file.sync_all();
    }
    if let Err(error) = replace_file(&tmp, to) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

fn replace_file(from: &Path, to: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let from_wide: Vec<u16> = from.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let to_wide: Vec<u16> = to.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let ok = unsafe { MoveFileExW(from_wide.as_ptr(), to_wide.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to).map_err(|error| error.to_string())
    }
}

fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

#[cfg(windows)]
const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
#[cfg(windows)]
const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkImport {
    pub settings: Settings,
    pub preferences: u32,
    pub repositories: u32,
    pub workspaces: u32,
}

/// Read a Fork `settings.json`, merge the matching fields, and save AweGit's file.
pub fn import_fork_at(path: &std::path::Path) -> Result<ForkImport, String> {
    if !path.is_file() {
        return Err("fork-settings-missing".into());
    }
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let mut current = load().unwrap_or_else(|_| Settings::default());
    let report = apply_fork(&mut current, &value, &text);
    save(&current)?;
    Ok(ForkImport {
        settings: current,
        preferences: report.0,
        repositories: report.1,
        workspaces: report.2,
    })
}

/// Merge Fork values into `settings`. Secrets, commands, and the window rectangle stay as they are.
pub fn apply_fork(
    settings: &mut Settings,
    fork: &serde_json::Value,
    text: &str,
) -> (u32, u32, u32) {
    let mut preferences = 0u32;
    take_bool(
        fork,
        "Pull_Rebase",
        &mut settings.pull_rebase,
        &mut preferences,
    );
    take_bool(
        fork,
        "FetchRemotesAutomatically",
        &mut settings.fetch_automatically,
        &mut preferences,
    );
    take_bool(
        fork,
        "FetchAllTags",
        &mut settings.fetch_tags,
        &mut preferences,
    );
    take_bool(
        fork,
        "PushAutomaticallyOnCommit",
        &mut settings.push_on_commit,
        &mut preferences,
    );
    take_bool(
        fork,
        "UpdateSubmodulesOnCheckout",
        &mut settings.update_submodules_on_checkout,
        &mut preferences,
    );
    take_bool(
        fork,
        "DiffIgnoreWhitespaces",
        &mut settings.ignore_space,
        &mut preferences,
    );
    take_bool(
        fork,
        "DiffShowHiddenSymbols",
        &mut settings.show_whitespace,
        &mut preferences,
    );
    take_bool(
        fork,
        "DiffShowChangeMarks",
        &mut settings.show_diff_marks,
        &mut preferences,
    );
    take_bool(
        fork,
        "DiffShowEntireFile",
        &mut settings.show_entire_file,
        &mut preferences,
    );
    take_bool(
        fork,
        "DiffWordWrap",
        &mut settings.diff_word_wrap,
        &mut preferences,
    );
    take_bool(
        fork,
        "CompactBranchLabels",
        &mut settings.compact_branch_labels,
        &mut preferences,
    );
    take_bool(
        fork,
        "DisableSyntaxHighlighting",
        &mut settings.disable_syntax_highlight,
        &mut preferences,
    );
    take_bool(
        fork,
        "Fetch_FetchAllRemotes",
        &mut settings.fetch_all_remotes,
        &mut preferences,
    );
    take_bool(
        fork,
        "Push_PushAllTags",
        &mut settings.push_all_tags,
        &mut preferences,
    );
    take_bool(
        fork,
        "CreateBranch_Checkout",
        &mut settings.checkout_after_create,
        &mut preferences,
    );
    take_bool(
        fork,
        "SaveStash_StageNewFiles",
        &mut settings.stash_include_untracked,
        &mut preferences,
    );
    take_bool(
        fork,
        "ApplyStash_DeleteAfterApply",
        &mut settings.apply_stash_delete,
        &mut preferences,
    );
    take_bool(
        fork,
        "CreateTag_Push",
        &mut settings.push_tag_on_create,
        &mut preferences,
    );
    take_bool(
        fork,
        "ShowWorktrees",
        &mut settings.show_worktrees,
        &mut preferences,
    );
    take_bool(
        fork,
        "RebaseUpdateRefs",
        &mut settings.rebase_update_refs,
        &mut preferences,
    );
    take_u32(
        fork,
        "CodeEditorFontSize",
        &mut settings.diff_font_size,
        &mut preferences,
        1,
    );
    take_u32(
        fork,
        "CommitSubjectLowLimit",
        &mut settings.message_low,
        &mut preferences,
        1,
    );
    take_u32(
        fork,
        "CommitSubjectHighLimit",
        &mut settings.message_high,
        &mut preferences,
        1,
    );
    take_u32(
        fork,
        "PageGuideLinePosition",
        &mut settings.page_guide,
        &mut preferences,
        1,
    );
    take_u32(
        fork,
        "DiffContextSize",
        &mut settings.diff_context,
        &mut preferences,
        0,
    );
    take_u32(
        fork,
        "AutomaticStatusUpdateInterval",
        &mut settings.status_interval,
        &mut preferences,
        0,
    );
    take_u32(
        fork,
        "MaxCommitCount",
        &mut settings.max_commits,
        &mut preferences,
        1,
    );
    if let Some(value) = fork
        .get("ReferenceSpaceCharacterReplacement")
        .and_then(serde_json::Value::as_str)
    {
        settings.branch_space = value.to_string();
        preferences += 1;
    }
    if let Some(mode) = fork
        .get("CommitSpellCheckingMode")
        .and_then(serde_json::Value::as_i64)
    {
        settings.spell_checking = if mode == 0 { "disable" } else { "enable" }.into();
        preferences += 1;
    }
    if fork
        .get("FollowSystemTheme")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        settings.theme = "system".into();
        preferences += 1;
    } else if let Some(theme) = fork.get("Theme").and_then(serde_json::Value::as_i64) {
        settings.theme = if theme == 1 { "dark" } else { "light" }.into();
        preferences += 1;
    }
    if let Some(mode) = fork.get("FileListMode").and_then(serde_json::Value::as_i64) {
        match mode {
            1 => {
                settings.file_layout = "tree".into();
                settings.tree_files = true;
            }
            2 => {
                settings.file_layout = "combined".into();
                settings.tree_files = false;
            }
            _ => {
                settings.file_layout = "list".into();
                settings.tree_files = false;
            }
        }
        preferences += 1;
    }
    if let Some(mode) = [
        "HistoryDiffLayoutMode",
        "CommitDiffLayoutMode",
        "RevisionDiffLayoutMode",
    ]
    .into_iter()
    .find_map(|key| fork.get(key).and_then(serde_json::Value::as_i64))
    {
        settings.diff_style = if mode == 0 { "unified" } else { "split" }.into();
        preferences += 1;
    }
    if let Some(depth) = fork
        .pointer("/RepositoryManager/ScanDepth")
        .and_then(serde_json::Value::as_u64)
    {
        if depth > 0 {
            settings.scan_depth = depth.min(u32::MAX as u64) as u32;
            preferences += 1;
        }
    }
    if let Some(show) = fork
        .pointer("/Workspaces/ShowInTitle")
        .and_then(serde_json::Value::as_bool)
    {
        settings.workspace_show_title = show;
        preferences += 1;
    }
    apply_tools(settings, text, &mut preferences);
    let repositories = merge_repositories(settings, fork);
    let workspaces = merge_workspaces(settings, fork);
    assign_tab_widths(settings);
    (preferences, repositories, workspaces)
}

fn take_bool(fork: &serde_json::Value, key: &str, dest: &mut bool, count: &mut u32) {
    if let Some(value) = fork.get(key).and_then(serde_json::Value::as_bool) {
        *dest = value;
        *count += 1;
    }
}

fn take_u32(fork: &serde_json::Value, key: &str, dest: &mut u32, count: &mut u32, minimum: u64) {
    let Some(value) = fork.get(key) else { return };
    let Some(number) = value
        .as_u64()
        .or_else(|| value.as_f64().map(|item| item as u64))
    else {
        return;
    };
    if number < minimum {
        return;
    }
    *dest = number.min(u32::MAX as u64) as u32;
    *count += 1;
}

fn apply_tools(settings: &mut Settings, text: &str, count: &mut u32) {
    let tools = crate::tools::tools_in_fork_text(text);
    if let Some(tool) = tools
        .merge
        .iter()
        .find(|item| item.primary)
        .or(tools.merge.first())
    {
        settings.merge_tool_name = tool.name.clone();
        settings.merge_tool_path = tool.path.clone();
        settings.merge_tool_args = tool.args.clone();
        settings.merge_tool = compose_tool(&tool.path, &tool.args);
        *count += 1;
    }
    if let Some(tool) = tools
        .diff
        .iter()
        .find(|item| item.primary)
        .or(tools.diff.first())
    {
        settings.diff_tool_name = tool.name.clone();
        settings.diff_tool_path = tool.path.clone();
        settings.diff_tool_args = tool.args.clone();
        settings.diff_tool = compose_tool(&tool.path, &tool.args);
        *count += 1;
    }
    append_imported(&mut settings.merge_tools, &tools.merge);
    append_imported(&mut settings.diff_tools, &tools.diff);
}

fn append_imported(list: &mut Vec<ToolRecord>, imported: &[crate::tools::ExternalTool]) {
    for tool in imported {
        if list.iter().any(|item| same_tool_path(&item.path, &tool.path)) {
            continue;
        }
        let id = format!("tool-{:016x}", path_hash(&tool.path));
        list.push(ToolRecord {
            id,
            name: tool.name.clone(),
            path: tool.path.clone(),
            args: tool.args.clone(),
            extensions: Vec::new(),
            fallback: false,
        });
    }
}

fn path_hash(path: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.trim().replace('/', "\\").to_ascii_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn same_tool_path(left: &str, right: &str) -> bool {
    let norm = |value: &str| value.trim().trim_end_matches(['\\', '/']).replace('/', "\\").to_ascii_lowercase();
    !left.trim().is_empty() && norm(left) == norm(right)
}

pub(crate) fn compose_tool(path: &str, args: &str) -> String {
    let file = path.trim();
    let rest = args.trim();
    if file.is_empty() {
        return rest.to_string();
    }
    let quoted = if file.contains(' ') {
        format!("\"{file}\"")
    } else {
        file.to_string()
    };
    if rest.is_empty() {
        quoted
    } else {
        format!("{quoted} {rest}")
    }
}

fn merge_repositories(settings: &mut Settings, fork: &serde_json::Value) -> u32 {
    let Some(rows) = fork
        .pointer("/RepositoryManager/Repositories")
        .and_then(serde_json::Value::as_array)
    else {
        return 0;
    };
    let mut ordered: Vec<(String, String)> = rows
        .iter()
        .filter_map(|item| {
            let path = item
                .get("Path")
                .and_then(serde_json::Value::as_str)?
                .trim()
                .to_string();
            if path.is_empty() {
                return None;
            }
            let time = item
                .get("LastAccessTime")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string();
            Some((time, path))
        })
        .collect();
    ordered.sort_by(|left, right| right.0.cmp(&left.0));
    let imported: Vec<String> = ordered.into_iter().map(|(_, path)| path).collect();
    let count = unique_paths(&imported);
    let roots = string_list(fork.pointer("/RepositoryManager/SourceDirectories"));
    settings.source_directories = merge_paths(&roots, &settings.source_directories);
    settings.recent = merge_paths(&imported, &settings.recent);
    count
}

fn merge_workspaces(settings: &mut Settings, fork: &serde_json::Value) -> u32 {
    let Some(rows) = fork
        .pointer("/Workspaces/All")
        .and_then(serde_json::Value::as_array)
    else {
        return 0;
    };
    let mut count = 0u32;
    for item in rows {
        let Some(name) = item
            .get("Name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let repos = string_list(item.get("Repositories"));
        let active = item
            .get("ActiveRepository")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if let Some(existing) = settings
            .workspaces
            .iter_mut()
            .find(|workspace| workspace.name == name)
        {
            existing.repositories = merge_paths(&repos, &existing.repositories);
            let (tabs, selected) = open_workspace(&existing.repositories, &active);
            existing.open_tabs = tabs;
            existing.selected_tab = selected;
            existing.tabs_seeded = true;
        } else {
            let id = fresh_workspace_id(settings, name);
            let (open_tabs, selected_tab) = open_workspace(&repos, &active);
            settings.workspaces.push(WorkspaceRecord {
                id,
                name: name.to_string(),
                repositories: repos,
                open_tabs,
                selected_tab,
                tabs_seeded: true,
                tab_width: 0,
            });
        }
        count += 1;
    }
    if let Some(active_name) = fork
        .pointer("/Workspaces/ActiveWorkspace")
        .and_then(serde_json::Value::as_str)
    {
        if let Some(workspace) = settings
            .workspaces
            .iter()
            .find(|item| item.name == active_name)
        {
            settings.current_workspace = workspace.id.clone();
        }
    }
    count
}

/// More repositories share a narrower fixed tab. This is stored, not measured from the window.
fn workspace_tab_width(count: usize) -> u32 {
    match count {
        0 | 1 => 220,
        2 => 200,
        3 | 4 => 168,
        5..=8 => 140,
        9..=12 => 112,
        _ => 96,
    }
}

fn assign_tab_widths(settings: &mut Settings) -> bool {
    let mut changed = false;
    for workspace in &mut settings.workspaces {
        let count = if workspace.repositories.is_empty() {
            workspace.open_tabs.len()
        } else {
            workspace.repositories.len()
        };
        let width = workspace_tab_width(count);
        if workspace.tab_width != width {
            workspace.tab_width = width;
            changed = true;
        }
    }
    changed
}

/// Fork stores every workspace repository as an open tab and one of them as the active tab.
fn open_workspace(repos: &[String], active: &str) -> (Vec<String>, u32) {
    let selected = repos
        .iter()
        .position(|path| same_path(path, active))
        .unwrap_or(0) as u32;
    (repos.to_vec(), selected)
}

/// The first import kept only Fork's active repository in `open_tabs`.
fn repair_imported_tabs(settings: &mut Settings) -> bool {
    let mut changed = false;
    for workspace in &mut settings.workspaces {
        if workspace.tabs_seeded || !workspace.id.starts_with("fork-") {
            continue;
        }
        if workspace.open_tabs.len() < workspace.repositories.len() {
            let active = workspace.open_tabs.first().cloned().unwrap_or_default();
            let (tabs, selected) = open_workspace(&workspace.repositories, &active);
            workspace.open_tabs = tabs;
            workspace.selected_tab = selected;
        }
        workspace.tabs_seeded = true;
        changed = true;
    }
    changed
}

fn string_list(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|item| {
                    item.as_str()
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn unique_paths(paths: &[String]) -> u32 {
    merge_paths(paths, &[]).len() as u32
}

fn merge_paths(primary: &[String], extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in primary.iter().chain(extra.iter()) {
        let path = path.trim();
        if path.is_empty() || out.iter().any(|item| same_path(item, path)) {
            continue;
        }
        out.push(path.to_string());
    }
    out
}

fn same_path(left: &str, right: &str) -> bool {
    let norm = |value: &str| {
        value
            .trim()
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
            .to_ascii_lowercase()
    };
    !left.trim().is_empty() && norm(left) == norm(right)
}

fn fresh_workspace_id(settings: &Settings, name: &str) -> String {
    let base = format!("fork-{}", slug(name));
    if !settings
        .workspaces
        .iter()
        .any(|workspace| workspace.id == base)
    {
        return base;
    }
    let mut index = 2u32;
    loop {
        let id = format!("{base}-{index}");
        if !settings
            .workspaces
            .iter()
            .any(|workspace| workspace.id == id)
        {
            return id;
        }
        index += 1;
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "ws".into()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fonts_default_to_system_and_keep_existing_sizes_and_choices() {
        let defaults: super::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(defaults.ui_font, "");
        assert_eq!(defaults.code_font, "");
        assert_eq!(defaults.ui_scale, 14);
        assert!(!defaults.senior_mode);
        assert_eq!(defaults.diff_font_size, 13);
        assert_eq!(defaults.ui_font_weight, 400);
        assert_eq!(defaults.code_font_weight, 400);
        assert_eq!(defaults.commit_row_height, 30);
        assert_eq!(defaults.commit_subject_font_size, 17);
        assert_eq!(defaults.commit_author_font_size, 14);
        assert_eq!(defaults.commit_sha_font_size, 14);
        assert_eq!(defaults.commit_time_font_size, 15);
        assert_eq!(defaults.changes_row_height, 28);
        assert_eq!(defaults.changes_font_size, 14);
        assert_eq!(defaults.changes_meta_font_size, 11);
        assert_eq!(defaults.changes_indent_ch, 0.8);
        assert_eq!(defaults.detail_body_font_size, 14);
        assert_eq!(defaults.detail_tab_font_size, 13);
        assert_eq!(defaults.detail_meta_font_size, 12);
        assert_eq!(defaults.sidebar_font_size, 20);
        assert_eq!(defaults.sidebar_section_font_size, 16);
        let saved: super::Settings = serde_json::from_str(r#"{"uiScale":13,"diffFontSize":16,"uiFont":"inter","codeFont":"jetbrains-mono","uiFontWeight":500,"codeFontWeight":600}"#).unwrap();
        assert_eq!(saved.ui_scale, 13);
        let senior: super::Settings = serde_json::from_str(r#"{"seniorMode":true}"#).unwrap();
        assert!(senior.senior_mode);
        assert_eq!(saved.diff_font_size, 16);
        assert_eq!(saved.ui_font, "inter");
        assert_eq!(saved.code_font, "jetbrains-mono");
        assert_eq!(saved.ui_font_weight, 500);
        assert_eq!(saved.code_font_weight, 600);
        let decimal: super::Settings = serde_json::from_str(r#"{"changesIndentCh":0.6}"#).unwrap();
        assert!((decimal.changes_indent_ch - 0.6).abs() < f32::EPSILON);
    }

    use super::*;

    fn sample() -> (serde_json::Value, String) {
        let text = r#"{
          "FollowSystemTheme": false,
          "Theme": 1,
          "Pull_Rebase": true,
          "CommitSpellCheckingMode": 0,
          "ReferenceSpaceCharacterReplacement": "_",
          "CodeEditorFontSize": 15.0,
          "FileListMode": 1,
          "HistoryDiffLayoutMode": 1,
          "AutomaticStatusUpdateInterval": 60,
          "MergeTool": {
            "Type": "Custom",
            "ApplicationPath": "C:/Tools/merge.exe",
            "Arguments": "$LOCAL,$BASE,$REMOTE,$MERGED"
          },
          "ExternalDiffTool": {
            "Type": "Custom",
            "ApplicationPath": "C:/Tools/diff.exe",
            "Arguments": "\"$REMOTE\" \"$LOCAL\""
          },
          "RepositoryManager": {
            "SourceDirectories": ["D:/work"],
            "ScanDepth": 4,
            "Repositories": [
              { "Name": "one", "Path": "D:/work/one", "LastAccessTime": "2026-01-02T00:00:00" },
              { "Name": "two", "Path": "D:/work/two", "LastAccessTime": "2026-01-01T00:00:00" }
            ]
          },
          "Workspaces": {
            "All": [
              {
                "Name": "Blog",
                "Repositories": ["D:/work/one", "D:/work/two"],
                "ActiveRepository": "D:/work/two"
              },
              {
                "Name": "Home",
                "Repositories": ["D:/work/one"],
                "ActiveRepository": "D:/work/one"
              }
            ],
            "ActiveWorkspace": "Blog",
            "ShowInTitle": true
          }
        }"#;
        (serde_json::from_str(text).unwrap(), text.to_string())
    }

    #[test]
    fn automatic_stash_untracked_defaults_off_and_keeps_an_explicit_choice() {
        assert!(!Settings::default().autostash_include_untracked);
        assert!(!serde_json::from_str::<Settings>(r#"{"pullRebase":true}"#).unwrap().autostash_include_untracked);
        for enabled in [false, true] {
            let settings: Settings = serde_json::from_value(serde_json::json!({
                "autostashIncludeUntracked": enabled,
            })).unwrap();
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["autostashIncludeUntracked"], enabled);
            assert_eq!(serde_json::from_value::<Settings>(saved).unwrap().autostash_include_untracked, enabled);
        }
    }

    #[test]
    fn excel_auto_save_on_pull_defaults_on_and_can_be_disabled() {
        assert!(Settings::default().excel_auto_save_on_pull);
        assert!(serde_json::from_str::<Settings>(r#"{}"#).unwrap().excel_auto_save_on_pull);
        assert!(!serde_json::from_str::<Settings>(r#"{"excelAutoSaveOnPull":false}"#).unwrap().excel_auto_save_on_pull);
    }

    #[test]
    fn excel_merge_focus_mode_defaults_on_and_can_be_disabled() {
        assert!(Settings::default().excel_merge_focus_mode);
        assert!(serde_json::from_str::<Settings>(r#"{}"#).unwrap().excel_merge_focus_mode);
        assert!(!serde_json::from_str::<Settings>(r#"{"excelMergeFocusMode":false}"#).unwrap().excel_merge_focus_mode);
    }

    #[test]
    fn sync_dialogs_default_on_and_can_be_turned_off_independently() {
        let defaults: Settings = serde_json::from_str("{}").unwrap();
        assert!(defaults.fetch_dialogs && defaults.pull_dialogs && defaults.push_dialogs);
        let settings: Settings =
            serde_json::from_str(r#"{"fetchDialogs":false,"pullDialogs":true,"pushDialogs":false}"#).unwrap();
        assert!(!settings.fetch_dialogs);
        assert!(settings.pull_dialogs);
        assert!(!settings.push_dialogs);
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["fetchDialogs"], false);
        assert_eq!(saved["pullDialogs"], true);
        assert_eq!(saved["pushDialogs"], false);
    }

    #[test]
    fn missing_commit_type_stays_feat() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.commit_type, "feat");
    }

    #[test]
    fn shortcuts_default_to_builtin_and_keep_custom_bindings() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.shortcuts.is_empty());
        let settings: Settings = serde_json::from_str(r#"{"shortcuts":{"launch":["Ctrl+J","Ctrl+P"],"search":[]}}"#).unwrap();
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["shortcuts"]["launch"], serde_json::json!(["Ctrl+J", "Ctrl+P"]));
        assert_eq!(saved["shortcuts"]["search"], serde_json::json!([]));
        assert_eq!(serde_json::from_value::<Settings>(saved).unwrap().shortcuts, settings.shortcuts);
    }

    #[test]
    fn operation_observer_defaults_on_and_keeps_an_explicit_opt_out() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.flow_auto_open);
        assert!(Settings::default().flow_auto_open);
        let settings: Settings = serde_json::from_str(r#"{"flowAutoOpen":false}"#).unwrap();
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["flowAutoOpen"], false);
        assert!(!serde_json::from_value::<Settings>(saved).unwrap().flow_auto_open);
    }

    #[test]
    fn operation_observer_auto_close_defaults_off_and_keeps_an_explicit_choice() {
        let settings: Settings = serde_json::from_str(r#"{"flowAutoOpen":true}"#).unwrap();
        assert!(!settings.flow_auto_close);
        assert!(!Settings::default().flow_auto_close);
        for enabled in [false, true] {
            let settings: Settings = serde_json::from_value(serde_json::json!({
                "flowAutoClose": enabled,
            })).unwrap();
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["flowAutoClose"], enabled);
            assert_eq!(serde_json::from_value::<Settings>(saved).unwrap().flow_auto_close, enabled);
        }
    }

    #[test]
    fn missing_ai_language_defaults_to_chinese() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.ai_language, "zh");
    }

    #[test]
    fn ai_reasoning_effort_defaults_to_medium_and_round_trips() {
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.ai_reasoning_effort, ReasoningEffort::Medium);
        assert_eq!(Settings::default().ai_reasoning_effort, ReasoningEffort::Medium);
        for (value, effort) in [("low", ReasoningEffort::Low), ("medium", ReasoningEffort::Medium), ("high", ReasoningEffort::High)] {
            let settings: Settings = serde_json::from_value(serde_json::json!({ "aiReasoningEffort": value })).unwrap();
            assert_eq!(settings.ai_reasoning_effort, effort);
            assert_eq!(serde_json::to_value(settings).unwrap()["aiReasoningEffort"], value);
        }
        let unknown: Settings = serde_json::from_str(r#"{"aiReasoningEffort":"unknown"}"#).unwrap();
        assert_eq!(unknown.ai_reasoning_effort, ReasoningEffort::Medium);
    }

    #[test]
    fn settings_keep_custom_commit_types() {
        let settings: Settings = serde_json::from_str(
            r##"{"commitTypes":[{"name":"ui","color":"#123456","label":"界面"},{"name":"feat"}]}"##,
        )
        .unwrap();
        assert_eq!(settings.commit_types.len(), 2);
        assert_eq!(settings.commit_types[0].name, "ui");
        assert_eq!(settings.commit_types[0].color, "#123456");
        assert_eq!(settings.commit_types[0].label, "界面");
        assert_eq!(settings.commit_types[1].name, "feat");
        assert!(settings.commit_types[1].label.is_empty());
        assert!(Settings::default().commit_types.is_empty());
    }

    #[test]
    fn missing_silent_install_defaults_on_and_keeps_an_explicit_opt_out() {
        assert!(serde_json::from_str::<Settings>("{}").unwrap().silent_install);
        assert!(Settings::default().silent_install);
        let settings: Settings = serde_json::from_str(r#"{"silentInstall":false}"#).unwrap();
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["silentInstall"], false);
        assert!(!serde_json::from_value::<Settings>(saved).unwrap().silent_install);
    }

    #[test]
    fn missing_features_intro_counts_as_seen() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.features_intro, "seen");
    }

    #[test]
    fn missing_onboarding_counts_as_seen() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.onboarding, "seen");
    }

    #[test]
    fn branch_status_labels_default_off_and_preserve_an_explicit_choice() {
        assert!(!Settings::default().show_branch_status_labels);
        assert!(!serde_json::from_str::<Settings>("{}").unwrap().show_branch_status_labels);
        let settings: Settings = serde_json::from_str(r#"{"showBranchStatusLabels":true}"#).unwrap();
        let saved = serde_json::to_value(&settings).unwrap();
        assert!(serde_json::from_value::<Settings>(saved).unwrap().show_branch_status_labels);
    }

    #[test]
    fn missing_conflict_preview_defaults_off_and_keeps_an_explicit_choice() {
        assert!(!serde_json::from_str::<Settings>("{}").unwrap().show_conflict_preview);
        assert!(!Settings::default().show_conflict_preview);
        let settings: Settings = serde_json::from_str(r#"{"showConflictPreview":true}"#).unwrap();
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["showConflictPreview"], true);
        assert!(serde_json::from_value::<Settings>(saved).unwrap().show_conflict_preview);
    }

    #[test]
    fn maps_fork_settings_without_touching_secrets() {
        let mut settings = Settings::default();
        settings.github_token = "secret".into();
        settings.ai_api_key = "key".into();
        settings.window_width = 1400;
        settings.commands = vec![CommandRecord {
            id: "cmd-1".into(),
            name: "Open".into(),
            target: "repository".into(),
            command: "echo hi".into(),
            prompt: String::new(),
            shared: true,
            repo: String::new(),
        }];
        settings.recent = vec!["D:/keep".into()];
        settings.workspaces = vec![WorkspaceRecord {
            id: "ws-1".into(),
            name: "Blog".into(),
            repositories: vec!["D:/work/old".into()],
            open_tabs: vec!["D:/work/old".into()],
            selected_tab: 0,
            tabs_seeded: false,
            tab_width: 0,
        }];
        let (value, text) = sample();
        let (preferences, repositories, workspaces) = apply_fork(&mut settings, &value, &text);
        assert!(preferences >= 8, "{preferences}");
        assert_eq!(repositories, 2);
        assert_eq!(workspaces, 2);
        assert_eq!(settings.theme, "dark");
        assert_eq!(settings.diff_font_size, 15);
        assert_eq!(settings.branch_space, "_");
        assert_eq!(settings.spell_checking, "disable");
        assert_eq!(settings.file_layout, "tree");
        assert!(settings.tree_files);
        assert_eq!(settings.diff_style, "split");
        assert_eq!(settings.status_interval, 60);
        assert_eq!(settings.scan_depth, 4);
        assert!(settings.pull_rebase);
        assert!(settings.workspace_show_title);
        assert_eq!(settings.merge_tool_args, "{ours},{base},{theirs},{working}");
        assert!(settings.diff_tool_args.find("{right}") < settings.diff_tool_args.find("{left}"));
        assert_eq!(settings.github_token, "secret");
        assert_eq!(settings.ai_api_key, "key");
        assert_eq!(settings.window_width, 1400);
        assert_eq!(settings.commands.len(), 1);
        assert_eq!(settings.workspaces.len(), 2);
        assert_eq!(settings.workspaces[0].id, "ws-1");
        assert_eq!(
            settings.workspaces[0].open_tabs,
            vec![
                "D:/work/one".to_string(),
                "D:/work/two".to_string(),
                "D:/work/old".to_string()
            ]
        );
        assert_eq!(settings.workspaces[0].selected_tab, 1);
        assert!(settings.workspaces[0].tabs_seeded);
        assert_eq!(settings.workspaces[0].tab_width, 168);
        assert_eq!(settings.workspaces[1].tab_width, 220);
        assert!(settings.workspaces[0]
            .repositories
            .iter()
            .any(|path| path.ends_with("old")));
        assert!(settings.workspaces[0]
            .repositories
            .iter()
            .any(|path| path.ends_with("two")));
        assert_eq!(
            settings.workspaces[1].open_tabs,
            vec!["D:/work/one".to_string()]
        );
        assert_eq!(settings.current_workspace, "ws-1");
        assert!(settings.recent.iter().any(|path| path.ends_with("one")));
        assert!(settings.recent.iter().any(|path| path == "D:/keep"));
        assert!(settings
            .source_directories
            .iter()
            .any(|path| same_path(path, "D:/work")));
        let again = apply_fork(&mut settings, &value, &text);
        assert_eq!(again.2, 2);
        assert_eq!(settings.workspaces.len(), 2);
        assert_eq!(settings.workspaces[0].open_tabs.len(), 3);
    }

    #[test]
    fn repairs_imported_workspace_that_only_kept_the_active_tab() {
        let mut settings = Settings::default();
        settings.workspaces = vec![
            WorkspaceRecord {
                id: "fork-blog".into(),
                name: "Blog".into(),
                repositories: vec!["D:/a".into(), "D:/b".into()],
                open_tabs: vec!["D:/b".into()],
                selected_tab: 0,
                tabs_seeded: false,
                tab_width: 0,
            },
            WorkspaceRecord {
                id: "ws-1".into(),
                name: "work".into(),
                repositories: vec!["D:/a".into(), "D:/b".into()],
                open_tabs: vec!["D:/a".into()],
                selected_tab: 0,
                tabs_seeded: false,
                tab_width: 0,
            },
        ];
        assert!(repair_imported_tabs(&mut settings));
        assert_eq!(
            settings.workspaces[0].open_tabs,
            vec!["D:/a".to_string(), "D:/b".to_string()]
        );
        assert_eq!(settings.workspaces[0].selected_tab, 1);
        assert!(settings.workspaces[0].tabs_seeded);
        assert_eq!(settings.workspaces[1].open_tabs, vec!["D:/a".to_string()]);
        settings.workspaces[0].open_tabs = vec!["D:/a".into()];
        assert!(!repair_imported_tabs(&mut settings));
        assert_eq!(settings.workspaces[0].open_tabs, vec!["D:/a".to_string()]);
    }

    #[test]
    fn follow_system_theme_wins() {
        let mut settings = Settings::default();
        apply_fork(
            &mut settings,
            &serde_json::json!({"FollowSystemTheme": true, "Theme": 1}),
            "{}",
        );
        assert_eq!(settings.theme, "system");
    }

    struct TempSettings {
        dir: std::path::PathBuf,
        path: std::path::PathBuf,
        previous_secrets: Option<std::ffi::OsString>,
        previous_settings: Option<std::ffi::OsString>,
    }

    impl TempSettings {
        fn new() -> Self {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let dir = std::env::temp_dir().join(format!("awegit-settings-{nanos}-{}", std::process::id()));
            let secrets = dir.join("secrets");
            std::fs::create_dir_all(&secrets).unwrap();
            let previous_secrets = std::env::var_os("AWEGIT_SECRET_DIR");
            unsafe { std::env::set_var("AWEGIT_SECRET_DIR", &secrets) };
            let path = dir.join("settings.json");
            let previous_settings = std::env::var_os("AWEGIT_SETTINGS");
            unsafe { std::env::set_var("AWEGIT_SETTINGS", &path) };
            Self { dir, path, previous_secrets, previous_settings }
        }
    }

    impl Drop for TempSettings {
        fn drop(&mut self) {
            match self.previous_secrets.take() {
                Some(value) => unsafe { std::env::set_var("AWEGIT_SECRET_DIR", value) },
                None => unsafe { std::env::remove_var("AWEGIT_SECRET_DIR") },
            }
            match self.previous_settings.take() {
                Some(value) => unsafe { std::env::set_var("AWEGIT_SETTINGS", value) },
                None => unsafe { std::env::remove_var("AWEGIT_SETTINGS") },
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn sample_settings() -> Settings {
        let mut settings = Settings::default();
        settings.theme = "dark".into();
        settings.github_token = "secret".into();
        settings.commit_type = "fix".into();
        settings
    }

    #[test]
    fn appearance_defaults_to_apple_and_preserves_saved_choices() {
        let dir = TempSettings::new();
        assert_eq!(load_at(&dir.path).unwrap().theme, "apple");
        for theme in ["apple", "light", "dark", "system"] {
            let mut settings = Settings::default();
            settings.theme = theme.into();
            save_at(&dir.path, &settings).unwrap();
            assert_eq!(load_at(&dir.path).unwrap().theme, theme);
        }
    }

    #[test]
    fn settings_interrupted_temp_write_keeps_the_last_good_file() {
        let dir = TempSettings::new();
        let settings = sample_settings();
        save_at(&dir.path, &settings).unwrap();
        std::fs::write(sibling(&dir.path, ".tmp"), b"{").unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.github_token, "secret");
        assert!(loaded.recovery_notice.is_empty());
    }

    #[test]
    fn backup_copies_the_settings_file_without_secrets() {
        let dir = TempSettings::new();
        save_at(&dir.path, &sample_settings()).unwrap();
        let target = dir.dir.join("backups").join(backup_name("2026-11-25"));
        assert_eq!(target.file_name().unwrap(), "awegit-settings-2026-11-25.json");
        backup_to(&target).unwrap();
        let text = std::fs::read_to_string(&target).unwrap();
        assert!(text.contains("\"theme\": \"dark\""), "{text}");
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn backup_needs_a_saved_settings_file() {
        let dir = TempSettings::new();
        let target = dir.dir.join("missing.json");
        assert!(backup_to(&target).is_err());
        assert!(!target.exists());
    }

    #[test]
    fn window_bounds_save_keeps_accounts_and_other_fields() {
        let dir = TempSettings::new();
        let mut settings = sample_settings();
        settings.accounts.push(Account {
            id: "acct-1".into(),
            forge: "github".into(),
            label: "work".into(),
            token: "token-1".into(),
            host: "github.com".into(),
            client_id: String::new(),
            login: "octo".into(),
            name: "Octo".into(),
            email: String::new(),
            avatar_url: String::new(),
            default_for_host: true,
        });
        save_at(&dir.path, &settings).unwrap();
        save_window_bounds(1400, 900, 12, 34).unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.window_width, 1400);
        assert_eq!(loaded.window_height, 900);
        assert_eq!(loaded.window_x, 12);
        assert_eq!(loaded.window_y, 34);
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.accounts.len(), 1);
        assert_eq!(loaded.accounts[0].id, "acct-1");
        assert_eq!(loaded.accounts[0].token, "token-1");
    }

    #[test]
    fn settings_empty_and_invalid_files_restore_the_backup() {
        let dir = TempSettings::new();
        save_at(&dir.path, &sample_settings()).unwrap();
        assert!(sibling(&dir.path, ".bak").is_file());

        std::fs::write(&dir.path, b"").unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.github_token, "secret");
        assert_eq!(loaded.recovery_notice, "recovered-backup");
        assert!(std::fs::read_to_string(&dir.path).unwrap().contains("dark"));
        assert!(!std::fs::read_to_string(&dir.path).unwrap().contains("recoveryNotice"));

        std::fs::write(&dir.path, b"{nope").unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.commit_type, "fix");
        assert_eq!(loaded.recovery_notice, "recovered-backup");
    }

    #[test]
    fn recent_workspace_settings_default_and_round_trip() {
        let legacy: super::Settings = serde_json::from_str(r#"{"recent":["repo-a"]}"#).unwrap();
        assert_eq!(legacy.recent_workspace_limit, 5);
        assert!(legacy.recent_repo_pins.is_empty());
        assert_eq!(legacy.recent, ["repo-a"]);

        let dir = TempSettings::new();
        let mut settings = legacy;
        settings.recent_workspace_limit = 14;
        settings.recent_repo_pins.push(super::RecentRepoPin { id: "repo-b".into(), path: "Repo-B".into() });
        save_at(&dir.path, &settings).unwrap();
        let saved = load_at(&dir.path).unwrap();
        assert_eq!(saved.recent_workspace_limit, 14);
        assert_eq!(saved.recent_repo_pins.len(), 1);
        assert_eq!(saved.recent_repo_pins[0].id, "repo-b");
        assert_eq!(saved.recent_repo_pins[0].path, "Repo-B");
    }

    #[test]
    fn settings_old_fields_survive_and_gain_a_schema() {
        let dir = TempSettings::new();
        std::fs::write(&dir.path, r#"{"theme":"dark","githubToken":"abc","commitType":"fix"}"#).unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.github_token, "abc");
        assert_eq!(loaded.commit_type, "fix");
        assert_eq!(loaded.schema, SETTINGS_SCHEMA);
        assert!(loaded.recovery_notice.is_empty());
        let disk = std::fs::read_to_string(&dir.path).unwrap();
        assert!(disk.contains(&format!("\"schema\": {SETTINGS_SCHEMA}")), "{disk}");
        assert!(!disk.contains("abc"), "{disk}");
        let again = load_at(&dir.path).unwrap();
        assert!(again.recovery_notice.is_empty());
        assert_eq!(again.github_token, "abc");
    }

    #[test]
    fn settings_old_terminal_clis_migrate_to_presets_at_the_new_schema() {
        let dir = TempSettings::new();
        std::fs::write(&dir.path, r#"{"schema":1,"terminalClis":["codex","claude"]}"#).unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.schema, SETTINGS_SCHEMA);
        assert!(loaded.terminal_clis.iter().any(|cli| cli.id == "codex"));
        let disk: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&dir.path).unwrap()).unwrap();
        assert_eq!(disk["schema"], SETTINGS_SCHEMA as u64);
        assert!(disk["terminalClis"][0].is_object(), "{disk}");
    }

    #[test]
    fn settings_schema_3_adds_ccswitch_clis_once_and_keeps_an_empty_list() {
        let dir = TempSettings::new();
        std::fs::write(
            &dir.path,
            r#"{"schema":2,"terminalClis":[
                {"id":"grok","name":"My Grok","path":"grok"},
                {"id":"kimi","name":"Kimi CLI","path":"kimi"},
                {"id":"copilot","name":"GitHub Copilot","path":"copilot"},
                {"id":"mine","name":"Mine","path":"C:/tools/mine.exe"}
            ]}"#,
        )
        .unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.schema, SETTINGS_SCHEMA);
        let presets = crate::tools::default_terminal_clis();
        let mut expected = vec!["grok".to_string(), "kimi".into(), "copilot".into(), "mine".into()];
        for preset in &presets {
            if !expected.iter().any(|id| id == &preset.id) {
                expected.push(preset.id.clone());
            }
        }
        let ids: Vec<_> = loaded.terminal_clis.iter().map(|cli| cli.id.clone()).collect();
        assert_eq!(ids, expected);
        let name = |id: &str| loaded.terminal_clis.iter().find(|cli| cli.id == id).unwrap().name.as_str();
        assert_eq!(name("grok"), "My Grok");
        assert_eq!(name("kimi"), "Kimi Code");
        assert_eq!(name("copilot"), "GitHub Copilot CLI");
        assert_eq!(name("mine"), "Mine");
        assert_eq!(name("openclaw"), "OpenClaw");
        assert_eq!(name("hermes"), "Hermes");
        assert_eq!(name("pi"), "Pi");
        assert_eq!(name("mcode"), "MiniMax Code");
        assert_eq!(name("dsh"), "DeepSeek Harness");
        assert_eq!(name("agy"), "Antigravity CLI");
        assert_eq!(name("omp"), "Oh My Pi");
        let again = load_at(&dir.path).unwrap();
        assert_eq!(again.terminal_clis.len(), loaded.terminal_clis.len());
        assert_eq!(again.terminal_clis.iter().filter(|cli| cli.id == "openclaw").count(), 1);

        let renamed = TempSettings::new();
        std::fs::write(
            &renamed.path,
            r#"{"schema":2,"terminalClis":[
                {"id":"grok","name":"Grok CLI","path":"grok"},
                {"id":"kimi","name":"Kimi CLI","path":"C:/kimi.exe"}
            ]}"#,
        )
        .unwrap();
        let renamed_loaded = load_at(&renamed.path).unwrap();
        assert_eq!(renamed_loaded.terminal_clis.iter().find(|cli| cli.id == "grok").unwrap().name, "Grok Build");
        assert_eq!(renamed_loaded.terminal_clis.iter().find(|cli| cli.id == "kimi").unwrap().name, "Kimi CLI");

        let empty = TempSettings::new();
        std::fs::write(&empty.path, r#"{"schema":2,"terminalClis":[]}"#).unwrap();
        let cleared = load_at(&empty.path).unwrap();
        assert!(cleared.terminal_clis.is_empty());
        assert_eq!(cleared.schema, SETTINGS_SCHEMA);
        assert!(load_at(&empty.path).unwrap().terminal_clis.is_empty());

        let kept = TempSettings::new();
        std::fs::write(&kept.path, r#"{"schema":3,"terminalClis":[{"id":"mine","name":"Mine","path":"mine"}]}"#).unwrap();
        let kept_loaded = load_at(&kept.path).unwrap();
        assert_eq!(kept_loaded.terminal_clis.len(), 1);
        assert_eq!(kept_loaded.terminal_clis[0].id, "mine");
    }

    #[test]
    fn settings_missing_agent_desktops_use_presets_without_a_schema_bump() {
        let dir = TempSettings::new();
        std::fs::write(&dir.path, r#"{"schema":2,"theme":"light"}"#).unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.schema, SETTINGS_SCHEMA);
        assert_eq!(loaded.theme, "light");
        assert!(loaded.agent_desktops.iter().any(|app| app.id == "claude-desktop"));
        assert!(loaded.agent_desktops.iter().any(|app| app.id == "cursor"));
        assert!(loaded.agent_desktops.iter().any(|app| app.id == "workbuddy"));
        assert!(loaded.agent_desktop_found.is_none());
        save_at(&dir.path, &loaded).unwrap();
        let disk: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&dir.path).unwrap()).unwrap();
        assert_eq!(disk["schema"], SETTINGS_SCHEMA as u64);
        assert!(disk["agentDesktops"].as_array().unwrap().iter().any(|app| app["id"] == "claude-desktop"));
        let mut cleared = loaded;
        cleared.agent_desktops.clear();
        cleared.agent_desktop_found = Some(BTreeMap::from([("cursor".into(), "url:cursor://".into())]));
        save_at(&dir.path, &cleared).unwrap();
        let again = load_at(&dir.path).unwrap();
        assert!(again.agent_desktops.is_empty());
        assert_eq!(again.agent_desktop_found.as_ref().and_then(|found| found.get("cursor")).map(String::as_str), Some("url:cursor://"));
    }

    #[test]
    fn agent_profile_switches_round_trip_without_losing_detection() {
        let dir = TempSettings::new();
        let mut settings = load_at(&dir.path).unwrap();
        let desktop = &mut settings.agent_desktops[0];
        let cli = &mut settings.terminal_clis[0];
        assert!(!desktop.disabled && !cli.disabled);
        desktop.disabled = true;
        cli.disabled = true;
        settings.agent_desktop_found = Some(BTreeMap::from([(desktop.id.clone(), "url:claude://".into())]));
        settings.terminal_cli_found = Some(BTreeMap::from([(cli.id.clone(), "C:/bin/claude.cmd".into())]));

        save_at(&dir.path, &settings).unwrap();
        let mut loaded = load_at(&dir.path).unwrap();
        assert!(loaded.agent_desktops[0].disabled && loaded.terminal_clis[0].disabled);
        assert_eq!(loaded.agent_desktop_found, settings.agent_desktop_found);
        assert_eq!(loaded.terminal_cli_found, settings.terminal_cli_found);

        loaded.agent_desktops[0].disabled = false;
        loaded.terminal_clis[0].disabled = false;
        save_at(&dir.path, &loaded).unwrap();
        let enabled = load_at(&dir.path).unwrap();
        assert!(!enabled.agent_desktops[0].disabled && !enabled.terminal_clis[0].disabled);
    }

    #[test]
    fn settings_corrupt_file_without_a_backup_is_kept_and_defaults_are_written() {
        let dir = TempSettings::new();
        std::fs::write(&dir.path, b"[]").unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.recovery_notice, "reset-corrupt");
        assert_eq!(loaded.theme, "apple");
        assert_eq!(loaded.github_token, "");

        let kept: Vec<_> = std::fs::read_dir(&dir.dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("settings.json.corrupt-"))
            })
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read(&kept[0]).unwrap(), b"[]");

        let disk = std::fs::read_to_string(&dir.path).unwrap();
        assert!(disk.contains("\"schema\""), "{disk}");
        assert!(!disk.contains("recoveryNotice"), "{disk}");
        let again = load_at(&dir.path).unwrap();
        assert!(again.recovery_notice.is_empty());
        assert_eq!(again.theme, "apple");
    }

    #[test]
    fn settings_corrupt_file_and_corrupt_backup_fall_back_to_defaults() {
        let dir = TempSettings::new();
        save_at(&dir.path, &sample_settings()).unwrap();
        std::fs::write(&dir.path, b"{nope").unwrap();
        std::fs::write(sibling(&dir.path, ".bak"), b"{nope").unwrap();
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.recovery_notice, "reset-corrupt");
        assert_eq!(loaded.theme, "apple");
        assert_eq!(loaded.commit_type, "feat");
        // Tokens live in the vault, so the reset keeps them.
        assert_eq!(loaded.github_token, "secret");
        assert!(sibling(&dir.path, ".bak").is_file());
    }

    #[test]
    fn settings_corrupt_file_does_not_replace_a_newer_backup() {
        let dir = TempSettings::new();
        std::fs::write(&dir.path, b"{nope").unwrap();
        let newer = r#"{"schema":99,"theme":"dark"}"#;
        std::fs::write(sibling(&dir.path, ".bak"), newer).unwrap();
        let error = load_at(&dir.path).unwrap_err();
        assert!(error.contains("99"), "{error}");
        assert_eq!(std::fs::read(&dir.path).unwrap(), b"{nope");
        assert_eq!(std::fs::read_to_string(sibling(&dir.path, ".bak")).unwrap(), newer);
    }

    #[test]
    fn settings_newer_schema_is_not_overwritten() {
        let dir = TempSettings::new();
        let original = r#"{"schema":99,"theme":"dark","githubToken":"keep"}"#;
        std::fs::write(&dir.path, original).unwrap();
        let error = load_at(&dir.path).unwrap_err();
        assert!(error.contains("99"), "{error}");
        assert_eq!(std::fs::read_to_string(&dir.path).unwrap(), original);
        let mut settings = sample_settings();
        settings.schema = 1;
        let error = save_at(&dir.path, &settings).unwrap_err();
        assert!(error.contains("99"), "{error}");
        assert_eq!(std::fs::read_to_string(&dir.path).unwrap(), original);
    }

    #[test]
    fn settings_save_does_not_persist_the_recovery_notice() {
        let dir = TempSettings::new();
        let mut settings = sample_settings();
        settings.recovery_notice = "recovered-backup".into();
        save_at(&dir.path, &settings).unwrap();
        let text = std::fs::read_to_string(&dir.path).unwrap();
        assert!(!text.contains("recoveryNotice"), "{text}");
        assert!(!text.contains("secret"), "{text}");
        assert_eq!(load_at(&dir.path).unwrap().github_token, "secret");
    }

    #[test]
    fn settings_account_tokens_leave_the_file_and_a_clear_removes_the_vault_entry() {
        let dir = TempSettings::new();
        let mut settings = sample_settings();
        settings.proxy_password = "proxy-secret".into();
        settings.ai_api_key = "ai-secret".into();
        settings.accounts.push(Account {
            id: "gh-1".into(),
            forge: "github".into(),
            label: "me".into(),
            token: "acct-secret".into(),
            host: String::new(),
            client_id: String::new(),
            login: String::new(),
            name: String::new(),
            email: String::new(),
            avatar_url: String::new(),
            default_for_host: false,
        });
        save_at(&dir.path, &settings).unwrap();
        let disk = std::fs::read_to_string(&dir.path).unwrap();
        assert!(!disk.contains("secret"), "{disk}");
        let loaded = load_at(&dir.path).unwrap();
        assert_eq!(loaded.github_token, "secret");
        assert_eq!(loaded.proxy_password, "proxy-secret");
        assert_eq!(loaded.ai_api_key, "ai-secret");
        assert_eq!(loaded.accounts[0].token, "acct-secret");
        let mut cleared = loaded;
        cleared.github_token.clear();
        cleared.accounts[0].token.clear();
        save_at(&dir.path, &cleared).unwrap();
        let again = load_at(&dir.path).unwrap();
        assert!(again.github_token.is_empty());
        assert!(again.accounts[0].token.is_empty());
        assert_eq!(again.proxy_password, "proxy-secret");
        assert_eq!(again.ai_api_key, "ai-secret");
    }
}
