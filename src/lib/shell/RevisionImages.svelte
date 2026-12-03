<script lang="ts">
  import { invoke } from "../perf";
  import type { FileDiff, FilePreview } from "../status";
  import { getShell } from "./context";
  import BinaryDiff from "./BinaryDiff.svelte";
  import ImageComparison from "./ImageComparison.svelte";
  import type { PatchSides } from "./types";

  const shell = getShell();
  let { file, diff, compact = false, sides = null }: { file: string; diff: FileDiff; compact?: boolean; sides?: PatchSides | null } = $props();
  let before = $state<FilePreview | null>(null);
  let after = $state<FilePreview | null>(null);
  let loading = $state(true);
  let failed = $state(false);

  $effect(() => {
    const path = shell.repoPath();
    const id = shell.selectedCommit;
    const pair = shell.comparePair;
    const change = shell.commitFiles.find((item) => item.path === file);
    const oldFile = change?.previousPath || file;
    let cancelled = false;
    before = after = null;
    failed = false;
    loading = true;
    // The backend caps each preview at 8 MB. Keep only the visible revision pair.
    const read = async (rev: string, name: string | null, bytes: number | null | undefined) => {
      if (!name || bytes == null || bytes > 8_000_000) return null;
      const result = await invoke<FilePreview | null>("revision_preview", { path, rev, file: name }).catch(() => null);
      return result?.mime.startsWith("image/") ? result : null;
    };
    const readSide = async (side: PatchSides["before"], bytes: number | null | undefined) => {
      if (!side || bytes == null || bytes > 8_000_000) return null;
      const result = side.kind === "worktree"
        ? await invoke<FilePreview | null>("file_preview", { path, file: side.file, staged: false }).catch(() => null)
        : await invoke<FilePreview | null>("revision_preview", { path, rev: side.rev, file: side.file }).catch(() => null);
      return result?.mime.startsWith("image/") ? result : null;
    };
    const finish = ([old, next]: [FilePreview | null, FilePreview | null]) => {
      if (cancelled) return;
      before = old;
      after = next;
      loading = false;
    };
    if (sides) {
      if (file && diff) void Promise.all([
        readSide(sides.before, diff.oldBytes),
        readSide(sides.after, diff.newBytes),
      ]).then(finish);
      else loading = false;
    } else if (id && file && diff) {
      void Promise.all([
        read(pair?.[0] ?? `${id}^`, oldFile, diff.oldBytes),
        read(pair?.[1] ?? id, file, diff.newBytes),
      ]).then(finish);
    } else loading = false;
    return () => { cancelled = true; };
  });
</script>

{#if loading}
  <p class="diff-empty" role="status">{shell.tr("chrome.reading")}</p>
{:else if (before || after) && !failed}
  <div class="revision-images">
    <ImageComparison before={before?.dataUrl ?? null} after={after?.dataUrl ?? null} oldBytes={diff.oldBytes} newBytes={diff.newBytes} onerror={() => (failed = true)} />
  </div>
{:else}
  <BinaryDiff path={file} oldBytes={diff.oldBytes} newBytes={diff.newBytes} {compact} />
{/if}

<style>
  .revision-images { display: flex; min-width: 0; min-height: 0; max-height: 100%; }
</style>
