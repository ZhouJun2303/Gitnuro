import { invoke } from "../perf";
import { acceptTask } from "../tasks";
import { recentWorkspaceId, type CommandRecord, type DiffLine, type ToolRecord } from "../status";
import type { ShellState } from "../shell/state.svelte";
import type { PaneId, DetachedPaneId } from "../shell/types";
import type { LabDialog, LabScene } from "./scenes";
import { previewCherrySelection } from "../shell/cherrySelection";
import { historyDiffLineMenu } from "../shell/menus";
import { beginWorktree, viewWorktreeHistory } from "../shell/worktrees";
import { beginAiMerge } from "../shell/ai-merge";

const FILL = 24;

function pad(n: number) {
  return String(n).padStart(2, "0");
}

function lines(count: number, prefix: string) {
  return Array.from({ length: count }, (_, index) => `${prefix} ${index + 1}`).join("\n");
}

const updateNotes = [
  "✨ 新功能",
  "· 提交图支持按作者过滤，分支较多时也能快速定位",
  "· 更新面板显示下载进度、速度和校验状态",
  "",
  "⚡ 体验优化",
  "· 大型差异滚动更流畅，自动换行时不再卡顿",
  "· 提交图在浅色主题下对比更清楚，配色也更柔和",
  "",
  "🐛 问题修复",
  "· 按 Delete 打开丢弃确认时默认选中确认按钮",
  "· 文件历史关闭时询问保留还是强制删除预览",
].join("\n");

const longUpdateNotes = [
  "✨ 新功能",
  "· 提交图支持按作者过滤，分支较多时也能快速定位",
  "· 更新面板显示下载进度、速度和校验状态",
  "· 支持自定义快捷键，可以用 Ctrl+P 打开快速启动",
  "· 文件历史可以为常见图片和文档格式生成版本预览",
  "· 仓库标签右键可以查看路径、类型、大小和远程地址",
  "· 还原时可以选择是否顺便提交，并预览提交说明",
  "· 关于面板显示构建时间、版本类型和当前平台",
  "· 快速启动支持中英文双向搜索，输入拼音也能找到命令",
  "· 同名仓库标签会自动补上父目录名，切换仓库时更容易区分",
  "· 偏好设置里可以查看历史预览支持的格式清单",
  "· 推送前检查会提示将要更新的远程分支和提交数量",
  "· 新仓库可以先初始化再自动打开，不用手动选择目录",
  "",
  "⚡ 体验优化",
  "· 账号头像缓存到本地，打开面板不再重复下载",
  "· 大型差异滚动更流畅，自动换行时屏幕外的行不再高亮",
  "· 拖动分隔条更跟手，窗口缩放后布局保持稳定",
  "· 文件历史的预览按钮更醒目，长路径会从中间省略",
  "· 提交图在浅色主题下对比更清楚，配色也更柔和",
  "· 拉取和刷新时先保留当前界面，完成后一次性替换",
  "· 搜索索引跟着提交数据更新，输入时不再整表重算",
  "· 更新检查失败时显示原因，可以直接重试",
  "· 暂存和取消暂存按仓库排队，连续点击不会乱序",
  "· 弹窗打开后焦点落在第一个可操作项，键盘操作更顺",
  "",
  "🐛 问题修复",
  "· 按 Delete 打开丢弃确认时默认选中确认按钮",
  "· 文件历史关闭时询问保留还是强制删除预览",
  "· 差异标题中的路径可以选中复制",
  "· 复制 Unity 预览文件名时不再带后缀",
  "· 打开文件历史时完整显示路径，长路径不再重叠",
  "· 没有工程设置时仍能预览 Unity 预设",
  "· 首次提交前取消暂存不再丢掉工作区改动",
  "· 冲突中全部暂存或空选择不再误解决冲突",
  "· 不会把同名文件误当成分支来检出",
  "· 分支与标签同名时仍可正常检出和推送",
  "· 使用旧版 Git 时也能预览变基结果",
  "· 操作失败时同时显示原因和警告",
  "· 拉取后会保留本地已删除文件的状态",
  "· 文件被短暂占用时会自动重试",
  "· 差异自动换行时文字不再互相覆盖",
  "· 长列表过滤后不再出现空白",
  "· 切换提交或仓库时不再显示过时内容",
  "· 后台加载不再抢走当前选中的文件",
].join("\n");

function fillCommandLog(shell: ShellState) {
  const now = Date.now();
  shell.commandLog = Array.from({ length: FILL }, (_, index) => {
    const n = pad(index + 1);
    return {
      id: index + 1,
      title: `git status #${n}`,
      summary: index % 5 === 0 ? "failed in lab" : "ok in lab",
      command: `git status --short # ${n}`,
      output: lines(FILL, `output ${n}`),
      ok: index % 5 !== 0,
      at: now - index * 60_000,
      source: index % 3 === 0 ? "background" as const : "user" as const,
    };
  });
}

function manyCommands(): CommandRecord[] {
  return Array.from({ length: FILL }, (_, index) => {
    const n = pad(index + 1);
    return {
      id: `lab-${n}`,
      name: `实验室命令 ${n}`,
      target: "repository",
      command: `git status --short # ${n}`,
      prompt: "",
      shared: true,
      repo: "",
    };
  });
}

function fillSourceRoots(shell: ShellState) {
  const recent = shell.settings.recent;
  const roots = recent.length >= FILL
    ? recent.slice(0, FILL)
    : Array.from({ length: FILL }, (_, index) => {
      const base = shell.settings.cloneDirectory || recent[0] || "D:\\lab";
      return `${base}\\source-${pad(index + 1)}`;
    });
  shell.settings = {
    ...shell.settings,
    sourceDirectories: roots,
    groupNames: roots.map((path, index) => `${path}\t源目录 ${pad(index + 1)}`),
  };
}

async function showChange(shell: ShellState, path: string, side: "staged" | "unstaged") {
  shell.section = "changes";
  shell.selectedSide = side;
  shell.selectedPath = path;
  await shell.loadDiff();
}

async function showHistory(shell: ShellState) {
  shell.section = "history";
  // An opening read may have been superseded as the repository scope settled.
  await shell.loadContext();
  const first = shell.commitsLive[0];
  if (first) await shell.selectCommit(first.id);
}

async function showCommitBySummary(shell: ShellState, summary: string) {
  shell.section = "history";
  await shell.loadContext();
  const target = shell.commitsLive.find((row) => row.summary === summary);
  if (target) await shell.selectCommit(target.id);
  return target;
}

