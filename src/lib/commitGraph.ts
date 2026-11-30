export const laneColors = [
  "#FF9502", "#FFCC00", "#FF3B30", "#A2845E", "#64DA38", "#1CADF8", "#CB73E1",
  "#8E8E91", "#FF2968", "#30D5C8", "#5856D6", "#B4D435", "#FF6F61",
];

type Commit = { id: string; parents: readonly string[] };
type Lane = { next: string; color: number };
type GraphLine = Readonly<{ color: number; top: number; middle: number; bottom: number }>;
export type GraphRow = Readonly<{ lines: readonly GraphLine[]; column: number; color: number }>;

const COLUMN_WIDTH = 12;
const MAX_LANES = 200;
const NO_COLUMN = -1;
const straightLines: GraphLine[][] = laneColors.map(() => []);

/** A line keeps its color when it moves left or joins another line at a commit. */
export class CommitGraph {
  readonly rows: GraphRow[] = [];
  private incoming: Lane[] = [];
  private outgoing: Lane[] = [];

  extend(commits: readonly Commit[], end = commits.length, parentsOf = (commit: Commit, _row: number) => commit.parents) {
    for (let index = this.rows.length; index < end; index++) {
      const commit = commits[index];
      this.rows.push(this.layout(commit.id, parentsOf(commit, index)));
    }
  }

  private layout(id: string, parents: readonly string[]): GraphRow {
    const next = this.outgoing;
    next.length = 0;
    const lines: GraphLine[] = [];
    let column = NO_COLUMN;
    let color = NO_COLUMN;
    const firstParent = parents[0];

    for (let top = 0; top < this.incoming.length; top++) {
      const lane = this.incoming[top];
      const bottom = next.length;
      if (lane.next !== id) {
        next.push(lane);
        lines.push(top === bottom ? straightLine(lane.color, top) : { color: lane.color, top, middle: bottom, bottom });
      } else if (column === NO_COLUMN) {
        column = bottom;
        color = lane.color;
        if (firstParent) {
          // Two first-parent lines can await the same commit. Both stay on screen until that row.
          next.push({ next: firstParent, color });
          lines.push(top === bottom ? straightLine(color, top) : { color, top, middle: column, bottom });
        } else {
          lines.push({ color, top, middle: column, bottom: NO_COLUMN });
        }
      } else {
        lines.push({ color: lane.color, top, middle: column, bottom: NO_COLUMN });
      }
    }

    const canAddLanes = next.length < MAX_LANES;
    if (column === NO_COLUMN && firstParent && canAddLanes) {
      column = next.length;
      color = column % laneColors.length;
      next.push({ next: firstParent, color });
      lines.push({ color, top: NO_COLUMN, middle: column, bottom: column });
    }

    for (let index = 1; canAddLanes && index < parents.length; index++) {
      const parent = parents[index];
      let bottom = next.findIndex((lane) => lane.next === parent);
      if (bottom < 0) {
        if (next.length === MAX_LANES) continue;
        bottom = next.length;
        next.push({ next: parent, color: bottom % laneColors.length });
      }
      // The through line is already present. Draw this connection over it in the receiving lane's color.
      lines.push({ color: next[bottom].color, top: NO_COLUMN, middle: column, bottom });
    }

    this.outgoing = this.incoming;
    this.incoming = next;
    // Straight stretches share their geometry, even when many lanes run through them.
    const previous = this.rows.at(-1);
    if (previous?.column === column && previous.color === color && previous.lines.length === lines.length
      && lines.every((line, index) => line === previous.lines[index])) {
      return previous;
    }
    return { lines, column, color };
  }
}

function straightLine(color: number, column: number): GraphLine {
  return straightLines[color][column] ??= { color, top: column, middle: column, bottom: column };
}

export function sameGraphPrefix(previous: readonly Commit[], current: readonly Commit[], count: number) {
  if (current.length < count) return false;
  for (let index = 0; index < count; index++) {
    const a = previous[index];
    const b = current[index];
    if (a === b) continue;
    if (a.id !== b.id || a.parents.length !== b.parents.length || a.parents.some((parent, at) => parent !== b.parents[at])) return false;
  }
  return true;
}

