import type { ConflictSides } from "../status";
import type { AlignedLine, MergeDocumentPiece, MergeSide } from "./mergeLayout";
import type { MergePiece } from "./types";

export function physicalLines(text: string) {
  if (!text) return [];
  const lines = text.split("\n");
  if (text.endsWith("\n")) lines.pop();
  return lines;
}

function sameLine(left: string, right: string | undefined) {
  return right !== undefined && (left === right || left.replace(/\r$/, "") === right.replace(/\r$/, ""));
}

function sameBody(text: string, lines: string[], count?: number) {
  return lines.length === count && (!count || text.split("\n").every((line, index) => sameLine(line, lines[index])));
}

/** Git's combined patch shows both index stages and the auto-merged worktree in one pass. */
export function alignMergeInput(sides: ConflictSides, pieces: MergePiece[]): MergeDocumentPiece[] {
  const patch = sides.combined;
  const conflicts = pieces.filter((piece) => piece.kind === "hunk");
  if (!patch || !conflicts.length || conflicts.some((piece) => !piece.markers)) return pieces;
  const header = /^@@@ -(\d+)(?:,(\d+))? -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@@[^\n]*(?:\n|$)/m.exec(patch);
  if (!header) return pieces;

  const source = { ours: physicalLines(sides.ours), theirs: physicalLines(sides.theirs), result: physicalLines(sides.working) };
  const position = { ours: 0, theirs: 0, result: 0 };
  const order = ["ours", "theirs", "result"] as const;
  if (order.some((column, index) => Number(header[1 + index * 2]) > 1
    || Number(header[2 + index * 2] ?? 1) !== source[column].length)) return pieces;

  const aligned: MergeDocumentPiece[] = [];
  let context: string[] = [];
  let change: Record<MergeSide, AlignedLine[]> | undefined;
  let conflict = 0;
  let inConflict: { ours: string[]; theirs: string[] } | undefined;

  function flush() {
    if (context.length) aligned.push({ kind: "context", lines: context });
    if (change) aligned.push({ kind: "change", columns: change });
    context = [];
    change = undefined;
  }

  let at = header.index + header[0].length;
  while (at < patch.length) {
    const newline = patch.indexOf("\n", at);
    const end = newline < 0 ? patch.length : newline;
    const prefix = patch.slice(at, at + 2);
    const text = patch.slice(at + 2, end);
    at = end + 1;
    if (prefix.startsWith("\\")) continue;
    if (!/^(?:[ +]{2}|[- ]{2})$/.test(prefix)) return pieces;
    const removed = prefix.includes("-");
    const hasOurs = prefix[0] === (removed ? "-" : " ");
    const hasTheirs = prefix[1] === (removed ? "-" : " ");
    const ours = hasOurs ? source.ours[position.ours++] : undefined;
    const theirs = hasTheirs ? source.theirs[position.theirs++] : undefined;
    const resultIndex = position.result;
    const result = removed ? undefined : source.result[position.result++];
    if ((hasOurs && !sameLine(text, ours)) || (hasTheirs && !sameLine(text, theirs))
      || (!removed && !sameLine(text, result))) return pieces;

    const hunk = conflicts[conflict];
    if (!removed && hunk?.markers?.[0] === resultIndex) {
      flush();
      inConflict = { ours: [], theirs: [] };
    }
    if (inConflict && hunk) {
      if (ours !== undefined) inConflict.ours.push(ours);
      if (theirs !== undefined) inConflict.theirs.push(theirs);
      if (!removed && hunk.markers?.[1] === resultIndex) {
        // Keep the marker text for picks so writing preserves the worktree's newline style.
        if (!sameBody(hunk.ours, inConflict.ours, hunk.oursLines)
          || !sameBody(hunk.theirs, inConflict.theirs, hunk.theirsLines)) {
          return pieces;
        }
        aligned.push(hunk);
        conflict++;
        inConflict = undefined;
      }
    } else if (prefix === "  " && result !== undefined) {
      if (change) flush();
      context.push(result);
    } else {
      if (context.length) flush();
      change ??= { ours: [], theirs: [], result: [] };
      const kind = hasOurs ? "add-ours" : hasTheirs ? "add-theirs" : "context";
      if (ours !== undefined) change.ours.push({ text: ours, kind: removed ? "removed" : kind });
      if (theirs !== undefined) change.theirs.push({ text: theirs, kind: removed ? "removed" : kind });
      if (result !== undefined) change.result.push({ text: result, kind });
    }
  }
  if (inConflict || conflict !== conflicts.length || order.some((column) => position[column] !== source[column].length)) return pieces;
  flush();
  return aligned;
}