async function fillSurface(shell: ShellState, id: string) {
  if (id === "operation-tasks") {
    for (const [index, state] of (["running", "queued", "verifying", "completed", "conflict", "failed", "cancelled", "blocked"] as const).entries()) {
      acceptTask({ id: `lab-task-${index}`, path: shell.repoPath() ?? "", action: "fetch", label: `git fetch origin · ${index + 1}`, targets: ["origin"], state,
        dependsOn: index === 1 ? ["lab-task-0"] : [], revision: 0, queuedMs: 12, executeMs: 240, verifyMs: 8 });
    }
    shell.openCommandLog("all");
    requestAnimationFrame(() => document.querySelector<HTMLDetailsElement>(".command-filters .task-queue")?.setAttribute("open", ""));
    return;
  }
  if (id === "sync-busy") {
    const path = shell.repoPath() ?? "";
    shell.jobs = { ...shell.jobs, [shell.jobKey(path)]: { label: "pull", percent: 42, depth: 1 } };
    return;
  }
  if (["fetch-progress", "pull-progress", "push-progress", "checkout-progress", "fetch-background-progress"].includes(id)) {
    const path = shell.repoPath() ?? "";
    const action = id.split("-")[0];
    const job = { label: shell.taskLabel(action), percent: null, depth: 1 };
    if (id === "fetch-background-progress") shell.backgroundJobs[shell.jobKey(path)] = job;
    else shell.jobs[shell.jobKey(path)] = job;
    acceptTask({ id: `lab-${id}`, path, action, label: job.label, targets: [], state: "running", dependsOn: [], revision: 0, queuedMs: 0, executeMs: 0, verifyMs: 0,
      phase: action === "fetch" ? "fetch" : ["pull", "checkout"].includes(action) ? "integration" : "operation",
      percent: action === "pull" ? 50 : action === "checkout" ? 20 : action === "push" ? 66 : 33,
      transfer: action === "push" ? { stage: "writing", percent: 42, current: 84, total: 200, throughput: "12.50 MiB | 1.25 MiB/s" } : null });
    return;
  }
  if (id === "sync-stash-conflict") {
    // Stash restoration can leave conflicts after Git's merge/rebase has ended.
    shell.progress = null;
    return;
  }
  if (id.startsWith("checkout-")) {
    shell.section = "changes";
    shell.collapsedSide = [];
    shell.sideQuery = "";
    return;
  }
  if (["changes", "stage-many", "stage-queue", "stage-dense", "pull-deleted", "pull-noop", "pull-disjoint", "unstage-initial", "stage-conflict-paths", "discard-unstaged"].includes(id)) {
    shell.section = "changes";
    if (id === "stage-many" || id === "discard-unstaged") shell.settings = { ...shell.settings, fileLayout: "tree" };
    return;
  }
  if (id === "commit-too-long" || id === "commit-no-staged") {
    shell.section = "changes";
    shell.settings = { ...shell.settings, messageHigh: 70 };
    shell.applySubject(`feat: ${id === "commit-too-long" ? "x".repeat(80) : "ready to commit"}`);
    return;
  }
  if (id === "cherry-pick-paused") {
    shell.section = "changes";
    shell.progress = "cherryPick";
    return;
  }
  if (id.startsWith("suggest-")) {
    shell.section = "changes";
    shell.prefTab = "ai";
    shell.settings.aiEnabled = id !== "suggest-disabled";
    shell.settings.aiBaseUrl = id === "suggest-no-url" ? "" : "https://example.invalid/v1";
    shell.settings.aiApiKey = "";
    if (id === "suggest-commit-message") shell.settings.aiPromptStyle = "long";
    return;
  }
  if (id === "changes-combined") {
    shell.section = "changes";
    shell.setLayout("combined");
    return;
  }
  if (id === "diff-text") return showChange(shell, "README.md", "unstaged");
  if (id === "diff-image") return showChange(shell, "art/mark.png", "unstaged");
  if (id === "diff-image-size") return showChange(shell, "art/mark.png", "unstaged");
  if (id === "diff-image-staged") return showChange(shell, "art/mark.png", "staged");
  if (id === "diff-binary") return showChange(shell, "data/sheet.xlsx", "unstaged");
  if (id === "diff-python-bytecode") return showChange(shell, "data/module.pyc", "unstaged");
  if (id === "diff-binary-large") return showChange(shell, "data/large.pak", "unstaged");
  if (id === "diff-excel") return showChange(shell, "data/report.xlsx", "unstaged");
  if (id === "diff-excel-added") return showChange(shell, "data/new-report.xlsx", "unstaged");
  if (id === "diff-excel-large") return showChange(shell, "data/large-report.xlsx", "unstaged");
  if (id === "diff-rename") return showChange(shell, "src/renamed.txt", "staged");
  if (id === "diff-long") return showChange(shell, "notes/long.txt", "unstaged");
  if (id === "diff-wrap") {
    shell.settings = { ...shell.settings, diffWordWrap: true };
    return showChange(shell, "notes/wrap.txt", "unstaged");
  }
  if (id === "diff-wrap-unified") {
    shell.settings = { ...shell.settings, diffWordWrap: true, diffStyle: "unified" };
    return showChange(shell, "notes/wrap.txt", "unstaged");
  }
  if (id === "diff-toolbar") return showChange(shell, "README.md", "unstaged");
  if (id === "diff-whole-file") {
    shell.settings = { ...shell.settings, showEntireFile: true };
    return showChange(shell, "README.md", "unstaged");
  }
  if (id === "diff-line-menu") {
    await showChange(shell, "README.md", "unstaged");
    const header = shell.diffLines.findIndex((line) => line.kind === "hunk");
    shell.menu = { x: 320, y: 150, items: shell.diffLineMenu(Math.max(header, 0)) };
    return;
  }
  if (id === "history" || id === "commit" || id === "history-remote" || id === "refspecs-patches") return showHistory(shell);
  if (id === "history-baseline" || id === "history-baseline-details") {
    await showHistory(shell);
    const base = shell.commitsLive[1] ?? shell.commitsLive[0];
    if (base) await shell.loadBaseline(base);
    if (id === "history-baseline-details") {
      const file = shell.commitFiles.find((item) => item.path)?.path;
      if (file) await shell.openBaselineFileHistory(file);
    }
    return;
  }
  if (id === "history-baseline-filter") {
    await showHistory(shell);
    const base = shell.commitsLive[1] ?? shell.commitsLive[0];
    if (base) await shell.loadBaseline(base);
    shell.baselineFilterOpen = true;
    return;
  }
  if (id === "history-baseline-window") {
    await showHistory(shell);
    const base = shell.commitsLive[1] ?? shell.commitsLive[0];
    if (base) await shell.loadBaseline(base);
    return;
  }
  if (id === "history-baseline-menu") {
    await showHistory(shell);
    const base = shell.commitsLive[1] ?? shell.commitsLive[0];
    if (base) shell.menu = { x: 320, y: 120, items: shell.commitMenu(base) };
    return;
  }
  if (id === "history-baseline-line-menu") {
    const cursor = editorFixtures().find((tool) => tool.name === "Cursor");
    shell.settings = { ...shell.settings, editorTools: cursor ? [{ ...cursor, extensions: [], fallback: true }] : editorFixtures() };
    await showHistory(shell);
    const base = shell.commitsLive[1] ?? shell.commitsLive[0];
    if (base) await shell.loadBaseline(base);
    const changedLine = (list: DiffLine[]) => list.findIndex((line) => line.kind === "add" || line.kind === "delete");
    const paths = shell.commitFiles.map((item) => item.path);
    let file: string | null = null;
    let lines: DiffLine[] = [];
    for (const path of paths) {
      if (path !== shell.historyFile) await shell.selectBaselineFile(path);
      const next = shell.patchOf(path)?.lines ?? [];
      if (changedLine(next) >= 0) {
        file = path;
        lines = next;
        break;
      }
    }
    const changed = changedLine(lines);
    if (file && changed >= 0) {
      const items = historyDiffLineMenu(shell, file, changed);
      shell.menu = { x: 320, y: 150, items };
      shell.submenu = { x: 720, y: 150, items: items[0]?.children ?? [] };
    }
    return;
  }
  if (id.startsWith("pane-max-")) {
    await showHistory(shell);
    shell.toggleMaximizedPane(id.slice("pane-max-".length) as PaneId);
    return;
  }
  if (id.startsWith("pane-window-")) {
    await showHistory(shell);
    await shell.toggleDetachedPane(id.slice("pane-window-".length) as DetachedPaneId);
    return;
  }
  if (id === "commit-tab-sticky") {
    await showHistory(shell);
    await shell.openHistoryTab("changes");
    const second = shell.commitsLive[1];
    if (second) await shell.selectCommit(second.id);
    return;
  }
  if (id === "history-graph") {
    const merge = await showCommitBySummary(shell, "merge graph");
    if (merge) shell.scrollToCommit(merge.id);
    return;
  }
  if (id === "history-multiselect" || id === "cherry-many-confirm") {
    await showHistory(shell);
    const commits = shell.commitsLive.slice(0, 3);
    shell.commitSelection.ids = new Set(commits.map((commit) => commit.id));
    if (id === "cherry-many-confirm") previewCherrySelection(shell, commits, false);
    return;
  }
  if (id === "commit-binary") {
    await showCommitBySummary(shell, "add the large pak");
    await shell.openHistoryTab("changes");
    return;
  }
  if (id === "commit-excel") {
    await showCommitBySummary(shell, "update the report");
    await shell.openHistoryTab("changes");
    return;
  }
  if (id === "commit-excel-inline") {
    await showCommitBySummary(shell, "update the report");
    shell.togglePatch("data/report.xlsx");
    return;
  }
  if (id === "commit-long-ref") {
    await showCommitBySummary(shell, "record the graph branch");
    return;
  }
  if (id === "commit-filter") {
    await showCommitBySummary(shell, "add lab submodules");
    shell.searchOpen.detail = true;
    shell.detailQuery = "libs/";
    return;
  }
  if (id === "tree") {
    await showHistory(shell);
    await shell.openHistoryTab("tree");
    return;
  }
  if (id === "commit-deleted-file") {
    await shell.openHistoryTab("changes");
    await showCommitBySummary(shell, "delete Unity metadata");
    return;
  }
  if (id === "search") {
    shell.commitSearch = "topic";
    shell.showSideSearch();
    shell.queueCommitSearch();
    return;
  }
  if (id === "file-history") {
    await shell.showFileHistory("README.md");
    return;
  }
  if (id === "file-history-unity") {
    const file = new URLSearchParams(window.location.search).get("file") || "Assets/Prefabs/UIChapter.prefab";
    await shell.showFileHistory(file);
    return;
  }
  if (id === "file-history-excel") {
    await shell.showFileHistory("data/sheet.xlsx");
    return;
  }
  if (id === "file-history-excel-diff") {
    await shell.showFileHistory("data/report.xlsx");
    return;
  }
  if (id === "file-history-image") {
    await shell.showFileHistory(new URLSearchParams(window.location.search).get("file") || "art/mark.png");
    return;
  }
  if (id === "commit-image") {
    await shell.showFileHistory("art/mark.png");
    shell.historyFilter = "";
    shell.historyDetailHeight = 480;
    await shell.openHistoryTab("changes");
    return;
  }
  if (id === "commit-changes-long") {
    const commit = await showCommitBySummary(shell, "wrap note");
    if (commit) {
      await shell.openHistoryTab("changes");
      shell.selectChangeFile("notes/wrap.txt");
    }
    return;
  }
  if (id === "history-branches") {
    shell.section = "history";
    shell.collapsedSide = [];
    shell.graphBranches = ["main", "topic"];
    shell.allBranches = false;
    await shell.loadContext();
    return;
  }
  if (id === "history-gone-upstream") {
    shell.section = "history";
    shell.collapsedSide = [];
    shell.graphBranches = ["Dev/EnterFast_2026_10_27"];
    shell.allBranches = false;
    await shell.loadContext();
    return;
  }
  if (id === "blob") {
    shell.blobFile = "README.md";
    shell.blobRev = "HEAD";
    await shell.loadBlobPane();
    return;
  }
  if (id === "sidebar" || id === "branch-sync") {
    shell.collapsedSide = [];
    shell.sideQuery = "";
    return;
  }
  if (id === "tag-order") {
    shell.collapsedSide = ["branches", "remotes", "stashes", "submodules", "worktrees"];
    shell.sideQuery = "";
    if (shell.refs) shell.refs = { ...shell.refs, hiddenRefs: [], expandedGroups: ["tag:release", "tag:archive"] };
    return;
  }
  if (id === "vertical-tabs") {
    shell.settings = { ...shell.settings, verticalTabs: true };
    return;
  }
  if (id === "workspace-recent") {
    shell.settings.verticalTabs = false;
    await shell.switchWorkspace(recentWorkspaceId);
    return;
  }
  if (id === "missing-workspace") {
    const layout = await invoke<{ full: string }>("lab_layout");
    const missing = "D:\\MyGit\\TestNewR";
    const live = layout.full;
    shell.settings = {
      ...shell.settings,
      verticalTabs: false,
      currentWorkspace: "lab-missing",
      workspaces: [
        { id: "lab-missing", name: "缺失", repositories: [missing, live], openTabs: [missing, live], selectedTab: 1, tabsSeeded: true },
        { id: "lab-only-missing", name: "仅缺失", repositories: [missing], openTabs: [missing], selectedTab: 0, tabsSeeded: true },
        { id: "lab-intact", name: "完好", repositories: [live], openTabs: [live], selectedTab: 0, tabsSeeded: true },
      ],
    };
    shell.repos = [missing, live];
    return;
  }
  if (id === "workspace-tabs" || id === "workspace-tabs-many") {
    const layout = await invoke<{ full: string; even: string; ahead: string; behind: string; unity: string; recentList: string }>("lab_layout");
    shell.settings.verticalTabs = false;
    shell.repos = id === "workspace-tabs"
      ? [layout.full, layout.even, layout.ahead, layout.behind, layout.unity]
      : [...new Set([layout.full, ...layout.recentList.split(/\r?\n/).filter(Boolean)])];
    if (id === "workspace-tabs") shell.settings.tabLabels = shell.pairSetting(shell.settings.tabLabels, layout.ahead, "AweGit-performance-branch");
    return;
  }
  if (id === "tab-copy-path" || id === "tab-repo-info") {
    const layout = await invoke<{ full: string; even: string }>("lab_layout");
    shell.settings.verticalTabs = false;
    shell.repos = [layout.full, layout.even];
    shell.settings.tabLabels = shell.pairSetting(shell.settings.tabLabels, layout.even, "MyTest");
    return;
  }
  if (id === "tab-same-name") {
    const layout = await invoke<{ full: string; duplicate: string }>("lab_layout");
    shell.settings.verticalTabs = false;
    shell.repos = [layout.full, layout.duplicate];
    return;
  }
  if (id === "picker") {
    await shell.toggleRepoPicker();
    return;
  }
  if (id === "picker-truncated") {
    await shell.toggleRepoPicker();
    shell.repoScanTruncated = true;
    return;
  }
  if (id === "commands") {
    fillCommandLog(shell);
    shell.commandPick = 1;
    shell.openCommandLog();
    return;
  }
  if (id === "commands-errors") {
    fillCommandLog(shell);
    // Saved errors keep their own id counter, so a stale command id can happen to match one.
    shell.errorLog = Array.from({ length: 80 }, (_, index) => ({
      id: 80 - index,
      at: Date.now() - index * 60_000,
      title: `lab error ${index + 1}`,
      text: `lab error text ${index + 1}`,
      command: "",
    }));
    shell.errorSeq = 80;
    shell.unseenErrors = 1;
    shell.commandPick = 1;
    shell.openCommandLog();
    return;
  }
  if (id === "commands-file-access" || id === "commands-file-access-unknown") {
    const unknown = id.endsWith("-unknown");
    const output = [
      "Git operation failed: the following files could not be updated.",
      "",
      "File: art/角色 source.psd",
      "Cause: File is in use (locked by another process).",
      "In use by: Image Editor (PID 123)",
      ...(unknown ? ["", "File: data/cache.db", "Cause: Possible file lock, read-only attribute, or insufficient permissions; no holding process was identified."] : []),
      "",
      "How to release access:",
      "1. Save your work and close the affected files in the programs using them. If a lock remains, fully quit those programs.",
      "2. If a listed program remains running, check its PID in Task Manager > Details. End only that process, after saving your work.",
      ...(unknown ? ["3. To find an unidentified holder, open Resource Monitor > CPU > Associated Handles and search for the file name. Also check the file's read-only attribute and your write permissions."] : []),
      `${unknown ? 4 : 3}. After releasing access, refresh the repository status. If a Git operation is still in progress, continue that operation; otherwise retry the failed action.`,
      "error: unable to unlink old 'art/角色 source.psd': Invalid argument",
      ...(unknown ? ["error: unable to create file data/cache.db: Permission denied"] : []),
    ].join("\n");
    shell.commandLog = [];
    shell.errorLog = [];
    shell.recordCommand("merge", { title: "Merge branch", command: "git merge --ff-only other" }, output, false, "user");
    shell.actionError = output;
    shell.openCommandLog("errors");
    return;
  }
  if (id === "notes") {
    shell.notices = Array.from({ length: FILL }, (_, index) => {
      const n = pad(index + 1);
      return {
        id: `lab-${n}`,
        title: `实验室通知 ${n}`,
        url: `https://example.com/lab/notice/${n}`,
        unread: index % 2 === 0,
      };
    });
    shell.forgeOpen = "notes";
    return;
  }
  if (id === "pulls") {
    shell.pulls = Array.from({ length: FILL }, (_, index) => {
      const n = pad(index + 1);
      return {
        title: `实验室拉取请求 ${n}`,
        author: `lab-${n}`,
        branch: `feat/${n}`,
        url: `https://example.com/lab/pull/${n}`,
      };
    });
    shell.forgeOpen = "pulls";
    return;
  }
  if (id === "launch") {
    shell.launchMode = "commands";
    shell.launch = "";
    shell.launchOpen = true;
    return;
  }
  if (id === "launch-files") {
    shell.launchMode = "files";
    shell.launch = "";
    await shell.loadLaunchFiles();
    shell.launchOpen = true;
    return;
  }
  if (id === "perf") {
    window.dispatchEvent(new CustomEvent("awegit-perf", { detail: { open: true } }));
    return;
  }
  if (id === "conflict") return showChange(shell, "src/both-sides.ts", "unstaged");
  if (id === "conflict-preview" || id === "conflict-preview-compact") {
    shell.settings = {
      ...shell.settings,
      showConflictPreview: true,
      ...(id === "conflict-preview-compact" ? { verticalTabs: false } : {}),
    };
    if (id === "conflict-preview-compact") shell.changesWidth = 650;
    return showChange(shell, id === "conflict-preview" ? "src/both-sides.ts" : "src/many-hunks.ts", "unstaged");
  }
  if (id === "conflict-compact") {
    shell.sidebarCollapsed = false;
    shell.sidebarWidth = 280;
    shell.changesWidth = 650;
    shell.settings.verticalTabs = false;
    shell.settings.mergeTools = mergeFixtures();
    return showChange(shell, "data/sheet.xlsx", "unstaged");
  }
  if (id === "conflict-batch") {
    shell.section = "changes";
    shell.picked = [];
    return;
  }
  if (id === "bisect") {
    await shell.loadFacts(true, false);
    return;
  }
  if (id === "ignored") {
    shell.section = "changes";
    shell.showIgnored = true;
    await shell.loadFacts(true, true);
    return;
  }
  if (id === "submodule") {
    shell.collapsedSide = [];
    shell.sideQuery = "vendor";
    return;
  }
  if (id === "submodule-diff") {
    return showChange(shell, "vendor", "unstaged");
  }
  if (id === "worktree" || id.startsWith("worktree-")) {
    shell.collapsedSide = ["tags", "remotes", "stashes", "submodules"];
    const rows = shell.refs?.worktrees ?? [];
    const detached = rows.find((row) => row.detached);
    if (id === "worktree-tabs") {
      shell.settings.verticalTabs = false;
      shell.repos = [...shell.repos, ...rows.filter((row) => !row.main && !row.missing).map((row) => row.path)];
    }
    if (id === "worktree-manage") beginWorktree(shell, { kind: "manage", path: rows.find((row) => row.branch === "topic")?.path });
    if (id === "worktree-remove" && detached) beginWorktree(shell, { kind: "remove", path: detached.path });
    if (id === "worktree-remove-branch") {
      const missing = rows.find((row) => row.branch === "missing");
      if (missing) beginWorktree(shell, { kind: "remove", path: missing.path });
    }
    if (id === "worktree-prune") beginWorktree(shell, { kind: "prune" });
    if (id === "worktree-history" && detached) viewWorktreeHistory(shell, detached);
    if (id === "worktree-status") {
      requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-worktree-path$="/topic"]')?.scrollIntoView({ block: "nearest" }));
    }
    return;
  }
  if (id === "blame") {
    await showChange(shell, "README.md", "unstaged");
    await shell.showBlame("README.md");
    return;
  }
  if (id === "reflog") {
    shell.section = "history";
    if (!shell.reflogOn) await shell.showReflog();
    return;
  }
  if (id === "clone-progress" || id === "clone-waiting") {
    const repo = shell.repoPath() ?? "";
    const destination = `${repo.replace(/[\\/][^\\/]+$/, "")}/lab-clone`;
    shell.cloneJob = { name: "lab-clone", destination, workspace: shell.settings.currentWorkspace || "" };
    shell.jobs = { ...shell.jobs, [shell.jobKey(destination)]: { label: "clone", percent: null, depth: 1 } };
    acceptTask({ id: `lab-${id}`, path: destination, action: "clone", label: "clone", targets: [], state: "running", dependsOn: [], revision: 0, queuedMs: 0, executeMs: 0, verifyMs: 0,
      phase: "operation", percent: id === "clone-waiting" ? 33 : 66,
      transfer: id === "clone-waiting" ? null : { stage: "receiving", percent: 42, current: 420, total: 1000, throughput: "12.50 MiB | 1.25 MiB/s" } });
    return;
  }
  if (id === "clone-done") {
    shell.cloneDone = shell.repoPath() ?? null;
    shell.openCommandLog("clone-done");
    return;
  }
  if (id === "update") {
    shell.updatePhase = "available";
    shell.updateNotice = {
      appVersion: "9.9.9",
      appCode: 999,
      downloadUrl: "https://github.com/ZhouJun2303/Gitnuro/releases/latest",
      notes: lines(FILL, "实验室更新说明"),
      installable: false,
      sha256: "",
      releaseUrl: "https://github.com/ZhouJun2303/Gitnuro/releases/latest",
    };
    shell.openCommandLog("update");
    return;
  }
  if (id === "action-error") {
    shell.actionError = "实验室操作错误：推送被拒绝";
    return;
  }
  if (id === "action-error-coded") {
    shell.actionError = shell.message("awegit:update:sha256 mismatch");
    return;
  }
  if (id === "action-error-signin") {
    shell.actionError = shell.message("fatal: unable to update url base from redirection:\nasked for: https://codeup.aliyun.com/lab/repo/info/refs?service=git-upload-pack\nredirect: https://account.aliyun.com/login/login.htm");
    return;
  }
  if (id === "action-error-retry") {
    shell.actionError = "error: Your local changes to the following files would be overwritten by merge:";
    shell.stashRetry = { request: { action: "stashApply", name: "stash@{0}" }, source: "user" };
    return;
  }
  if (id === "settings-recovered") {
    shell.adoptSettings({ ...shell.settings, recoveryNotice: "recovered-backup" });
    return;
  }
  if (id === "settings-reset-corrupt") {
    shell.adoptSettings({ ...shell.settings, recoveryNotice: "reset-corrupt" });
    return;
  }
  if (id === "text-merge-many") {
    await showChange(shell, "src/many-hunks.ts", "unstaged");
    await shell.openTextMerge("src/many-hunks.ts");
    return;
  }
  if (id === "text-merge-window") {
    // The standalone window should become interactive while the initial
    // conflict preview is still loading. A delayed conflict_sides response
    // must not block the scene from opening the merge workbench.
    shell.section = "changes";
    shell.selectedSide = "unstaged";
    shell.selectedPath = "src/both-sides.ts";
    void shell.loadDiff();
    await shell.openTextMerge("src/both-sides.ts");
    return;
  }
  if (id === "text-merge") {
    await showChange(shell, "src/both-sides.ts", "unstaged");
    await shell.openTextMerge("src/both-sides.ts");
    return;
  }
  if (id === "diff-large-asset") {
    await showChange(shell, "assets/Config/Generated.asset", "unstaged");
    return;
  }
  if (id === "conflict-large-asset") {
    await showChange(shell, "assets/Config/Generated.asset", "unstaged");
    await shell.openTextMerge("assets/Config/Generated.asset");
    return;
  }
  if (id === "file-merge") {
    await showChange(shell, "art/removed-here.png", "unstaged");
    await shell.openTextMerge("art/removed-here.png");
    return;
  }
  if (id === "excel-merge") {
    await showChange(shell, "data/sheet.xlsx", "unstaged");
    await shell.openTextMerge("data/sheet.xlsx");
    return;
  }
  if (id === "confirm") {
    shell.draft = "feature/lab";
    shell.draftExtra = "main";
    shell.dialog = "branch";
    shell.confirmAsk = { title: shell.tr("dialog.deleteBranch"), body: shell.tr("dialog.deleteBranchBody"), subject: "rewrite/tauri", danger: true, confirmLabel: shell.tr("menu.delete"), run: () => {} };
    return;
  }
  if (id === "force-delete-confirm") {
    shell.confirmAsk = { title: shell.tr("dialog.forceDeleteBranch"), body: shell.tr("dialog.forceDeleteBranchBody"), subject: "rewrite/tauri", danger: true, confirmLabel: shell.tr("menu.forceDelete"), run: () => {} };
    return;
  }
  if (id === "discard-many-confirm") {
    const names = [
      "src/Excel/Y语言表_Data_Language.xlsx",
      "src/features/settlement/rates.ts",
      "src/features/skills/hero-skills.ts",
      "src/i18n/zh-CN.json",
      "README.md",
      "docs/release-notes.md",
      ...Array.from({ length: 114 }, (_, index) => `generated/changes/file-${String(index + 7).padStart(3, "0")}.ts`),
    ];
    shell.discardChosen(names.slice(0, 3), true, names);
    if (!shell.confirmAsk) shell.ask(shell.tr("chrome.discardSelected"), shell.tr("dialog.discardFilesBody"), () => {}, names, { danger: true, focusConfirm: true, selectedFiles: names.slice(0, 3) });
    return;
  }
  if (id === "stash-many-confirm") {
    const names = Array.from({ length: 120 }, (_, index) => `generated/stash/file-${String(index + 1).padStart(3, "0")}.txt`);
    shell.openStash(names.slice(0, 3), names);
    return;
  }
  if (id === "stash-apply-confirm") {
    const stash = shell.refs?.stashes[0];
    shell.confirmApplyStash(stash?.name ?? "stash@{0}", stash?.summary ?? "WIP before the palette");
    return;
  }
  if (id === "stash-apply-long-confirm") {
    shell.confirmApplyStash("stash@{0}", "On develop: AweGit autostash: checkout origin/Dev/KingEquipDev_2026_09_14 (12 files: .gitignore, Assets/Editor/Build/ExportSetting.asset, Assets/Editor/Protobuf/ProtobufSetting.asset, +9)");
    return;
  }
  if (id === "revert-confirm" || id === "revert-no-commit") {
    const commit = shell.commitsLive[0];
    shell.confirmRevert(commit?.id ?? "f2c87af", commit?.summary ?? "feat: 英雄词条和技能翻译修复");
    if (id === "revert-no-commit" && shell.confirmAsk?.revert) shell.confirmAsk.revert.commit = false;
    return;
  }
  if (id === "stash-pop-confirm") {
    shell.confirmPopStash();
    return;
  }
  if (id === "reset-confirm") {
    const commit = shell.commitsLive[0];
    shell.confirmReset(commit?.id ?? "HEAD", "mixed", commit?.summary ?? "");
    return;
  }
  if (id === "cherry-confirm") {
    const commit = shell.commitsLive[0];
    if (commit) await shell.previewCherry(commit.id, true, commit.summary);
    return;
  }
  if (id === "stale-lock-confirm" || id === "stale-submodule-lock-confirm") {
    const subject = id === "stale-submodule-lock-confirm"
      ? ".git/modules/Packages/HlwdFramework/index.lock"
      : ".git/index.lock";
    shell.ask(
      shell.tr("dialog.staleLockBlocked"),
      shell.tr("dialog.staleLockBlockedBody"),
      () => {},
      [],
      {
        subject,
        detail: shell.tr("dialog.staleLockAge", { seconds: "812" }),
        danger: true,
        confirmLabel: shell.tr("dialog.removeLockAndRetry"),
      },
    );
    return;
  }
  if (id === "workspace-menu-busy") {
    const key = shell.jobKey(shell.snapshot?.path);
    shell.jobs[key] = { label: "刷新中", percent: null, depth: 1 };
    shell.menu = { x: 72, y: 96, items: () => shell.workspaceItems() };
    window.setTimeout(() => { delete shell.jobs[key]; }, 2000);
    return;
  }
  if (id === "folder-menu") {
    shell.section = "changes";
    shell.settings = { ...shell.settings, fileLayout: "tree" };
    shell.menu = { x: 72, y: 96, items: shell.dirMenu("pending", "unstaged") };
    return;
  }
  if (id === "file-menu") {
    const file = shell.shownUnstaged[0] ?? shell.shownStaged[0];
    if (file) {
      const side = shell.shownUnstaged.includes(file) ? "unstaged" : "staged";
      shell.menu = { x: 72, y: 96, items: shell.fileMenu(file, side) };
    }
    return;
  }
  if (id === "external-tool-menu") {
    shell.settings.diffTools = diffFixtures();
    shell.settings.mergeTools = mergeFixtures();
    const file = shell.shownUnstaged.find((item) => /\.(xlsx|xls)$/i.test(item.path)) ?? shell.shownUnstaged[0] ?? shell.shownStaged[0];
    if (file) {
      const side = shell.shownUnstaged.includes(file) ? "unstaged" : "staged";
      const items = shell.fileMenu(file, side);
      const external = items.find((item) => item.label === shell.tr("menu.externalMerge"));
      shell.menu = { x: 220, y: 120, items };
      shell.submenu = { x: 520, y: 250, items: external?.children ?? [] };
    }
    return;
  }
  if (id === "editor-menu") {
    shell.settings = { ...shell.settings, editorTools: editorFixtures() };
    await showChange(shell, "src/staged.ts", "staged");
    const file = shell.shownStaged.find((item) => item.path === "src/staged.ts") ?? shell.shownStaged[0];
    if (file) {
      const items = shell.fileMenu(file, "staged");
      const editor = items.find((item) => item.label === shell.tr("menu.openInEditor"));
      shell.menu = { x: 220, y: 120, items };
      shell.submenu = { x: 520, y: 250, items: editor?.children ?? [] };
    }
    return;
  }
  if (id === "appearance-menu") {
    shell.menu = { x: 72, y: 96, items: shell.appearanceItems() };
    return;
  }
  if (id === "menu") {
    shell.menu = {
      x: 72,
      y: 96,
      items: Array.from({ length: FILL }, (_, index) => {
        const n = pad(index + 1);
        if (index === 1) {
          return {
            label: `更多 ${n}`,
            children: Array.from({ length: FILL }, (_, child) => ({
              label: `子项 ${pad(child + 1)}`,
              run: () => {},
            })),
          };
        }
        return { label: `菜单项 ${n}`, run: () => {} };
      }),
    };
    shell.submenu = {
      x: 300,
      y: 124,
      items: Array.from({ length: FILL }, (_, index) => ({
        label: `子项 ${pad(index + 1)}`,
        run: () => {},
      })),
    };
  }
}

