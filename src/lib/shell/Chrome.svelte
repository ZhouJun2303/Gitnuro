<script lang="ts">
  import { getShell } from "./context";
  import { fillWorkspaceTabs, workspaceTabFontDefault, workspaceTabFontMin } from "../status";
  import "./Chrome.css";
  import { shortcutLabel } from "../keys";
  import { invoke } from "../perf";
  import type { MenuItem } from "./types";
  import AgentIcon from "./AgentIcon.svelte";
  import { agentDesktopMenu, openAgentDesktop } from "./agent-desktop";
  import { launchName, resolvedCli, resolvedDesktop } from "./launch-memory.svelte";
  import { openTerminal, terminalMenu } from "./terminal-menu";

  const shell = getShell();
  const launchShortcut = $derived.by(() => { shell.settings.shortcuts; return shortcutLabel("launch"); });
  function syncDialogsFor(kind: "fetch" | "pull" | "push") {
    return kind === "fetch" ? shell.settings.fetchDialogs : kind === "pull" ? shell.settings.pullDialogs : shell.settings.pushDialogs;
  }
  function syncTitle(kind: "fetch" | "pull" | "push", label: string) {
    return syncDialogsFor(kind) ? label : `${label} · ${shell.tr("chrome.directSyncHint")}`;
  }
  const tabPaths = $derived([...shell.repos].sort().join("\0"));
  let linkedWorktrees = $state.raw<Set<string>>(new Set());
  const worktreeBadge = $derived(shell.tr("worktree.tabBadge"));
  /** Re-fit names after tab labels or badge widths change. */
  const tabSignature = $derived(shell.repos.map((repo) =>
    `${repo}\t${shell.tabText(repo)}\t${linkedWorktrees.has(repo) ? worktreeBadge : ""}`).join("\n"));

  $effect(() => {
    const paths = tabPaths;
    if (!paths || !shell.backend()) return;
    let current = true;
    void invoke<string[]>("linked_worktree_paths", { paths: paths.split("\0") }).then((linked) => {
      if (current) linkedWorktrees = new Set(linked);
    }).catch(() => {});
    return () => { current = false; };
  });

  function tabAgentMenu(path: string): MenuItem[] {
    const item = agentDesktopMenu(shell, path);
    return item ? [item] : [];
  }

  function onTabWheel(event: WheelEvent) {
    const strip = event.currentTarget as HTMLElement;
    if (strip.scrollWidth <= strip.clientWidth) return;
    const delta = Math.abs(event.deltaX) >= Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
    if (!delta) return;
    const next = Math.max(0, Math.min(strip.scrollWidth - strip.clientWidth, strip.scrollLeft + delta));
    if (next === strip.scrollLeft) return;
    event.preventDefault();
    strip.scrollLeft = next;
  }

  $effect(() => {
    const path = shell.meterPath ?? shell.snapshot?.path ?? "";
    shell.repos.length;
    if (!path || typeof document === "undefined") return;
    queueMicrotask(() => {
      document.querySelector<HTMLElement>(".chrome-side .tab.active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
    });
  });

  /** One size for the whole workspace: keep the default while every name fits, then step down to the floor. */
  let tabCanvas: CanvasRenderingContext2D | null = null;

  function fitTabFontSize(node: HTMLElement) {
    const labels = node.querySelectorAll<HTMLElement>(".tab-name");
    if (labels.length === 0) return workspaceTabFontDefault;
    tabCanvas ??= document.createElement("canvas").getContext("2d");
    if (!tabCanvas) return workspaceTabFontDefault;
    const base = parseFloat(getComputedStyle(node).fontSize) || workspaceTabFontDefault;
    const family = getComputedStyle(labels[0]).fontFamily;
    const widths = Array.from(labels, (label) => ({ text: label.textContent ?? "", width: label.clientWidth }));
    for (let size = base; size > workspaceTabFontMin; size -= 0.5) {
      tabCanvas.font = `600 ${size}px ${family}`;
      if (widths.every((item) => tabCanvas!.measureText(item.text).width <= item.width)) return size;
    }
    return workspaceTabFontMin;
  }

  /** Write tab width and the workspace-wide font size, only when the strip or its labels change. */
  function fillTabs(node: HTMLElement, value: { count: number; key: string }) {
    let current = Math.max(1, value.count);
    let key = value.key;
    let dirty = false;
    let frame = 0;
    let painted = "";
    let geometry = "";
    let misses = 0;

    const flush = () => {
      frame = 0;
      if (!dirty) return;
      if (!node.isConnected || node.clientWidth <= 0) {
        dirty = true;
        if (misses < 8) {
          misses += 1;
          frame = requestAnimationFrame(flush);
        }
        return;
      }
      dirty = false;
      misses = 0;
      if (node.closest(".vertical-tabs")) {
        if (!painted) return;
        node.style.removeProperty("--tab-width");
        node.style.removeProperty("--tab-extra");
        node.style.removeProperty("--tab-font-size");
        painted = "";
        geometry = "";
        return;
      }
      const { width, extra } = fillWorkspaceTabs(node.clientWidth, current);
      const nextGeometry = `${width}:${extra}`;
      // Width first: the labels' available width is what the font has to fit.
      if (nextGeometry !== geometry) {
        geometry = nextGeometry;
        node.style.setProperty("--tab-width", `${width}px`);
        node.style.setProperty("--tab-extra", `${extra}px`);
      }
      const fontSize = fitTabFontSize(node);
      const next = `${geometry}:${fontSize}`;
      if (next === painted) return;
      painted = next;
      node.style.setProperty("--tab-font-size", `${fontSize}px`);
    };

    const mark = () => {
      dirty = true;
      if (frame) return;
      if (node.isConnected && node.clientWidth > 0) {
        flush();
        return;
      }
      frame = requestAnimationFrame(flush);
    };

    const observer = new ResizeObserver(mark);
    observer.observe(node);
    mark();
    return {
      update(next: { count: number; key: string }) {
        const countNext = Math.max(1, next.count);
        const changed = countNext !== current || next.key !== key;
        current = countNext;
        key = next.key;
        if (changed) mark();
      },
      destroy() {
        if (frame) cancelAnimationFrame(frame);
        observer.disconnect();
      },
    };
  }

  /** Drag a project tab onto another tab's leading or trailing half to move it there. */
  let dragTab = $state("");
  let dropTab = $state<{ path: string; after: boolean } | null>(null);
  let pendingTab: { path: string; x: number; y: number; node: HTMLElement; strip: HTMLElement; pointerId: number } | null = null;
  let swallowTabClick = false;

  /** Hover strip under a project tab: launch the last-used AgentGUI or CLI for that repo. */
  let launchStrip = $state<{ path: string; top: number; left: number } | null>(null);
  let launchStripShowTimer = 0;
  let launchStripHideTimer = 0;
  const launchStripButton = 24;
  const launchStripGap = 2;
  const launchStripChrome = 6;
  const launchStripHeight = launchStripButton + launchStripChrome;
  const launchStripDesktop = $derived(launchStrip ? resolvedDesktop(shell.settings, launchStrip.path) : null);
  const launchStripCli = $derived(launchStrip && shell.mode === "live" ? resolvedCli(shell.settings, launchStrip.path) : null);

  function launchStripWidth(count: number) {
    return count * launchStripButton + (count - 1) * launchStripGap + launchStripChrome;
  }

  function showLaunchStrip(node: HTMLElement, path: string) {
    if (dragTab || pendingTab) return;
    clearTimeout(launchStripShowTimer);
    launchStripShowTimer = window.setTimeout(() => {
      if (dragTab || pendingTab) return;
      const count = (resolvedDesktop(shell.settings, path) ? 1 : 0)
        + (shell.mode === "live" && resolvedCli(shell.settings, path) ? 1 : 0);
      if (count === 0) {
        launchStrip = null;
        return;
      }
      const width = launchStripWidth(count);
      const rect = node.getBoundingClientRect();
      if (node.closest(".vertical-tabs")) {
        launchStrip = {
          path,
          left: Math.min(rect.right + 4, window.innerWidth - width - 6),
          top: Math.min(Math.max(rect.top + rect.height / 2 - launchStripHeight / 2, 8), window.innerHeight - launchStripHeight - 8),
        };
      } else {
        const center = rect.left + rect.width / 2;
        launchStrip = {
          path,
          left: Math.min(Math.max(center - width / 2, 6), window.innerWidth - width - 6),
          top: rect.bottom,
        };
      }
    }, 200);
  }

  function hideLaunchStripSoon() {
    clearTimeout(launchStripShowTimer);
    clearTimeout(launchStripHideTimer);
    launchStripHideTimer = window.setTimeout(() => { launchStrip = null; }, 180);
  }

  function hideLaunchStrip() {
    clearTimeout(launchStripShowTimer);
    clearTimeout(launchStripHideTimer);
    launchStrip = null;
  }

  $effect(() => {
    shell.repos.join("\0");
    hideLaunchStrip();
  });

  $effect(() => {
    if (shell.menu) hideLaunchStrip();
  });

  function beginTabPointer(event: PointerEvent, path: string) {
    hideLaunchStrip();
    if (event.button !== 0 || event.pointerType === "touch") return;
    if ((event.target as Element | null)?.closest(".tab-close")) return;
    const node = event.currentTarget as HTMLElement;
    const strip = node.closest<HTMLElement>(".tabs");
    if (!strip) return;
    pendingTab = { path, x: event.clientX, y: event.clientY, node, strip, pointerId: event.pointerId };
    window.addEventListener("pointermove", moveTabPointer);
    window.addEventListener("pointerup", endTabPointer);
    window.addEventListener("pointercancel", cancelTabPointer);
    window.addEventListener("blur", cancelTabPointer);
  }

  function moveTabPointer(event: PointerEvent) {
    const start = pendingTab;
    if (!start || event.pointerId !== start.pointerId) return;
    if (!dragTab) {
      if (Math.abs(event.clientX - start.x) + Math.abs(event.clientY - start.y) < 6) return;
      dragTab = start.path;
      dropTab = null;
      try { start.strip.setPointerCapture(event.pointerId); } catch { /* pointer already released */ }
    }
    event.preventDefault();
    const vertical = !!start.strip.closest(".vertical-tabs");
    const bounds = start.strip.getBoundingClientRect();
    if (vertical) {
      if (event.clientY < bounds.top + 28) start.strip.scrollTop -= 14;
      else if (event.clientY > bounds.bottom - 28) start.strip.scrollTop += 14;
    } else if (event.clientX < bounds.left + 28) start.strip.scrollLeft -= 14;
    else if (event.clientX > bounds.right - 28) start.strip.scrollLeft += 14;
    const node = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>(".tab");
    const path = node?.dataset.repo;
    if (!node || !path || path === dragTab) {
      dropTab = null;
      return;
    }
    const rect = node.getBoundingClientRect();
    const after = vertical ? event.clientY > rect.top + rect.height / 2 : event.clientX > rect.left + rect.width / 2;
    dropTab = { path, after };
  }

  function endTabPointer(event: PointerEvent) {
    const start = pendingTab;
    if (!start || event.pointerId !== start.pointerId) return;
    detachTabPointer(start);
    const target = dropTab;
    const moving = dragTab;
    dragTab = "";
    dropTab = null;
    if (!target || !moving || target.path === moving) return;
    swallowTabClick = true;
    setTimeout(() => { swallowTabClick = false; }, 0);
    shell.moveTab(moving, target.path, target.after);
  }

  function cancelTabPointer() {
    const start = pendingTab;
    if (start) detachTabPointer(start);
    dragTab = "";
    dropTab = null;
  }

  function detachTabPointer(start: NonNullable<typeof pendingTab>) {
    window.removeEventListener("pointermove", moveTabPointer);
    window.removeEventListener("pointerup", endTabPointer);
    window.removeEventListener("pointercancel", cancelTabPointer);
    window.removeEventListener("blur", cancelTabPointer);
    pendingTab = null;
    try { start.strip.releasePointerCapture(start.pointerId); } catch { /* pointer already released */ }
  }

  function guardTabClicks(node: HTMLElement) {
    const stop = (event: MouseEvent) => {
      if (!swallowTabClick) return;
      swallowTabClick = false;
      event.preventDefault();
      event.stopPropagation();
    };
    node.addEventListener("click", stop, true);
    return { destroy: () => node.removeEventListener("click", stop, true) };
  }

</script>

<p class="sr-only" role="status" aria-live="polite">{shell.floorNotice?.title ?? ""}</p>
{#snippet syncToggle(kind: "fetch" | "pull" | "push")}
  <button
    class="sync-toggle"
    type="button"
    aria-pressed={!syncDialogsFor(kind)}
    aria-label={shell.tr(syncDialogsFor(kind) ? "chrome.syncToggleDialogOn" : "chrome.syncToggleDialogOff")}
    title={shell.tr(syncDialogsFor(kind) ? "chrome.syncToggleDialogOn" : "chrome.syncToggleDialogOff")}
    onclick={() => shell.toggleSyncDialog(kind)}
  >
    {#if syncDialogsFor(kind)}
      <svg class="sync-toggle-solid" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="11"/><path d="M13.2 4.6 6.4 13h4.2l-.6 6.4 7.4-9.1h-4.4z"/></svg>
    {:else}
      <svg class="line-icon sync-toggle-hollow" viewBox="0 0 24 24" aria-hidden="true"><path d="M13.2 4.6 6.4 13h4.2l-.6 6.4 7.4-9.1h-4.4z"/></svg>
    {/if}
  </button>
{/snippet}
<svelte:window onresize={hideLaunchStrip} />
  <nav class="menubar">
    <button type="button" aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.fileItems())}>{shell.tr("chrome.file")}</button>
    <button type="button" aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.viewItems())}>{shell.tr("chrome.view")}</button>
    <button type="button" aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.repositoryItems())}>{shell.tr("chrome.repository")}</button>
    <button type="button" aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.windowItems())}>{shell.tr("chrome.window")}</button>
    <button type="button" aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.helpItems())}>{shell.tr("chrome.help")}</button>
  </nav>
  <header class="chrome">
    <div class="chrome-tools">
      <div class="chrome-left">
        <button class="tool-btn stack" type="button" title="{shell.tr("chrome.quickLaunch")} ({launchShortcut})" onclick={() => void shell.openLaunch()}>
          <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M13 2 4 14h7l-1 8 9-12h-7z"/></svg>
          <span>{shell.tr("chrome.launch")}</span>
        </button>
        <span class="sync-slot"><button class="tool-btn stack" type="button" title={syncTitle("fetch", shell.tr("chrome.fetch"))} disabled={shell.syncDisabled("fetch")} onclick={() => shell.confirmSync("fetch")} oncontextmenu={(event) => shell.openMenu(event, [
          { label: shell.tr("chrome.fetch"), shortcut: shortcutLabel("fetch"), disabled: shell.syncDisabled("fetch"), run: () => void shell.doFetch() },
          { label: shell.tr("chrome.fetchAll"), disabled: shell.syncDisabled("fetch"), run: () => void shell.mutate({ action: "fetch", remote: null, prune: shell.settings.fetchPrune, tags: shell.settings.fetchTags }) },
        ])}><svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8.2"/><path d="M12 7.5v8.3M8.8 12.6 12 15.8l3.2-3.2"/></svg><span>{shell.tr("chrome.fetch")}</span></button>{@render syncToggle("fetch")}</span>
        <span class="sync-slot"><button class="tool-btn stack" type="button" title={syncTitle("pull", shell.tr("chrome.pull"))} disabled={shell.syncDisabled("pull")} onclick={() => shell.confirmSync("pull")} oncontextmenu={(event) => shell.openMenu(event, [
          { label: shell.tr("chrome.pull"), shortcut: shortcutLabel("pull"), disabled: shell.syncDisabled("pull"), run: () => void shell.doPull() },
          { label: shell.tr("dialog.fastForward"), disabled: shell.syncDisabled("pull"), run: () => { shell.settings.pullRebase = false; void shell.doPull(); } },
        ])}><svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 18.5h14V21H5z"/><path d="M12 17 4.5 9.5H9V3h6v6.5h4.5z"/></svg><span>{shell.tr("chrome.pull")}</span>{#if shell.currentBranch && shell.currentBranch.behind > 0}<em class="sync-count">{shell.currentBranch.behind > 99 ? "99+" : shell.currentBranch.behind}</em>{/if}</button>{@render syncToggle("pull")}</span>
        <span class="sync-slot"><button class="tool-btn stack" type="button" title={syncTitle("push", shell.settings.killerPush ? `${shell.tr("chrome.push")} · ${shell.tr("chrome.killerPushTooltip")}` : shell.tr("chrome.push"))} disabled={shell.syncDisabled("push")} onclick={() => shell.confirmSync("push")} oncontextmenu={(event) => shell.openMenu(event, [
          { label: shell.tr("chrome.push"), shortcut: shortcutLabel("push"), disabled: shell.syncDisabled("push"), run: () => void shell.doPush() },
          { label: shell.tr("chrome.pushTags"), disabled: shell.syncDisabled("push"), run: () => void shell.mutate({ action: "push", remote: null, setUpstream: true, tags: true, forceWithLease: shell.settings.forceWithLease, killerPush: shell.settings.killerPush, rebase: shell.settings.pullRebase }) },
          { label: shell.tr("menu.pushSelectedBranches"), disabled: shell.pushRefsDisabled("branches"), run: () => shell.openPushRefs("branches") },
          { label: shell.tr("menu.pushSelectedTags"), disabled: shell.pushRefsDisabled("tags"), run: () => shell.openPushRefs("tags") },
        ])}>{#if shell.settings.killerPush}<svg class="push-icon solid" viewBox="0 0 24 24" aria-hidden="true" fill="currentColor"><path d="M5 3h14v2.5H5z"/><path d="M12 7 4.5 14.5H9V21h6v-6.5h4.5z"/></svg>{:else}<svg class="line-icon push-icon outline" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 3h14v2.5H5z"/><path d="M12 7 4.5 14.5H9V21h6v-6.5h4.5z"/></svg>{/if}<span>{shell.tr("chrome.push")}</span>{#if shell.currentBranch && shell.currentBranch.ahead > 0}<em class="sync-count">{shell.currentBranch.ahead > 99 ? "99+" : shell.currentBranch.ahead}</em>{/if}</button>{@render syncToggle("push")}</span>
        <button class="tool-btn stack" type="button" title={shell.tr("chrome.stash")} disabled={shell.writeBlocked || shell.mode !== "live"} onclick={() => shell.openStash([])} oncontextmenu={(event) => shell.openMenu(event, shell.stashItems())}>
          <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 8v13H3V8M1 3h22v5H1zM10 12h4"/></svg>
          <span>{shell.tr("chrome.stash")}</span>
        </button>
        <button class="tool-btn caret-only" type="button" disabled={shell.writeBlocked || shell.mode !== "live"} aria-label={shell.tr("chrome.stash")} aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.stashItems())}>
          <svg class="line-icon caret" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>
        </button>
      </div>
      <div class="chrome-identity">
        {#if true}
          {@const notice = shell.floorNotice}
          {@const tone = shell.identityTone}
          {@const primary = notice ? shell.floorNoticeAction(notice) : null}
          {@const transfer = notice ? null : shell.workTransfer}
          {@const repository = shell.focusPath && !shell.viewing(shell.focusPath) ? shell.folderName(shell.focusPath) : shell.snapshot ? shell.folderName(shell.snapshot.path) : shell.mode === "sample" ? "AweGit" : shell.tr("chrome.welcomeTitle")}
          {@const operation = shell.showingClone && shell.cloneJob ? shell.tr("chrome.cloning", { name: shell.cloneJob.name }) : shell.busyLabel || shell.tr("chrome.working")}
          <div
            class="identity-floor"
            class:transferring={!!transfer}
            class:working={shell.workDepth > 0 || !!notice}
            class:tone-conflict={tone === "conflict"}
            class:tone-progress={tone === "progress"}
            class:tone-busy={tone === "busy"}
            class:tone-error={tone === "error"}
            data-layer={notice?.dataLayer}
          >
            <button class="icon-btn history-btn" class:on={shell.commandLogOpen} class:alert={shell.unseenErrors > 0} type="button" bind:this={shell.commandButton} title={shell.shortcutTitle(shell.tr("chrome.commandHistory"), "commandLog")} aria-label={shell.unseenErrors > 0 ? `${shell.tr("chrome.commandHistory")} (${shell.unseenErrors})` : shell.tr("chrome.commandHistory")} aria-expanded={shell.commandLogOpen} aria-haspopup="dialog" onclick={() => (shell.commandLogOpen ? (shell.commandLogOpen = false) : shell.openCommandLog())}>
              {#if shell.unseenErrors > 0}
                <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" stroke="none" d="M12 2.6 23 21.4H1L12 2.6z"/><path d="M12 8.3v6.2" stroke="var(--deleted)" stroke-width="1.6" stroke-linecap="round"/><circle cx="12" cy="17.9" r="1.05" fill="var(--deleted)" stroke="none"/></svg>
              {:else}
                <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M4 12h16M4 17h12"/></svg>
              {/if}
              {#if shell.unseenErrors > 0}<em class="error-count">{shell.unseenErrors > 99 ? "99+" : shell.unseenErrors}</em>{:else if shell.statusNotices.length > 0}<em class="notice-count">{shell.statusNotices.length > 99 ? "99+" : shell.statusNotices.length}</em>{/if}
            </button>
            <button class="identity-copy" type="button" onclick={() => shell.openCommandLog(notice?.id ?? "notices")}>
              <strong>{transfer ? `${repository} · ${operation}` : repository}</strong>
              <span>
                {#if notice}
                  <em class="identity-branch">{notice.title}</em>
                {:else if transfer}
                  {@const counts = transfer.throughput ? ` · ${transfer.current}/${transfer.total}` : ""}
                  <em class="identity-branch" data-layer={shell.showingClone ? "clone" : undefined} title={`${operation} · ${shell.workPhaseLabel}${counts}`}>{shell.workPhaseLabel}</em>
                {:else if shell.showingClone && shell.cloneJob}
                  <em class="identity-branch" data-layer="clone">{operation}{shell.workPhaseLabel ? ` · ${shell.workPhaseLabel}` : ""}</em>
                {:else if shell.workDepth > 0}
                  <em class="identity-branch">{shell.busyLabel ? `${shell.tr("chrome.working")} ${shell.busyLabel}` : shell.tr("chrome.working")}{shell.workPhaseLabel ? ` · ${shell.workPhaseLabel}` : ""}</em>
                {:else if shell.snapshot || shell.mode === "sample"}
                  <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 3v12a3 3 0 1 0 3 3"/><circle cx="6" cy="18" r="2.2"/><circle cx="18" cy="6" r="2.2"/><path d="M18 8.2A6 6 0 0 1 9 12"/></svg>
                  <em class="identity-branch" data-branch={shell.branchLabel}>{shell.branchLabel}</em>
                {:else}
                  {shell.tr("chrome.openRepo")}
                {/if}
                {#if shell.workPercent != null}<em class="identity-pct">{shell.workPercent}%</em>{/if}
              </span>
            </button>
            {#if notice && primary}
              <button class="text-button identity-cancel" type="button" disabled={primary.disabled} onclick={() => shell.runStatusNoticeAction(notice.id, primary.id)}>{primary.label}</button>
            {:else if shell.workDepth > 0}
              <button class="text-button identity-cancel" type="button" onclick={() => (shell.showingClone ? shell.cancelClone() : void shell.cancelOperation(shell.meterPath || shell.repoPath() || ""))}>{shell.tr("chrome.cancel")}</button>
            {/if}
            <button class="tool-btn stack branch-chip" type="button" aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.branchItems())}>
              <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 3v12a3 3 0 1 0 3 3"/><circle cx="6" cy="18" r="2.2"/><circle cx="18" cy="6" r="2.2"/><path d="M18 8.2A6 6 0 0 1 9 12"/></svg>
              <span>{shell.tr("dialog.branch")}<svg class="line-icon caret" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg></span>
            </button>
            {#if shell.workDepth > 0}
              <div class="identity-bar" role="progressbar" aria-label={operation} aria-valuemin="0" aria-valuemax="100" aria-valuenow={shell.workPercent ?? 0} aria-valuetext={`${shell.workPhaseLabel ? `${shell.workPhaseLabel} · ` : ""}${shell.workPercent ?? 0}%`}>
                <span style:width="{shell.workPercent ?? 0}%"></span>
              </div>
            {/if}
            {#if tone}
              <div class="identity-sweep" aria-hidden="true"></div>
            {/if}
          </div>
        {/if}
      </div>
      <div class="chrome-right">
        <button class="tool-btn stack" type="button" title={shell.tr("chrome.explorer")} disabled={!shell.snapshot} onclick={() => shell.snapshot && void shell.openLocal(shell.snapshot.path)}>
          <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/></svg>
          <span>{shell.tr("chrome.explorer")}</span>
        </button>
        <button class="tool-btn stack" type="button" title={shell.tr("chrome.terminal")} disabled={shell.mode !== "live"} onclick={() => invoke("open_terminal", { path: shell.repoPath() })}>
          <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="3" width="18" height="18" rx="3"/><path d="m7 9 3 3-3 3M12 15h5"/></svg>
          <span>{shell.tr("chrome.terminal")}</span>
        </button>
        <button class="tool-btn stack" type="button" title={shell.tr("dialog.appearance")} aria-haspopup="menu" onclick={(event) => shell.openBar(event, shell.appearanceItems())}>
          <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M9 9v11"/></svg>
          <span>{shell.tr("dialog.appearance")}</span>
        </button>
        <button class="tool-btn stack workspace-chip" type="button" title={shell.currentWorkspace ? shell.workspaceName(shell.currentWorkspace) : shell.tr("chrome.workspace")} aria-label={shell.tr("chrome.workspace")} aria-haspopup="menu" onclick={(event) => shell.openBar(event, () => shell.workspaceItems())}>
          <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="3" width="13" height="13" rx="2"/><path d="M8 20h11a2 2 0 0 0 2-2V8"/></svg>
          <span><span class="workspace-name">{shell.currentWorkspace ? shell.workspaceName(shell.currentWorkspace) : shell.tr("chrome.workspace")}</span><svg class="line-icon caret" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg></span>
        </button>
      </div>
    </div>
    <div class="chrome-tabs">
      <div class="chrome-side tabs" role="group" aria-label={shell.tr("chrome.repositories")} use:fillTabs={{ count: shell.repos.length, key: tabSignature }} use:guardTabClicks onscroll={hideLaunchStrip} onwheel={onTabWheel}>
      {#each shell.repos as repo (repo)}
        {@const job = shell.jobs[shell.jobKey(repo)] ?? shell.backgroundJobs[shell.jobKey(repo)]}
        <div class="tab" role="group" data-repo={repo} class:active={shell.jobKey(repo) === shell.jobKey(shell.meterPath)} class:working={(job?.depth ?? 0) > 0} class:dirty={shell.settings.tabIndicator && !shell.switching && shell.jobKey(shell.snapshot?.path) === shell.jobKey(repo) && shell.changeCount > 0} class:dragging={dragTab === repo} class:drop-before={dropTab?.path === repo && !dropTab.after} class:drop-after={dropTab?.path === repo && dropTab.after} style:box-shadow={shell.tabColor(repo) ? `inset 0 -2px 0 ${shell.tabColor(repo)}` : ""} onpointerenter={(event) => { if (event.pointerType !== "touch") showLaunchStrip(event.currentTarget as HTMLElement, repo); }} onpointerleave={hideLaunchStripSoon} onpointerdown={(event) => beginTabPointer(event, repo)} oncontextmenu={(event) => { hideLaunchStrip(); shell.openMenu(event, [
          { label: shell.tr("repoInfo.title"), children: [
            { label: shell.tr("statistics.overview"), run: () => { shell.repoInfoPath = repo; shell.dialog = "repoInfo"; } },
            { label: shell.tr("chrome.stats"), run: () => { shell.repoInfoPath = repo; shell.dialog = "stats"; } },
          ] },
          terminalMenu(shell, repo, shell.mode !== "live"),
          ...tabAgentMenu(repo),
          { label: shell.tr("chrome.explorer"), run: () => void shell.openLocal(repo) },
          { label: shell.tr("menu.copyProjectPath"), run: () => shell.copyText(repo) },
          shell.recentRepoPinItem(repo),
          { label: shell.tr("menu.renameTab"), run: () => { shell.draft = shell.tabText(repo); shell.draftExtra = repo; shell.dialog = "renameTab"; } },
          { label: shell.tr("menu.tabColor"), run: () => { shell.draft = shell.tabColor(repo); shell.draftExtra = repo; shell.dialog = "colorTab"; } },
          { label: shell.tr("chrome.close"), run: () => shell.closeTab(repo) },
        ]); }}>
          <button class="file-select" type="button" title={job && job.depth > 0 ? (job.percent != null ? `${job.label} ${job.percent}%` : job.label) : shell.tabDisplay(repo)} onclick={() => shell.openRepo(repo)}>
            {#if linkedWorktrees.has(repo)}
              <span class="tab-worktree" role="img" aria-label={worktreeBadge} title={worktreeBadge}>
                <span class="tab-worktree-full" aria-hidden="true">{worktreeBadge}</span>
                <span class="tab-worktree-short" aria-hidden="true">WT</span>
              </span>
            {/if}
            {#if job && job.depth > 0}<i class="tab-job" aria-hidden="true"></i>{/if}
            {#if shell.isRecentRepoPinned(repo)}
              <svg class="line-icon tab-pin" viewBox="0 0 24 24" role="img" aria-label={shell.tr("chrome.pinnedInRecent")}>
                <title>{shell.tr("chrome.pinnedInRecent")}</title>
                <path d="M9 3.5h6v6.2l2.2 2.1v2.2h-4.1L12 20.5l-1.1-6.5H6.8v-2.2L9 9.7z" fill="currentColor" />
              </svg>
            {/if}
            <span class="tab-name">{shell.tabDisplay(repo)}</span>
          </button>
          <button class="text-button row-action tab-close" type="button" onclick={() => shell.closeTab(repo)} aria-label={`${shell.tr("chrome.close")} ${shell.tabDisplay(repo)}`} title={`${shell.tr("chrome.close")} ${shell.tabDisplay(repo)}`}>
            <svg class="line-icon" viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 3.5 9 9M12.5 3.5l-9 9"/></svg>
          </button>
        </div>
      {:else}
        <button class="tab active" type="button">{shell.tabLabel}</button>
      {/each}
      </div>
      <button class="tab-add" type="button" bind:this={shell.repoPickerButton} title={shell.shortcutTitle(shell.tr("chrome.manager"), "repositoryManager")} aria-label={shell.tr("chrome.manager")} aria-expanded={shell.repoPickerOpen} aria-haspopup="dialog" onclick={() => void shell.toggleRepoPicker()}>
        <svg class="line-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>
      </button>
    </div>
  </header>
  {#if launchStrip && (launchStripDesktop || launchStripCli)}
    {@const stripPath = launchStrip.path}
    <div class="tab-launch-strip" role="toolbar" tabindex="-1" style:top={`${launchStrip.top}px`} style:left={`${launchStrip.left}px`} onpointerenter={() => { clearTimeout(launchStripHideTimer); }} onpointerleave={hideLaunchStripSoon}>
      {#if launchStripDesktop}
        <button type="button" title={`${shell.tr("menu.agentGui")} · ${launchName("desktop", launchStripDesktop.profile)}`} aria-label={`${shell.tr("menu.agentGui")} · ${launchName("desktop", launchStripDesktop.profile)}`} onclick={() => { void openAgentDesktop(shell, stripPath, launchStripDesktop!.profile, launchStripDesktop!.found); hideLaunchStrip(); }}>
          <AgentIcon id={launchStripDesktop.profile.id} kind="desktop" size={16} />
        </button>
      {/if}
      {#if launchStripCli}
        <button type="button" title={`${shell.tr("chrome.terminal")} · ${launchName("cli", launchStripCli.profile)}`} aria-label={`${shell.tr("chrome.terminal")} · ${launchName("cli", launchStripCli.profile)}`} onclick={() => { void openTerminal(shell, stripPath, launchStripCli!.profile); hideLaunchStrip(); }}>
          <AgentIcon id={launchStripCli.profile.id} kind="cli" size={16} />
        </button>
      {/if}
    </div>
  {/if}
