<script lang="ts">
  import type { ExcelSource } from "../excel";
  import type { FileDiff } from "../status";
  import BinaryDiff from "./BinaryDiff.svelte";
  import { getShell } from "./context";
  import type { PatchSide, PatchSides } from "./types";

  let { file, diff, sides = null, compact = false }: { file: string; diff: FileDiff; sides?: PatchSides | null; compact?: boolean } = $props();
  const shell = getShell();
  const pair = $derived(shell.comparePair);
  const id = $derived(shell.selectedCommit);
  const previousPath = $derived(shell.commitFiles.find((item) => item.path === file)?.previousPath ?? null);

  function source(side: PatchSide | null): ExcelSource | null {
    if (!side) return null;
    return side.kind === "worktree" ? { kind: "worktree" } : { kind: "rev", rev: side.rev };
  }

  const before = $derived<ExcelSource | null>(sides ? source(sides.before) : id ? { kind: "rev", rev: pair?.[0] ?? `${id}^` } : null);
  const after = $derived<ExcelSource | null>(sides ? source(sides.after) : id ? { kind: "rev", rev: pair?.[1] ?? id } : null);
  const oldFile = $derived(sides ? (sides.before?.file ?? null) : previousPath);
</script>

<BinaryDiff path={file} oldBytes={diff.oldBytes} newBytes={diff.newBytes} {before} {after} {oldFile} {diff} {compact} />