async function fillDialog(shell: ShellState, dialog: LabDialog, sceneId = "") {
  const head = shell.commitsLive[0]?.id ?? "HEAD";
  const parent = (shell.repoPath() ?? "").replace(/[\\/][^\\/]+$/, "");
  switch (dialog) {
    case "branch":
      shell.draft = "feature/lab";
      shell.draftExtra = "main";
      break;
    case "flow":
      shell.draft = "palette";
      shell.flowKind = "feature";
      break;
    case "clone":
      shell.cloneIntent = "clone";
      shell.draft = "https://example.com/lab/repo.git";
      fillSourceRoots(shell);
      break;
    case "open":
      shell.draft = shell.repoPath() ?? "";
      fillSourceRoots(shell);
      break;
    case "editorImport":
      shell.toolImportKind = sceneId === "detect-diff-tools" ? "diff" : sceneId === "detect-merge-tools" ? "merge" : "editor";
      shell.editorCandidates = shell.toolImportKind === "editor" ? [
        { name: "Visual Studio Code", path: "C:\\Program Files\\Microsoft VS Code\\Code.exe", args: "-g \"{file}:{line}\"" },
        { name: "Cursor", path: "C:\\Users\\lab\\AppData\\Local\\Programs\\cursor\\Cursor.exe", args: "-g \"{file}:{line}\"" },
        { name: "Sublime Text", path: "C:\\Program Files\\Sublime Text\\sublime_text.exe", args: "\"{file}:{line}\"" },
      ] : [
        { name: "Beyond Compare", path: "C:\\Program Files\\Beyond Compare 5\\BComp.exe", args: shell.toolImportKind === "diff" ? '"{left}" "{right}"' : '"{ours}" "{theirs}" "{base}" "{working}"' },
        { name: "WinMerge", path: "C:\\Program Files\\WinMerge\\WinMergeU.exe", args: shell.toolImportKind === "diff" ? '"{left}" "{right}"' : '-e -u -o "{working}" "{ours}" "{base}" "{theirs}"' },
        { name: "VS Code", path: "C:\\Program Files\\Microsoft VS Code\\Code.exe", args: shell.toolImportKind === "diff" ? '--wait --diff "{left}" "{right}"' : '--wait --merge "{ours}" "{theirs}" "{base}" "{working}"' },
      ];
      shell.editorPicked = [];
      shell.editorDetecting = false;
      break;
    case "prefs": {
      const prefTabs: Record<string, "general" | "fonts" | "workspace" | "diff" | "previewFormats" | "shortcuts" | "commit" | "ai" | "git" | "integration" | "commands" | "network" | "accounts" | "advanced"> = {
        "prefs-fonts": "fonts",
        "prefs-flow": "advanced",
        "prefs-workspace": "workspace",
        "prefs-shortcuts": "shortcuts",
        "prefs-diff": "diff",
        "prefs-preview-formats": "previewFormats",
        "prefs-commit": "commit",
        "prefs-ai": "ai",
        "prefs-git": "git",
        "prefs-autostash": "git",
        "prefs-integration": "integration",
        "prefs-integration-merge": "integration",
        "prefs-integration-editor": "integration",
        "prefs-commands": "commands",
        "prefs-network": "network",
        "prefs-accounts": "accounts",
        "prefs-advanced": "advanced",
      };
      if (sceneId === "prefs-language") shell.settings.locale = "zh";
      shell.prefTab = prefTabs[sceneId] ?? "general";
      if (shell.prefTab === "advanced") shell.settingsPath = await invoke<string>("settings_path");
      if (sceneId === "prefs-autostash") {
        shell.section = "changes";
        shell.collapsedSide = [];
        shell.sideQuery = "";
      }
      fillSourceRoots(shell);
      fillLabTools(shell);
      if (sceneId === "prefs-commit") shell.resetCommitTypes();
      if (sceneId === "prefs-integration-merge") {
        shell.toolKind = "merge";
        shell.toolPick = "lab-merge-xlsx";
      }
      if (sceneId === "prefs-integration-editor") {
        shell.toolKind = "editor";
        shell.toolPick = "lab-editor-cursor";
      }
      if (sceneId === "prefs-accounts") {
        shell.settings = {
          ...shell.settings,
          authorName: "Lab User",
          authorEmail: "lab@example.com",
          githubToken: "",
          gitlabToken: "",
          bitbucketToken: "",
          azureToken: "",
          accounts: [
            {
              id: "lab-github",
              forge: "github",
              label: "Lab GitHub",
              token: "",
              host: "github.com",
              clientId: "",
              login: "lab",
              name: "Lab User",
              email: "lab@example.com",
              avatarUrl: "",
              defaultForHost: true,
            },
            {
              id: "lab-gitlab",
              forge: "gitlab",
              label: "Lab GitLab",
              token: "",
              host: "gitlab.com",
              clientId: "",
              login: "lab",
              name: "Lab User",
              email: "lab@example.com",
              avatarUrl: "",
              defaultForHost: true,
            },
          ],
        };
      }
      break;
    }
    case "update":
      shell.updateReleaseUrl = "https://github.com/ZhouJun2303/Gitnuro/releases/latest";
      if (sceneId === "update-current") {
        shell.updateNotice = null;
        shell.updatePhase = "current";
        shell.updateCheckedAt = Date.now();
        break;
      }
      shell.updateNotice = {
        appVersion: "2.1.0",
        appCode: 29,
        downloadUrl: "https://github.com/ZhouJun2303/Gitnuro/releases/download/v2.1.0/AweGit_2.1.0_x64-setup.exe",
        notes: sceneId === "update-long" ? longUpdateNotes : updateNotes,
        installable: true,
        sha256: "ab".repeat(32),
        releaseUrl: "https://github.com/ZhouJun2303/Gitnuro/releases/latest",
        fileName: "AweGit_2.1.0_x64-setup.exe",
      };
      shell.updatePhase = sceneId === "update-downloading" ? "downloading" : sceneId === "update-ready" ? "ready" : "available";
      shell.updatePercent = sceneId === "update-downloading" ? 42 : sceneId === "update-ready" ? 100 : null;
      shell.updateReceived = sceneId === "update-downloading" ? 18_450_432 : 0;
      shell.updateTotal = sceneId === "update-downloading" ? 43_000_000 : 0;
      shell.updateSpeed = sceneId === "update-downloading" ? 2_400_000 : null;
      break;
    case "reset":
      shell.openReset(head, shell.commitsLive[0]?.summary ?? "");
      break;
    case "command":
      shell.settings = {
        ...shell.settings,
        commands: manyCommands(),
      };
      shell.draft = "实验室命令 01";
      shell.draftExtra = "repository";
      shell.draftUser = "git status --short # 01";
      break;
    case "tag":
      shell.draft = "v2.0.1";
      shell.draftExtra = "HEAD";
      shell.draftUser = "实验室标签";
      break;
    case "remote":
      shell.remoteEdit = false;
      shell.draft = "";
      shell.draftExtra = "https://github.com/lab/example.git";
      break;
    case "remoteRefspecs":
      await shell.openRemoteRefspecs(shell.refs?.remotes[0]?.name ?? "origin");
      return;
    case "repoInfo":
      shell.repoInfoPath = shell.repoPath() ?? "";
      break;
    case "squash":
      if (shell.commitsLive[0]) shell.selectedCommit = shell.commitsLive[0].id;
      shell.draft = "squash the lab range";
      break;
    case "credential":
      shell.draft = "https";
      shell.draftExtra = "github.com";
      shell.draftUser = "lab";
      shell.draftSecret = "lab-secret";
      break;
    case "fetch":
      shell.draft = "origin";
      break;
    case "pull":
      shell.draft = "origin";
      shell.draftExtra = shell.pullBranchFor("origin") || "main";
      break;
    case "push":
      shell.pushBranch = shell.refs?.branches.find((branch) => branch.current)?.name ?? shell.snapshot?.branch ?? "main";
      shell.resetPushTarget();
      shell.draft = "origin";
      break;
    case "pushRefs":
      shell.openPushRefs("branches", shell.refs?.branches.find((branch) => branch.current)?.name);
      return;
    case "stash":
      shell.draft = "WIP before the palette";
      shell.stashFiles = Array.from({ length: FILL }, (_, index) => `pending/file-${pad(index + 1)}.txt`);
      break;
    case "rename":
      shell.draft = "main";
      shell.draftExtra = "trunk";
      break;
    case "upstream":
      shell.draft = "main";
      shell.draftExtra = "origin/main";
      break;
    case "rebase": {
      const onto = shell.commitsLive[shell.commitsLive.length - 1];
      if (onto) shell.selectedCommit = onto.id;
      shell.openRebase();
      return;
    }
    case "patch":
      shell.openPatchImport([
        "diff --git a/README.md b/README.md",
        "--- a/README.md",
        "+++ b/README.md",
        ...Array.from({ length: FILL }, (_, index) => `+patch line ${index + 1}`),
      ].join("\n"));
      return;
    case "exportPatch": {
      const last = shell.commitsLive[0]?.id ?? "HEAD";
      const first = shell.commitsLive[1]?.id ?? last;
      shell.openPatchExport(first, last);
      return;
    }
    case "submodule":
      shell.draft = "https://example.com/lab/lib.git";
      shell.draftExtra = "vendor";
      break;
    case "worktree":
      beginWorktree(shell);
      return;
    case "output":
      shell.commandOutput = lines(FILL, "实验室审查输出");
      break;
    case "mergeConflict":
      shell.commandOutput = [
        "Auto-merging README.md",
        "CONFLICT (content): Merge conflict in README.md",
        "Automatic merge failed; fix conflicts and then commit the result.",
        "On branch main",
        "You have unmerged paths.",
        "  (fix conflicts and run \"git commit\")",
        "Unmerged paths:",
        "  both modified:   README.md",
        ...Array.from({ length: Math.min(12, FILL) }, (_, index) => `  both modified:   conflict-${pad(index + 1)}.txt`),
      ].join("\n");
      break;
    case "workspace":
      shell.draft = "实验室工作区";
      shell.settings.workspaces = ["Team", "Design", "Releases", "Frontend", "Backend", "Docs", "Tools", "Archive"].map((name) => ({
        id: `lab-${name.toLowerCase()}`,
        name: name === "Team" ? "Lab Team" : name,
        repositories: [],
        openTabs: [],
        selectedTab: 0,
        tabsSeeded: true,
      }));
      shell.syncRecentWorkspace();
      break;
    case "reword":
      shell.draft = "实验室改写提交说明";
      shell.draftExtra = head;
      break;
    case "merge":
      shell.draft = "topic";
      shell.draftExtra = "ff";
      shell.dialog = "merge";
      await Promise.resolve();
      await shell.loadMergePreview();
      return;
    case "aiMerge":
      if (shell.settings.agentDesktopFound == null) {
        const agentDesktops = shell.settings.agentDesktops.some((app) => app.id === "claude-desktop")
          ? shell.settings.agentDesktops
          : [...shell.settings.agentDesktops, { id: "claude-desktop", name: "Claude Desktop", url: "claude://code/new?folder={path}" }];
        shell.settings = { ...shell.settings, agentDesktops, agentDesktopFound: { "claude-desktop": "url:claude://" } };
      }
      if (shell.settings.terminalCliFound == null) {
        const terminalClis = shell.settings.terminalClis.some((cli) => cli.id === "claude")
          ? shell.settings.terminalClis
          : [...shell.settings.terminalClis, { id: "claude", name: "Claude Code", path: "claude" }];
        shell.settings = { ...shell.settings, terminalClis, terminalCliFound: { claude: "C:/bin/claude.exe" } };
      }
      beginAiMerge(shell, { source: "topic", target: shell.snapshot?.branch || "main", kind: "branch" });
      break;
    case "repo":
      shell.draft = shell.settings.authorName || "AweGit Lab";
      shell.draftExtra = shell.settings.authorEmail || "lab@example.com";
      shell.draftUser = "AweGit Lab <lab@example.com>";
      break;
    case "continue":
      shell.editContinue = true;
      shell.draft = "继续变基并保留说明";
      break;
    case "gitignore":
      shell.draft = ["secret.tmp", "ignored/", ...Array.from({ length: FILL }, (_, index) => `pattern-${pad(index + 1)}.tmp`)].join("\n") + "\n";
      break;
    case "stats":
      shell.repoInfoPath = shell.repoPath() ?? "";
      shell.settings = { ...shell.settings, recent: ["statistics-compare", "full", "unborn", "missing-statistics"].map((name) => `${parent}/${name}`) };
      break;
    case "lfs":
      await shell.loadFacts(true, true);
      break;
    case "github":
      shell.hostForge = "github";
      shell.draft = "awegit-lab";
      shell.draftExtra = "github.com";
      shell.draftUser = "lab";
      shell.privateRepo = true;
      break;
    case "stashRename":
      shell.draft = "整理过的贮藏";
      shell.draftExtra = "stash@{0}";
      break;
    case "stashBranch":
      shell.draft = "from-stash";
      shell.draftExtra = "stash@{0}";
      break;
    case "checkoutNotice":
      shell.pendingCheckout = "topic";
      break;
    case "activity":
      shell.sessionLog = Array.from({ length: FILL }, (_, index) => `实验室会话 ${pad(index + 1)}`);
      shell.activityLines = await invoke<string[]>("activity_log").catch(() => []);
      if (shell.activityLines.length < FILL) {
        shell.activityLines = [
          ...shell.activityLines,
          ...Array.from({ length: FILL - shell.activityLines.length }, (_, index) => `实验室活动 ${pad(index + 1)}`),
        ];
      }
      break;
    case "mailmap":
      shell.draft = Array.from({ length: FILL }, (_, index) => {
        const n = pad(index + 1);
        return `Lab Author ${n} <lab${n}@example.com> <alias${n}@example.com>`;
      }).join("\n") + "\n";
      break;
    case "ssh":
      shell.draft = Array.from({ length: FILL }, (_, index) => {
        const n = pad(index + 1);
        return `Host lab-${n}\n  HostName git.example.com\n  User git\n  IdentityFile ~/.ssh/lab_${n}`;
      }).join("\n\n") + "\n";
      break;
    case "stale":
      shell.staleNames = await invoke<string[]>("merged_branches", { path: shell.repoPath() }).catch(() => []);
      if (shell.staleNames.length < FILL) {
        shell.staleNames = [
          ...shell.staleNames,
          ...Array.from({ length: FILL - shell.staleNames.length }, (_, index) => `merged/${pad(index + 1)}`),
        ];
      }
      shell.stalePicked = shell.staleNames.slice(0, 3);
      break;
    case "pushAs":
      shell.draft = "topic";
      shell.draftExtra = "origin";
      shell.draftUser = "topic";
      break;
    case "askInput":
      shell.pendingCommand = {
        id: "lab",
        name: "状态",
        target: "repository",
        command: "git status",
        prompt: "说明",
        shared: false,
        repo: "",
      };
      shell.commandPrompt = "说明";
      shell.draft = "实验室";
      shell.fieldValues = {};
      break;
    case "renameTab":
      shell.draft = "实验室";
      break;
    case "colorTab":
      shell.draft = sceneId === "dialog-colorTab-none" ? "" : "#5b8def";
      break;
    case "groupRename":
      shell.draft = "工作";
      break;
    case "conflictAgent":
      shell.settings = {
        ...shell.settings,
        terminalCliFound: { grok: "C:\\lab\\grok.exe" },
        agentDesktopFound: { cursor: "C:\\lab\\Cursor.exe" },
      };
      break;
    default:
      break;
  }
  if (sceneId === "continue-too-long" || sceneId === "reword-too-long") {
    shell.settings = { ...shell.settings, messageHigh: 70 };
    shell.draft = `feat: ${"x".repeat(80)}`;
    if (dialog === "continue") shell.editContinue = true;
  }
  shell.dialog = dialog;
}

