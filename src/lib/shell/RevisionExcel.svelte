<script lang="ts">
  import { getShell } from "./context";
  import ExcelDiff from "./ExcelDiff.svelte";
  import { revisionExcelSides, type ExcelSource } from "../excel";
  import type { FileDiff } from "../status";

  let { file, diff }: { file: string; diff: FileDiff } = $props();

  const shell = getShell();
  const commit = $derived(shell.selectedCommitRow);
  const pair = $derived(shell.comparePair);
  const change = $derived(shell.commitFiles.find((item) => item.path === file));
  const oldFile = $derived(pair ? null : (change?.previousPath || null));
  const sides = $derived.by((): { before: ExcelSource | null; after: ExcelSource | null } => {
    if (pair) {
      return { before: { kind: "rev", rev: pair[0] }, after: { kind: "rev", rev: pair[1] } };
    }
    if (!shell.selectedCommit) return { before: null, after: null };
    return revisionExcelSides(shell.selectedCommit, commit?.parents[0] ?? null);
  });
</script>

<ExcelDiff {file} before={sides.before} after={sides.after} {oldFile} oldBytes={diff.oldBytes} newBytes={diff.newBytes} />
