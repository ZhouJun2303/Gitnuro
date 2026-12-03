<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { getShell } from "./context";
  import "./ChangesView.css";
  import SplitHandle from "../SplitHandle.svelte";
  import DiffPane from "./DiffPane.svelte";
  import { onVirtualScroll, syncVirtualScroll } from "../view";
  import { formatBytes } from "../format";
  import type { Row, SearchKey, Side } from "./types";
  import type { CommitType } from "./commitMessage";

  const shell = getShell();
  const suggestStyle = $derived(shell.tr(shell.settings.aiPromptStyle === "long" ? "chrome.promptLong" : "chrome.promptShort"));
  const suggestHint = $derived(shell.aiPending ? shell.tr("chrome.suggestGenerating")
    : shell.staged.length === 0 ? shell.tr("chrome.suggestNeedStaged") : shell.tr("chrome.suggestTitle", { style: suggestStyle }));
  const pickedPaths = $derived(new Set(shell.picked));
  const focusOnMount = (node: HTMLInputElement) => shell.focusOnMount(node);
  const onStagedScroll = onVirtualScroll((top) => (shell.stagedTop = top));
  const onFileScroll = onVirtualScroll((top) => (shell.fileTop = top));
  const onCombinedScroll = onVirtualScroll((top) => (shell.combinedTop = top));
  const stagedScrollSync = {
    getTop: () => shell.stagedTop,
    setTop: (top: number) => { shell.stagedTop = top; },
  };
  const fileScrollSync = {
    getTop: () => shell.fileTop,
    setTop: (top: number) => { shell.fileTop = top; },
  };
  const combinedScrollSync = {
    getTop: () => shell.combinedTop,
    setTop: (top: number) => { shell.combinedTop = top; },
  };
  let typeOpen = $state(false);
  let sizeTipOpen = $state(false);
  let sizeTip = $state<HTMLElement | null>(null);

  function onWindowPointer(event: PointerEvent) {
    if (!sizeTipOpen) return;
    const target = event.target as Node | null;
    if (target && (sizeTip?.contains(target) || (target instanceof Element && target.closest(".size-warn")))) return;
    sizeTipOpen = false;
  }

  function onWindowKey(event: KeyboardEvent) {
    if (event.key === "Escape") sizeTipOpen = false;
  }

  function treeIndent(depth: number) {
    return `calc(8px + ${depth} * var(--changes-indent-ch, 0.8) * 1ch)`;
  }

  onMount(() => {
    // A refresh while the history view was open clears the diff; reload it here
    // instead of leaving the pane on its "reading" placeholder.
    const stale = !!shell.diff && shell.diff.path !== shell.selectedPath;
    if (shell.mode === "live" && shell.selectedPath && (stale || (!shell.diff && !shell.diffError && !shell.conflictView))) {
      void shell.loadDiff();
    }
  });

  function openViewMenu(event: MouseEvent) {
    shell.openMenu(event, shell.fileViewMenu());
  }

  function flipFile(event: MouseEvent, path: string, side: Side) {
    if (event.shiftKey || event.ctrlKey || event.metaKey || event.altKey || event.button !== 0) return;
    event.preventDefault();
    void shell.flipStage(path, side);
  }

  // A click on the folder name picks every file under it, so discard and
  // stage act on the whole folder. The pick bar appears above the list, so the
  // selection waits briefly: a double-click stages the folder without moving
  // the row out from under the second click.
  let dirClickTimer = 0;

  function clearDirClick() {
    window.clearTimeout(dirClickTimer);
    dirClickTimer = 0;
  }
  onDestroy(clearDirClick);

  function onTwistClick(event: MouseEvent, path: string) {
    clearDirClick();
    if (event.button !== 0 || event.detail > 1) return;
    shell.toggleDir(path);
  }

  function onDirClick(event: MouseEvent, path: string, side: Side) {
    if (event.button !== 0 || event.detail > 1) return;
    clearDirClick();
    const repo = shell.repoPath();
    const gen = shell.openGen;
    dirClickTimer = window.setTimeout(() => {
      dirClickTimer = 0;
      if (gen === shell.openGen && shell.repoPath() === repo) shell.selectFolder(path, side, event);
    }, 280);
  }

  function flipDir(event: MouseEvent, path: string, side: Side) {
    if (event.shiftKey || event.ctrlKey || event.metaKey || event.altKey || event.button !== 0) return;
    clearDirClick();
    event.preventDefault();
    if (shell.mode !== "live" || shell.dialog || shell.menu || shell.launchOpen) return;
    shell.stageFolder(path, side === "staged");
  }

  function pickType(type: CommitType) {
    shell.rememberCommitType(type);
    shell.fitSummary();
    shell.clearComposerValidation();
    typeOpen = false;
    queueMicrotask(() => document.querySelector<HTMLInputElement>(".composer .summary-input")?.focus());
  }

  async function moveType(step: number) {
    const list = shell.commitTypeList();
    const index = list.findIndex((item) => item.name === shell.commitType);
    const next = list[(index + step + list.length) % list.length];
    if (!next) return;
    shell.rememberCommitType(next.name);
    shell.fitSummary();
    shell.clearComposerValidation();
    await tick();
    document.querySelector<HTMLElement>(".type-option.selected")?.scrollIntoView({ block: "nearest" });
  }

  function onTypeKey(event: KeyboardEvent) {
    if (event.key === "Escape") {
      typeOpen = false;
      return;
    }
    if (!typeOpen && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      event.preventDefault();
      typeOpen = true;
      return;
    }
    if (!typeOpen) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      void moveType(event.key === "ArrowDown" ? 1 : -1);
    }
  }

  // The menu renders outside the right pane: the Apple theme's backdrop-filter there
  // would otherwise become the containing block for the fixed-position menu.
  function placeTypeMenu(node: HTMLElement) {
    const place = () => {
      const chip = document.querySelector<HTMLElement>(".composer .type-chip");
      if (!chip) return;
      const rect = chip.getBoundingClientRect();
      const width = 280;
      const gap = 6;
      const spaceBelow = window.innerHeight - rect.bottom - gap - 8;
      const spaceAbove = rect.top - gap - 8;
      const openUp = spaceAbove >= 220 || spaceAbove >= spaceBelow;
      node.style.left = `${Math.max(8, Math.min(rect.left, window.innerWidth - width - 8))}px`;
      node.style.width = `${width}px`;
      node.style.maxHeight = `${Math.max(120, Math.min(320, openUp ? spaceAbove : spaceBelow))}px`;
      node.style.top = openUp ? `${Math.max(8, rect.top - gap - node.offsetHeight)}px` : `${rect.bottom + gap}px`;
    };
    place();
    const frame = requestAnimationFrame(() => {
      place();
      node.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
    });
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return {
      destroy() {
        cancelAnimationFrame(frame);
        window.removeEventListener("resize", place);
        window.removeEventListener("scroll", place, true);
      },
    };
  }

  $effect(() => {
    if (!shell.stagedSizeWarning) sizeTipOpen = false;
  });

  $effect(() => {
    if (shell.writeBlocked) typeOpen = false;
  });

  $effect(() => {
    const path = shell.selectedPath;
    const side = shell.selectedSide;
    if (!path) return;
    queueMicrotask(() => {
      document.querySelector<HTMLElement>(".file-list .file.selected, .file-list .side.selected")?.scrollIntoView({ block: "nearest" });
    });
    void side;
  });
