<script lang="ts">
  import { untrack } from "svelte";
  import { getShell } from "./context";
  import StashPlates from "./StashPlates.svelte";
  import RefChip from "./RefChip.svelte";
  import "./HistoryView.css";
  import SplitHandle from "../SplitHandle.svelte";
  import CommitDetail from "./CommitDetail.svelte";
  import PaneMaxButton from "./PaneMaxButton.svelte";
  import PaneFloatButton from "./PaneFloatButton.svelte";
  import { dragFloatPane, resizeFloatPaneWithKeys } from "./float";
  import WorktreeHistoryBar from "./WorktreeHistoryBar.svelte";
  import { worktreeName } from "./worktrees";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { sampleReflog } from "../sample";
  import { gravatarUrl, onVirtualScroll, syncVirtualScroll, windowSlice } from "../view";
  import { laneColors, rowGraph, type GraphRow } from "../commitGraph";
  import { mergeGraphMenu } from "./menus";
  import type { Row, SearchKey } from "./types";

  const shell = getShell();
  const focusOnMount = (node: HTMLInputElement) => shell.focusOnMount(node);
  const onHistoryScroll = onVirtualScroll((top) => (shell.historyTop = top));
  const historyScrollSync = {
    getTop: () => shell.historyTop,
    setTop: (top: number) => { shell.historyTop = top; },
  };
  const graphRows = $derived.by(() => {
    if (shell.mode === "sample" || shell.reflogOn) return [];
    const rows = shell.liveGraph.graph.rows;
    const start = shell.historyStart;
    const end = start + shell.historyRows.length;
    if (rows.length < end) shell.graphVersion;
    return rows.slice(start, end);
  });
  const reflogWindow = $derived(windowSlice(shell.reflogRows, shell.historyTop, shell.rowCommit, 80, shell.windowRows(shell.historyHeight, shell.rowCommit)));
  const historyContentKey = $derived.by(() => {
    if (shell.reflogOn) return shell.mode === "sample" ? sampleReflog : shell.reflogRows;
    if (shell.contentHits) return shell.contentHits;
    return shell.mode === "sample" ? shell.sampleShown : shell.historyItems;
  });

  $effect(() => {
    const rows = shell.mode === "sample" ? shell.sampleShown : shell.historyItems;
    untrack(() => shell.commitSelection.retain(rows, shell.selectedCommit));
  });

  function focusSelectionSoon() {
    requestAnimationFrame(() => shell.historyEl?.querySelector<HTMLElement>(".commit-row.selected")?.focus());
  }

  function onCommitQuery(event: Event) {
    if (event instanceof InputEvent && event.isComposing) return;
    if (event.currentTarget instanceof HTMLInputElement) shell.commitQuery = event.currentTarget.value;
    shell.followCommitQuery();
  }
</script>

