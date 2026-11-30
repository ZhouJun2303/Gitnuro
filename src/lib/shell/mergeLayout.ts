import type { MergePiece } from "./types";

export type MergeSourceSide = "theirs" | "ours";
export type MergeSide = MergeSourceSide | "result";

export const mergeConflictMark = "--- Merge Conflict ---";

export type AlignedLine = { text: string; kind: "add-theirs" | "add-ours" | "removed" | "context" };
export type MergeDocumentPiece = MergePiece
  | { kind: "context"; lines: string[] }
  | { kind: "change"; columns: Record<MergeSide, AlignedLine[]> };

type SelectionRange = { side: MergeSourceSide; start: number; end: number };

export type MergeChunkDraft = {
  at: number;
  selection: SelectionRange[];
  edited?: string[];
};

type Chunk = {
  context: string[];
  change?: Record<MergeSide, AlignedLine[]>;
  sources?: Record<MergeSourceSide, string[]>;
  selection: SelectionRange[];
  selected?: Record<MergeSourceSide, Uint8Array>;
  counts: Record<MergeSourceSide, number>;
  ends: number[];
  edited?: string[];
  numbers: Record<MergeSourceSide, number>;
};

export type MergeRow = {
  index: number;
  text: string;
  number?: number;
  kind: AlignedLine["kind"] | "theirs" | "ours" | "padding" | "pending";
  empty?: boolean;
  selected?: boolean;
};

export type MergeBlock = {
  chunk: number;
  start: number;
  rows: MergeRow[];
  conflict: boolean;
  resolved: boolean;
  allSelected: boolean;
};

/** Prefix sums support changes in result height without moving downstream chunks. */
class LineIndex {
  private readonly tree: Int32Array;

  constructor(counts: number[]) {
    this.tree = new Int32Array(counts.length + 1);
    for (let at = 1; at < this.tree.length; at++) {
      this.tree[at] += counts[at - 1];
      const parent = at + (at & -at);
      if (parent < this.tree.length) this.tree[parent] += this.tree[at];
    }
  }

  before(index: number) {
    let total = 0;
    for (let at = index; at > 0; at -= at & -at) total += this.tree[at];
    return total;
  }

  add(index: number, delta: number) {
    for (let at = index + 1; delta && at < this.tree.length; at += at & -at) this.tree[at] += delta;
  }

  at(line: number) {
    let index = 0;
    for (let step = 2 ** Math.floor(Math.log2(this.tree.length)); step; step >>= 1) {
      const next = index + step;
      if (next >= this.tree.length || this.tree[next] > line) continue;
      line -= this.tree[next];
      index = next;
    }
    return Math.max(0, Math.min(index, this.tree.length - 2));
  }
}

function sourceLines(text: string, count?: number) {
  return text || count === 1 ? text.split("\n") : [];
}

function resolved(chunk: Chunk) {
  return chunk.selection.length > 0 || chunk.edited !== undefined;
}

function resultLength(chunk: Chunk) {
  return chunk.edited?.length ?? (chunk.sources ? chunk.ends.at(-1) ?? 0 : chunk.context.length);
}

function sourceLength(chunk: Chunk, side: MergeSourceSide) {
  if (chunk.sources) return Math.max(1, chunk.sources[side].length);
  return chunk.change?.[side].length ?? chunk.context.length;
}

function height(chunk: Chunk) {
  return Math.max(resultLength(chunk), sourceLength(chunk, "theirs"), sourceLength(chunk, "ours"));
}

function sourceRange(chunk: Chunk, side: MergeSourceSide) {
  return { side, start: 0, end: sourceLength(chunk, side) };
}

/** Three editors share row coordinates. Selections store runs of source lines in pick order. */
export class MergeDocument {
  readonly conflicts: number[] = [];
  private readonly chunks: Chunk[] = [];
  private readonly layout: LineIndex;
  private readonly resultLines: LineIndex;
  private readonly finalNewline: boolean;
  private readonly newline: string;
  private readonly full = { theirs: 0, ours: 0 };
  private resolvedCount = 0;
  columns = 0;