type Stroke = { color: number; d: string };
type Drawing = { width: number; x: number; height: number; strokes: Stroke[] };
const drawings = new WeakMap<GraphRow, Drawing>();

/** SVG paths are generated when a row first enters the viewport. */
export function rowGraph(row: GraphRow, height: number): Drawing {
  const cached = drawings.get(row);
  if (cached?.height === height) return cached;
  const center = height / 2;
  const strokes: Stroke[] = [];
  for (const { color, top, middle, bottom } of row.lines) {
    const x = middle * COLUMN_WIDTH;
    const start = top * COLUMN_WIDTH;
    const end = bottom * COLUMN_WIDTH;
    let d: string;
    if (top === NO_COLUMN) {
      d = middle === bottom ? `M${x} ${center}V${height}` : `M${x} ${center}C${end} ${center} ${end} ${center + 5} ${end} ${height}`;
    } else if (bottom === NO_COLUMN) {
      d = top === middle ? `M${start} 0V${center}` : `M${start} 0C${start} ${center} ${x + 5} ${center} ${x} ${center}`;
    } else {
      d = top === bottom ? `M${start} 0V${height}` : `M${start} 0C${start} ${height - 5} ${end} 5 ${end} ${height}`;
    }
    const previous = strokes.at(-1);
    if (previous?.color === color) previous.d += d;
    else strokes.push({ color, d });
  }
  const drawing = {
    width: row.lines.length * COLUMN_WIDTH,
    x: row.column * COLUMN_WIDTH,
    height,
    strokes,
  };
  drawings.set(row, drawing);
  return drawing;
}

export type MergeCollapse = { all: boolean; toggled: ReadonlySet<string> };
export const expandedHistory: MergeCollapse = { all: false, toggled: new Set() };

export function mergeCollapsed(collapse: MergeCollapse, id: string) {
  return collapse.all !== collapse.toggled.has(id);
}

type FoldedPath = Readonly<{ merge: string; outer: FoldedPath | undefined; first: string }>;
const noHiddenCommits: ReadonlyMap<string, FoldedPath> = new Map();

/** Walk the already scoped child-before-parent history. A visible path takes precedence over a folded one. */
export function foldHistory<T extends Commit>(
  commits: T[],
  collapse: MergeCollapse,
): { rows: T[]; hiddenBy: ReadonlyMap<string, FoldedPath> } {
  if (!collapse.all && collapse.toggled.size === 0) return { rows: commits, hiddenBy: noHiddenCommits };

  const visibleParents = new Set<string>();
  const hiddenParents = new Map<string, FoldedPath>();
  const hiddenBy = new Map<string, FoldedPath>();
  const rows: T[] = [];
  for (const commit of commits) {
    const hidden = !visibleParents.delete(commit.id) ? hiddenParents.get(commit.id) : undefined;
    hiddenParents.delete(commit.id);
    if (hidden) hiddenBy.set(commit.id, hidden);
    else rows.push(commit);
    const side = commit.parents.length > 1 && mergeCollapsed(collapse, commit.id)
      ? { merge: commit.id, outer: hidden, first: hidden?.first ?? commit.id }
      : hidden;
    for (let index = 0; index < commit.parents.length; index++) {
      const parent = commit.parents[index];
      const path = index === 0 ? hidden : side;
      if (!path) visibleParents.add(parent);
      else if (!visibleParents.has(parent) && !hiddenParents.has(parent)) hiddenParents.set(parent, path);
    }
  }
  return { rows: hiddenBy.size > 0 ? rows : commits, hiddenBy };
}

/** Search and path histories omit some ancestors. Complete history can keep pending lines across pages. */
export function graphParents(commits: readonly Commit[], collapse: MergeCollapse, sparse: boolean) {
  const indexes = sparse ? new Map(commits.map((commit, index) => [commit.id, index])) : null;
  return (commit: Commit, index: number) => {
    const parents = commit.parents.length > 1 && mergeCollapsed(collapse, commit.id) ? commit.parents.slice(0, 1) : commit.parents;
    return indexes ? parents.filter((parent) => (indexes.get(parent) ?? -1) > index) : parents;
  };
}
