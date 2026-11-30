<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import { recentWorkspaceId } from "../status";
  import { getShell } from "./context";

  const shell = getShell();
  const workspaces = $derived(shell.settings.workspaces);
  let list: HTMLUListElement;
  let pointer: { id: string; handle: HTMLElement; pointerId: number; x: number; y: number } | null = null;
  let dragging = $state("");
  let drop = $state<{ id: string; after: boolean } | null>(null);
  let frame = 0;

  async function moveWithArrow(button: HTMLButtonElement, id: string, target: string, after: boolean) {
    const row = button.closest(".workspace-row");
    const focused = document.activeElement === button;
    shell.moveWorkspace(id, target, after);
    await tick();
    row?.scrollIntoView({ block: "nearest" });
    if (!focused) return;
    const next = button.disabled ? row?.querySelector<HTMLButtonElement>(".workspace-order button:enabled") : button;
    next?.focus({ preventScroll: true });
  }

  function startDrag(event: PointerEvent, id: string) {
    if (!event.isPrimary || event.button !== 0 || pointer) return;
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    pointer = { id, handle, pointerId: event.pointerId, x: event.clientX, y: event.clientY };
    dragging = id;
  }

  function moveDrag(event: PointerEvent) {
    if (pointer?.pointerId !== event.pointerId) return;
    pointer.x = event.clientX;
    pointer.y = event.clientY;
    if (!frame) frame = requestAnimationFrame(updateDrag);
  }

  function dropAt(x: number, y: number) {
    const row = document.elementFromPoint(x, y)?.closest<HTMLElement>(".workspace-row");
    const id = row?.dataset.workspaceId;
    if (!row || !id || id === recentWorkspaceId || id === dragging || !list.contains(row)) return null;
    const bounds = row.getBoundingClientRect();
    return { id, after: y >= bounds.top + bounds.height / 2 };
  }

  function updateDrag() {
    frame = 0;
    if (!pointer) return;
    const { x, y } = pointer;
    const bounds = list.getBoundingClientRect();
    if (x >= bounds.left && x < bounds.right && y >= bounds.top && y < bounds.bottom) {
      const step = y < bounds.top + 24 ? -10 : y >= bounds.bottom - 24 ? 10 : 0;
      const previous = list.scrollTop;
      if (step) list.scrollTop += step;
      if (list.scrollTop !== previous) frame = requestAnimationFrame(updateDrag);
    }
    const target = dropAt(x, y);
    if (drop?.id !== target?.id || drop?.after !== target?.after) drop = target;
  }

  function finishDrag(event: PointerEvent) {
    if (pointer?.pointerId !== event.pointerId) return;
    const source = pointer.id;
    const target = dropAt(event.clientX, event.clientY);
    cancelDrag();
    if (target) shell.moveWorkspace(source, target.id, target.after);
  }

  function cancelDrag() {
    if (!pointer) return;
    const { handle, pointerId } = pointer;
    pointer = null;
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
    dragging = "";
    drop = null;
    if (handle.hasPointerCapture(pointerId)) handle.releasePointerCapture(pointerId);
  }

  onDestroy(cancelDrag);
</script>

<svelte:window onblur={cancelDrag} />

<ul class="workspace-list" aria-label={shell.tr("chrome.workspace")} bind:this={list}>
  {#each workspaces as item, index (item.id)}
    {@const recent = item.id === recentWorkspaceId}
    {@const previous = workspaces[index - 1]}
    {@const next = workspaces[index + 1]}
    <li class="workspace-row" data-workspace-id={item.id} class:current={item.id === shell.settings.currentWorkspace}
      class:dragging={dragging === item.id} class:drop-before={drop?.id === item.id && !drop.after} class:drop-after={drop?.id === item.id && drop.after}>
      <span class="workspace-mark" aria-hidden="true"></span>
      {#if recent}
        <span class="workspace-name-fixed" title={shell.workspaceName(item)}>{shell.workspaceName(item)}</span>
      {:else}
        {@const dragLabel = shell.tr("chrome.workspaceDrag", { name: item.name })}
        <span class="workspace-drag" aria-hidden="true" title={dragLabel} onpointerdown={(event) => startDrag(event, item.id)}
          onpointermove={moveDrag} onpointerup={finishDrag} onlostpointercapture={(event) => { if (event.pointerId === pointer?.pointerId) cancelDrag(); }}></span>
        <input value={item.name} aria-label={shell.tr("chrome.workspaceName")} onchange={(event) => shell.renameWorkspace(item.id, event.currentTarget.value)} />
      {/if}
      <span class="workspace-count" title={shell.tr("chrome.manager")}>{item.repositories.length}</span>
      {#if !recent}
        {@const up = shell.tr("chrome.workspaceMoveUp", { name: item.name })}
        {@const down = shell.tr("chrome.workspaceMoveDown", { name: item.name })}
        <div class="workspace-order">
          <button class="text-button" type="button" title={up} aria-label={up} disabled={!previous || previous.id === recentWorkspaceId}
            onclick={(event) => previous && void moveWithArrow(event.currentTarget, item.id, previous.id, false)}>↑</button>
          <button class="text-button" type="button" title={down} aria-label={down} disabled={!next}
            onclick={(event) => next && void moveWithArrow(event.currentTarget, item.id, next.id, true)}>↓</button>
        </div>
        <button class="text-button workspace-delete" type="button" onclick={() => shell.ask(shell.tr("dialog.deleteWorkspace"), shell.tr("dialog.deleteWorkspaceBody"), () => void shell.deleteWorkspace(item.id), [], { subject: item.name, danger: true })}>{shell.tr("menu.delete")}</button>
      {/if}
    </li>
  {/each}
</ul>
