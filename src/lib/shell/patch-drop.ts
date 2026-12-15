import { getCurrentWindow } from "@tauri-apps/api/window";
import { TauriEvent } from "@tauri-apps/api/event";
import type { ShellState } from "./state.svelte";

const patchName = /\.(patch|diff|mbox|eml)$/i;

export function watchPatchDrops(shell: ShellState) {
  let stopped = false;
  const ready = () => !stopped && !shell.standalone && !!shell.snapshot && !shell.patchImportBlocked
    && (!shell.dialog || shell.dialog === "patch") && !shell.dialogLoading && !shell.confirmAsk
    && !shell.textMerge && !shell.launchOpen && !shell.repoPickerOpen && !shell.commandLogOpen && !shell.forgeOpen;

  function accept(names: string[]) {
    if (!ready() || !names.some((name) => patchName.test(name))) return false;
    if (names.length !== 1) {
      shell.actionError = shell.tr("dialog.patchDropSingle");
      return false;
    }
    shell.dismissMenu(false);
    shell.actionError = null;
    return true;
  }

  if (shell.inApp()) {
    // Pass the native path through the same confirmation as the file picker.
    let unlisten = () => {};
    void getCurrentWindow().listen<{ paths: string[] }>(TauriEvent.DRAG_DROP, ({ payload }) => {
      if (!accept(payload.paths)) return;
      if (shell.dialog !== "patch") shell.openPatchImport();
      shell.patchFile = payload.paths[0];
    }).then((stop) => {
      if (stopped) stop();
      else unlisten = stop;
    }).catch((error) => {
      if (!stopped) shell.actionError = shell.message(error);
    });
    return () => {
      stopped = true;
      unlisten();
    };
  }

  // Browser drops expose File objects without a filesystem path.
  function dragOver(event: DragEvent) {
    if (event.dataTransfer?.types.includes("Files")) event.preventDefault();
  }
  async function drop(event: DragEvent) {
    const files = Array.from(event.dataTransfer?.files ?? []);
    if (!files.length) return;
    event.preventDefault();
    if (!accept(files.map((file) => file.name))) return;
    const repo = shell.openGen, dialog = ++shell.dialogLoadGen, draft = shell.draft;
    const current = () => ready() && repo === shell.openGen && dialog === shell.dialogLoadGen && draft === shell.draft;
    try {
      const text = await files[0].text();
      if (!current()) return;
      if (shell.dialog !== "patch") shell.openPatchImport(text);
      else {
        shell.patchFile = "";
        shell.draft = text;
      }
    } catch (error) {
      if (current()) shell.actionError = shell.message(error);
    }
  }
  window.addEventListener("dragover", dragOver);
  window.addEventListener("drop", drop);
  return () => {
    stopped = true;
    window.removeEventListener("dragover", dragOver);
    window.removeEventListener("drop", drop);
  };
}