function diffFixtures(): ToolRecord[] {
  return [
    { id: "lab-diff-xlsx", name: "ExcelMergeFork", path: "D:\\MyGit\\ForkExcelMergeTool\\ExcelMergeFork.exe", args: "\"{right}\" \"{left}\"", extensions: ["xlsx", "xls"], fallback: false },
    { id: "lab-diff-bc", name: "Beyond Compare", path: "C:\\Program Files\\Beyond Compare 4\\BCompare.exe", args: "{left} {right}", extensions: [], fallback: true },
    { id: "lab-diff-code", name: "VS Code", path: "C:\\Program Files\\Microsoft VS Code\\Code.exe", args: "--diff \"{left}\" \"{right}\"", extensions: ["json", "ts", "svelte"], fallback: false },
  ];
}

function mergeFixtures(): ToolRecord[] {
  return [
    { id: "lab-merge-xlsx", name: "ExcelMergeFork", path: "D:\\MyGit\\ForkExcelMergeTool\\ExcelMergeFork.exe", args: "{ours},{base},{theirs},{working}", extensions: ["xlsx", "xls"], fallback: false },
    { id: "lab-merge-bc", name: "Beyond Compare", path: "C:\\Program Files\\Beyond Compare 4\\BCompare.exe", args: "{ours} {theirs} {base} {working}", extensions: [], fallback: true },
  ];
}

