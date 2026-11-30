<script lang="ts">
  import WorktreeDialog from "./WorktreeDialog.svelte";
  import ConflictAgentDialog from "./ConflictAgentDialog.svelte";
  import AiMergeBranchField from "./AiMergeBranchField.svelte";
  import { getShell } from "./context";
  import "./DialogHost.css";
  import PrefsDialog from "./PrefsDialog.svelte";
  import UpdatePanel from "./UpdatePanel.svelte";
  import ResetPanel from "./ResetPanel.svelte";
  import { flushClientLog, invoke } from "../perf";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { cloneTarget, cloneUrl } from "../clonePath";
  import { buildRebaseSteps, type RebaseStep } from "./dialogs.svelte";
  import { recentWorkspaceId, type Account } from "../status";
  import { resolveRemoteAccount } from "./remoteAccount";
  import RepoInfoPanel from "./RepoInfoPanel.svelte";
  import AccountAvatar from "./AccountAvatar.svelte";
  import WrappedRows from "../WrappedRows.svelte";
  import { unpickFiles } from "./diff.svelte";
  import { patchFiles } from "../patch-preview";
  import { aiMergeBranchOptions, aiMergeCanLaunch, launchAiMerge, regenerateAiMergePrompt, setAiMergeAgent, setAiMergePromptLanguage, setAiMergeSource, setAiMergeTarget, targetIsLocal, touchAiMergePrompt } from "./ai-merge";
  import AgentPromptEditor from "./AgentPromptEditor.svelte";
  import AgentLaunchTest from "./AgentLaunchTest.svelte";
  import type { AiMergePromptLanguage } from "./types";

  const shell = getShell();
  const rebaseEntries = $derived(shell.rebaseSteps.map((step) => ({ text: "", step })));
  const rebasePicked = $derived(new Set(shell.rebasePicked));
  const staleEntries = $derived(shell.staleNames.map((name) => ({ text: "", name })));
  const stalePicked = $derived(new Set(shell.stalePicked));
  let testingAgents = $state(false);
  const loading = $derived((shell.dialogLoading !== null && shell.dialogLoading === shell.dialog) || (shell.dialog === "aiMerge" && testingAgents));
  const subjectError = $derived(shell.dialog === "reword" || (shell.dialog === "continue" && shell.editContinue) ? shell.commitSubjectError(shell.draft) : "");
  const messageBlockReason = $derived(subjectError || (shell.dialog === "continue" ? shell.continueBlockReason : ""));
  const patchTargets = $derived(shell.dialog === "patch" && !shell.patchFile ? patchFiles(shell.draft) : []);
  const patchReady = $derived(!!shell.patchFile || (shell.patchCommit ? !!shell.draft.trim() : patchTargets.length > 0));
  const pushRefsEntries = $derived(shell.dialog === "pushRefs"
    ? (shell.refs?.[shell.pushRefsKind] ?? []).filter(({ name }) => shell.matchesQuery(name, shell.pushRefsQuery)).map(({ name }) => ({ text: name }))
    : []);
  let remoteAccountPick = $state("");
  let remoteDialogKey = "";
  let remoteLoadedOverride = "";
  let remoteMatchWait: Promise<void> = Promise.resolve();
  const remotePreview = $derived(resolveRemoteAccount(shell.settings.accounts, shell.draftExtra, remoteAccountPick));
  const remotePickValue = $derived(remotePreview.choices.some((item) => item.id === remoteAccountPick) ? remoteAccountPick : "");

  $effect(() => {
    if (shell.dialog !== "remote") {
      remoteDialogKey = "";
      return;
    }
    const key = `${shell.remoteEdit}:${shell.draft}`;
    if (remoteDialogKey === key) return;
    remoteDialogKey = key;
    remoteAccountPick = "";
    remoteLoadedOverride = "";
    if (!shell.remoteEdit) {
      remoteMatchWait = Promise.resolve();
      return;
    }
    const name = shell.draft;
    const path = shell.repoPath();
    if (!path) {
      remoteMatchWait = Promise.resolve();
      return;
    }
    remoteMatchWait = invoke<{ remote: string; accountId: string; reason: string }[]>("remote_matches", { path }).then((rows) => {
      if (shell.dialog !== "remote" || shell.draft !== name) return;
      const row = rows.find((item) => item.remote === name && item.reason === "override" && item.accountId);
      if (!row) return;
      remoteAccountPick = row.accountId;
      remoteLoadedOverride = row.accountId;
    }).catch(() => {});
  });

  function accountInitial(account: Account) {
    const source = (account.name || account.login || account.label || account.forge).trim();
    return source.slice(0, 1).toUpperCase() || "?";
  }

  function remoteReason(reason: string) {
    switch (reason) {
      case "login": return shell.tr("dialog.remoteAccountLogin");
      case "default": return shell.tr("dialog.remoteAccountDefault");
      case "only": return shell.tr("dialog.remoteAccountOnly");
      case "override": return shell.tr("dialog.remoteAccountOverride");
      default: return "";
    }
  }
  let diagnosticsCopied = $state(false);

  async function copyDiagnostics() {
    try {
      await flushClientLog();
      const text = await invoke<string>("diagnostics");
      shell.copyText(text);
      diagnosticsCopied = true;
      window.setTimeout(() => {
        diagnosticsCopied = false;
      }, 1500);
    } catch (error) {
      shell.actionError = shell.message(error);
    }
  }
  let primedDialog = "";
  let lastFocus: HTMLElement | null = null;
  const largeDialogs = new Set(["prefs", "stats", "rebase", "output", "mergeConflict", "conflictAgent", "aiMerge"]);
  const smallDialogs = new Set(["reset", "branch", "tag", "rename", "upstream", "reword", "remote", "submodule", "worktree", "continue", "about", "features", "checkoutNotice", "stashRename", "stashBranch", "renameTab", "colorTab", "groupRename", "askInput", "workspace", "credential"]);
  function dialogSize(kind: string) {
    if (kind === "worktree" && shell.worktreeDialog.kind === "manage") return "lg";
    if (largeDialogs.has(kind)) return "lg";
    if (smallDialogs.has(kind)) return "sm";
    return "md";
  }

  function closeDialog() {
    if (shell.writeBlocked) return;
    if (shell.dialog === "editorImport") {
      shell.closeEditorImport();
      return;
    }
    if (shell.dialog === "stash") {
      shell.stashFiles = [];
      shell.stashSelectedFiles = [];
    }
    shell.dialog = null;
  }

  async function pickPatchFile() {
    const path = shell.repoPath();
    const gen = ++shell.dialogLoadGen;
    shell.dialogLoading = "patch";
    try {
      const file = await invoke<string | null>("pick_file", { initial: shell.patchFile || path, kind: "patch" });
      if (file && shell.viewing(path) && shell.dialogLoadGen === gen) {
        shell.patchFile = file;
        shell.actionError = null;
      }
    } catch (error) {
      if (shell.viewing(path) && shell.dialogLoadGen === gen) shell.actionError = shell.message(error);
    } finally {
      if (shell.dialogLoadGen === gen) shell.dialogLoading = null;
    }
  }

  async function exportPatch() {
    const path = shell.repoPath(), first = shell.draft.trim(), last = shell.draftExtra.trim();
    if (!first || !last) return;
    const gen = ++shell.dialogLoadGen;
    shell.dialogLoading = "exportPatch";
    shell.actionError = null;
    try {
      const saved = await invoke<boolean>("export_patch", { path, first, last });
      if (saved && shell.viewing(path) && shell.dialogLoadGen === gen) closeDialog();
    } catch (error) {
      if (shell.viewing(path) && shell.dialogLoadGen === gen) shell.actionError = shell.message(error);
    } finally {
      if (shell.dialogLoadGen === gen) shell.dialogLoading = null;
    }
  }

  async function saveRefspecs() {
    const expected = shell.refspecsBefore;
    if (!expected) return;
    const lines = (text: string, original: string[]) => text === original.join("\n")
      ? original : text.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
    const gen = shell.dialogLoadGen;
    shell.dialogLoading = "remoteRefspecs";
    try {
      await shell.mutate({ action: "setRemoteRefspecs", name: shell.draft, expected,
        refspecs: { fetch: lines(shell.draftExtra, expected.fetch), push: lines(shell.draftUser, expected.push) } });
    } finally {
      if (shell.dialogLoadGen === gen) shell.dialogLoading = null;
    }
  }

  function toggleStashFile(file: string, checked: boolean) {
    const selected = new Set(shell.stashSelectedFiles);
    if (checked) selected.add(file);
    else selected.delete(file);
    shell.stashSelectedFiles = shell.stashFiles.filter((path) => selected.has(path));
  }

  function trapTab(event: KeyboardEvent) {
    if (event.key !== "Tab") return;
    const box = event.currentTarget as HTMLElement;
    const nodes = [...box.querySelectorAll<HTMLElement>('a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])')].filter((node) => node.offsetParent !== null);
    if (nodes.length === 0) return;
    const first = nodes[0];
    const last = nodes[nodes.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  $effect(() => {
    const dialog = shell.dialog ?? "";
    if (dialog === primedDialog) return;
    if (dialog !== "credential") shell.draftSecret = "";
    primedDialog = dialog;
    shell.actionError = null;
    if (dialog === "branch") shell.checkoutNewBranch = shell.settings.checkoutAfterCreate;
    if (dialog === "rebase") shell.updateRefs = shell.settings.rebaseUpdateRefs;
    if (dialog === "merge") {
      shell.mergeSummary = "";
      shell.mergeBody = "";
      shell.mergeAutoSummary = "";
      shell.mergeFiles = [];
      void shell.loadMergePreview();
    }
  });

  $effect(() => {
    const dialog = shell.dialog ?? "";
    if (!dialog) return;
    lastFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    queueMicrotask(() => {
      const box = document.querySelector<HTMLElement>(".dialog[data-dialog]");
      if (!box) return;
      box.setAttribute("aria-modal", "true");
      const title = box.querySelector<HTMLElement>("h2");
      if (title) {
        title.id = "awegit-dialog-title";
        box.setAttribute("aria-labelledby", title.id);
      } else {
        box.setAttribute("aria-label", shell.tr("dialog.preferences"));
      }
      if (box.dataset.dialog === "conflictAgent") {
        const cancel = box.querySelector<HTMLElement>("[data-conflict-cancel]");
        (cancel ?? box).focus({ preventScroll: true });
        return;
      }
      const fields = [...box.querySelectorAll<HTMLElement>('input:not([type="checkbox"]):not([type="radio"]):not([type="hidden"]):not([type="color"]), select, textarea, [role="combobox"]')];
      const target = fields.find((item) => item.offsetParent !== null) ?? box;
      target.focus({ preventScroll: true });
      if (target instanceof HTMLTextAreaElement) {
        target.setSelectionRange(0, 0);
        target.scrollTop = 0;
      }
      (target?.closest<HTMLElement>(".pref-page") ?? box.querySelector<HTMLElement>(".pref-page, form"))?.scrollTo({ top: 0 });
    });
    return () => {
      if (!shell.dialog) lastFocus?.focus?.();
    };
  });
  const focusOnMount = (node: HTMLInputElement) => shell.focusOnMount(node);
  const focusWhen = (node: HTMLInputElement, on: boolean) => shell.focusWhen(node, on);
</script>

{#snippet rebaseStep(step: RebaseStep, index: number)}
  <div class="composer-row" role="listitem" draggable="true" ondragstart={() => (shell.dragStep = index)} ondragover={(event) => event.preventDefault()} ondrop={() => { if (shell.dragStep == null || shell.dragStep === index) return; const copy = [...shell.rebaseSteps]; const [item] = copy.splice(shell.dragStep, 1); copy.splice(index, 0, item); shell.rebaseSteps = copy; shell.dragStep = null; }}>
    <input type="checkbox" checked={rebasePicked.has(step.rev)} aria-label={`${shell.tr("dialog.rebaseVerb")} ${step.summary}`} title={step.summary} onchange={() => { shell.rebasePicked = rebasePicked.has(step.rev) ? shell.rebasePicked.filter((rev) => rev !== step.rev) : [...shell.rebasePicked, step.rev]; }} />
    <select aria-label={`${shell.tr("dialog.rebaseVerb")} ${step.summary}`} value={step.verb} onchange={(event) => shell.setRebaseVerb(step.rev, event.currentTarget.value)}>
      <option value="pick">pick</option>
      <option value="reword">reword</option>
      <option value="squash">squash</option>
      <option value="fixup">fixup</option>
      <option value="drop">drop</option>
      <option value="edit">edit</option>
    </select>
    <span>{step.summary}</span>
  </div>
  {#if step.verb === "reword" || step.verb === "squash" || step.verb === "exec"}
    <input placeholder={shell.tr("dialog.message")} aria-label={shell.tr("dialog.message")} bind:value={step.message} />
  {/if}
{/snippet}

{#snippet staleBranch(name: string)}
  <label class="check"><input type="checkbox" checked={stalePicked.has(name)} onchange={() => { shell.stalePicked = stalePicked.has(name) ? shell.stalePicked.filter((item) => item !== name) : [...shell.stalePicked, name]; }} /> {name}</label>
{/snippet}

{#snippet pushRef(name: string)}
  <label class="check" title={name}>
    <input type="checkbox" checked={shell.pushRefsSelected.has(name)} onchange={(event) => {
      const next = new Set(shell.pushRefsSelected);
      if (event.currentTarget.checked) next.add(name);
      else next.delete(name);
      shell.pushRefsSelected = next;
    }} /> <span>{name}</span>
  </label>
{/snippet}

{#if shell.dialog}
    <div class="scrim" class:slider-preview={shell.dialog === "prefs" && shell.prefSliderDragging} role="presentation" onclick={() => { if (shell.writeBlocked || shell.dialog === "prefs") return; closeDialog(); }}>
      <div class="dialog {dialogSize(shell.dialog ?? "")}" class:prefs={shell.dialog === "prefs"} class:slider-dragging={shell.dialog === "prefs" && shell.prefSliderDragging} class:path-dialog={shell.dialog === "clone"} class:workspace={shell.dialog === "workspace"} data-dialog={shell.dialog} role="dialog" tabindex="-1" onclick={(event) => event.stopPropagation()} onkeydown={trapTab}>
      <button class="dialog-close" type="button" aria-label={shell.tr("chrome.close")} title={shell.tr("chrome.close")} onclick={closeDialog}>×</button>
      {#if shell.dialog === "worktree"}
        {#key shell.worktreeDialog}
          <WorktreeDialog view={shell.worktreeDialog} />
        {/key}
      {:else if shell.dialog === "conflictAgent"}
        <ConflictAgentDialog />
      {:else}
      <form
        onchange={() => { if (shell.dialog === "prefs") void shell.savePrefs(false); }}
        onsubmit={async (event) => {
          event.preventDefault();
          if (loading || messageBlockReason) return;
          if (shell.dialog === "branch") {
            const name = shell.branchName(shell.draft);
            const path = shell.repoPath(), checkout = shell.checkoutNewBranch;
            const outcome = await shell.mutate({ action: "createBranch", name, start: shell.draftExtra || null });
            if (checkout && outcome === "completed") await shell.mutate({ action: "checkout", name }, "user", false, path);
          }
          else if (shell.dialog === "clone") {
            if (shell.cloneIntent === "init") void shell.startInit();
            else void shell.startClone();
          }
          else if (shell.dialog === "command") void shell.runCommand({ command: shell.draftUser || shell.draft, prompt: shell.commandPrompt });
          else if (shell.dialog === "flow") void shell.mutate({ action: "gitFlowStart", name: shell.draft, kind: shell.flowKind });
          else if (shell.dialog === "prefs") void shell.savePrefs();
          else if (shell.dialog === "reset" && !shell.progress && shell.draft) shell.confirmReset(shell.draft, shell.resetMode, shell.draftExtra);
          else if (shell.dialog === "editorImport") shell.importEditorCandidates();
          else if (shell.dialog === "tag") {
            const path = shell.repoPath(), push = shell.settings.pushTagOnCreate, forceWithLease = shell.settings.forceWithLease;
            const outcome = await shell.mutate({ action: "tag", name: shell.draft, rev: shell.draftExtra || "HEAD", message: shell.draftUser });
            if (outcome === "completed" && push) await shell.mutate({ action: "push", remote: null, setUpstream: true, tags: true, forceWithLease, killerPush: shell.settings.killerPush, rebase: shell.settings.pullRebase }, "user", false, path);
          }
          else if (shell.dialog === "remote") {
            const name = shell.remoteEdit ? shell.draft.trim() : shell.remoteName();
            const url = shell.draftExtra.trim();
            const path = shell.repoPath();
            const editing = shell.remoteEdit;
            const accountId = remotePickValue;
            const clearOverride = remoteLoadedOverride !== "" && !accountId;
            const outcome = editing
              ? await shell.mutate({ action: "setRemoteUrl", name, url })
              : await shell.mutate({ action: "addRemote", name, url });
            if (outcome === "completed" && path && name && (accountId || clearOverride)) {
              await invoke("save_remote_account", { path, remote: name, accountId }).catch((error) => (shell.actionError = shell.message(error)));
            }
          }
          else if (shell.dialog === "fetch") {
            const remote = shell.syncAll ? null : shell.draft || null;
            const prune = shell.settings.fetchPrune;
            const tags = shell.syncTags;
            shell.settings = { ...shell.settings, fetchPrune: prune, fetchAllRemotes: shell.syncAll, fetchTags: tags };
            void shell.savePrefs(false);
            shell.dialog = null;
            void shell.mutate({ action: "fetch", remote, prune, tags });
          }
          else if (shell.dialog === "pull") {
            const request = shell.draft && shell.draftExtra
              ? { action: "pullRef", remote: shell.draft, branch: shell.draftExtra, rebase: shell.syncRebase, autostash: true }
              : { action: "pull", rebase: shell.syncRebase, autostash: true };
            shell.settings = { ...shell.settings, pullRebase: shell.syncRebase };
            void shell.savePrefs(false);
            shell.dialog = null;
            void shell.mutate(request);
          }
          else if (shell.dialog === "push") {
            const target = shell.pushTarget(shell.pushBranch, shell.pushTo);
            const custom = shell.pushCustom?.trim();
            if (shell.pushCustom !== null && (!custom || !target || !shell.pushBranch)) return;
            const remoteRef = custom?.startsWith("refs/") ? custom : undefined;
            const request = target && shell.pushBranch
              ? {
                action: "pushRef", remote: target.remote, branch: shell.pushBranch, remoteRef,
                remoteBranch: remoteRef ? "" : custom ?? target.branch, setUpstream: !remoteRef && target.setUpstream,
                tags: shell.syncTags, forceWithLease: shell.syncForce, force: false,
                killerPush: !remoteRef && shell.settings.killerPush, rebase: shell.settings.pullRebase,
              }
              : { action: "push", remote: shell.draft || null, setUpstream: !shell.refs?.branches.some((branch) => branch.current && branch.upstream), tags: shell.syncTags, forceWithLease: shell.syncForce, killerPush: shell.settings.killerPush, rebase: shell.settings.pullRebase };
            shell.settings = { ...shell.settings, pushAllTags: shell.syncTags };
            void shell.savePrefs(false);
            shell.dialog = null;
            void shell.mutate(request);
          }
          else if (shell.dialog === "pushRefs") {
            const kind = shell.pushRefsKind;
            if (!shell.draft || !shell.pushRefsSelected.size || shell.pushRefsDisabled(kind)) return;
            void shell.mutate({ action: "pushRefs", kind, remote: shell.draft, names: [...shell.pushRefsSelected],
              forceWithLease: shell.syncForce, setUpstream: kind === "branches" && shell.pushRefsUpstream });
          }
          else if (shell.dialog === "stash") {
            const hasPaths = shell.stashFiles.length > 0;
            const files = [...shell.stashSelectedFiles];
            if (hasPaths && files.length === 0) return;
            shell.stashFiles = [];
            shell.stashSelectedFiles = [];
            if (hasPaths && files.length > 0) {
              await shell.mutate({ action: "stashPaths", files, message: shell.draft, includeUntracked: shell.includeUntracked });
              if (!shell.actionError) unpickFiles(shell, files);
            } else if (!hasPaths) await shell.mutate({ action: "stash", message: shell.draft, includeUntracked: shell.includeUntracked });
          }
          else if (shell.dialog === "rename") void shell.mutate({ action: "renameBranch", name: shell.draft, to: shell.draftExtra });
          else if (shell.dialog === "upstream") void shell.mutate({ action: "setUpstream", branch: shell.draft, upstream: shell.draftExtra });
          else if (shell.dialog === "reword") void shell.mutate({ action: "reword", rev: shell.draftExtra || "HEAD", summary: shell.draft });
          else if (shell.dialog === "rebase" && shell.selectedCommit) void shell.mutate({ action: "rebaseInteractive", onto: shell.selectedCommit, drop: [], steps: buildRebaseSteps(shell.rebaseSteps, shell.rebasePicked), autostash: true, updateRefs: shell.updateRefs });
          else if (shell.dialog === "aiMerge") {
            await launchAiMerge(shell);
            return;
          }
          else if (shell.dialog === "merge") void shell.mutate({ action: "merge", name: shell.draft, squash: shell.draftExtra === "squash", noFf: shell.draftExtra === "no-ff", autostash: true, summary: shell.mergeSummary, description: shell.mergeBody });
          else if (shell.dialog === "continue") void shell.mutate({ action: "continue", message: shell.editContinue ? shell.draft : "" });
          else if (shell.dialog === "repo") {
            const path = shell.repoPath(), name = shell.draft, email = shell.draftExtra;
            const request = { action: "setSignOff", enabled: shell.repoSignOff, format: shell.draftUser || shell.settings.signOffFormat };
            shell.dialog = null;
            try {
              await invoke("set_repo_author", { path, name, email });
              await shell.mutate(request, "user", false, path);
            } catch (error) {
              shell.actionError = shell.message(error);
            }
          }
          else if (shell.dialog === "patch") {
            if (!patchReady || shell.writeBlocked || shell.progress || shell.conflicted) return;
            if (shell.patchFile || shell.patchCommit) {
              const source = shell.patchFile ? { file: shell.patchFile } : { text: shell.draft };
              void shell.mutate({ action: "importPatch", source, createCommits: shell.patchCommit });
            } else void shell.mutate({ action: "applyPatch", patch: shell.draft });
          }
          else if (shell.dialog === "exportPatch") void exportPatch();
          else if (shell.dialog === "remoteRefspecs") void saveRefspecs();
          else if (shell.dialog === "submodule") void shell.mutate({ action: "submoduleAdd", url: shell.draft, path: shell.draftExtra });
          else if (shell.dialog === "workspace") {
            if (shell.draft.trim()) {
              shell.dialog = null;
              await shell.createWorkspace(shell.draft);
            }
          }
          else if (shell.dialog === "gitignore") void shell.mutate({ action: "writeGitignore", text: shell.draft });
          else if (shell.dialog === "stashRename") void shell.mutate({ action: "stashRename", name: shell.draftExtra, message: shell.draft });
          else if (shell.dialog === "stashBranch") void shell.mutate({ action: "stashBranch", name: shell.draftExtra, branch: shell.draft });
          else if (shell.dialog === "github") {
            try {
              const url = await invoke<string>("create_hosted_repo", { forgeName: shell.hostForge, name: shell.draft, privateRepo: shell.privateRepo, host: shell.draftExtra, org: shell.draftUser || shell.settings.azureOrg });
              shell.dialog = null;
              if (url) void openUrl(url);
            } catch (error) {
              shell.actionError = shell.message(error);
            }
          }
          else if (shell.dialog === "mailmap") void shell.mutate({ action: "writeMailmap", text: shell.draft });
          else if (shell.dialog === "ssh") {
            const text = shell.draft, gen = shell.dialogLoadGen;
            try {
              await invoke("write_ssh_config", { text });
              if (shell.dialog === "ssh" && shell.dialogLoadGen === gen && shell.draft === text) shell.dialog = null;
            } catch (error) {
              if (shell.dialog === "ssh" && shell.dialogLoadGen === gen) shell.actionError = shell.message(error);
            }
          }
          else if (shell.dialog === "pushAs") {
            const target = shell.draftUser.trim();
            const remoteRef = target.startsWith("refs/") ? target : undefined;
            void shell.mutate({
              action: "pushRef", remote: shell.draftExtra || "origin", branch: shell.draft,
              remoteBranch: remoteRef ? "" : target, remoteRef,
              forceWithLease: false, force: false, killerPush: !remoteRef && shell.settings.killerPush, rebase: shell.settings.pullRebase,
            });
          }
          else if (shell.dialog === "askInput" && shell.pendingCommand) {
            const answers = Object.keys(shell.fieldValues).length > 0 ? { ...shell.fieldValues } : { input: shell.draft };
            const text = shell.fillCommand(shell.pendingCommand.command, answers);
            shell.pendingCommand = null;
            if (/^https?:\/\//i.test(text.trim())) {
              shell.dialog = null;
              void openUrl(text.trim());
            } else shell.sendCommand(text);
          }
          else if (shell.dialog === "renameTab") {
            shell.settings = { ...shell.settings, tabLabels: shell.pairSetting(shell.settings.tabLabels, shell.draftExtra, shell.draft) };
            void shell.savePrefs(false);
            shell.dialog = null;
          }
          else if (shell.dialog === "colorTab") {
            shell.settings = { ...shell.settings, tabColors: shell.pairSetting(shell.settings.tabColors, shell.draftExtra, shell.draft) };
            void shell.savePrefs(false);
            shell.dialog = null;
          }
          else if (shell.dialog === "groupRename" && shell.draft.trim()) {
            const folder = shell.draftExtra;
            shell.settings = { ...shell.settings, groupNames: [...shell.settings.groupNames.filter((item) => !item.startsWith(`${folder}\t`)), `${folder}\t${shell.draft.trim()}`] };
            void shell.savePrefs(false);
            shell.dialog = null;
          }
          else if (shell.dialog === "squash" && shell.selectedCommit) {
            const chosen = shell.shownCommits.filter((commit) => shell.drops.includes(commit.id));
            const from = chosen.length >= 2 ? chosen[chosen.length - 1].id : shell.selectedCommit;
            const to = chosen.length >= 2 ? chosen[0].id : "HEAD";
            void shell.mutate({ action: "squash", from, to, summary: shell.draft });
          }
          else if (shell.dialog === "credential") {
            const path = shell.repoPath(), openGen = shell.openGen;
            const args = { path, protocol: shell.draft, host: shell.draftExtra, username: shell.draftUser, password: shell.draftSecret };
            shell.draftSecret = "";
            shell.dialog = null;
            try {
              await invoke("approve_credential", args);
            } catch (error) {
              if (shell.viewing(path) && shell.openGen === openGen) shell.actionError = shell.message(error);
            }
          }
        }}
      >
        {#if shell.dialog === "prefs"}
          <PrefsDialog />
        {:else if shell.dialog === "editorImport"}
          <h2>{shell.tr(shell.toolImportKind === "editor" ? "dialog.detectEditors" : shell.toolImportKind === "diff" ? "dialog.detectDiffTools" : "dialog.detectMergeTools")}</h2>
          {#if shell.editorDetecting}
            <p class="empty">{shell.tr("dialog.detectingEditors")}</p>
          {:else if shell.editorCandidates.length === 0}
            <p class="empty">{shell.tr(shell.toolImportKind === "editor" ? "dialog.noEditorsFound" : "dialog.noToolsFound")}</p>
          {:else}
            <p class="empty">{shell.tr(shell.toolImportKind === "editor" ? "dialog.editorImportHint" : "dialog.toolImportHint")}</p>
            <div class="editor-candidates">
              {#each shell.editorCandidates as item (item.path)}
                {@const added = shell.toolsOf(shell.toolImportKind).some((tool) => shell.pathsMatch(tool.path, item.path))}
                <label class="check editor-candidate">
                  <input type="checkbox" disabled={added} checked={added || shell.editorPicked.some((path) => shell.pathsMatch(path, item.path))} onchange={() => shell.toggleEditorCandidate(item.path)} />
                  <span class="editor-candidate-name">{item.name}</span>
                  <span class="meta editor-candidate-path" title={item.path}>{added ? shell.tr("dialog.editorAlreadyAdded") : item.path}</span>
                </label>
              {/each}
            </div>
          {/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" disabled={shell.editorDetecting} onclick={() => void shell.detectEditors()}>{shell.tr("dialog.detectAgain")}</button>
            <span class="grow"></span>
            <button class="text-button" type="button" onclick={() => shell.closeEditorImport()}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || shell.editorDetecting || shell.editorPicked.length === 0}>{shell.tr("dialog.importSelected")}</button>
          </div>
        {:else if shell.dialog === "update"}
          <UpdatePanel />
        {:else if shell.dialog === "reset"}
          <ResetPanel />
        {:else if shell.dialog === "flow"}
          <h2>{shell.tr("chrome.flow")}</h2>
          <label>{shell.tr("dialog.flowName")}<input bind:value={shell.draft} /></label>
          <label>{shell.tr("dialog.flowMaster")}<input bind:value={shell.settings.flowMaster} onchange={() => void shell.savePrefs(false)} /></label>
          <label>{shell.tr("dialog.flowDevelop")}<input bind:value={shell.settings.flowDevelop} onchange={() => void shell.savePrefs(false)} /></label>
          <label>{shell.tr("dialog.flowFeaturePrefix")}<input bind:value={shell.settings.flowFeature} onchange={() => void shell.savePrefs(false)} /></label>
          <label>{shell.tr("dialog.flowReleasePrefix")}<input bind:value={shell.settings.flowRelease} onchange={() => void shell.savePrefs(false)} /></label>
          <label>{shell.tr("dialog.flowHotfixPrefix")}<input bind:value={shell.settings.flowHotfix} onchange={() => void shell.savePrefs(false)} /></label>
          <label>{shell.tr("dialog.flowSupportPrefix")}<input bind:value={shell.settings.flowSupport} onchange={() => void shell.savePrefs(false)} /></label>
          <label>{shell.tr("dialog.flowKind")}
            <select bind:value={shell.flowKind}>
              <option value="feature">feature</option>
              <option value="release">release</option>
              <option value="hotfix">hotfix</option>
              <option value="support">support</option>
            </select>
          </label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => shell.mutate({ action: "gitFlowInit", master: shell.settings.flowMaster, develop: shell.settings.flowDevelop, feature: shell.settings.flowFeature, release: shell.settings.flowRelease, hotfix: shell.settings.flowHotfix, support: shell.settings.flowSupport })}>{shell.tr("dialog.flowInit")}</button>
            <span class="grow"></span>
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="text-button" type="button" onclick={() => shell.mutate({ action: "gitFlowFinish", name: shell.draft, kind: shell.flowKind })}>{shell.tr("dialog.flowFinish")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.flowStart")}</button>
          </div>
        {:else if shell.dialog === "branch"}
          <h2>{shell.tr("dialog.newBranch")}</h2>
          <label>{shell.tr("dialog.name")}<input bind:value={shell.draft} /></label>
          <label>{shell.tr("dialog.startPoint")}<input bind:value={shell.draftExtra} /></label>
          <label class="check"><input type="checkbox" bind:checked={shell.checkoutNewBranch} /> {shell.tr("dialog.checkoutAfter")}</label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.create")}</button>
          </div>
        {:else if shell.dialog === "clone"}
          <h2>{shell.cloneIntent === "init" ? shell.tr("chrome.newRepo") : shell.tr("chrome.clone")}</h2>
          {#if shell.cloneIntent === "clone"}
            <label>{shell.tr("dialog.url")}
              <input placeholder="https://github.com/org/repo.git" value={shell.draft} use:focusOnMount oninput={(event) => shell.onCloneUrl(event.currentTarget.value)} />
            </label>
          {/if}
          <label>{shell.tr("dialog.folderName")}
            <input placeholder={shell.tr("dialog.folderName")} value={shell.cloneFolder} use:focusWhen={shell.cloneIntent === "init"} oninput={(event) => shell.onCloneFolder(event.currentTarget.value)} />
          </label>
          <div class="k">{shell.tr("dialog.sourceFolder")}</div>
          {#if shell.sourceRootList().length === 0}
            <p class="empty">{shell.tr("dialog.noSourceFolders")}</p>
          {:else}
            <div class="open-col">
              {#each shell.sourceRootList() as root (root.path)}
                <button class="text-button pick clone-root" type="button" aria-pressed={shell.cloneRoot === root.path} onclick={() => (shell.cloneRoot = root.path)}>
                  <strong>{root.alias}</strong>
                  <span>{cloneTarget(root.path, shell.cloneFolder, shell.draft) || root.path}</span>
                </button>
              {/each}
            </div>
          {/if}
          <button class="text-button left" type="button" onclick={() => void shell.browseCloneRoot()}>{shell.tr("dialog.browse")}</button>
          {#if shell.cloneTargetPath}
            <p class="empty">{shell.tr("dialog.cloneInto", { path: shell.cloneTargetPath })}</p>
          {/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            {#if shell.cloneIntent === "init"}
              <button class="commit" type="submit" disabled={!shell.cloneTargetPath || !!shell.cloneJob || loading}>{shell.tr("dialog.create")}</button>
            {:else}
              <button class="text-button" type="button" disabled={!shell.cloneTargetPath || !!shell.cloneJob || loading} onclick={() => void shell.startInit()}>{shell.tr("chrome.newRepo")}</button>
              <button class="commit" type="submit" disabled={!cloneUrl(shell.draft) || !shell.cloneTargetPath || !!shell.cloneJob || loading}>{shell.tr("chrome.clone")}</button>
            {/if}
          </div>
        {:else if shell.dialog === "open"}
          <h2>{shell.tr("chrome.openRepo")}</h2>
          {#if shell.sourceRootList().length === 0}
            <p class="empty">{shell.tr("dialog.noSourceFolders")}</p>
          {:else}
            <div class="open-col">
              {#each shell.sourceRootList() as root (root.path)}
                <button class="text-button pick" type="button" onclick={() => shell.openSourceRoot(root.path)}>{root.alias}</button>
              {/each}
            </div>
          {/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="text-button" type="button" onclick={async () => { const folder = await shell.browseFolder(); if (folder) void shell.openRepo(folder); }}>{shell.tr("dialog.browse")}</button>
            <button class="text-button" type="button" onclick={() => void shell.beginClone("clone")}>{shell.tr("chrome.clone")}</button>
          </div>
        {:else if shell.dialog === "tag"}
          <h2>{shell.tr("dialog.newTag")}</h2>
          <label>{shell.tr("dialog.name")}<input bind:value={shell.draft} /></label>
          <label>{shell.tr("dialog.tagRevision")}<input bind:value={shell.draftExtra} /></label>
          <label>{shell.tr("dialog.tagMessage")}<input bind:value={shell.draftUser} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.create")}</button>
          </div>
        {:else if shell.dialog === "fetch"}
          <h2>{shell.tr("chrome.fetch")}</h2>
          <p>{shell.tr("dialog.fetchBody")}</p>
          <label class="sync-row">
            <span>{shell.tr("dialog.remoteName")}</span>
            {#if (shell.refs?.remotes.length ?? 0) > 0}
              <select bind:value={shell.draft} disabled={shell.syncAll}>
                {#each shell.refs?.remotes ?? [] as remote (remote.name)}
                  <option value={remote.name}>{remote.name}</option>
                {/each}
              </select>
            {:else}
              <input placeholder={shell.tr("dialog.remoteName")} bind:value={shell.draft} disabled={shell.syncAll} />
            {/if}
          </label>
          <label class="check sync-indent"><input type="checkbox" bind:checked={shell.syncAll} onchange={(event) => { shell.settings = { ...shell.settings, fetchAllRemotes: event.currentTarget.checked }; void shell.savePrefs(false); }} /> {shell.tr("dialog.fetchAllRemotes")}</label>
          <label class="check sync-indent"><input type="checkbox" checked={shell.settings.fetchPrune} onchange={(event) => { shell.settings = { ...shell.settings, fetchPrune: event.currentTarget.checked }; void shell.savePrefs(false); }} /> {shell.tr("dialog.pruneOnFetch")}</label>
          <label class="check sync-indent"><input type="checkbox" bind:checked={shell.syncTags} onchange={(event) => { shell.settings = { ...shell.settings, fetchTags: event.currentTarget.checked }; void shell.savePrefs(false); }} /> {shell.tr("dialog.includeTags")}</label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("chrome.fetch")}</button>
          </div>
        {:else if shell.dialog === "pull"}
          <h2>{shell.tr("chrome.pull")}</h2>
          <p>{shell.tr("dialog.pullBody")}</p>
          {#if (shell.refs?.remotes.length ?? 0) > 0}
            <div class="sync-row remote-target">
              <span>{shell.tr("dialog.remoteName")}</span>
              <div class="remote-target-body">
                {#if (shell.refs?.remotes ?? []).length > 6}
                  <select
                    aria-label={shell.tr("dialog.remoteName")}
                    value={shell.draft}
                    onchange={(event) => { shell.draft = event.currentTarget.value; shell.draftExtra = shell.pullBranchFor(shell.draft); }}
                  >
                    {#each shell.refs?.remotes ?? [] as remote (remote.name)}
                      <option value={remote.name}>{remote.name}</option>
                    {/each}
                  </select>
                {:else}
                  <div class="remote-tabs" role="tablist" aria-label={shell.tr("dialog.remoteName")}>
                    {#each shell.refs?.remotes ?? [] as remote (remote.name)}
                      <button type="button" role="tab" title={remote.url ?? remote.name} class:on={shell.draft === remote.name} aria-selected={shell.draft === remote.name} onclick={() => { shell.draft = remote.name; shell.draftExtra = shell.pullBranchFor(remote.name); }}>{remote.name}</button>
                    {/each}
                  </div>
                {/if}
                {#if (shell.refs?.remotes.find((remote) => remote.name === shell.draft)?.branches.length ?? 0) > 0}
                  <select bind:value={shell.draftExtra} aria-label={shell.tr("dialog.branch")}>
                    {#if shell.draftExtra && !(shell.refs?.remotes.find((remote) => remote.name === shell.draft)?.branches.includes(shell.draftExtra))}
                      <option value={shell.draftExtra}>{shell.draft}/{shell.draftExtra}</option>
                    {/if}
                    {#each shell.refs?.remotes.find((remote) => remote.name === shell.draft)?.branches ?? [] as branch (branch)}
                      <option value={branch}>{shell.draft}/{branch}</option>
                    {/each}
                  </select>
                {:else}
                  <input placeholder={shell.tr("dialog.branch")} aria-label={shell.tr("dialog.branch")} bind:value={shell.draftExtra} />
                {/if}
              </div>
            </div>
          {:else}
            <label class="sync-row">
              <span>{shell.tr("dialog.remoteName")}</span>
              <input placeholder={shell.tr("dialog.remoteName")} bind:value={shell.draft} />
            </label>
            <label class="sync-row">
              <span>{shell.tr("dialog.branch")}</span>
              <input placeholder={shell.tr("dialog.branch")} bind:value={shell.draftExtra} />
            </label>
          {/if}
          <div class="sync-row">
            <span>{shell.tr("dialog.pullInto")}</span>
            <strong class="sync-value">{shell.snapshot?.branch ?? ""}</strong>
          </div>
          <label class="check sync-indent"><input type="checkbox" bind:checked={shell.syncRebase} onchange={(event) => { shell.settings = { ...shell.settings, pullRebase: event.currentTarget.checked }; void shell.savePrefs(false); }} /> {shell.tr("dialog.pullWithRebase")}</label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("chrome.pull")}</button>
          </div>
        {:else if shell.dialog === "push"}
          <h2>{shell.tr("chrome.push")}</h2>
          <p>{shell.tr("dialog.pushBody")}</p>
          <label class="sync-row">
            <span>{shell.tr("dialog.branch")}</span>
            <select value={shell.pushBranch} onchange={(event) => { shell.pushBranch = event.currentTarget.value; shell.resetPushTarget(); }}>
              {#if shell.pushBranch && !(shell.refs?.branches.some((branch) => branch.name === shell.pushBranch))}
                <option value={shell.pushBranch}>{shell.pushBranch}</option>
              {/if}
              {#each shell.refs?.branches ?? [] as branch (branch.name)}
                <option value={branch.name}>{branch.name}</option>
              {/each}
            </select>
          </label>
          <div class="sync-row remote-target">
            <span>{shell.tr("dialog.pushTo")}</span>
            <div class="remote-target-body">
              {#if (shell.refs?.remotes ?? []).length > 0}
                {#if (shell.refs?.remotes ?? []).length > 6}
                  <select aria-label={shell.tr("dialog.pushTo")} value={shell.pushRemoteName()} onchange={(event) => shell.selectPushRemote(event.currentTarget.value)}>
                    {#each shell.refs?.remotes ?? [] as remote (remote.name)}
                      <option value={remote.name}>{remote.name}</option>
                    {/each}
                  </select>
                {:else}
                  <div class="remote-tabs" role="tablist" aria-label={shell.tr("dialog.pushTo")}>
                    {#each shell.refs?.remotes ?? [] as remote (remote.name)}
                      <button type="button" role="tab" title={remote.url ?? remote.name} class:on={shell.pushRemoteName() === remote.name} aria-selected={shell.pushRemoteName() === remote.name} onclick={() => shell.selectPushRemote(remote.name)}>{remote.name}</button>
                    {/each}
                  </div>
                {/if}
                <select value={shell.pushCustom === null ? shell.pushTo : "custom"} aria-label={shell.tr("dialog.remoteBranch")} onchange={(event) => {
                  const value = event.currentTarget.value;
                  shell.pushCustom = value === "custom" ? "" : null;
                  if (shell.pushCustom === null) shell.pushTo = value;
                }}>
                  {#each shell.pushBranchOptions() as option (option.value)}
                    <option value={option.value}>{option.label}</option>
                  {/each}
                  <option value="custom">{shell.tr("dialog.pushCustomDestination")}</option>
                </select>
                {#if shell.pushCustom !== null}
                  <input aria-label={shell.tr("dialog.pushDestination")} placeholder={shell.tr("dialog.pushDestination")} bind:value={shell.pushCustom} required />
                {/if}
              {:else}
                <span class="remote-target-empty">{shell.tr("dialog.noRemotes")}</span>
              {/if}
            </div>
          </div>
          <label class="check sync-indent"><input type="checkbox" bind:checked={shell.syncTags} onchange={(event) => { shell.settings = { ...shell.settings, pushAllTags: event.currentTarget.checked }; void shell.savePrefs(false); }} /> {shell.tr("dialog.pushAllTags")}</label>
          <label class="check sync-indent"><input type="checkbox" bind:checked={shell.syncForce} /> {shell.tr("dialog.forcePush")}</label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || shell.pushCustom !== null && !shell.pushCustom.trim()}>{shell.tr("chrome.push")}</button>
          </div>
        {:else if shell.dialog === "stash"}
          <h2>{shell.tr("chrome.stash")}</h2>
          {#if shell.stashFiles.length > 0}
            <div class="path-picker" data-dialog-files>
              <div class="path-picker-count">{shell.tr("dialog.fileCount", { count: String(shell.stashFiles.length) })}</div>
              <ol class="path-picker-list">
                {#each shell.stashFiles as file (file)}
                  {@const cut = Math.max(file.lastIndexOf("/"), file.lastIndexOf("\\"))}
                  <li title={file}>
                    <label class="path-picker-item">
                      <input type="checkbox" checked={shell.stashSelectedFiles.includes(file)} aria-label={file} onchange={(event) => toggleStashFile(file, event.currentTarget.checked)} />
                      <span class="path-picker-path"><span class="path-picker-dir">{cut > 0 ? file.slice(0, cut + 1) : ""}</span><span class="path-picker-name">{cut > 0 ? file.slice(cut + 1) : file}</span></span>
                    </label>
                  </li>
                {/each}
              </ol>
            </div>
          {/if}
          <label>{shell.tr("dialog.message")}<input bind:value={shell.draft} /></label>
          <label class="check"><input type="checkbox" bind:checked={shell.includeUntracked} /> {shell.tr("dialog.includeUntracked")}</label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || shell.stashFiles.length > 0 && shell.stashSelectedFiles.length === 0}>{shell.tr("chrome.stash")}</button>
          </div>
        {:else if shell.dialog === "rename"}
          <h2>{shell.tr("dialog.renameBranch")}</h2>
          <label>{shell.tr("dialog.currentName")}<input bind:value={shell.draft} /></label>
          <label>{shell.tr("dialog.to")}<input bind:value={shell.draftExtra} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.renameBranch")}</button>
          </div>
        {:else if shell.dialog === "upstream"}
          <h2>{shell.tr("menu.setUpstream")}</h2>
          <div class="dialog-subject" title={shell.draft}>{shell.draft}</div>
          <label>{shell.tr("dialog.upstreamEmpty")}<input bind:value={shell.draftExtra} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "reword"}
          <h2>{shell.tr("dialog.rewordTitle", { name: shell.draftExtra.slice(0, 7) })}</h2>
          <label>{shell.tr("dialog.message")}<input bind:value={shell.draft} aria-invalid={!!subjectError} aria-describedby={subjectError ? "dialog-subject-error" : undefined} /></label>
          {#if messageBlockReason}<p class="dialog-error" id="dialog-subject-error" role="status">{messageBlockReason}</p>{/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" title={messageBlockReason || undefined} disabled={loading || !!messageBlockReason}>{shell.tr("dialog.rewordAction")}</button>
          </div>
        {:else if shell.dialog === "rebase"}
          <h2>{shell.tr("dialog.rebase")}</h2>
          <p class="empty">{!shell.rebaseConflictKnown ? shell.tr("flow.preview-unavailable") : shell.rebaseConflictFiles.length === 0 ? shell.tr("dialog.conflictNone") : shell.tr("dialog.conflictSome", { name: shell.rebaseConflictFiles.join(", ") })}</p>
          <p class="empty">{shell.tr("dialog.rebaseInclude")}</p>
          <label class="check"><input type="checkbox" bind:checked={shell.updateRefs} /> {shell.tr("dialog.updateRefs")}</label>
          <div class="dialog-scroll">
          {#if rebaseEntries.length > 100}
            <WrappedRows items={rebaseEntries} rowHeight={40}>
              {#snippet children(entry, index)}<div class="rebase-entry">{@render rebaseStep(entry.step, index)}</div>{/snippet}
            </WrappedRows>
          {:else}
            {#each shell.rebaseSteps as step, index (step.rev)}{@render rebaseStep(step, index)}{/each}
          {/if}
          </div>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => { shell.rebaseSteps = [...shell.rebaseSteps, { verb: "break", rev: `break-${Date.now()}`, summary: "break", message: "" }]; }}>break</button>
            <button class="text-button" type="button" onclick={() => { shell.rebaseSteps = [...shell.rebaseSteps, { verb: "exec", rev: `exec-${Date.now()}`, summary: "exec", message: "echo awegit" }]; }}>exec</button>
            <span class="grow"></span>
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={shell.mode !== "live" || shell.rebasePicked.length === 0 || loading}>{shell.tr("dialog.startRebase")}</button>
          </div>
        {:else if shell.dialog === "pushRefs"}
          <h2>{shell.tr(shell.pushRefsKind === "branches" ? "menu.pushSelectedBranches" : "menu.pushSelectedTags")}</h2>
          <label>{shell.tr("dialog.remoteName")}
            <select bind:value={shell.draft}>
              {#each shell.refs?.remotes ?? [] as remote (remote.name)}<option value={remote.name}>{remote.name}</option>{/each}
            </select>
          </label>
          <input type="search" aria-label={shell.tr("chrome.search")} placeholder={shell.tr("chrome.search")} bind:value={shell.pushRefsQuery} />
          <div class="branch-pick-list">
            {#if pushRefsEntries.length > 100}
              <WrappedRows items={pushRefsEntries} rowHeight={26}>
                {#snippet children(entry)}<div class="push-ref-entry">{@render pushRef(entry.text)}</div>{/snippet}
              </WrappedRows>
            {:else}
              {#each pushRefsEntries as entry (entry.text)}{@render pushRef(entry.text)}{/each}
            {/if}
          </div>
          <label class="check"><input type="checkbox" bind:checked={shell.syncForce} /> {shell.tr("dialog.forceWithLease")}</label>
          {#if shell.pushRefsKind === "branches"}
            <label class="check"><input type="checkbox" bind:checked={shell.pushRefsUpstream} /> {shell.tr("dialog.pushRefsUpstream")}</label>
          {/if}
          <div class="composer-row actions">
            <span class="meta" aria-live="polite">{shell.tr("dialog.pushRefsCount", { count: String(shell.pushRefsSelected.size) })}</span>
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || !shell.draft || !shell.pushRefsSelected.size || shell.pushRefsDisabled(shell.pushRefsKind)}>{shell.tr("chrome.push")}</button>
          </div>
        {:else if shell.dialog === "patch"}
          <h2>{shell.tr("dialog.applyPatch")}</h2>
          <div class="composer-row">
            <button class="text-button" type="button" disabled={loading} onclick={pickPatchFile}>{shell.tr("dialog.patchFile")}</button>
            {#if shell.patchFile}<button class="text-button" type="button" disabled={loading} onclick={() => (shell.patchFile = "")}>{shell.tr("dialog.usePatchText")}</button>{/if}
          </div>
          {#if shell.patchFile}
            <p class="patch-targets" title={shell.patchFile}>{shell.patchFile}</p>
          {:else}
            <textarea rows="8" aria-label={shell.tr("dialog.patchBody")} placeholder={shell.tr("dialog.patchBody")} bind:value={shell.draft}></textarea>
            <div class="patch-targets" aria-live="polite">{#each patchTargets.slice(0, 100) as file}<div>{file}</div>{/each}{#if patchTargets.length > 100}<div>… {patchTargets.length}</div>{/if}</div>
          {/if}
          <label class="check"><input type="checkbox" bind:checked={shell.patchCommit} /> {shell.tr("dialog.patchCreateCommits")}</label>
          {#if shell.patchCommit}<p class="empty">{shell.tr("dialog.patchCommitHint")}</p>{/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || !patchReady || shell.writeBlocked || !!shell.progress || shell.conflicted}>{shell.tr("dialog.applyNow")}</button>
          </div>
        {:else if shell.dialog === "exportPatch"}
          <h2>{shell.tr("menu.exportPatch")}</h2>
          <p class="empty">{shell.tr("dialog.patchRangeHint")}</p>
          <label>{shell.tr("dialog.patchFirstCommit")}<input spellcheck="false" bind:value={shell.draft} disabled={loading} /></label>
          <label>{shell.tr("dialog.patchLastCommit")}<input spellcheck="false" bind:value={shell.draftExtra} disabled={loading} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || !shell.draft.trim() || !shell.draftExtra.trim()}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "remoteRefspecs"}
          <h2>{shell.tr("menu.editRefspecs")} {shell.draft}</h2>
          <p class="empty">{shell.tr("dialog.refspecsHint")}</p>
          <label>{shell.tr("dialog.fetchRefspecs")}<textarea rows="4" spellcheck="false" bind:value={shell.draftExtra} disabled={loading || !shell.refspecsBefore}></textarea></label>
          <label>{shell.tr("dialog.pushRefspecs")}<textarea rows="4" spellcheck="false" bind:value={shell.draftUser} disabled={loading || !shell.refspecsBefore}></textarea></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || !shell.refspecsBefore || shell.writeBlocked}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "submodule"}
          <h2>{shell.tr("dialog.addSubmodule")}</h2>
          <label>{shell.tr("dialog.url")}<input bind:value={shell.draft} /></label>
          <label>{shell.tr("dialog.path")}<input bind:value={shell.draftExtra} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.create")}</button>
          </div>
        {:else if shell.dialog === "workspace"}
          <h2>{shell.tr("chrome.workspace")}</h2>
          <div class="workspace-list">
            {#each shell.settings.workspaces as item (item.id)}
              <div class="workspace-row" class:current={item.id === shell.settings.currentWorkspace}>
                <span class="workspace-mark" aria-hidden="true"></span>
                {#if item.id === recentWorkspaceId}
                  <span class="workspace-name-fixed" title={shell.workspaceName(item)}>{shell.workspaceName(item)}</span>
                {:else}
                  <input value={item.name} aria-label={shell.tr("chrome.workspaceName")} onchange={(event) => shell.renameWorkspace(item.id, event.currentTarget.value)} />
                {/if}
                <span class="workspace-count" title={shell.tr("chrome.manager")}>{item.repositories.length}</span>
                {#if item.id !== recentWorkspaceId}
                  <button class="text-button workspace-delete" type="button" onclick={() => shell.ask(shell.tr("dialog.deleteWorkspace"), shell.tr("dialog.deleteWorkspaceBody"), () => void shell.deleteWorkspace(item.id), [], { subject: item.name, danger: true })}>{shell.tr("menu.delete")}</button>
                {/if}
              </div>
            {/each}
          </div>
          <div class="composer-row actions workspace-create">
            <label class="grow">{shell.tr("chrome.workspaceName")}<input bind:value={shell.draft} /></label>
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("chrome.workspaceCreate")}</button>
          </div>
        {:else if shell.dialog === "merge"}
          {@const into = shell.mergeInto || shell.snapshot?.branch || "HEAD"}
          {@const dirty = (shell.snapshot?.staged.length ?? 0) > 0 || (shell.snapshot?.unstaged.some((file) => file.kind !== "untracked") ?? false)}
          <h2>{shell.tr(shell.draftExtra === "squash" ? "dialog.mergeSquashTitle" : "dialog.mergeTitleLine", { source: shell.draft, into })}</h2>
          <div class="merge-route">
            <span>{shell.draft}</span>
            <span class="meta" aria-hidden="true">→</span>
            <span>{into}</span>
          </div>
          <label>{shell.tr("dialog.merge")}
            <select value={shell.draftExtra} onchange={(event) => { const target = event.currentTarget; if (!(target instanceof HTMLSelectElement)) return; shell.draftExtra = target.value; shell.refreshMergeSummary(); }}>
              <option value="ff">{shell.tr("dialog.fastForward")}</option>
              <option value="no-ff">{shell.tr("dialog.noFastForward")}</option>
              <option value="squash">{shell.tr("dialog.squash")}</option>
            </select>
          </label>
          <label>{shell.tr("dialog.message")}
            <input bind:value={shell.mergeSummary} />
          </label>
          <label>{shell.tr("dialog.mergeDetail")}
            <textarea class="merge-body" rows="6" bind:value={shell.mergeBody}></textarea>
          </label>
          <p class="empty">{shell.tr("dialog.mergeFileCount", { count: String(shell.mergeFiles.length) })}</p>
          {#if shell.draftExtra === "ff"}<p class="empty">{shell.tr("dialog.mergeFastForwardNote")}</p>{/if}
          {#if dirty}<p class="empty">{shell.tr("dialog.mergeAutostash")}</p>{/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.merge")}</button>
          </div>
        {:else if shell.dialog === "aiMerge" && shell.aiMerge}
          {@const state = shell.aiMerge}
          {@const options = aiMergeBranchOptions(shell.refs)}
          {@const desktops = shell.settings.agentDesktops.filter((app) => !!shell.settings.agentDesktopFound?.[app.id])}
          {@const clis = shell.settings.terminalClis.filter((cli) => !!shell.settings.terminalCliFound?.[cli.id])}
          {@const sourceName = state.source.trim()}
          {@const targetName = state.target.trim()}
          {@const targetLocal = targetIsLocal(shell, targetName)}
          {@const repo = shell.repoPath() ?? ""}
          {@const dirty = !!repo && shell.pathsMatch(state.directory, repo) && ((shell.snapshot?.staged.length ?? 0) > 0 || !!shell.snapshot?.unstaged.some((file) => file.kind !== "untracked"))}
          {@const desktopOn = state.agentKind === "desktop" && desktops.some((app) => app.id === state.agentId)}
          {@const cliOn = state.agentKind === "cli" && clis.some((cli) => cli.id === state.agentId)}
          <h2>{shell.tr("dialog.aiMergeTitle")}</h2>
          <div class="agent-dialog-body">
          <div class="ai-merge-route">
            <AiMergeBranchField side="source" label={shell.tr("dialog.aiMergeFrom")} branches={options.sources} value={state.source} disabled={loading} onchange={(branch) => setAiMergeSource(shell, branch)} />
            <span aria-hidden="true">→</span>
            <AiMergeBranchField side="target" label={shell.tr("dialog.aiMergeTo")} branches={options.targets} value={state.target} disabled={loading} onchange={(branch) => setAiMergeTarget(shell, branch)} />
          </div>
          <p data-ai-merge-directory>{shell.tr("dialog.aiMergeDirectory", { path: state.directory })}</p>
          {#if sourceName !== "" && sourceName === targetName}<p class="empty" role="status">{shell.tr("dialog.aiMergeSameBranch")}</p>{/if}
          {#if targetName !== "" && !targetLocal}<p class="empty" role="status">{shell.tr("dialog.aiMergeTargetLocal")}</p>{/if}
          {#if shell.progress}<p class="empty" role="status">{shell.tr("dialog.aiMergeInProgress")}</p>{/if}
          {#if !state.checkedOut}<p class="empty" role="status">{shell.tr("dialog.aiMergeSituationCheckout")}</p>{/if}
          {#if dirty}<p class="empty" role="status">{shell.tr("dialog.aiMergeDirty")}</p>{/if}
          <div class="ai-merge-agents">
            <p>{shell.tr("dialog.aiMergeAgents")}</p>
            {#if desktops.length === 0}
              <p>{shell.tr("dialog.aiMergeNone")}</p>
            {:else}
              {#each desktops as app (app.id)}
                <label class="check">
                  <input type="radio" name="ai-merge-agent" data-ai-merge-agent data-agent-kind="desktop" data-agent-id={app.id} checked={state.agentKind === "desktop" && state.agentId === app.id} disabled={loading} onchange={() => setAiMergeAgent(shell, "desktop", app.id)} />
                  <span>{app.name.trim() || app.url.trim() || app.id}</span>
                </label>
              {/each}
            {/if}
          </div>
          <div class="ai-merge-agents">
            <p>{shell.tr("dialog.aiMergeClis")}</p>
            {#if clis.length === 0}
              <p>{shell.tr("dialog.aiMergeNone")}</p>
            {:else}
              {#each clis as cli (cli.id)}
                <label class="check">
                  <input type="radio" name="ai-merge-agent" data-ai-merge-agent data-agent-kind="cli" data-agent-id={cli.id} checked={state.agentKind === "cli" && state.agentId === cli.id} disabled={loading} onchange={() => setAiMergeAgent(shell, "cli", cli.id)} />
                  <span>{cli.name.trim() || cli.path.trim() || cli.id}</span>
                </label>
              {/each}
            {/if}
          </div>
          <p class="empty" data-ai-merge-note>{desktopOn ? shell.tr("dialog.aiMergeDesktopNote") : cliOn ? shell.tr("dialog.aiMergeCliNote") : shell.tr("dialog.aiMergeNoneHint")}</p>
          <label class="ai-merge-prompt-language">
            <span>{shell.tr("dialog.aiMergePromptLanguage")}</span>
            <select value={state.promptLanguage} disabled={loading} onchange={(event) => setAiMergePromptLanguage(shell, event.currentTarget.value as AiMergePromptLanguage)}>
              <option value="zh">{shell.tr("dialog.chinese")}</option>
              <option value="en">{shell.tr("dialog.english")}</option>
              {#if shell.settings.aiMergePrompt.trim()}
                <option value="custom">{shell.tr("dialog.aiMergePromptCustom")}</option>
              {/if}
            </select>
          </label>
          {#key state.promptRevision}
            <AgentPromptEditor id="ai-merge-prompt" label={shell.tr("dialog.aiMergePrompt")} pages={state.promptPages} disabled={loading} onedit={(page, text) => touchAiMergePrompt(shell, page, text)} />
          {/key}
          {#if state.promptFile}
            <div class="conflict-agent-launched" role="status">
              <p>{shell.tr("dialog.agentPastePromptFile")}</p>
              <p class="conflict-agent-brief" data-ai-merge-prompt-file>{state.promptFile}</p>
              <button class="text-button" type="button" data-agent-copy-file onclick={() => shell.copyText(state.promptFile)}>{shell.tr("dialog.agentCopyPromptFile")}</button>
            </div>
          {/if}
          </div>
          {#if state.rulesPending}<p class="empty" role="status">{shell.tr("dialog.aiMergeLoadingRules")}</p>{/if}
          {#if state.rulesError}<p class="dialog-error" role="alert">{state.rulesError}</p>{/if}
          <div class="composer-row actions">
            <AgentLaunchTest path={state.directory} disabled={loading} bind:testing={testingAgents} />
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="text-button" type="button" disabled={loading || state.rulesPending} onclick={() => regenerateAiMergePrompt(shell)}>{shell.tr("dialog.aiMergeRegenerate")}</button>
            <button class="commit" type="submit" data-ai-merge-launch disabled={loading || !aiMergeCanLaunch(shell)}>{shell.tr("dialog.aiMergeLaunch")}</button>
          </div>
        {:else if shell.dialog === "repo"}
          <h2>{shell.tr("chrome.repoSettings")}</h2>
          <label>{shell.tr("dialog.authorName")} <input bind:value={shell.draft} placeholder={shell.tr("dialog.authorEmpty")} /></label>
          <label>{shell.tr("dialog.authorEmail")} <input bind:value={shell.draftExtra} /></label>
          <label class="check"><input type="checkbox" bind:checked={shell.repoSignOff} /> {shell.tr("dialog.signOffRepo")}</label>
          <label>{shell.tr("dialog.signOffFormat")} <input bind:value={shell.draftUser} /></label>
          <p class="empty">{shell.tr("dialog.repoLocalHint")}</p>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "continue"}
          <h2>{shell.tr("dialog.continueRebase")}</h2>
          {#if shell.continueDetail}
            <p class="empty">{shell.tr("dialog.continueCurrent", { author: shell.continueDetail.author, summary: shell.continueDetail.summary })}</p>
          {/if}
          <p class="empty">{shell.tr("dialog.continueHint")}</p>
          <label class="check"><input type="checkbox" bind:checked={shell.editContinue} /> {shell.tr("dialog.continueEdit")}</label>
          {#if shell.editContinue}<label>{shell.tr("dialog.continueMessage")}<input bind:value={shell.draft} aria-invalid={!!subjectError} aria-describedby={subjectError ? "dialog-subject-error" : undefined} /></label>{/if}
          {#if messageBlockReason}<p class="dialog-error" id="dialog-subject-error" role="status">{messageBlockReason}</p>{/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" title={messageBlockReason || undefined} disabled={loading || !!messageBlockReason}>{shell.tr("dialog.continueAction")}</button>
          </div>
        {:else if shell.dialog === "features"}
          <div class="dialog-lead">
            <span class="dialog-lead-icon" aria-hidden="true">
              <svg class="line-icon" viewBox="0 0 24 24"><path d="m12 3 1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z"/><path d="M18.5 15.5 19.4 18l2.6.9-2.6.9-.9 2.6-.9-2.6L15 19l2.6-.9z"/></svg>
            </span>
            <div class="dialog-lead-copy">
              <h2>{shell.tr("dialog.featuresTitle")}</h2>
              <p class="empty">{shell.tr("dialog.featuresBody")}</p>
            </div>
          </div>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("dialog.featuresLater")}</button>
            <button class="commit" type="button" onclick={() => { shell.openFeaturesPage(); shell.dialog = null; }}>{shell.tr("dialog.featuresOpen")}</button>
          </div>
        {:else if shell.dialog === "about"}
          <h2>{shell.tr("dialog.about")} {shell.appVersion}</h2>
          <p class="empty">{shell.tr("dialog.aboutBody")}</p>
          {#if shell.appInfo}
            <p class="empty" data-build-marker={shell.appInfo.build}>{shell.tr("dialog.aboutBuild", { utc: shell.appBuildUtc(), local: shell.appBuildLocal(), zone: shell.appBuildZone() })}</p>
            <p class="empty">{shell.tr("dialog.aboutAppCode", { code: String(shell.appInfo.appCode || "—"), profile: shell.tr(shell.appInfo.debug ? "dialog.aboutProfileDebug" : "dialog.aboutProfileRelease") })}</p>
            <p class="empty">{shell.tr("dialog.aboutPlatform", { platform: shell.appInfo.platform, arch: shell.appInfo.arch, tauri: shell.appInfo.tauri })}</p>
          {/if}
          {#if shell.gitRuntime?.version}
            <p class="empty">{shell.tr("chrome.gitSummary", { version: shell.gitRuntime.version, program: shell.gitRuntime.program })}</p>
            {#if !shell.gitRuntime.lfs}<p class="empty">{shell.tr("chrome.gitNoLfs")}</p>{/if}
          {:else if shell.gitRuntime}
            <p class="empty">{shell.tr("chrome.gitMissing")}</p>
          {/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => shell.openFeaturesPage()}>{shell.tr("dialog.openGuide")}</button>
            <button class="text-button" type="button" onclick={() => void copyDiagnostics()}>{diagnosticsCopied ? shell.tr("chrome.copied") : shell.tr("dialog.copyDiagnostics")}</button>
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("chrome.close")}</button>
          </div>
        {:else if shell.dialog === "output"}
          <h2>{shell.tr("dialog.commandOutput")}</h2>
          {#if loading}<p class="empty" role="status">{shell.tr("chrome.reading")}</p>{:else}<pre class="diff-body">{shell.commandOutput}</pre>{/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("chrome.close")}</button>
          </div>
        {:else if shell.dialog === "mergeConflict"}
          <div class="dialog-lead">
            <span class="dialog-lead-icon danger" aria-hidden="true">
              <svg class="line-icon" viewBox="0 0 24 24"><path d="M10.3 4.2 2.6 18a2 2 0 0 0 1.7 3h15.4a2 2 0 0 0 1.7-3L13.7 4.2a2 2 0 0 0-3.4 0Z"/><path d="M12 9.4v4.3"/><path d="M12 17.3h.01"/></svg>
            </span>
            <div class="dialog-lead-copy">
              <h2>{shell.tr(shell.mergeConflictRestore ? "dialog.restoreConflictTitle" : "dialog.mergeConflictTitle")}</h2>
              <p class="empty">{shell.tr(shell.mergeConflictRestore ? "dialog.restoreConflictBody" : shell.progress ? "dialog.mergeConflictBodyFlow" : "dialog.mergeConflictBody", { action: shell.flowLabel() })}</p>
            </div>
          </div>
          <pre class="diff-body merge-conflict-log" data-layer="merge-conflict">{shell.commandOutput}</pre>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => { shell.mergeConflictRestore = false; shell.dialog = null; }}>{shell.tr("chrome.close")}</button>
          </div>
        {:else if shell.dialog === "remote"}
          <h2>{shell.tr("chrome.groupRemote")}</h2>
          <label>{shell.tr("dialog.url")}<input placeholder="https://github.com/org/repo.git" bind:value={shell.draftExtra} /></label>
          {#if !shell.remoteEdit && shell.draftExtra.trim()}
            <p class="empty">{shell.tr("dialog.remoteNameAuto", { name: shell.remoteName() })}</p>
          {/if}
          {#if remotePreview.host}
            {@const account = remotePreview.account}
            <div class="remote-account" data-remote-account={remotePreview.reason}>
              <p class="remote-account-title">{shell.tr("dialog.remoteAccountTitle")}</p>
              <div class="remote-account-facts">
                {#if remotePreview.protocol}<span>{remotePreview.protocol}</span>{/if}
                <span>{remotePreview.host}</span>
                {#if remotePreview.path}<span>{remotePreview.path}</span>{/if}
                {#if remotePreview.username}<span>@{remotePreview.username}</span>{/if}
              </div>
              {#if account}
                <div class="account-identity">
                  <AccountAvatar url={account.avatarUrl} initial={accountInitial(account)} />
                  <div class="account-copy">
                    <div class="account-name">
                      <span>{account.name || account.label || account.login || account.forge}</span>
                      {#if account.defaultForHost}<em class="account-badge">{shell.tr("dialog.accountsDefault")}</em>{/if}
                    </div>
                    <div class="account-meta">{[account.login ? `@${account.login}` : "", account.email].filter(Boolean).join(" · ")}</div>
                  </div>
                </div>
                <p class="account-note">{remoteReason(remotePreview.reason)}{remotePreview.ssh ? ` · ${shell.tr("dialog.accountsSshNote")}` : ` · ${shell.tr("dialog.accountsHttpsNote")}`}</p>
              {:else}
                <p class="empty">{shell.tr("dialog.remoteAccountNone", { host: remotePreview.host })}</p>
              {/if}
              {#if remotePreview.choices.length > 1}
                <label>{shell.tr("dialog.remoteAccountPick")}
                  <select aria-label={shell.tr("dialog.remoteAccountPick")} value={remotePickValue} onchange={(event) => (remoteAccountPick = (event.currentTarget as HTMLSelectElement).value)}>
                    <option value="">{shell.tr("dialog.remoteAccountAuto")}</option>
                    {#each remotePreview.choices as item (item.id)}
                      <option value={item.id}>{item.name || item.login || item.label}</option>
                    {/each}
                  </select>
                </label>
              {/if}
            </div>
          {/if}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading || !shell.draftExtra.trim()}>{shell.tr(shell.remoteEdit ? "dialog.setRemoteUrl" : "dialog.create")}</button>
          </div>
        {:else if shell.dialog === "repoInfo"}
          {#key shell.repoInfoPath}
            <RepoInfoPanel path={shell.repoInfoPath} />
          {/key}
        {:else if shell.dialog === "squash"}
          <h2>{shell.tr("dialog.squash")}</h2>
          <p class="empty">{shell.tr("dialog.squashHint")}</p>
          <input placeholder={shell.tr("dialog.message")} aria-label={shell.tr("dialog.message")} bind:value={shell.draft} />
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.squash")}</button>
          </div>
        {:else if shell.dialog === "checkoutNotice"}
          <div class="dialog-lead">
            <span class="dialog-lead-icon" aria-hidden="true">
              <svg class="line-icon" viewBox="0 0 24 24"><path d="M6 3v12a3 3 0 1 0 3 3"/><circle cx="6" cy="18" r="2.2"/><circle cx="18" cy="6" r="2.2"/><path d="M18 8.2A6 6 0 0 1 9 12"/></svg>
            </span>
            <div class="dialog-lead-copy">
              <h2>{shell.tr("menu.checkout")}</h2>
              <p class="empty">{shell.tr("dialog.checkoutStashed", { name: shell.pendingCheckout })}</p>
            </div>
          </div>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("chrome.close")}</button>
            <button class="commit" type="button" onclick={() => { shell.dialog = null; void shell.mutate({ action: "stashPop", name: "stash@{0}" }); }}>{shell.tr("dialog.applyStash")}</button>
          </div>
        {:else if shell.dialog === "activity"}
          <h2>{shell.tr("chrome.activity")}</h2>
          <pre class="diff-body">{[...shell.sessionLog, ...shell.activityLines].join("\n") || shell.tr("chrome.noChanges")}</pre>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("chrome.close")}</button>
          </div>
        {:else if shell.dialog === "mailmap"}
          <h2>{shell.tr("chrome.mailmap")}</h2>
          {#if loading}<p class="empty" role="status">{shell.tr("chrome.reading")}</p>{/if}
          <textarea rows="8" aria-label={shell.tr("chrome.mailmap")} placeholder="Name <email> <alias>" bind:value={shell.draft} disabled={loading}></textarea>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "ssh"}
          <h2>{shell.tr("chrome.sshConfig")}</h2>
          <textarea rows="10" aria-label={shell.tr("chrome.sshConfig")} bind:value={shell.draft}></textarea>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "stale"}
          <h2>{shell.tr("chrome.stale")}</h2>
          {#if loading}<p class="empty" role="status">{shell.tr("chrome.reading")}</p>{/if}
          <div class="branch-pick-list">
            {#if staleEntries.length > 100}
              <WrappedRows items={staleEntries} rowHeight={26}>
                {#snippet children(entry)}<div class="stale-entry">{@render staleBranch(entry.name)}</div>{/snippet}
              </WrappedRows>
            {:else}
              {#each shell.staleNames as name (name)}{@render staleBranch(name)}{/each}
            {/if}
          </div>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit danger" type="button" disabled={shell.stalePicked.length === 0} onclick={() => { const names = [...shell.stalePicked]; shell.ask(shell.tr("dialog.deleteBranch"), shell.tr("dialog.deleteBranchBody"), () => { shell.dialog = null; void (async () => { for (const name of names) await shell.mutate({ action: "deleteBranch", name }); })(); }, [], { subject: names.join(", "), danger: true }); }}>{shell.tr("menu.delete")}</button>
          </div>
        {:else if shell.dialog === "pushAs"}
          <h2>{shell.tr("menu.pushAs")}</h2>
          <label>{shell.tr("dialog.branch")}<input bind:value={shell.draft} /></label>
          <label>{shell.tr("dialog.remoteName")}<input bind:value={shell.draftExtra} /></label>
          <label>{shell.tr("dialog.pushDestination")}<input bind:value={shell.draftUser} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("chrome.push")}</button>
          </div>
        {:else if shell.dialog === "askInput"}
          <h2>{shell.pendingCommand?.prompt.split("\n")[0]}</h2>
          {#each Object.keys(shell.fieldValues) as label (label)}
            <label>{label}<input value={shell.fieldValues[label] ?? ""} oninput={(event) => { shell.fieldValues = { ...shell.fieldValues, [label]: (event.currentTarget as HTMLInputElement).value }; }} /></label>
          {:else}
            <label>{shell.tr("dialog.commandInput")}<input bind:value={shell.draft} /></label>
          {/each}
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.run")}</button>
          </div>
        {:else if shell.dialog === "renameTab"}
          <h2>{shell.tr("menu.renameTab")}</h2>
          <label>{shell.tr("dialog.name")}<input aria-label={shell.tr("menu.renameTab")} bind:value={shell.draft} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "colorTab"}
          <h2>{shell.tr("menu.tabColor")}</h2>
          <div class="composer-row swatch-row">
            <button class="swatch none" type="button" class:on={!shell.draft} aria-pressed={!shell.draft} title={shell.tr("menu.noColor")} aria-label={shell.tr("menu.noColor")} onclick={() => (shell.draft = "")}></button>
            {#each ["#5b8def", "#e07a3d", "#3aa76d", "#c45b8a", "#7a6ad8", "#c9a227", "#d16464"] as color (color)}
              <button class="swatch" type="button" class:on={shell.draft === color} aria-pressed={shell.draft === color} style:background={color} aria-label={color} onclick={() => (shell.draft = color)}></button>
            {/each}
            <input type="color" value={shell.draft || "#5b8def"} aria-label={shell.tr("menu.tabColor")} oninput={(event) => (shell.draft = (event.currentTarget as HTMLInputElement).value)} />
          </div>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "groupRename"}
          <h2>{shell.tr("chrome.workspaceGroupRename")}</h2>
          <label>{shell.tr("dialog.name")}<input aria-label={shell.tr("dialog.name")} bind:value={shell.draft} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "gitignore"}
          <h2>{shell.tr("dialog.gitignore")}</h2>
          <div class="composer-row">
            <button class="text-button" type="button" onclick={() => (shell.draft = "node_modules/\ndist/\n")}>Node</button>
            <button class="text-button" type="button" onclick={() => (shell.draft = "target/\n")}>Rust</button>
            <button class="text-button" type="button" onclick={() => (shell.draft = ".DS_Store\nThumbs.db\n")}>OS</button>
            <button class="text-button" type="button" onclick={() => (shell.draft = "__pycache__/\n.venv/\n")}>Python</button>
          </div>
          <textarea rows="8" aria-label={shell.tr("dialog.gitignore")} bind:value={shell.draft}></textarea>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "stats"}
          <h2>{shell.tr("chrome.stats")}</h2>
          <div class="stats-row">{#each shell.tr("dialog.weekdays").split(" ") as day}<span>{day}</span>{/each}</div>
          <div class="stats-row">{#each shell.facts?.weekday ?? [] as count, index (index)}<span title={String(count)}>{count}</span>{/each}</div>
          <p class="empty">{shell.tr("dialog.byHour")}</p>
          <div class="stats-row">{#each shell.facts?.hour ?? [] as count, index (index)}<span title={`${index}:00 ${count}`} aria-label={`${index}:00 ${count}`}>{count}</span>{/each}</div>
          <div class="treemap">
            {#each shell.facts?.hot ?? [] as item (item.path)}
              <span style:flex-grow={item.count} title={`${item.path} ${item.count}`}>{item.path.split("/").pop()}</span>
            {/each}
          </div>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("chrome.close")}</button>
          </div>
        {:else if shell.dialog === "lfs"}
          <h2>{shell.tr("chrome.lfsFiles")}</h2>
          <pre class="diff-body">{shell.facts?.lfs || shell.tr("chrome.noChanges")}</pre>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => void shell.mutate({ action: "lfsPull" })}>{shell.tr("chrome.pull")}</button>
            <button class="text-button" type="button" onclick={() => void shell.mutate({ action: "lfsPush" })}>{shell.tr("chrome.push")}</button>
            <span class="grow"></span>
            <button class="text-button" type="button" onclick={() => (shell.dialog = null)}>{shell.tr("chrome.close")}</button>
          </div>
        {:else if shell.dialog === "github"}
          <h2>{shell.tr("chrome.githubRepo")}</h2>
          <label>{shell.tr("dialog.forge")}
            <select bind:value={shell.hostForge}>
              <option value="github">GitHub</option>
              <option value="gitlab">GitLab</option>
              <option value="bitbucket">Bitbucket</option>
              <option value="azure">Azure</option>
            </select>
          </label>
          <label>{shell.tr("dialog.name")}<input placeholder={shell.tr("dialog.name")} bind:value={shell.draft} /></label>
          <label>{shell.hostForge === "azure" ? shell.tr("dialog.project") : shell.tr("dialog.host")}<input placeholder={shell.hostForge === "azure" ? shell.tr("dialog.project") : shell.tr("dialog.host")} bind:value={shell.draftExtra} /></label>
          <label>{shell.hostForge === "bitbucket" ? shell.tr("dialog.workspaceName") : shell.tr("dialog.org")}<input placeholder={shell.hostForge === "bitbucket" ? shell.tr("dialog.workspaceName") : shell.tr("dialog.org")} bind:value={shell.draftUser} /></label>
          <label class="check"><input type="checkbox" bind:checked={shell.privateRepo} /> {shell.tr("dialog.privateRepo")}</label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.create")}</button>
          </div>
        {:else if shell.dialog === "stashRename"}
          <h2>{shell.tr("menu.renameStash")}</h2>
          <label>{shell.tr("dialog.message")}<input placeholder={shell.tr("dialog.message")} bind:value={shell.draft} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.save")}</button>
          </div>
        {:else if shell.dialog === "stashBranch"}
          <h2>{shell.tr("menu.stashBranch")}</h2>
          <label>{shell.tr("dialog.branch")}<input placeholder={shell.tr("dialog.branch")} bind:value={shell.draft} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={closeDialog}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.create")}</button>
          </div>
        {:else if shell.dialog === "credential"}
          <h2>{shell.tr("dialog.httpsLogin")}</h2>
          <p class="empty">{shell.tr("dialog.httpsHint")}</p>
          <label>{shell.tr("dialog.protocol")}<input bind:value={shell.draft} /></label>
          <label>{shell.tr("dialog.host")}<input bind:value={shell.draftExtra} /></label>
          <label>{shell.tr("dialog.username")}<input bind:value={shell.draftUser} /></label>
          <label>{shell.tr("dialog.password")}<input type="password" bind:value={shell.draftSecret} /></label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={() => { shell.draftSecret = ""; closeDialog(); }}>{shell.tr("dialog.cancel")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.saveInGit")}</button>
          </div>
        {:else}
          <h2>{shell.tr("dialog.customCommands")}</h2>
          {#each shell.settings.commands as command (command.id)}
            <div class="composer-row">
              <span>{command.name}</span>
              <span class="meta">{command.target}</span>
              <span class="grow"></span>
              <button class="text-button" type="button" onclick={() => shell.runCommand(command)}>{shell.tr("dialog.run")}</button>
              <button class="text-button" type="button" onclick={() => shell.removeCommand(command.id)}>{shell.tr("menu.delete")}</button>
            </div>
          {/each}
          <input placeholder={shell.tr("dialog.name")} aria-label={shell.tr("dialog.name")} bind:value={shell.draft} />
          <select aria-label={shell.tr("dialog.commandTarget")} bind:value={shell.draftExtra}>
            <option value="repository">{shell.tr("chrome.repository")}</option>
            <option value="commit">{shell.tr("chrome.commit")}</option>
            <option value="branch">{shell.tr("dialog.branch")}</option>
            <option value="file">{shell.tr("dialog.file")}</option>
          </select>
          <input placeholder={"${repo} ${sha} ${branch} ${file} ${input}"} aria-label={shell.tr("dialog.commandTemplate")} bind:value={shell.draftUser} />
          <textarea rows="3" placeholder={shell.tr("dialog.commandPrompt")} aria-label={shell.tr("dialog.commandPrompt")} bind:value={shell.commandPrompt}></textarea>
          <label class="check"><input type="checkbox" bind:checked={shell.commandShared} /> {shell.tr("chrome.shared")}</label>
          <div class="composer-row actions">
            <button class="text-button" type="button" onclick={shell.saveCommand.bind(shell)}>{shell.tr("dialog.save")}</button>
            <button class="commit" type="submit" disabled={loading}>{shell.tr("dialog.run")}</button>
          </div>
        {/if}
      </form>
      {/if}
      {#if shell.actionError}<p class="dialog-error" role="alert">{shell.actionError}</p>{/if}
      </div>
    </div>
  {/if}
