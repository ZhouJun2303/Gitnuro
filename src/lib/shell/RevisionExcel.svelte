<script lang="ts">
  import { getShell } from "./context";
  import ExcelDiff from "./ExcelDiff.svelte";
  import { revisionExcelSides, type ExcelSource } from "../excel";
  import type { FileDiff } from "../status";
  import type { PatchSide, PatchSides } from "./types";

  let { file, diff, sides = null }: { file: string; diff: FileDiff; sides?: PatchSides | null } = $props();

  const shell = getShell();
  const commit = $derived(shell.selectedCommitRow);
  const pair = $derived(shell.comparePair);
  const change = $derived(shell.commitFiles.find((item) => item.path === file));
  const source = (side: PatchSide | null): ExcelSource | null => !side
    ? null
    : side.kind === "worktree" ? { kind: "worktree" } : { kind: "rev", rev: side.rev };
  const sources = $derived.by((): { before: ExcelSource | null; after: ExcelSource | null } => {
    if (sides) return { before: source(sides.before), after: source(sides.after) };
    if (pair) {
      return { before: { kind: "rev", rev: pair[0] }, after: { kind: "rev", rev: pair[1] } };
    }
    if (!shell.selectedCommit) return { before: null, after: null };
    return revisionExcelSides(shell.selectedCommit, commit?.parents[0] ?? null);
  });
  const oldFile = $derived(sides
    ? (sides.before && sides.before.file !== file ? sides.before.file : null)
    : (pair ? null : (change?.previousPath || null)));
</script>

<ExcelDiff {file} before={sources.before} after={sources.after} {oldFile} oldBytes={diff.oldBytes} newBytes={diff.newBytes} />