</script>

<svelte:window onpointerdown={onWindowPointer} onkeydown={onWindowKey} />

<section class="changes-column" style:width="{shell.changesWidth}px">
        {#if shell.fileLayout === "combined"}
          <div class="status-pane unstaged-pane flex-fill">{@render combinedPane()}</div>
        {:else if !shell.settings.swapPanes}
          <div class="status-pane unstaged-pane" style:height="{shell.unstagedHeight}px">
            {@render unstagedPane()}
          </div>

          <SplitHandle
            direction="horizontal"
            bind:size={shell.unstagedHeight}
            min={100}
            max={650}
            defaultSize={280}
            label={shell.tr("chrome.resizeStage")}
            onchange={shell.handleLayoutChange.bind(shell)}
          />

          <div class="status-pane staged-pane flex-fill">
            {@render stagedPane()}
          </div>
        {:else}
          <div class="status-pane staged-pane" style:height="{shell.unstagedHeight}px">
            {@render stagedPane()}
          </div>

          <SplitHandle
            direction="horizontal"
            bind:size={shell.unstagedHeight}
            min={100}
            max={650}
            defaultSize={280}
            label={shell.tr("chrome.resizeStage")}
            onchange={shell.handleLayoutChange.bind(shell)}
          />

          <div class="status-pane unstaged-pane flex-fill">
            {@render unstagedPane()}
          </div>
        {/if}
      </section>

      <SplitHandle
        direction="vertical"
        bind:size={shell.changesWidth}
        min={220}
        max={650}
        defaultSize={300}
        label={shell.tr("chrome.resizeFiles")}
        onchange={shell.handleLayoutChange.bind(shell)}
      />

      <div class="right-stage flex-fill">
      <DiffPane />

        <SplitHandle
          direction="horizontal"
          bind:size={shell.composerHeight}
          min={120}
          max={450}
          defaultSize={170}
          reverse
          label={shell.tr("chrome.resizeComposer")}
          onchange={shell.handleLayoutChange.bind(shell)}
        />

        <form class="composer" class:has-feedback={!!shell.composerBlockReason || !!shell.progress} style:height="{shell.composerHeight}px" onsubmit={(event) => { event.preventDefault(); if (shell.progress) void shell.continueFlow(); else void shell.submitCommit(false); }}>
          <div class="summary-line">
            <div class="type-picker" class:open={typeOpen}>
              <button
                class="type-chip"
                type="button"
                style:--type-color={shell.commitTypeColor(shell.commitType)}
                aria-label={shell.tr("chrome.commitType")}
                aria-haspopup="listbox"
                aria-expanded={typeOpen}
                title={shell.commitTypeLabel(shell.commitType) ? `${shell.commitType}: ${shell.commitTypeLabel(shell.commitType)}` : shell.commitType}
                disabled={shell.writeBlocked}
                onclick={() => (typeOpen = !typeOpen)}
                onkeydown={onTypeKey}
              >
                <span class="type-swatch" aria-hidden="true"></span>
                <span class="type-name">{shell.commitType}</span>
                <svg class="chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 6.25 8 9.75l3.5-3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
              </button>
            </div>
            <input class="summary-input {shell.progress ? '' : shell.summaryTone} guided" placeholder={shell.tr("chrome.commitSubject")} aria-label={shell.tr("chrome.commitSubject")} bind:value={shell.summary} maxlength={shell.summaryRoom} aria-invalid={!shell.progress && shell.summary.trim().length > 0 && !!shell.commitMessageError} aria-describedby={shell.composerBlockReason || shell.progress ? "commit-feedback" : undefined} spellcheck={shell.settings.spellChecking === "enable"} oninput={() => { shell.clearComposerValidation(); shell.normalizeSummary(); }} />
            <button
              class="suggest-message"
              class:long={shell.settings.aiPromptStyle === "long"}
              type="button"
              title={suggestHint}
              aria-label={suggestHint}
              aria-busy={shell.aiPending}
              disabled={shell.writeBlocked || shell.aiPending || shell.staged.length === 0}
              onclick={() => void shell.suggestMessage()}
              oncontextmenu={(event) => shell.togglePromptStyle(event)}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true"><path fill="currentColor" d="M8 1.1 9.15 5.7 13.8 6.9 9.15 8.05 8 12.7 6.85 8.05 2.2 6.9l4.65-1.2z"/></svg>
              <span>{shell.aiPending ? shell.tr("chrome.suggestGenerating") : shell.tr("chrome.suggestGenerate", { style: suggestStyle })}</span>
            </button>
          </div>
          {#if shell.progress && shell.actionError}
            <p id="commit-feedback" class="convention-hint validation-error" role="alert">{shell.actionError}</p>
          {:else if shell.composerBlockReason || shell.progress}
            <p id="commit-feedback" class="convention-hint" class:validation-error={!shell.progress && shell.summary.trim().length > 0 && !!shell.commitMessageError} role="status">{shell.composerBlockReason || shell.tr(shell.progress === "cherryPick" ? "chrome.cherryPickHint" : "chrome.flowHint")}</p>
          {/if}
          <textarea class="guided composer-desc flex-fill" class:guide-only={shell.descriptionIsGuide} placeholder={shell.tr("chrome.description")} aria-label={shell.tr("chrome.description")} bind:value={shell.description} spellcheck={shell.settings.spellChecking === "enable"}></textarea>
          <div class="composer-row">
            <label class="check"><input type="checkbox" bind:checked={shell.amend} onchange={() => { shell.clearComposerValidation(); if (shell.amend) void shell.loadFacts().then((value) => { if (value?.headMessage && !shell.summary.trim()) void shell.fillFromMessage(value.headMessage); }); }} /> {shell.tr("chrome.amend")}</label>
            {#if !shell.progress}<span class="summary-count" class:over={shell.summaryTooLong} title={shell.tr("chrome.commitSubjectCount")}>{shell.fullSummary.length}/{shell.messageHigh}</span>{/if}
            <button class="text-button more" type="button" aria-label={shell.tr("chrome.more")} title={shell.tr("chrome.more")} onclick={(event) => shell.openBar(event, shell.commitExtras())}>⋯</button>
            <button class="commit" type="submit" title={shell.composerBlockReason || undefined} aria-describedby={shell.composerBlockReason ? "commit-feedback" : undefined} disabled={!!shell.composerBlockReason}>{shell.commitPending ? shell.tr("chrome.working") : shell.progress ? shell.flowLabel() : shell.tr("chrome.commit")}</button>
          </div>
        </form>
      </div>

{#if typeOpen}
  <button class="type-dismiss" type="button" tabindex="-1" aria-label={shell.tr("chrome.close")} onclick={() => (typeOpen = false)}></button>
  <div class="type-menu" role="listbox" aria-label={shell.tr("chrome.commitType")} use:placeTypeMenu>
    {#each shell.commitTypeList() as type (type.name)}
      <button
        class="type-option"
        class:selected={type.name === shell.commitType}
        type="button"
        role="option"
        aria-selected={type.name === shell.commitType}
        style:--type-color={type.color}
        onclick={() => pickType(type.name)}
      >
        <span class="type-swatch" aria-hidden="true"></span>
        <span class="type-name">{type.name}</span>
        <span class="type-detail">{shell.commitTypeLabel(type.name)}</span>
      </button>
    {/each}
  </div>
{/if}

{#snippet dirRow(path: string, side: Side, depth: number)}
      {@const open = !shell.collapsedDirs.includes(path)}
      <div class="tree-row dir-row" aria-busy={shell.pendingStage(path) !== undefined || shell.pathPending(path)} class:picked={side === "staged" ? shell.pickedStagedDirs.has(path) : shell.pickedUnstagedDirs.has(path)} style:padding-left={treeIndent(depth)} role="group" oncontextmenu={(event) => shell.openMenu(event, shell.dirMenu(path, side))}>
        <button class="twist-btn" type="button" aria-expanded={open} aria-label={shell.fileName(path)} onclick={(event) => onTwistClick(event, path)}>
          {@render disclosure(open)}
        </button>
        <button class="file-select" type="button" title={path} onclick={(event) => onDirClick(event, path, side)} ondblclick={(event) => flipDir(event, path, side)}>
          {@render folderIcon()}
          <span class="name">{shell.fileName(path)}</span>
          {@render pendingMark(path)}
        </button>
      </div>
    {/snippet}

{#snippet combinedPane()}
      <div class="pane-head">
        {#if shell.searchOpen.file}
          {@render fileFilter()}
        {:else}
          <div class="pane-label">
            <span class="pane-title">{shell.tr("chrome.combined")}</span>
          </div>
        {/if}
        <div class="pane-tools">
          {@render searchToggle("file", shell.tr("chrome.filterFiles"))}
          {@render fileViewButton()}
        </div>
      </div>
      {@render pickedActions("combined", shell.pickedIn(shell.shownUnstaged), shell.pickedIn(shell.shownStaged))}
      <div class="file-list" role="group" onscroll={onCombinedScroll} bind:clientHeight={shell.combinedHeight} use:syncVirtualScroll={{ ...combinedScrollSync, contentKey: shell.combinedRows }} oncontextmenu={openViewMenu}>
        <div class="commit-window" style:height="{shell.combinedRows.length * shell.rowFile}px">
          {#each shell.combinedWindow.rows as entry, index (entry.key)}
            <div class="virtual-row" style:top="{(shell.combinedWindow.start + index) * shell.rowFile}px">
              <button
                class="side"
                aria-busy={shell.pendingStage(entry.file.path) !== undefined || shell.pathPending(entry.file.path)}
                type="button"
                class:selected={shell.selectedPath === entry.file.path && shell.selectedSide === entry.side}
                class:picked={pickedPaths.has(entry.file.path) && !(shell.selectedPath === entry.file.path && shell.selectedSide === entry.side)}
                onclick={(event) => shell.selectFile(entry.file.path, entry.side, event)}
                ondblclick={(event) => flipFile(event, entry.file.path, entry.side)}
              >
                {#if entry.file.letter === "C"}{@render conflictMark()}{/if}
                <span class="meta">{shell.tr(entry.side === "staged" ? "chrome.staged" : "chrome.unstaged")}</span>
                <span class="name">{entry.file.path}</span>
                {@render pendingMark(entry.file.path)}
              </button>
            </div>
          {/each}
        </div>
      </div>
    {/snippet}

{#snippet stagedPane()}
      {@const stagedPicked = shell.pickedIn(shell.shownStaged)}
      <div class="pane-head staged-head">
        <div class="pane-label">
          <span class="pane-title">{shell.tr("chrome.staged")}</span>
          <span class="count">{shell.staged.length}</span>
          {#if shell.stagedSizeReport}
            <span class="commit-size" class:over={!!shell.stagedSizeWarning} title={shell.tr("chrome.commitSize")}>{formatBytes(shell.stagedSizeReport.totalBytes, shell.activeLocale)}</span>
          {:else if shell.staged.length > 0 && !shell.stagedSizeFailed}
            <span class="commit-size pending" aria-hidden="true">…</span>
          {/if}
          {#if shell.stagedSizeWarning}
            <button
              class="size-warn"
              type="button"
              aria-label={shell.tr("chrome.commitSizeWarning")}
              aria-controls="staged-size-tip"
              aria-expanded={sizeTipOpen}
              title={shell.tr("chrome.commitSizeWarning")}
              onclick={() => (sizeTipOpen = !sizeTipOpen)}
            >!</button>
          {/if}
        </div>
        <div class="pane-tools">
          <button class="pane-chip" type="button" disabled={shell.stageDisabled || shell.staged.length === 0} onclick={() => shell.runChange("unstage_all")}>{shell.tr("chrome.unstageAll")}</button>
        </div>
        {#if sizeTipOpen && shell.stagedSizeWarning}
          {@const warning = shell.stagedSizeWarning}
          <div class="size-tip" id="staged-size-tip" role="tooltip" bind:this={sizeTip}>
            {#if warning.overTotal}
              <p class="size-tip-line">{shell.tr("chrome.commitSizeTotalOver", { size: formatBytes(warning.report.totalBytes, shell.activeLocale), limit: formatBytes(warning.limits.totalBytes, shell.activeLocale) })}</p>
            {/if}
            {#if warning.files.length > 0}
              <p class="size-tip-line">{shell.tr("chrome.commitSizeFileOver", { count: String(warning.files.length) })}</p>
              <ul class="size-tip-files">
                {#each warning.files.slice(0, 6) as file (file.path)}
                  <li><span class="size-tip-path" title={file.path}>{file.path}</span><span class="size-tip-bytes">{formatBytes(file.bytes, shell.activeLocale)}</span></li>
                {/each}
              </ul>
              {#if warning.files.length > 6}
                <p class="size-tip-line">{shell.tr("chrome.commitSizeMore", { count: String(warning.files.length - 6) })}</p>
              {/if}
            {/if}
          </div>
        {/if}
      </div>
      {@render pickedActions("staged", [], stagedPicked)}
      {#if shell.shownStaged.length === 0}
        <p class="empty" oncontextmenu={openViewMenu}>{shell.staged.length === 0 ? shell.tr("chrome.noStaged") : shell.tr("chrome.noMatch")}</p>
      {:else}
        <div class="file-list staged-list" role="group" onscroll={onStagedScroll} use:syncVirtualScroll={{ ...stagedScrollSync, contentKey: shell.stagedTree }} oncontextmenu={openViewMenu}>
          <div class="commit-window" style:height="{shell.stagedTree.length * shell.fileStride}px">
            {#each shell.stagedWindow.rows as entry, index (entry.key)}
              <div class="virtual-row" style:top="{(shell.stagedWindow.start + index) * shell.fileStride}px">
                {#if entry.kind === "dir"}
                  {@render dirRow(entry.path, "staged", entry.depth)}
                {:else if entry.file}
                  {@render fileRow(entry.file, "staged", entry.depth)}
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {/snippet}

{#snippet unstagedPane()}
      {@const unstagedPicked = shell.pickedIn(shell.shownUnstaged)}
      <div class="pane-head">
        {#if shell.searchOpen.file}
          {@render fileFilter()}
        {:else}
          <div class="pane-label">
            <span class="pane-title">{shell.showIgnored ? shell.tr("chrome.ignored") : shell.tr("chrome.unstaged")}</span>
            <span class="count">{shell.mode === "loading" ? "…" : shell.mode === "error" ? "—" : shell.showIgnored ? (shell.facts?.ignored.length ?? 0) : shell.shownUnstaged.length}</span>
          </div>
        {/if}
        <div class="pane-tools">
          {@render searchToggle("file", shell.tr("chrome.filterFiles"))}
          {@render fileViewButton()}
          {#if !shell.showIgnored}
            <button class="pane-chip pane-go" type="button" disabled={shell.stageDisabled || shell.unstaged.length === 0} onclick={() => shell.runChange("stage_all")}>{shell.tr("chrome.stageAll")}</button>
          {/if}
        </div>
      </div>
      {@render pickedActions("unstaged", unstagedPicked, [])}
      <div class="file-list" role="group" onscroll={onFileScroll} use:syncVirtualScroll={{ ...fileScrollSync, contentKey: shell.showIgnored ? (shell.facts?.ignored ?? []) : shell.unstagedTree }} oncontextmenu={openViewMenu}>
        {#if shell.showIgnored}
            {#if (shell.facts?.ignored.length ?? 0) === 0}
              <p class="empty">{shell.tr("chrome.noIgnored")}</p>
            {:else}
            <div class="commit-window" style:height="{(shell.facts?.ignored.length ?? 0) * shell.fileStride}px">
              {#each shell.ignoredWindow.rows as path, index (path)}
                <div class="virtual-row side quiet" style:top="{(shell.ignoredWindow.start + index) * shell.fileStride}px"><span class="name">{path}</span></div>
              {/each}
            </div>
          {/if}
        {:else if shell.mode === "loading"}
          <p class="empty">{shell.tr("chrome.readingStatus")}</p>
        {:else if shell.mode === "error"}
          <p class="empty">{shell.loadError}</p>
        {:else if shell.shownUnstaged.length === 0}
          <p class="empty">{shell.unstaged.length === 0 ? shell.tr("chrome.noUnstaged") : shell.tr("chrome.noMatch")}</p>
        {:else}
          <div class="commit-window" style:height="{shell.unstagedTree.length * shell.fileStride}px">
            {#each shell.fileWindow.rows as entry, index (entry.key)}
              <div class="virtual-row" style:top="{(shell.fileWindow.start + index) * shell.fileStride}px">
                {#if entry.kind === "dir"}
                  {@render dirRow(entry.path, "unstaged", entry.depth)}
                {:else if entry.file}
                  {@render fileRow(entry.file, "unstaged", entry.depth)}
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/snippet}

{#snippet pickedActions(pane: "combined" | Side, unstagedFiles: string[], stagedFiles: string[])}
      {@const canUnstagedBatch = unstagedFiles.length > 1}
      {@const canStagedBatch = stagedFiles.length > 1}
      <div class="pick-bar">
        <span class="pick-count">{shell.tr("chrome.pickedCount", { count: String(unstagedFiles.length + stagedFiles.length) })}</span>
        {#if shell.mode === "live" && shell.conflicted && pane !== "staged"}
          <button class="conflict-agent-btn" type="button" title={shell.tr("chrome.conflictAgentTip")} onclick={() => (shell.dialog = "conflictAgent")}>
            <svg class="conflict-agent-icon" viewBox="0 0 16 16" aria-hidden="true"><path fill="currentColor" d="M8 1.1 9.4 6.1 14.9 8 9.4 9.9 8 14.9 6.6 9.9 1.1 8 6.6 6.1z"/></svg>
            {shell.tr("chrome.conflictAgent")}
          </button>
        {/if}
        <div class="pick-actions">
          {#if pane !== "staged"}
            <button class="icon-btn pick-action" type="button" aria-label={shell.tr("chrome.stageSelected")} title={shell.tr("chrome.stageSelected")} disabled={!canUnstagedBatch || shell.stageDisabled} onclick={() => void shell.stagePicked(unstagedFiles)}>
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.2 9.2h3.1l1 1.5h3.4l1-1.5h3.1v3.3H2.2z" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M8 2.2v6M5.8 6l2.2 2.2L10.2 6" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/></svg>
            </button>
            <button class="icon-btn pick-action danger" type="button" aria-label={shell.tr("chrome.discardSelected")} title={shell.tr("chrome.discardSelected")} disabled={!canUnstagedBatch || shell.mode !== "live" || shell.writeBlocked} onclick={() => shell.discardChosen(unstagedFiles, false, shell.shownUnstaged.map((file) => file.path))}>
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.2 6.1a5 5 0 1 1 1.1 5.5" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/><path d="M3.2 2.8v3.5h3.5" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/></svg>
            </button>
            <button class="icon-btn pick-action" type="button" aria-label={shell.tr("chrome.stash")} title={shell.tr("chrome.stash")} disabled={!canUnstagedBatch || shell.mode !== "live" || shell.writeBlocked} onclick={() => shell.openStash(unstagedFiles, shell.shownUnstaged.map((file) => file.path))}>
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.2 5.4h11.6v7.9H2.2zM2.2 5.4l1.5-2.7h8.6l1.5 2.7" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M5.2 8.5h5.6" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/></svg>
            </button>
            <button class="icon-btn pick-action danger" type="button" aria-label={shell.tr("chrome.deleteSelected")} title={shell.tr("chrome.deleteSelected")} disabled={!canUnstagedBatch || shell.mode !== "live" || shell.writeBlocked} onclick={() => shell.deleteChosen(unstagedFiles, shell.shownUnstaged.map((file) => file.path))}>
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.6 4.8h8.8l-.7 9H4.3zM5.5 4.8V2.9h5v1.9M2.6 4.8h10.8M6.4 7v4.7M9.6 7v4.7" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>
            </button>
          {/if}
          {#if pane === "combined"}<span class="pick-divider" aria-hidden="true"></span>{/if}
          {#if pane !== "unstaged"}
            <button class="icon-btn pick-action" type="button" aria-label={shell.tr("chrome.unstageSelected")} title={shell.tr("chrome.unstageSelected")} disabled={!canStagedBatch || shell.stageDisabled} onclick={() => void shell.unstagePicked(stagedFiles)}>
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.2 9.2h3.1l1 1.5h3.4l1-1.5h3.1v3.3H2.2z" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M8 2.2v6M5.8 6.4 8 4.2l2.2 2.2" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/></svg>
            </button>
            <button class="icon-btn pick-action" type="button" aria-label={shell.tr("chrome.stash")} title={shell.tr("chrome.stash")} disabled={!canStagedBatch || shell.mode !== "live" || shell.writeBlocked} onclick={() => shell.openStash(stagedFiles, shell.shownStaged.map((file) => file.path))}>
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.2 5.4h11.6v7.9H2.2zM2.2 5.4l1.5-2.7h8.6l1.5 2.7" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M5.2 8.5h5.6" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/></svg>
            </button>
            <button class="icon-btn pick-action danger" type="button" aria-label={shell.tr("chrome.deleteSelected")} title={shell.tr("chrome.deleteSelected")} disabled={!canStagedBatch || shell.mode !== "live" || shell.writeBlocked} onclick={() => shell.deleteChosen(stagedFiles, shell.shownStaged.map((file) => file.path))}>
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.6 4.8h8.8l-.7 9H4.3zM5.5 4.8V2.9h5v1.9M2.6 4.8h10.8M6.4 7v4.7M9.6 7v4.7" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>
            </button>
          {/if}
        </div>
      </div>
    {/snippet}

{#snippet fileRow(file: Row, side: Side, depth = 0)}
      <div
        class="file"
        aria-busy={shell.pendingStage(file.path) !== undefined || shell.pathPending(file.path)}
        class:tree-row={shell.fileLayout === "tree"}
        style:padding-left={shell.fileLayout === "tree" ? treeIndent(depth) : `${8 + depth * 14}px`}
        class:selected={shell.selectedPath === file.path && (shell.mode !== "live" || shell.selectedSide === side)}
        class:picked={pickedPaths.has(file.path) && !(shell.selectedPath === file.path && (shell.mode !== "live" || shell.selectedSide === side))}
        role="group"
        oncontextmenu={(event) => shell.openMenu(event, shell.fileMenu(file, side))}
        ondblclick={(event) => flipFile(event, file.path, side)}
      >
        <button class="file-select" type="button" title={file.path} onclick={(event) => { clearDirClick(); shell.selectFile(file.path, side, event); }}>
          {#if shell.fileLayout === "tree"}
            {@render treeLine(file.path, file.letter)}
          {:else}
            {#if file.letter === "C"}
              {@render conflictMark()}
            {:else}
              <span class="badge {file.tone}">{file.letter}</span>
            {/if}
            <span class="file-name">{shell.fileName(file.path)}</span>
            {#if file.path.includes("/")}<span class="file-dir" title={file.path}>{file.path.slice(0, file.path.lastIndexOf("/") + 1)}</span>{/if}
          {/if}
          {@render pendingMark(file.path)}
        </button>
      </div>
    {/snippet}

{#snippet pendingMark(path: string)}
    {@const unstage = shell.pendingStage(path)}
    {#if unstage !== undefined}
      <span class="stage-pending" role="img" aria-label={shell.tr(unstage ? "chrome.unstagePending" : "chrome.stagePending")} title={shell.tr(unstage ? "chrome.unstagePending" : "chrome.stagePending")}></span>
    {:else if shell.pathPending(path)}
      <span class="stage-pending" role="img" aria-label={shell.tr("chrome.working")} title={shell.tr("chrome.working")}></span>
    {/if}
  {/snippet}

{#snippet treeLine(path: string, letter: string)}
    <span class="twist"></span>
    {#if letter === "C"}
      {@render conflictMark()}
    {:else if letter}
      {@render statusBadge(letter)}
    {/if}
    {@render typeIcon(path)}
    <span class="name">{shell.fileName(path)}</span>
  {/snippet}

{#snippet disclosure(open: boolean)}
    <span class="twist" aria-hidden="true">
      <svg class="twist-icon" viewBox="0 0 12 12">
        <path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d={open ? "M2.2 4.2 6 8l3.8-3.8" : "M4.2 2.2 8 6l-3.8 3.8"} />
      </svg>
    </span>
  {/snippet}

{#snippet folderIcon()}
    <svg class="tree-icon folder" viewBox="0 0 16 16" aria-hidden="true"><path fill="currentColor" d="M1.5 4.1A1.4 1.4 0 0 1 2.9 2.7h3.2l1.3 1.4H13a1.5 1.5 0 0 1 1.5 1.5v6.9A1.5 1.5 0 0 1 13 14H2.9a1.4 1.4 0 0 1-1.4-1.4z"/></svg>
  {/snippet}

{#snippet conflictMark()}
  <svg class="conflict-mark" viewBox="0 0 16 16" aria-hidden="true"><path fill="currentColor" d="M8 1.4 14.8 13.4H1.2L8 1.4z"/><path d="M8 6.1v3.3" stroke="#fff" stroke-width="1.4" stroke-linecap="round"/><circle cx="8" cy="11.4" r=".75" fill="#fff"/></svg>
{/snippet}

{#snippet statusBadge(letter: string)}
    {#if letter === "A" || letter === "?"}
      <svg class="tree-icon status added" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.2" fill="currentColor"/><path d="M8 4.9v6.2M4.9 8h6.2" stroke="#fff" stroke-width="1.5" stroke-linecap="round"/></svg>
    {:else if letter === "D"}
      <svg class="tree-icon status deleted" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6.2" fill="currentColor"/><path d="M4.9 8h6.2" stroke="#fff" stroke-width="1.5" stroke-linecap="round"/></svg>
    {:else if letter}
      <span class="tree-mark" class:alert={letter === "C"}>{letter}</span>
    {/if}
  {/snippet}

{#snippet typeIcon(path: string)}
    {@const kind = shell.fileKind(path)}
    <svg class="tree-icon type" class:code={kind === "code"} class:json={kind === "json"} class:markup={kind === "markup"} class:text={kind === "text"} class:image={kind === "image"} viewBox="0 0 16 16" aria-hidden="true">
      {#if kind === "image"}
        <rect x="1.8" y="3.1" width="12.4" height="9.8" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.2"/>
        <circle cx="5.3" cy="6.3" r="1" fill="currentColor"/>
        <path fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" d="M2.4 11.3 5.7 8.4l2 1.7 2.2-1.5 3.5 2.7"/>
      {:else}
        <path fill="none" stroke="currentColor" stroke-width="1.2" d="M3.2 1.5h6L12.8 5v9.5H3.2z"/>
        <path fill="none" stroke="currentColor" stroke-width="1.2" d="M9.1 1.6V5.1h3.6"/>
        {#if kind === "json"}
          <path fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" d="M6.3 7.2c-.8.5-.8 1.1 0 1.6.8.5.8 1.1 0 1.6M9.7 7.2c.8.5.8 1.1 0 1.6-.8.5-.8 1.1 0 1.6"/>
        {:else if kind === "markup"}
          <path fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" d="M6.4 7.3 4.8 8.8l1.6 1.5M9.6 7.3l1.6 1.5-1.6 1.5M8.6 7.1 7.4 10.6"/>
        {:else}
          <path fill="none" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" d="M5.4 7.4h5.2M5.4 9.3h5.2M5.4 11.2h3.2"/>
        {/if}
      {/if}
    </svg>
  {/snippet}

{#snippet fileFilter()}
    <input class="search pane-filter" data-panel-search="file" placeholder={shell.tr("chrome.filterFiles")} aria-label={shell.tr("chrome.filterFiles")} bind:value={shell.fileQuery} use:focusOnMount onkeydown={(event) => shell.searchKeys("file", event)} onblur={() => shell.searchBlur("file")} />
  {/snippet}

{#snippet fileViewButton()}
    <button class="icon-btn pane-more" type="button" aria-label={shell.tr("chrome.view")} aria-haspopup="menu" title={shell.tr("chrome.view")} onclick={shell.openFileView.bind(shell)}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 6.25 8 9.75l3.5-3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
    </button>
  {/snippet}

{#snippet searchToggle(key: SearchKey, label: string)}
    <button class="icon-btn search-toggle" class:on={shell.searchOpen[key]} type="button" data-panel-search-toggle={key} aria-label={label} aria-pressed={shell.searchOpen[key]} title={shell.shortcutTitle(label, "search")} onmousedown={(event) => event.preventDefault()} onclick={() => shell.toggleSearch(key)}>
      {#if shell.searchOpen[key]}
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/></svg>
      {:else}
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><circle cx="7" cy="7" r="4.25"/><path d="M10.25 10.25L13.5 13.5"/></svg>
      {/if}
    </button>
  {/snippet}