function editorFixtures(): ToolRecord[] {
  return [
    { id: "lab-editor-code", name: "Visual Studio Code", path: "C:\\Program Files\\Microsoft VS Code\\Code.exe", args: "-g \"{file}:{line}\"", extensions: [], fallback: true },
    { id: "lab-editor-cursor", name: "Cursor", path: "C:\\Users\\lab\\AppData\\Local\\Programs\\cursor\\Cursor.exe", args: "-g \"{file}:{line}\"", extensions: ["prefab", "unity", "ts", "json"], fallback: false },
  ];
}

function fillLabTools(shell: ShellState) {
  shell.mergeTools = Array.from({ length: FILL }, (_, index) => {
    const n = pad(index + 1);
    return { name: `Merge Tool ${n}`, path: `C:\\Tools\\merge-${n}.exe`, args: "$LOCAL $REMOTE $MERGED", primary: index === 0 };
  });
  shell.diffTools = Array.from({ length: FILL }, (_, index) => {
    const n = pad(index + 1);
    return { name: `Diff Tool ${n}`, path: `C:\\Tools\\diff-${n}.exe`, args: "$LOCAL $REMOTE", primary: index === 0 };
  });
  shell.settings.diffTools = diffFixtures();
  shell.settings.mergeTools = mergeFixtures();
  shell.settings.editorTools = editorFixtures();
  shell.toolKind = "diff";
  shell.toolPick = "lab-diff-xlsx";
  shell.aiModels = Array.from({ length: FILL }, (_, index) => `lab-model-${pad(index + 1)}`);
}

export async function applyLabScene(shell: ShellState, item: LabScene) {
  if (item.dialog) await fillDialog(shell, item.dialog, item.id);
  else await fillSurface(shell, item.id);
}