  constructor(readonly pieces: MergeDocumentPiece[], working: string, drafts: MergeChunkDraft[] = []) {
    this.finalNewline = working.endsWith("\n");
    const firstNewline = working.indexOf("\n");
    this.newline = firstNewline > 0 && working[firstNewline - 1] === "\r" ? "\r\n" : "\n";
    const numbers = { theirs: 1, ours: 1 };
    const saved = new Map(drafts.filter((draft) => draft && Number.isInteger(draft.at)).map((draft) => [draft.at, draft]));

    for (const [at, piece] of pieces.entries()) {
      const context = piece.kind === "text" ? piece.text.split("\n")
        : piece.kind === "context" ? piece.lines
          : piece.kind === "change" ? piece.columns.result.map((row) => row.text)
            : [];
      if (piece.kind === "text" && at === pieces.length - 1 && context.at(-1) === "" && (this.finalNewline || !working)) context.pop();
      const sources = piece.kind === "hunk" ? {
        theirs: sourceLines(piece.theirs, piece.theirsLines),
        ours: sourceLines(piece.ours, piece.oursLines),
      } : undefined;
      const change = piece.kind === "change" ? piece.columns : undefined;
      const chunk: Chunk = {
        context, sources, change, numbers: { ...numbers }, selection: [],
        counts: { theirs: 0, ours: 0 }, ends: [],
      };
      const draft = saved.get(at);
      if (Array.isArray(draft?.edited) && draft.edited.every((line) => typeof line === "string")) {
        chunk.edited = draft.edited.slice();
        this.measureLines(chunk.edited);
      }
      this.chunks.push(chunk);
      this.measureLines(context);
      if (change) {
        for (const row of change.theirs) this.measure(row.text);
        for (const row of change.ours) this.measure(row.text);
      }
      if (sources && piece.kind === "hunk") {
        this.conflicts.push(at);
        this.measureLines(sources.theirs);
        this.measureLines(sources.ours);
        chunk.selected = {
          theirs: new Uint8Array(sourceLength(chunk, "theirs")),
          ours: new Uint8Array(sourceLength(chunk, "ours")),
        };
        if (Array.isArray(draft?.selection)) {
          this.setRanges(chunk, draft.selection);
        } else {
          const selection: SelectionRange[] = [];
          if (piece.pick === "theirs" || piece.pick === "both") selection.push(sourceRange(chunk, "theirs"));
          if (piece.pick === "ours" || piece.pick === "both") selection.push(sourceRange(chunk, "ours"));
          this.setRanges(chunk, selection);
        }
        this.count(chunk, 1);
      }
      numbers.theirs += sources?.theirs.length ?? sourceLength(chunk, "theirs");
      numbers.ours += sources?.ours.length ?? sourceLength(chunk, "ours");
    }
    this.layout = new LineIndex(this.chunks.map(height));
    this.resultLines = new LineIndex(this.chunks.map(resultLength));
  }

  get lineCount() { return this.layout.before(this.chunks.length); }
  get total() { return this.conflicts.length; }
  get resolved() { return this.resolvedCount; }

  allSelected(side: MergeSourceSide) {
    return this.total > 0 && this.full[side] === this.total;
  }

  isResolved(index: number) { return resolved(this.chunks[index]); }
  hasEdit(index: number) { return this.chunks[index]?.edited !== undefined; }
  start(index: number) { return this.layout.before(index); }
  end(index: number) { return this.layout.before(index + 1); }
  at(line: number) { return this.layout.at(line); }

