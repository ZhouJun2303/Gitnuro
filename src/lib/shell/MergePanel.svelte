<script lang="ts">
  import { onMount, tick } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { getShell } from "./context";
  import { shortcut } from "../keys";
  import MergePane from "./MergePane.svelte";
  import ExcelMergePanel from "./ExcelMergePanel.svelte";
  import { MergeDocument, type MergeSourceSide } from "./mergeLayout";
  import type { ConflictParty } from "../status";
  import { formatAgo } from "../format";
  import { loadTextMerge, mergeTextReady } from "./dialogs.svelte";
  import "./MergePanel.css";

  const shell = getShell();
  const layoutKey = "awegit.mergeLayout";
  let columns = $state(false);
  let split = $state(60);
  let stage = $state<HTMLDivElement>();
  let panel = $state<HTMLElement | null>(null);
  let leftPane = $state<MergePane>();
  let rightPane = $state<MergePane>();
  let resultPane = $state<MergePane>();
  let fileSide = $state<MergeSourceSide | "">("");
  let revision = $state(0);
  let lastJump: { chunk: number; top: number } | undefined;
  let source: HTMLElement | undefined;
  let scrollFrame = 0;
  const mirrored = new WeakMap<HTMLElement, { top: number; left: number }>();

  const model = $derived(shell.mergeDocument);
  const rowHeight = $derived(shell.diffRowHeight);
  const conflictTotal = $derived(model?.total ?? 0);
  const conflictResolved = $derived.by(() => {
    revision;
    return shell.mergeEdited && shell.mergeManualReady ? conflictTotal : model?.resolved ?? 0;
  });
  const unresolved = $derived(conflictTotal - conflictResolved);
  const leftOn = $derived.by(() => {
    revision;
    return shell.mergeKind === "file" ? fileSide === "theirs" : !!model?.allSelected("theirs");
  });
  const rightOn = $derived.by(() => {
    revision;
    return shell.mergeKind === "file" ? fileSide === "ours" : !!model?.allSelected("ours");
  });
  const manualPreview = $derived(shell.mergeEdited && !shell.mergeEditing
    ? new MergeDocument([{ kind: "text", text: shell.mergeResult }], shell.mergeResult)
    : null);
  const canResolve = $derived(!shell.mergeLoading && (shell.mergeKind === "file"
    ? fileSide !== ""
    : !!model && !shell.mergeLarge && (shell.mergeEdited ? shell.mergeManualReady : unresolved === 0)));
  const canSaveDraft = $derived(shell.mergeKind === "text" && !!model && !shell.mergeApplying);
  const view = $derived(shell.activeConflict);
  const leftParty = $derived(view?.theirs ?? null);
  const rightParty = $derived(view?.ours ?? null);
  const mergeFiles = $derived(shell.conflictFiles);
  const currentFileAt = $derived(Math.max(0, mergeFiles.findIndex((entry) => entry.path === shell.mergeFile)));
  const currentFile = $derived(mergeFiles[currentFileAt]);
  const minHeight = $derived(Math.min(leftPane?.height() ?? 0, rightPane?.height() ?? 0,
    ...(resultPane && !manualPreview ? [resultPane.height()] : [])));

  function closePanel() {
    shell.closeTextMerge();
  }

  function scrollFileNavOnWheel(event: WheelEvent) {
    const node = (event.target as HTMLElement | null)?.closest<HTMLElement>(".merge-file-nav-list");
    if (!node) return;
    if (node.scrollWidth <= node.clientWidth) return;
    const delta = Math.abs(event.deltaX) >= Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
    if (!delta) return;
    const next = Math.max(0, Math.min(node.scrollWidth - node.clientWidth, node.scrollLeft + delta));
    if (next === node.scrollLeft) return;
    event.preventDefault();
    node.scrollLeft = next;
  }

  onMount(() => {
    try { columns = localStorage.getItem(layoutKey) === "columns"; } catch { /* use the default */ }
    const commitEdit = () => resultPane?.finishEdit();
    shell.commitMergeEdit = commitEdit;
    let disposed = false;
    let off: (() => void) | undefined;
    if (shell.inApp()) void getCurrentWindow().onCloseRequested((event) => {
      commitEdit();
      if (shell.mergeDirty || shell.mergeApplying) { event.preventDefault(); shell.closeTextMerge(); }
    }).then((value) => { if (disposed) value(); else off = value; });
    panel?.addEventListener("wheel", scrollFileNavOnWheel, { capture: true, passive: false });
    return () => {
      disposed = true;
      if (shell.commitMergeEdit === commitEdit) shell.commitMergeEdit = undefined;
      off?.();
      panel?.removeEventListener("wheel", scrollFileNavOnWheel, true);
      cancelAnimationFrame(scrollFrame);
    };
  });

  $effect(() => {
    shell.mergeFile;
    fileSide = "";
  });

  $effect(() => {
    const file = shell.mergeFile;
    if (!file || !panel || currentFile?.path !== file) return;
    panel.querySelector(".merge-file-nav-item.active")?.scrollIntoView({ inline: "nearest", block: "nearest" });
  });

  $effect(() => {
    if (shell.textMerge && panel) panel.focus({ preventScroll: true });
  });

  $effect(() => {
    const current = model;
    lastJump = undefined;
    source = undefined;
    if (!current) return;
    void tick().then(() => {
      if (current !== model) return;
      setScroll(0, 0);
      const first = current.conflicts[0];
      if (first !== undefined) reveal(first);
    });
  });

  function panes() {
    return [leftPane, rightPane, manualPreview ? undefined : resultPane];
  }

  function setScroll(top: number, left?: number, origin?: HTMLElement) {
    for (const pane of panes()) {
      const element = pane?.element();
      if (!element) continue;
      if (element !== origin) {
        const previousTop = element.scrollTop, previousLeft = element.scrollLeft;
        if (previousTop !== top) element.scrollTop = top;
        if (left !== undefined && previousLeft !== left) element.scrollLeft = left;
        if (previousTop !== element.scrollTop || previousLeft !== element.scrollLeft) {
          mirrored.set(element, { top: element.scrollTop, left: element.scrollLeft });
        }
      }
      pane?.refreshViewport();
    }
  }

  function syncScroll(target: HTMLElement) {
    const expected = mirrored.get(target);
    mirrored.delete(target);
    if (expected && target.scrollTop === expected.top && target.scrollLeft === expected.left) return;
    source = target;
    if (scrollFrame) return;
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      const origin = source;
      source = undefined;
      if (!origin?.isConnected) return;
      if (lastJump?.top !== origin.scrollTop) lastJump = undefined;
      setScroll(origin.scrollTop, origin.scrollLeft, origin);
    });
  }

  function reveal(chunk: number) {
    const current = rightPane?.element();
    if (!model || !current) return;
    const half = Math.floor((minHeight || current.clientHeight) / rowHeight / 2) * rowHeight;
    const top = Math.max(0, model.start(chunk) * rowHeight - half);
    setScroll(top);
    lastJump = { chunk, top: current.scrollTop };
  }

  function jumpConflict(direction: -1 | 1) {
    resultPane?.finishEdit();
    const current = rightPane?.element();
    if (!model || !current || !conflictTotal) return;
    const middle = Math.floor((current.scrollTop + current.clientHeight / 2) / rowHeight);
    const remembered = lastJump?.top === current.scrollTop ? lastJump.chunk : undefined;
    let low = 0, high = conflictTotal;
    while (low < high) {
      const mid = (low + high) >>> 1;
      const chunk = model.conflicts[mid];
      const before = remembered !== undefined
        ? direction > 0 ? chunk <= remembered : chunk < remembered
        : direction > 0 ? model.start(chunk) <= middle : model.end(chunk) <= middle;
      if (before) low = mid + 1;
      else high = mid;
    }
    const chunk = model.conflicts[direction > 0 ? low : low - 1];
    if (chunk !== undefined) reveal(chunk);
  }

  function overviewJump(line: number) {
    resultPane?.finishEdit();
    const chunk = model?.nearestConflict(line);
    if (chunk !== undefined) reveal(chunk);
  }

  async function toggleLayout() {
    resultPane?.finishEdit();
    const top = rightPane?.element()?.scrollTop ?? 0;
    columns = !columns;
    try { localStorage.setItem(layoutKey, columns ? "columns" : "stacked"); } catch { /* layout still changes */ }
    await tick();
    setScroll(top);
  }

  function setSplit(value: number) {
    split = Math.max(24, Math.min(76, value));
  }

  function moveSplit(event: PointerEvent) {
    const separator = event.currentTarget as HTMLElement;
    if (!separator.hasPointerCapture(event.pointerId)) return;
    const bounds = stage?.getBoundingClientRect();
    if (bounds && bounds.height > 0) setSplit((event.clientY - bounds.top) / bounds.height * 100);
  }

  function splitKey(event: KeyboardEvent) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    setSplit(split + (event.key === "ArrowUp" ? -4 : 4));
  }

  function changed(change: () => void) {
    if (!model) return;
    const current = model;
    const viewport = rightPane?.element();
    const top = viewport?.scrollTop ?? 0;
    const at = current.at(Math.floor(top / rowHeight));
    const oldStart = current.start(at);
    change();
    const shift = (current.start(at) - oldStart) * rowHeight;
    shell.mergeDirty = true;
    shell.mergeDraftSaved = false;
    revision++;
    if (shell.mergeEditing && !shell.mergeEdited) shell.mergeResult = current.text();
    if (shift) void tick().then(() => {
      if (current === model && viewport?.scrollTop === top) setScroll(top + shift);
    });
  }

  function withEditedGuard(affected: boolean, run: () => void) {
    if (!shell.mergeEdited && !affected) { run(); return; }
    shell.ask(shell.tr("dialog.mergeOverwriteEdits"), shell.tr("dialog.mergeOverwriteEditsBody"), () => {
      shell.mergeEdited = false;
      shell.mergeEditing = false;
      shell.mergeManualReady = false;
      run();
    }, [], { danger: true });
  }

  function headerPick(side: MergeSourceSide, event: Event) {
    const on = side === "theirs" ? leftOn : rightOn;
    if (shell.mergeKind === "file") {
      if (!on) chooseFileSide(side);
      else { fileSide = ""; shell.mergeDirty = true; }
      return;
    }
    resultPane?.finishEdit();
    const current = model;
    if (event.currentTarget instanceof HTMLInputElement) event.currentTarget.checked = on;
    if (!current?.total) return;
    withEditedGuard(current.selectionOverwritesEdit(side, !on), () => {
      changed(() => current.selectAll(side, !on));
    });
  }

  function chooseHunk(index: number, side: MergeSourceSide, line?: number) {
    resultPane?.finishEdit();
    const current = model;
    if (!current || shell.mergeApplying) return;
    withEditedGuard(current.hasEdit(index), () => {
      changed(() => current.toggle(index, side, line));
    });
  }

  function editLine(index: number, line: number, value: string) {
    const current = model;
    if (!current || shell.mergeApplying) return;
    changed(() => current.editLine(index, line, value));
  }

  function chooseFileSide(side: MergeSourceSide) {
    fileSide = side;
    shell.mergeDirty = true;
    shell.mergeDraftSaved = false;
  }

  async function toggleEdit() {
    resultPane?.finishEdit();
    if (!shell.mergeEditing && !shell.mergeEdited && model) {
      shell.mergeResult = model.text();
      shell.mergeManualReady = mergeTextReady(shell.mergeResult);
    }
    shell.mergeEditing = !shell.mergeEditing;
    await tick();
    if (shell.mergeEditing) panel?.querySelector<HTMLTextAreaElement>(".merge-result-edit")?.focus();
    else setScroll(rightPane?.element()?.scrollTop ?? 0);
  }

  function saveDraft() {
    resultPane?.finishEdit();
    shell.saveMergeDraft();
  }

  function trapTab(event: KeyboardEvent) {
    if (event.key !== "Tab" || event.ctrlKey || event.metaKey || event.altKey || !panel) return;
    const nodes = [...panel.querySelectorAll<HTMLElement>('a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])')]
      .filter((node) => node.tabIndex >= 0 && node.offsetParent !== null);
    if (nodes.length === 0) return;
    const first = nodes[0], last = nodes[nodes.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  function openMergeFile(file: string) {
    if (!file || file === shell.mergeFile || shell.mergeApplying) return;
    shell.guardMerge(() => void shell.openTextMerge(file));
  }

  function stepFile(delta: number) {
    if (mergeFiles.length < 2) return;
    const next = (currentFileAt + delta + mergeFiles.length) % mergeFiles.length;
    const entry = mergeFiles[next];
    if (entry) openMergeFile(entry.path);
  }
  function stateText(state: ConflictParty["state"]) {
    if (state === "added") return shell.tr("chrome.sideAdded");
    if (state === "modified") return shell.tr("chrome.sideModified");
    if (state === "deleted") return shell.tr("chrome.sideDeleted");
    return "";
  }

  function revisionsOf(party: ConflictParty | null | undefined) {
    if (!party) return [];
    return party.revisions.length > 0 ? party.revisions : party.commit ? [party.commit] : [];
  }

  function isoAt(at: number) {
    return at ? new Date(at * 1000).toISOString() : undefined;
  }

  function formatBytes(bytes: number) {
    const units = ["B", "KB", "MB", "GB"];
    let value = Math.max(0, bytes);
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit += 1;
    }
    const shown = new Intl.NumberFormat(shell.activeLocale === "zh" ? "zh-CN" : "en-US", {
      maximumFractionDigits: unit === 0 ? 0 : 1,
    }).format(value);
    return `${shown} ${units[unit]}`;
  }

  function fileKind(path: string) {
    const name = path.split(/[\\/]/).pop() ?? "";
    const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1).toLowerCase() : "";
    if (ext === "xls" || ext === "xlsx" || ext === "xlsm" || ext === "csv" || ext === "ods") return "sheet";
    if (ext === "png" || ext === "jpg" || ext === "jpeg" || ext === "gif" || ext === "webp" || ext === "bmp" || ext === "svg" || ext === "ico") return "image";
    return "doc";
  }

  function conflictKindLabel() {
    const kind = view?.kind ?? currentFile?.conflictKind;
    if (kind === "binary" || view?.binary || currentFile?.binary) return shell.tr("dialog.mergeConflictBinary");
    if (kind === "deleteModify") return shell.tr("dialog.mergeConflictDeleteModify");
    if (kind === "path") return shell.tr("dialog.mergeConflictPath");
    if (kind === "rename") return shell.tr("dialog.mergeConflictRename");
    return "";
  }

  async function resolve() {
    resultPane?.finishEdit();
    if (shell.mergeLoading || shell.mergeApplying || shell.mergeLarge) return;
    if (shell.mergeKind === "file") {
      if (fileSide) await shell.applyFileMerge(fileSide);
    } else {
      await shell.applyTextMerge();
    }
  }
