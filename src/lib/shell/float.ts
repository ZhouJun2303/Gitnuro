import type { ShellState } from "./state.svelte";

const MIN_WIDTH = 360;
const MIN_HEIGHT = 200;
/** The tab bar stays reachable when a pane is dragged past an edge. */
const KEEP_VISIBLE = 96;

export function dragFloatPane(shell: ShellState, event: PointerEvent, mode: "move" | "resize") {
  if (event.button !== 0) return;
  event.preventDefault();
  event.stopPropagation();
  const handle = event.currentTarget;
  if (!(handle instanceof HTMLElement)) return;
  handle.setPointerCapture(event.pointerId);
  const start = {
    x: shell.floatBox.x,
    y: shell.floatBox.y,
    w: shell.floatBox.w,
    h: shell.floatBox.h,
    px: event.clientX,
    py: event.clientY,
  };
  const move = (moveEvent: PointerEvent) => {
    const dx = moveEvent.clientX - start.px;
    const dy = moveEvent.clientY - start.py;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (mode === "move") {
      shell.floatBox = {
        ...shell.floatBox,
        x: Math.round(Math.min(Math.max(start.x + dx, KEEP_VISIBLE - start.w), vw - KEEP_VISIBLE)),
        y: Math.round(Math.min(Math.max(start.y + dy, 8), vh - 48)),
      };
    } else {
      shell.floatBox = {
        ...shell.floatBox,
        w: Math.round(Math.min(Math.max(start.w + dx, MIN_WIDTH), Math.max(MIN_WIDTH, vw - start.x - 8))),
        h: Math.round(Math.min(Math.max(start.h + dy, MIN_HEIGHT), Math.max(MIN_HEIGHT, vh - start.y - 8))),
      };
    }
  };
  const finish = () => {
    handle.removeEventListener("pointermove", move);
    handle.removeEventListener("pointerup", finish);
    handle.removeEventListener("pointercancel", finish);
    if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId);
  };
  handle.addEventListener("pointermove", move);
  handle.addEventListener("pointerup", finish);
  handle.addEventListener("pointercancel", finish);
}

export function resizeFloatPaneWithKeys(shell: ShellState, event: KeyboardEvent) {
  const step = event.shiftKey ? 48 : 16;
  let w = shell.floatBox.w;
  let h = shell.floatBox.h;
  if (event.key === "ArrowLeft") w -= step;
  else if (event.key === "ArrowRight") w += step;
  else if (event.key === "ArrowUp") h -= step;
  else if (event.key === "ArrowDown") h += step;
  else return;
  event.preventDefault();
  shell.floatBox = {
    ...shell.floatBox,
    w: Math.round(Math.min(Math.max(w, MIN_WIDTH), Math.max(MIN_WIDTH, window.innerWidth - shell.floatBox.x - 8))),
    h: Math.round(Math.min(Math.max(h, MIN_HEIGHT), Math.max(MIN_HEIGHT, window.innerHeight - shell.floatBox.y - 8))),
  };
}