  nearestConflict(line: number) {
    let low = 0, high = this.conflicts.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (this.start(this.conflicts[mid]) <= line) low = mid + 1;
      else high = mid;
    }
    const before = this.conflicts[low - 1], after = this.conflicts[low];
    if (before === undefined) return after;
    if (after === undefined || line - this.end(before) <= this.start(after) - line) return before;
    return after;
  }

  toggle(index: number, side: MergeSourceSide, line?: number) {
    const chunk = this.chunks[index];
    const selection = chunk?.selected?.[side];
    if (!selection) return;
    if (line === undefined) {
      const on = !this.chunkSelected(chunk, side);
      const other = chunk.selection.filter((range) => range.side !== side);
      this.setSelection(index, on ? [...other, sourceRange(chunk, side)] : other);
    } else if (selection[line]) {
      const rest: SelectionRange[] = [];
      for (const range of chunk.selection) {
        if (range.side !== side || line < range.start || line >= range.end) {
          rest.push(range);
          continue;
        }
        if (range.start < line) rest.push({ side, start: range.start, end: line });
        if (line + 1 < range.end) rest.push({ side, start: line + 1, end: range.end });
      }
      this.setSelection(index, rest);
    } else if (line >= 0 && line < selection.length) {
      this.setSelection(index, [...chunk.selection, { side, start: line, end: line + 1 }]);
    }
  }

  selectionOverwritesEdit(side: MergeSourceSide, on: boolean) {
    return this.conflicts.some((index) => this.hasEdit(index) && (on || this.chunks[index].counts[side] > 0));
  }

  selectAll(side: MergeSourceSide, on: boolean) {
    for (const index of this.conflicts) {
      const chunk = this.chunks[index];
      if (on) {
        if (!this.exclusivelySelected(chunk, side)) this.setSelection(index, [sourceRange(chunk, side)]);
      } else if (chunk.counts[side]) {
        this.setSelection(index, chunk.selection.filter((range) => range.side !== side));
      }
    }
  }

  editLine(index: number, line: number, text: string) {
    const chunk = this.chunks[index];
    if (!chunk || line < 0 || line > resultLength(chunk)) return;
    const previous = this.resultLine(chunk, line);
    const crlf = previous?.endsWith("\r") || this.newline === "\r\n";
    const replacement = text.split("\n").map((value) => crlf ? value + "\r" : value);
    this.measureLines(replacement);
    this.update(index, () => {
      const lines = chunk.edited ?? (chunk.sources ? this.pickedLines(chunk) : chunk.context.slice());
      if (replacement.length === 1) lines[line] = replacement[0];
      else chunk.edited = lines.slice(0, line).concat(replacement, lines.slice(line + 1));
      chunk.edited ??= lines;
    });
  }

  text() {
    const lines: string[] = [];
    for (const chunk of this.chunks) {
      if (chunk.sources && !resolved(chunk)) {
        lines.push(this.newline === "\r\n" ? mergeConflictMark + "\r" : mergeConflictMark);
        continue;
      }
      const resolvedLines = chunk.edited ?? (chunk.sources ? this.pickedLines(chunk) : chunk.context);
      for (const line of resolvedLines) lines.push(line);
    }
    if (this.finalNewline && lines.length > 0) lines.push("");
    if (!this.finalNewline && lines.length) lines[lines.length - 1] = lines[lines.length - 1].replace(/\r$/, "");
    return lines.join("\n");
  }

  drafts(): MergeChunkDraft[] {
    const drafts: MergeChunkDraft[] = [];
    this.chunks.forEach((chunk, at) => {
      if (chunk.selection.length || chunk.edited !== undefined) drafts.push({ at, selection: chunk.selection, edited: chunk.edited });
    });
    return drafts;
  }

  visible(side: MergeSide, start: number, end: number): MergeBlock[] {
    const blocks: MergeBlock[] = [];
    let index = this.at(start);
    let rowStart = this.start(index);
    let resultBefore = this.resultLines.before(index);
    for (; index < this.chunks.length && rowStart < end; index++) {
      const chunk = this.chunks[index];
      const length = height(chunk);
      const first = Math.max(0, start - rowStart);
      const last = Math.min(length, end - rowStart);
      const rows: MergeRow[] = [];
      for (let line = first; line < last; line++) rows.push(this.row(chunk, side, line, resultBefore));
      if (rows.length) blocks.push({
        chunk: index, start: rowStart + first, rows, conflict: !!chunk.sources,
        resolved: resolved(chunk), allSelected: side !== "result" && this.chunkSelected(chunk, side),
      });
      rowStart += length;
      resultBefore += resultLength(chunk);
    }
    return blocks;
  }

  private measureLines(lines: string[]) {
    for (const line of lines) this.measure(line);
  }

  private measure(text: string) {
    let width = text.length - Number(text.endsWith("\r"));
    if (/[^\x00-\x7f]|\t/.test(text)) {
      width = 0;
      for (const character of text) {
        if (character === "\r") continue;
        if (character === "\t") width += 4 - width % 4;
        else width += character.charCodeAt(0) >= 0x2e80 ? 2 : 1;
      }
    }
    this.columns = Math.max(this.columns, width);
  }

  private row(chunk: Chunk, side: MergeSide, index: number, resultBefore: number): MergeRow {
    if (side === "result") {
      const source = chunk.sources && !chunk.edited ? this.selectedRange(chunk, index) : undefined;
      const text = source ? chunk.sources?.[source.side][source.start + index - source.before] : this.resultLine(chunk, index);
      const kind = chunk.edited ? "context" : source?.side ?? chunk.change?.result[index]?.kind ?? "context";
      if (text !== undefined) return { index, text, number: resultBefore + index + 1, kind };
      if (chunk.sources && !resolved(chunk) && index === 0) return { index, text: mergeConflictMark, kind: "pending" };
    } else if (chunk.sources) {
      const lines = chunk.sources[side];
      if (index < lines.length || (!lines.length && !index)) {
        return { index, text: lines[index] ?? "", number: lines.length ? chunk.numbers[side] + index : undefined,
          kind: side, empty: !lines.length, selected: !!chunk.selected?.[side][index] };
      }
    } else if (chunk.change) {
      const row = chunk.change[side][index];
      if (row) return { index, ...row, number: chunk.numbers[side] + index };
    } else if (index < chunk.context.length) {
      return { index, text: chunk.context[index], number: chunk.numbers[side] + index, kind: "context" };
    }
    return { index, text: "", kind: "padding" };
  }

  private selectedRange(chunk: Chunk, index: number) {
    let low = 0, high = chunk.ends.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (chunk.ends[mid] <= index) low = mid + 1;
      else high = mid;
    }
    const range = chunk.selection[low];
    return range && { ...range, before: chunk.ends[low - 1] ?? 0 };
  }

  private resultLine(chunk: Chunk, line: number) {
    if (chunk.edited) return chunk.edited[line];
    if (!chunk.sources) return chunk.context[line];
    const range = this.selectedRange(chunk, line);
    return range ? chunk.sources[range.side][range.start + line - range.before] : undefined;
  }

  private pickedLines(chunk: Chunk) {
    const lines: string[] = [];
    for (const range of chunk.selection) {
      const source = chunk.sources?.[range.side];
      if (!source?.length) continue;
      for (let index = range.start; index < range.end; index++) lines.push(source[index]);
    }
    return lines;
  }

  private chunkSelected(chunk: Chunk, side: MergeSourceSide) {
    return !!chunk.sources && chunk.counts[side] === sourceLength(chunk, side);
  }

  private exclusivelySelected(chunk: Chunk, side: MergeSourceSide) {
    const other = side === "theirs" ? "ours" : "theirs";
    return chunk.edited === undefined && this.chunkSelected(chunk, side) && chunk.counts[other] === 0;
  }

  private count(chunk: Chunk, delta: number) {
    if (resolved(chunk)) this.resolvedCount += delta;
    if (this.exclusivelySelected(chunk, "theirs")) this.full.theirs += delta;
    if (this.exclusivelySelected(chunk, "ours")) this.full.ours += delta;
  }

  private setRanges(chunk: Chunk, ranges: SelectionRange[]) {
    if (!chunk.selected || !chunk.sources) return;
    chunk.selected.theirs.fill(0);
    chunk.selected.ours.fill(0);
    chunk.counts = { theirs: 0, ours: 0 };
    chunk.selection = [];
    chunk.ends = [];
    let total = 0;
    for (const range of ranges) {
      if (!range || (range.side !== "theirs" && range.side !== "ours")) continue;
      const { side, start, end } = range;
      const selected = chunk.selected[side];
      if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0 || end <= start || end > selected.length
        || selected.subarray(start, end).includes(1)) continue;
      selected.fill(1, start, end);
      chunk.counts[side] += end - start;
      if (chunk.sources[side].length) total += end - start;
      const last = chunk.selection.at(-1);
      if (last?.side === side && last.end === start) {
        last.end = end;
        chunk.ends[chunk.ends.length - 1] = total;
      } else {
        chunk.selection.push({ side, start, end });
        chunk.ends.push(total);
      }
    }
  }

  private setSelection(index: number, selection: SelectionRange[]) {
    const chunk = this.chunks[index];
    this.update(index, () => {
      this.setRanges(chunk, selection);
      chunk.edited = undefined;
    });
  }

  private update(index: number, change: () => void) {
    const chunk = this.chunks[index];
    const previousHeight = height(chunk), previousLength = resultLength(chunk);
    if (chunk.sources) this.count(chunk, -1);
    change();
    if (chunk.sources) this.count(chunk, 1);
    this.layout.add(index, height(chunk) - previousHeight);
    this.resultLines.add(index, resultLength(chunk) - previousLength);
  }
}