</script>

{#if shell.textMerge}
  {#if shell.mergeKind === "excel"}
    <ExcelMergePanel />
  {:else}
    <div class="merge-standalone" role="presentation">{@render mergeSurface()}</div>
  {/if}
{:else}
  <div class="merge-loading" role="status">
    <p>{shell.mergeError || shell.actionError || shell.loadError || shell.tr(shell.mergeLoading ? "chrome.reading" : "chrome.noChanges")}</p>
    <button class="text-button" type="button" onclick={closePanel}>{shell.tr("chrome.close")}</button>
  </div>
{/if}

{#snippet mergeSurface()}
    <div class="merge-panel standalone" data-layer="text-merge" bind:this={panel} role="dialog" aria-modal="false" aria-label={shell.tr("dialog.mergeTitle")} tabindex="-1" onkeydown={(event) => { if (!event.defaultPrevented && !event.isComposing && shortcut(event, true) === "exit" && !shell.confirmAsk) { event.preventDefault(); event.stopPropagation(); if (!event.repeat) closePanel(); return; } trapTab(event); }}>
      <header class="merge-panel-title">
        <strong>{shell.tr("dialog.mergeTitle")}</strong>
        {#if shell.mergeLoading}<span role="status">{shell.tr("chrome.reading")}</span>{/if}
        <span class="merge-title-file">
          {@render mark(fileKind(shell.mergeFile), 16)}
          <span>{shell.mergeFile}</span>
        </span>
        {#if mergeFiles.length > 0}
          <div class="merge-file-step" role="group" aria-label={shell.tr("dialog.mergeFiles") }>
            <span class="merge-file-position">{currentFileAt + 1}/{mergeFiles.length}</span>
            <button class="merge-file-nav-btn" type="button" aria-label={shell.tr("dialog.mergePreviousFile")} onclick={() => stepFile(-1)}>‹</button>
            <button class="merge-file-nav-btn" type="button" aria-label={shell.tr("dialog.mergeNextFile")} onclick={() => stepFile(1)}>›</button>
          </div>
        {/if}
        <button class="merge-close" type="button" disabled={shell.mergeApplying} aria-label={shell.tr("chrome.close")} title={shell.tr("chrome.close")} onclick={() => closePanel()}>×</button>
      </header>
      <div class="merge-head">
        {#if mergeFiles.length > 1}
          <nav class="merge-file-nav" aria-label={shell.tr("dialog.mergeFiles")}>
            <div class="merge-file-nav-list">
              {#each mergeFiles as entry (entry.path)}
                <button class="merge-file-nav-item" class:active={entry.path === shell.mergeFile} class:resolved={entry.kind === "resolved"} type="button" aria-current={entry.path === shell.mergeFile ? "true" : undefined} onclick={() => openMergeFile(entry.path)}>
                  <span class="merge-file-nav-status" class:binary={entry.binary} class:resolved={entry.kind === "resolved"} title={entry.kind === "resolved" ? shell.tr("dialog.mergeResolved") : entry.kind === "draft" ? shell.tr("dialog.mergeDraftSaved") : undefined}>{entry.kind === "resolved" ? "✓" : entry.kind === "draft" ? "✎" : entry.binary ? "◆" : "C"}</span>
                  <span class="merge-file-nav-name" title={entry.path}>{entry.path}</span>
                </button>
              {/each}
            </div>
          </nav>
        {/if}
        <div class="merge-parties" class:columns={columns && shell.mergeKind === "text"}>
          <div class="merge-party">
            <label class="merge-party-pick">
              <input type="checkbox" checked={leftOn} disabled={shell.mergeApplying || (shell.mergeKind === "text" && !conflictTotal)} aria-label={shell.tr("dialog.mergeKeepSide", { name: shell.mergeLeft })} onclick={(event) => headerPick("theirs", event)} />
              <span>{shell.tr("dialog.mergeKeepSide", { name: shell.mergeLeft })}</span>
              {#if leftParty && leftParty.state !== "unchanged"}<span class="merge-party-state">{stateText(leftParty.state)}</span>{/if}
            </label>
            {#if leftParty}
              {@const revisions = revisionsOf(leftParty)}
              <div class="merge-party-info">
                {#if revisions.length > 0}
                  <span class="merge-party-revisions">
                    {#each revisions as revision (revision.id)}
                      <span class="merge-party-revision">
                        <span class="merge-party-revision-head">
                          <span class="merge-party-subject" title={revision.subject}>{revision.subject}</span>
                          {#if revision.at}<time class="merge-party-when" datetime={isoAt(revision.at)} title={shell.forkWhenFull(revision.at)}>{shell.forkWhen(revision.at)}</time>{/if}
                        </span>
                        <span class="merge-party-meta">
                          <code title={revision.id}>{revision.short}</code>
                          <span title={revision.email}>{revision.author}</span>
                          {#if revision.at}<time datetime={isoAt(revision.at)} title={shell.forkWhenFull(revision.at)}>{formatAgo(revision.at, shell.activeLocale)}</time>{/if}
                        </span>
                      </span>
                    {/each}
                  </span>
                {:else}
                  <span class="merge-party-meta">{formatBytes(leftParty.bytes)}</span>
                {/if}
              </div>
            {/if}
          </div>
          {#if columns && shell.mergeKind === "text"}<div class="merge-party-result">{shell.tr("dialog.result")}</div>{/if}
          <div class="merge-party right">
            <label class="merge-party-pick">
              <input type="checkbox" checked={rightOn} disabled={shell.mergeApplying || (shell.mergeKind === "text" && !conflictTotal)} aria-label={shell.tr("dialog.mergeKeepSide", { name: shell.mergeRight })} onclick={(event) => headerPick("ours", event)} />
              <span>{shell.tr("dialog.mergeKeepSide", { name: shell.mergeRight })}</span>
              {#if rightParty && rightParty.state !== "unchanged"}<span class="merge-party-state">{stateText(rightParty.state)}</span>{/if}
            </label>
            {#if rightParty}
              {@const revisions = revisionsOf(rightParty)}
              <div class="merge-party-info">
                {#if revisions.length > 0}
                  <span class="merge-party-revisions">
                    {#each revisions as revision (revision.id)}
                      <span class="merge-party-revision">
                        <span class="merge-party-revision-head">
                          <span class="merge-party-subject" title={revision.subject}>{revision.subject}</span>
                          {#if revision.at}<time class="merge-party-when" datetime={isoAt(revision.at)} title={shell.forkWhenFull(revision.at)}>{shell.forkWhen(revision.at)}</time>{/if}
                        </span>
                        <span class="merge-party-meta">
                          <code title={revision.id}>{revision.short}</code>
                          <span title={revision.email}>{revision.author}</span>
                          {#if revision.at}<time datetime={isoAt(revision.at)} title={shell.forkWhenFull(revision.at)}>{formatAgo(revision.at, shell.activeLocale)}</time>{/if}
                        </span>
                      </span>
                    {/each}
                  </span>
                {:else}
                  <span class="merge-party-meta">{formatBytes(rightParty.bytes)}</span>
                {/if}
              </div>
            {/if}
            {#if shell.mergeKind === "text" && conflictTotal > 0}
              <div class="merge-nav">
                <span class="merge-count" class:done={unresolved === 0} role="status">{conflictResolved}/{conflictTotal}</span>
                <div class="merge-nav-buttons">
                  <button class="merge-nav-btn" type="button" aria-label={shell.tr("menu.prevHunk")} title={shell.tr("menu.prevHunk")} disabled={shell.mergeApplying} onclick={() => jumpConflict(-1)}>↑</button>
                  <button class="merge-nav-btn" type="button" aria-label={shell.tr("menu.nextHunk")} title={shell.tr("menu.nextHunk")} disabled={shell.mergeApplying} onclick={() => jumpConflict(1)}>↓</button>
                </div>
              </div>
            {/if}
          </div>
        </div>
      </div>
      {#if shell.mergeKind === "file"}
        <div class="merge-stage files">
          {@render fileCard(view?.theirs, "theirs")}
          {@render fileCard(view?.ours, "ours")}
        </div>
      {:else if shell.mergeLarge}
        <div class="merge-stage merge-large">
          <p>{shell.tr("dialog.mergeLargeHint")}</p>
          <button class="pane-chip" type="button" disabled={shell.mergeApplying || shell.mergeLoading} onclick={() => void loadTextMerge(shell)}>{shell.tr("dialog.loadMerge")}</button>
        </div>
      {:else if !model && !shell.mergeEditing}
        <div class="merge-stage merge-loading-state" role="status">
          <p>{shell.mergeLoading ? shell.tr("chrome.reading") : shell.mergeError || shell.tr("chrome.noChanges")}</p>
        </div>
      {:else}
        <div class="merge-top" class:columns bind:this={stage} style:--merge-row={rowHeight + "px"} style:--merge-split={split + "fr"} style:--merge-rest={100 - split + "fr"}>
          {#if model}
            <div class="merge-column incoming">
              <MergePane document={model} {revision} side="theirs" {rowHeight} {minHeight} bind:this={leftPane} onpick={chooseHunk} onscroll={syncScroll} />
            </div>
            <div class="merge-column current">
              <MergePane document={model} {revision} side="ours" {rowHeight} {minHeight} bind:this={rightPane} onpick={chooseHunk} onscroll={syncScroll} onoverview={overviewJump} />
            </div>
            {#if !columns}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (The separator is a focusable splitter with arrow key controls.) -->
              <div class="merge-divider" role="separator" tabindex="0" aria-label={shell.tr("dialog.mergeResize")} aria-orientation="horizontal" aria-valuemin={24} aria-valuemax={76} aria-valuenow={Math.round(split)}
                onpointerdown={(event) => { if (event.button === 0) event.currentTarget.setPointerCapture(event.pointerId); }}
                onpointermove={moveSplit} onkeydown={splitKey}></div>
            {/if}
          {/if}
          <div class="merge-result-pane" class:loading={!model}>
            {#if !columns}
              <div class="merge-result-head">
                <span>{shell.tr("dialog.result")}</span>
                {#if shell.mergeEditing}<span class="merge-result-mode">{shell.tr("dialog.editResult")}</span>{/if}
              </div>
            {/if}
            {#if shell.mergeEditing}
              <textarea class="merge-result-edit" aria-label={shell.tr("dialog.result")} spellcheck="false" wrap="off" bind:value={shell.mergeResult} disabled={shell.mergeApplying} oninput={() => { shell.mergeEdited = true; shell.mergeManualReady = mergeTextReady(shell.mergeResult); shell.mergeDraftSaved = false; shell.mergeDirty = true; }}></textarea>
            {:else if model}
              <MergePane document={manualPreview ?? model} {revision} side="result" {rowHeight} minHeight={manualPreview ? 0 : minHeight} bind:this={resultPane}
                onpick={chooseHunk} onscroll={manualPreview ? undefined : syncScroll} onedit={manualPreview ? undefined : editLine} />
            {/if}
          </div>
        </div>
      {/if}
      {#if currentFile?.previousPath || conflictKindLabel()}
        <div class="merge-path-note">
          {#if conflictKindLabel()}<span class="merge-kind-badge">{conflictKindLabel()}</span>{/if}
          {#if currentFile?.previousPath}<span>{currentFile.previousPath} → {shell.mergeFile}</span>{/if}
          {#if view?.basePath || view?.oursPath || view?.theirsPath}
            <span class="merge-paths">
              {#if view?.basePath}<span>{shell.tr("dialog.mergeBase")}: {view.basePath}</span>{/if}
              {#if view?.theirsPath}<span>{shell.tr("dialog.mergeIncoming")}: {view.theirsPath}</span>{/if}
              {#if view?.oursPath}<span>{shell.tr("dialog.mergeCurrent")}: {view.oursPath}</span>{/if}
            </span>
          {/if}
        </div>
      {/if}
      {#if shell.mergeError}<p class="merge-error" role="alert">{shell.mergeError}</p>{/if}
      <footer class="merge-panel-foot">
        {#if model}
          <button class="text-button merge-layout-toggle" type="button" aria-label={shell.tr("dialog.mergeSwitchLayout")} title={shell.tr("dialog.mergeSwitchLayout")}
            aria-pressed={columns} disabled={shell.mergeApplying} onclick={() => void toggleLayout()}>
            <span class="merge-layout-icon" class:columns aria-hidden="true"><i></i><i></i><i></i></span>
          </button>
        {/if}
        {#if shell.mergeKind === "text" && !shell.mergeLarge}
          {#if unresolved > 0}
            <span class="merge-edit-hint merge-unresolved" role="status">{shell.tr("dialog.mergeUnresolved", { count: String(unresolved) })}</span>
          {:else if model || shell.mergeEdited}
            <span class="merge-edit-hint">{shell.tr("dialog.editingAllowed")}</span>
          {/if}
        {/if}
        {#if shell.mergeKind === "text" && !shell.mergeLarge}
          <button
            class="text-button merge-edit-entry"
            disabled={shell.mergeApplying}
            type="button"
            aria-pressed={shell.mergeEditing}
            onclick={() => void toggleEdit()}
          >{shell.mergeEditing ? shell.tr("dialog.previewResult") : shell.tr("dialog.editResult")}</button>
          <button class="text-button merge-draft-button" type="button" disabled={!canSaveDraft} onclick={saveDraft}>{shell.mergeDraftSaved ? shell.tr("dialog.mergeDraftSaved") : shell.tr("dialog.mergeSaveDraft")}</button>
        {/if}
        {#if shell.progress && shell.mergeKind === "text" && unresolved === 0 && !shell.mergeLarge}
          <button class="text-button merge-continue" type="button" disabled={shell.mergeApplying || shell.conflicted} onclick={() => void shell.continueFlow()}>{shell.flowLabel()}</button>
        {/if}
        <button class="text-button" type="button" disabled={shell.mergeApplying} onclick={() => closePanel()}>{shell.tr("chrome.cancel")}</button>
        <button class="commit" type="button" data-dialog-primary disabled={shell.mergeApplying || !canResolve} title={!canResolve ? shell.tr(shell.mergeKind === "file" ? "dialog.mergePickFile" : "dialog.mergeUnresolved", shell.mergeKind === "file" ? {} : { count: String(unresolved) }) : shell.shortcutTitle(shell.tr("dialog.mergeResolve"), "dialogConfirm")} onclick={() => void resolve()}>{shell.tr("dialog.mergeResolve")}</button>
      </footer>
    </div>
{/snippet}

{#snippet fileCard(party: ConflictParty | undefined, side: "ours" | "theirs")}
  <div class="merge-file-slot">
    <div class="merge-file-card">
      {#if party?.state === "deleted"}
        <p class="merge-file-gone">{shell.tr("chrome.sideDeleted")}</p>
      {:else}
        {@render mark(fileKind(shell.mergeFile), 56)}
        {#if party}<span class="merge-file-size">{formatBytes(party.bytes)}</span>{/if}
      {/if}
      {#if party}
        {@const revisions = revisionsOf(party)}
        <div class="merge-file-title">
          <strong class="merge-file-side">{party.label}</strong>
          {#if party.state !== "unchanged"}<span class="merge-file-state">{stateText(party.state)}</span>{/if}
        </div>
        {#if revisions.length > 0}
          <span class="merge-file-revisions">
            {#each revisions as revision (revision.id)}
              <span class="merge-file-revision">
                <span class="merge-file-revision-head">
                  <span class="merge-file-subject" title={revision.subject}>{revision.subject}</span>
                  {#if revision.at}<time class="merge-file-when" datetime={isoAt(revision.at)} title={shell.forkWhenFull(revision.at)}>{shell.forkWhen(revision.at)}</time>{/if}
                </span>
                <span class="merge-file-meta-line">
                  <code title={revision.id}>{revision.short}</code>
                  <span title={revision.email}>{revision.author}</span>
                  {#if revision.at}<time datetime={isoAt(revision.at)} title={shell.forkWhenFull(revision.at)}>{formatAgo(revision.at, shell.activeLocale)}</time>{/if}
                </span>
              </span>
            {/each}
          </span>
        {/if}
        <button class="merge-file-choice" class:selected={side === fileSide} type="button" disabled={shell.mergeApplying} onclick={() => chooseFileSide(side)}>
          {shell.tr("dialog.mergeKeepSide", { name: party.label })}
        </button>
      {/if}
    </div>
  </div>
{/snippet}

{#snippet mark(kind: string, size: number)}
  <svg class="merge-mark {kind}" viewBox="0 0 48 56" width={size} height={size * 56 / 48} aria-hidden="true">
    <path fill="none" stroke="currentColor" stroke-width="1.6" d="M10 4h18l10 10v34a4 4 0 0 1-4 4H10a4 4 0 0 1-4-4V8a4 4 0 0 1 4-4z" />
    <path fill="none" stroke="currentColor" stroke-width="1.6" d="M28 4v10h10" />
    {#if kind === "sheet"}
      <rect x="8" y="28" width="20" height="18" rx="3" fill="#217346" stroke="none" />
      <path d="M13 32.5 23 41.5M23 32.5 13 41.5" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" />
    {:else if kind === "image"}
      <path fill="none" stroke="currentColor" stroke-width="1.4" d="M14 40l6-7 4 4 3-3 7 6" />
      <circle cx="18" cy="24" r="2" fill="currentColor" stroke="none" />
    {:else}
      <path fill="none" stroke="currentColor" stroke-width="1.4" d="M14 24h16M14 30h16M14 36h10" />
    {/if}
  </svg>
{/snippet}