<div class="history-stage flex-fill" class:history-floating={shell.detachedPane === "history"} class:detail-floating={shell.detachedPane === "detail"}>
        {#if shell.maximizedPane !== "detail"}
        <div class="history-panel" class:floating={shell.detachedPane === "history"} style:left="{shell.floatBox.x}px" style:top="{shell.floatBox.y}px" style:width="{shell.floatBox.w}px" style:height="{shell.floatBox.h}px">
        <div class="history-head">
          {#if shell.worktreeHistory}
            {#key shell.worktreeHistory.path}<WorktreeHistoryBar />{/key}
          {:else if shell.filterNames.length > 0}
            <div class="filter-bar">
              <span>{shell.tr("chrome.filteredBy", { name: shell.filterNames.map((name) => `'${name}'`).join(", ") })}</span>
              <button class="text-button" type="button" onclick={() => shell.clearHistoryFilter()}>{shell.tr("chrome.clearFilter")}</button>
            </div>
          {/if}
          <div class="pane-head">
            {#if shell.detachedPane === "history"}
              <button class="float-grip" type="button" aria-label={shell.tr("chrome.movePane")} title={shell.tr("chrome.movePane")} onpointerdown={(event) => dragFloatPane(shell, event, "move")}>
                <svg viewBox="0 0 10 16" fill="currentColor" aria-hidden="true"><circle cx="3" cy="4" r="1.1"/><circle cx="7" cy="4" r="1.1"/><circle cx="3" cy="8" r="1.1"/><circle cx="7" cy="8" r="1.1"/><circle cx="3" cy="12" r="1.1"/><circle cx="7" cy="12" r="1.1"/></svg>
              </button>
            {/if}
            {#if shell.searchOpen.commit}
              <input class="search" placeholder={shell.tr("chrome.findCommits")} aria-label={shell.tr("chrome.findCommits")} bind:this={shell.searchEl} bind:value={shell.commitQuery} use:focusOnMount oninput={onCommitQuery} oncompositionend={onCommitQuery} onkeydown={(event) => { if (event.key === "Enter") { event.preventDefault(); shell.commitSearchEnter(event); return; } if (event.key === "ArrowDown" || event.key === "ArrowUp") { event.preventDefault(); shell.stepCommitMatch(event.key === "ArrowDown" ? 1 : -1); return; } shell.searchKeys("commit", event); }} onblur={() => shell.searchBlur("commit")} />
              {#if shell.commitQuery.trim() && !/^[sg]:/i.test(shell.commitQuery.trim())}
                <span class="count match-count" data-match-count={shell.commitMatchIndexes.length} aria-live="polite">{shell.commitMatchLabel()}</span>
                {#if shell.commitMatchIndexes.length > 1}
                  <button class="icon-btn match-nav" type="button" aria-label={shell.tr("chrome.previousMatch")} title={shell.tr("chrome.previousMatch")} onmousedown={(event) => event.preventDefault()} onclick={() => shell.stepCommitMatch(-1)}>
                    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 10.5 8 5.5l4 5"/></svg>
                  </button>
                  <button class="icon-btn match-nav" type="button" aria-label={shell.tr("chrome.nextMatch")} title={shell.tr("chrome.nextMatch")} onmousedown={(event) => event.preventDefault()} onclick={() => shell.stepCommitMatch(1)}>
                    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 5.5 8 10.5l4-5"/></svg>
                  </button>
                {/if}
              {/if}
            {:else}
              <span class="pane-title">{shell.tr(shell.worktreeHistory ? "worktree.history" : "chrome.allCommits")}</span>
            {/if}
            {@render searchToggle("commit", shell.tr("chrome.findCommits"))}
            {#if shell.historyFilter}
              <button class="text-button" type="button" onclick={() => { shell.historyFilter = ""; void shell.loadContext(); }}>{shell.tr("chrome.allCommits")}</button>
            {/if}
            <PaneMaxButton pane="history" />
            <PaneFloatButton pane="history" />
          </div>
        </div>
        <section class="history flex-fill" bind:this={shell.historyEl} bind:clientHeight={shell.historyHeight} use:syncVirtualScroll={{ ...historyScrollSync, contentKey: historyContentKey }} onscroll={onHistoryScroll}>
          {#if shell.contentHits}
            <div class="pane-head"><span>{shell.tr("chrome.contentSearch")}</span><button class="text-button" type="button" onclick={() => { shell.contentSearchGen += 1; shell.contentHits = null; }}>{shell.tr("chrome.close")}</button></div>
            {#each shell.contentHits as hit (hit.id)}
              <button class="side" type="button" onclick={() => void shell.selectCommit(hit.id)}><span class="name">{hit.shortId} {hit.summary}</span></button>
            {/each}
          {/if}
          {#if shell.reflogOn}
            {#if shell.reflogRows.length === 0}
              <p class="empty">{shell.tr("chrome.noReflog")}</p>
            {:else}
              <div class="commit-window" style:height="{shell.reflogRows.length * shell.rowCommit}px">
              {#each reflogWindow.rows as row, index (`${row.selector}-${row.id}`)}
                <button class="commit-row virtual" style:top="{(reflogWindow.start + index) * shell.rowCommit}px" data-layer="reflog" type="button" oncontextmenu={(event) => shell.openMenu(event, shell.reflogMenu(row))}>
                  <span class="subject">{row.summary}</span>
                  <span class="commit-side">
                    <span class="meta selector" title={row.selector}>{row.selector}</span>
                    <span class="meta sha" title={row.shortId}>{row.shortId}</span>
                  </span>
                </button>
              {/each}
              </div>
            {/if}
          {:else if shell.mode !== "sample"}
            {#if shell.historyItems.length === 0}
              <p class="empty">{shell.historyLoading ? shell.tr("chrome.reading") : shell.historyFilter ? shell.tr("chrome.noMatch") : shell.tr("chrome.noCommits")}</p>
            {:else}
              <div class="commit-window" style:height="{shell.historyItems.length * shell.rowCommit}px">
                {#each shell.historyRows as commit, index (commit.id)}
                  {@const graphRow = graphRows[index]}
                  {@const plate = shell.stashParts(commit.summary, commit.refs)}
                  {@const worktrees = shell.worktreeHeads.get(commit.id) ?? []}
                  {@const refLabels = shell.branchRefLabels(commit.refs)}
                  {@const looseWorktrees = worktrees.filter((row) => !row.branch || !refLabels.includes(row.branch))}
                  <div
                    class="commit-row virtual"
                    class:match={shell.commitHit(shell.historyStart + index)}
                    class:current-match={shell.historyStart + index === shell.commitMatchCurrent}
                    class:selected={shell.commitSelection.has(commit.id, shell.selectedCommit)}
                    aria-pressed={shell.commitSelection.has(commit.id, shell.selectedCommit)}
                    data-commit-id={commit.id}
                    class:head={shell.refs?.head === commit.id}
                    class:unpushed={shell.isCommitUnpushed(commit)}
                    class:pushed={!commit.remoteMarksPending && (shell.refs?.remotes.length ?? 0) > 0 && !shell.isCommitUnpushed(commit) && commit.remoteOnly !== true}
                    class:remote-only={commit.remoteOnly === true}
                    class:good={shell.bisectMark(commit.id) === "good"}
                    class:bad={shell.bisectMark(commit.id) === "bad"}
                    style:top="{(shell.historyStart + index) * shell.rowCommit}px"
                    role="button"
                    tabindex="0"
                    draggable="true"
                    ondragstart={(event) => event.dataTransfer?.setData("text/plain", commit.id)}
                    ondragover={(event) => event.preventDefault()}
                    ondrop={(event) => { event.preventDefault(); const from = event.dataTransfer?.getData("text/plain") ?? ""; if (from && from !== commit.id) { shell.drops = [from, commit.id]; shell.draft = ""; shell.dialog = "squash"; } }}
                    onclick={(event) => shell.selectCommit(commit.id, event)}
                    onkeydown={(event) => {
                      if (event.target !== event.currentTarget) return;
                      if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                        focusSelectionSoon();
                        return;
                      }
                      if (event.key !== "Enter" && event.key !== " ") return;
                      event.preventDefault();
                      event.stopPropagation();
                      void shell.selectCommit(commit.id, event);
                    }}
                    oncontextmenu={(event) => shell.openMenu(event, shell.commitMenu(commit))}
                  >
                    {@render laneGraph(graphRow, commit.id, commit.parents.length > 1)}
                    <span class="commit-copy">
                      {@render branchChips(refLabels, graphRow && laneColors[graphRow.color])}
                      {#if looseWorktrees.length}
                        <span class="worktree-chips">
                          {#each looseWorktrees.slice(0, 2) as row (row.path)}
                            <span class="worktree-chip" data-worktree-head title={row.path}>
                              <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3.5" y="4" width="7" height="6" rx="1"/><rect x="13.5" y="4" width="7" height="6" rx="1"/><rect x="3.5" y="14" width="7" height="6" rx="1"/><rect x="13.5" y="14" width="7" height="6" rx="1"/></svg>
                              <span>{shell.tr("chrome.worktrees")} · {worktreeName(shell, row)}</span>
                            </span>
                          {/each}
                          {#if looseWorktrees.length > 2}
                            <span class="worktree-chip" title={looseWorktrees.slice(2).map((row) => row.path).join("\n")}>+{looseWorktrees.length - 2}</span>
                          {/if}
                        </span>
                      {/if}
                      {#if shell.plainRefLabels(commit.refs).length > 0}
                        <span class="badges">
                          {#each shell.plainRefLabels(commit.refs) as label (label)}<RefChip {label} kind={shell.refKind(label)} compact={shell.settings.compactBranchLabels} />{/each}
                        </span>
                      {/if}
                      {#if plate}
                        <StashPlates branch={plate.branch} message={plate.message} />
                      {:else}
                        <span class="subject">{@render linked(commit.summary)}</span>
                      {/if}
                    </span>
                    <span class="commit-side">
                      <span class="commit-author">
                        {#if shell.settings.gravatar && commit.email}
                          <img class="avatar tile" alt="" src={gravatarUrl(commit.email)} />
                        {:else}
                          <span class="avatar tile" style:background={shell.avatarColor(commit.author)} title={commit.author}>{commit.author.slice(0, 1).toUpperCase()}</span>
                        {/if}
                        <span class="meta author" title={commit.author}>{commit.author}</span>
                      </span>
                      <span class="meta sha">{commit.shortId}</span>
                      <span class="meta date" title={commit.at ? shell.forkWhenFull(commit.at) : commit.when}>{shell.whenLabel(commit)}</span>
                    </span>
                  </div>
                {/each}
              </div>
            {/if}
          {:else}
            {#if shell.repoStats}
              <div class="pane-head"><span class="meta">{shell.repoStats.lastSummary}</span></div>
            {/if}
            {#if shell.reflogOn}
              {#each sampleReflog as row (row.selector)}
                <button class="commit-row" data-layer="reflog" type="button" oncontextmenu={(event) => shell.openMenu(event, shell.reflogMenu(row))}>
                  <span class="subject">{row.summary}</span>
                  <span class="commit-side">
                    <span class="meta selector" title={row.selector}>{row.selector}</span>
                    <span class="meta sha">{row.shortId}</span>
                  </span>
                </button>
              {/each}
            {:else if shell.sampleShown.length === 0}
              <p class="empty">{shell.tr("chrome.noCommits")}</p>
            {:else}
              {#each shell.sampleShown as commit, index (commit.id)}
                {@const graphRow = shell.sampleShownGraph.rows[index]}
                {@const plate = shell.stashParts(commit.summary, commit.badges)}
                <div class="commit-row" data-commit-id={commit.id} class:match={shell.commitHit(index)} class:current-match={index === shell.commitMatchCurrent} class:selected={shell.commitSelection.has(commit.id, shell.selectedCommit)} class:unpushed={shell.isCommitUnpushed(commit)} class:pushed={(shell.refs?.remotes.length ?? 0) > 0 && !shell.isCommitUnpushed(commit) && commit.remoteOnly !== true} class:remote-only={commit.remoteOnly === true} role="button" tabindex="0" onclick={(event) => shell.selectSample(commit.id, event)} onkeydown={(event) => {
                  if (event.target !== event.currentTarget || (event.key !== "Enter" && event.key !== " ")) return;
                  event.preventDefault();
                  event.stopPropagation();
                  shell.selectSample(commit.id, event);
                }} oncontextmenu={(event) => commit.badges.includes("stash") ? shell.openMenu(event, [{ label: shell.tr("menu.apply"), disabled: true }, { label: shell.tr("menu.pop"), disabled: true }, { label: shell.tr("menu.drop"), disabled: true }]) : shell.openMenu(event, shell.commitMenu(commit))}>
                  {@render laneGraph(graphRow, commit.id, commit.parents.length > 1)}
                  <span class="commit-copy">
                    {@render branchChips(shell.branchRefLabels(commit.badges), graphRow && laneColors[graphRow.color])}
                    {#if shell.plainRefLabels(commit.badges).length > 0}
                      <span class="badges">
                        {#each shell.plainRefLabels(commit.badges) as label (label)}<RefChip {label} kind={shell.refKind(label)} compact={shell.settings.compactBranchLabels} />{/each}
                      </span>
                    {/if}
                    {#if plate}
                      <StashPlates branch={plate.branch} message={plate.message} />
                    {:else}
                      <span class="subject">{@render linked(commit.summary)}</span>
                    {/if}
                  </span>
                  <span class="commit-side">
                    <span class="commit-author">
                      <span class="avatar tile" style:background={shell.avatarColor(commit.author || "?")}>{(commit.author || "?").slice(0, 1).toUpperCase()}</span>
                      <span class="meta author" title={commit.author}>{commit.author}</span>
                    </span>
                    <span class="meta sha">{commit.id}</span>
                    <span class="meta date" title={commit.when}>{commit.when}</span>
                  </span>
                </div>
              {/each}
            {/if}
          {/if}
        </section>
        {#if shell.detachedPane === "history"}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="float-resize" role="separator" aria-label={shell.tr("chrome.resizePane")} tabindex="0" onpointerdown={(event) => dragFloatPane(shell, event, "resize")} onkeydown={(event) => resizeFloatPaneWithKeys(shell, event)}>
            <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M11 5v6H5M11 8.5v2.5H8.5" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/></svg>
          </div>
        {/if}
        </div>
        {/if}

        {#if !shell.maximizedPane && !shell.detachedPane}
        <SplitHandle
          direction="horizontal"
          bind:size={shell.historyDetailHeight}
          min={160}
          max={650}
          defaultSize={280}
          reverse
          label={shell.tr("chrome.resizeDetail")}
          onchange={shell.handleLayoutChange.bind(shell)}
        />
        {/if}

        {#if shell.maximizedPane !== "history"}
        <CommitDetail />
        {/if}

      </div>

{#snippet laneGraph(graphRow: GraphRow | undefined, commitId: string, isMerge: boolean)}
  {#if graphRow?.lines.length}
    {@const drawn = rowGraph(graphRow, shell.rowCommit)}
    {@const color = laneColors[graphRow.color]}
    <span class="graph" style:width="{drawn.width}px" role="presentation" oncontextmenu={isMerge ? (event) => shell.openMenu(event, mergeGraphMenu(shell, commitId)) : undefined}>
      <svg class="graph-svg" viewBox="0 0 {drawn.width} {drawn.height}" preserveAspectRatio="none" aria-hidden="true">
        {#each drawn.strokes as stroke}
          <path d={stroke.d} stroke={laneColors[stroke.color]} />
        {/each}
        {#if !isMerge && graphRow.column >= 0}
          <circle class="graph-node" cx={drawn.x} cy={drawn.height / 2} r="1.7" fill={color} stroke={color} />
        {/if}
      </svg>
      {#if isMerge && graphRow.column >= 0}
        {@const collapsed = shell.mergeCollapsed(commitId)}
        {@const label = shell.tr(collapsed ? "menu.unfold" : "menu.fold")}
        <button
          class="graph-toggle"
          type="button"
          style:left="{drawn.x}px"
          style:--lane={color}
          aria-label={label}
          aria-expanded={!collapsed}
          title={label}
          onclick={(event) => { event.stopPropagation(); shell.toggleFold(commitId); }}
        >
          <svg viewBox="0 0 14 14" aria-hidden="true">
            <circle cx="7" cy="7" r="5.75" />
            <path d={collapsed ? "M5.25 3.5L8.75 7L5.25 10.5" : "M3.5 5.25L7 8.75L10.5 5.25"} />
          </svg>
        </button>
      {/if}
    </span>
  {:else if !graphRow}
    <span class="graph pending"></span>
  {:else}
    <span class="graph"></span>
  {/if}
{/snippet}

{#snippet branchChips(labels: string[], tone: string | undefined)}
      {#if labels.length > 0}
        <span class="lane-names">
          {#each labels as label (label)}
            {@const remoteState = shell.branchRemoteState(label)}
            {@const kind = shell.refKind(label)}
            {@const worktreePaths = kind === "local" ? (shell.refs?.worktrees ?? []).filter((row) => row.branch === label).map((row) => row.path) : []}
            {@const chipTitle = [remoteState === "missing" ? `${label} · ${shell.tr("chrome.localOnly")}` : label, ...worktreePaths.map((path) => `${shell.tr("chrome.worktrees")}: ${path}`)].join("\n")}
            <span class="lane-name" class:compact={shell.settings.compactBranchLabels} class:local={kind === "local"} style:--lane={tone ?? "var(--text-secondary)"} title={chipTitle}>
              {#if kind === "remote" && !shell.refs?.branches.some((branch) => branch.name === label)}
                <svg class="lane-remote" viewBox="0 0 12 12" aria-hidden="true"><circle cx="6" cy="6" r="3.2" fill="none" stroke="currentColor" stroke-width="1.2"/><circle cx="6" cy="6" r="1.15" fill="currentColor"/></svg>
              {/if}
              {#if remoteState === "missing"}
                <span class="lane-dot missing"></span>
              {:else if remoteState === "mirrored"}
                <span class="lane-dot mirrored"></span>
              {/if}
              {#if worktreePaths.length}
                <svg class="line-icon lane-worktree" viewBox="0 0 24 24" aria-hidden="true"><rect x="3.5" y="4" width="7" height="6" rx="1"/><rect x="13.5" y="4" width="7" height="6" rx="1"/><rect x="3.5" y="14" width="7" height="6" rx="1"/><rect x="13.5" y="14" width="7" height="6" rx="1"/></svg>
              {/if}
              <span>{label}</span>
            </span>
          {/each}
        </span>
      {/if}
    {/snippet}

{#snippet linked(text: string)}
      {#each shell.linkParts(text) as part, index (`${index}-${part.text}`)}
        {#if part.href}
          <a class="issue" href={part.href} onclick={(event) => { event.preventDefault(); event.stopPropagation(); void openUrl(part.href); }}>{part.text}</a>
        {:else if shell.settings.highlightIssues && (/^#\d+$/.test(part.text) || part.text.startsWith("http"))}
          <span class="issue">{part.text}</span>
        {:else}
          {part.text}
        {/if}
      {/each}
    {/snippet}

{#snippet searchToggle(key: SearchKey, label: string)}
    <button class="icon-btn search-toggle" class:on={shell.searchOpen[key]} type="button" aria-label={label} aria-pressed={shell.searchOpen[key]} title={label} onmousedown={(event) => event.preventDefault()} onclick={() => shell.toggleSearch(key)}>
      {#if shell.searchOpen[key]}
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/></svg>
      {:else}
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><circle cx="7" cy="7" r="4.25"/><path d="M10.25 10.25L13.5 13.5"/></svg>
      {/if}
    </button>
  {/snippet}
