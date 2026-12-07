import type { CommitRow, DiffLine } from "./status";

export function numberedDiff(lines: DiffLine[]) {
  let oldNo = 0;
  let newNo = 0;
  return lines.map((line) => {
    const hunk = line.kind === "hunk" ? line.text.match(/@@ -(\d+)(?:,\d+)? \+(\d+)/) : null;
    if (hunk) {
      oldNo = Number(hunk[1]);
      newNo = Number(hunk[2]);
      return { ...line, oldNo: "", newNo: "" };
    }
    if (line.kind === "add") {
      const current = newNo;
      newNo += 1;
      return { ...line, oldNo: "", newNo: String(current) };
    }
    if (line.kind === "delete") {
      const current = oldNo;
      oldNo += 1;
      return { ...line, oldNo: String(current), newNo: "" };
    }
    if (line.kind === "context") {
      const left = oldNo;
      const right = newNo;
      oldNo += 1;
      newNo += 1;
      return { ...line, oldNo: String(left), newNo: String(right) };
    }
    return { ...line, oldNo: "", newNo: "" };
  });
}

export function windowSlice<T>(items: T[], scrollTop: number, rowHeight: number, limit = 80, size = 72) {
  if (items.length <= limit) return { start: 0, rows: items };
  // Filtering or refreshing can shrink the list before the browser clamps its scroll offset.
  const start = Math.min(Math.max(0, Math.floor(scrollTop / rowHeight) - 16), Math.max(0, items.length - size));
  return { start, rows: items.slice(start, Math.min(items.length, start + size)) };
}

const WRAP_COLUMNS = 96;
const wrapPrefixes = new WeakMap<object, Uint32Array>();

/** Visual rows a wrapped line occupies. One unit is about 96 columns. */
export function visualUnits(text: string, columns = WRAP_COLUMNS) {
  return Math.max(1, Math.ceil(text.length / columns));
}

/** Exclusive prefix of visual units. Cached on the row array. */
export function wrapPrefix(rows: ReadonlyArray<{ text?: string; left?: string; right?: string }>): Uint32Array {
  const key = rows as object;
  const cached = wrapPrefixes.get(key);
  if (cached && cached.length === rows.length + 1) return cached;
  const prefix = new Uint32Array(rows.length + 1);
  for (let index = 0; index < rows.length; index += 1) {
    const row = rows[index];
    const units = row.left !== undefined || row.right !== undefined
      ? Math.max(visualUnits(row.left ?? ""), visualUnits(row.right ?? ""))
      : visualUnits(row.text ?? "");
    prefix[index + 1] = prefix[index] + units;
  }
  wrapPrefixes.set(key, prefix);
  return prefix;
}

/** First row whose prefix end is past `unit`. */
export function rowAtUnit(prefix: Uint32Array, unit: number) {
  const last = prefix.length - 2;
  if (last < 0) return 0;
  let lo = 0;
  let hi = last;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (prefix[mid + 1] > unit) hi = mid;
    else lo = mid + 1;
  }
  return lo;
}

export function virtualLines<T extends { text: string }>(items: T[], scrollTop: number, rowHeight: number, viewRows: number, wrap: boolean) {
  if (!wrap) {
    const slice = windowSlice(items, scrollTop, rowHeight, 80, viewRows);
    return {
      start: slice.start,
      rows: slice.rows,
      height: items.length * rowHeight,
      tops: slice.rows.map((_, index) => (slice.start + index) * rowHeight),
    };
  }
  const prefix = wrapPrefix(items);
  const total = prefix.length > 0 ? prefix[prefix.length - 1] : 0;
  if (items.length <= 80) {
    return {
      start: 0,
      rows: items,
      height: total * rowHeight,
      tops: items.map((_, index) => prefix[index] * rowHeight),
    };
  }
  const unit = Math.max(0, Math.floor(scrollTop / Math.max(rowHeight, 1)));
  const span = Math.max(viewRows, 1);
  let start = Math.max(0, rowAtUnit(prefix, unit) - 16);
  let end = Math.min(items.length, rowAtUnit(prefix, unit + span) + 16);
  if (end < start) end = start;
  const rows = items.slice(start, end);
  return {
    start,
    rows,
    height: total * rowHeight,
    tops: rows.map((_, index) => prefix[start + index] * rowHeight),
  };
}

export function virtualSplit(rows: SplitRow[], scrollTop: number, rowHeight: number, viewPx: number, wrap: boolean) {
  if (!wrap) {
    const count = Math.ceil(Math.max(viewPx, 600) / rowHeight) + 36;
    if (rows.length <= count + 40) return { start: 0, rows, beforePx: 0, afterPx: 0 };
    const start = Math.min(Math.max(0, Math.floor(scrollTop / rowHeight) - 16), Math.max(0, rows.length - count));
    const slice = rows.slice(start, start + count);
    return { start, rows: slice, beforePx: start * rowHeight, afterPx: (rows.length - start - slice.length) * rowHeight };
  }
  const prefix = wrapPrefix(rows);
  const total = prefix[prefix.length - 1] ?? 0;
  if (rows.length <= 80) return { start: 0, rows, beforePx: 0, afterPx: 0 };
  const unit = Math.max(0, Math.floor(scrollTop / Math.max(rowHeight, 1)));
  const span = Math.max(1, Math.ceil(Math.max(viewPx, 1) / rowHeight));
  let start = Math.max(0, rowAtUnit(prefix, unit) - 8);
  let end = Math.min(rows.length, rowAtUnit(prefix, unit + span) + 8);
  if (end < start) end = start;
  return {
    start,
    rows: rows.slice(start, end),
    beforePx: prefix[start] * rowHeight,
    afterPx: (total - prefix[end]) * rowHeight,
  };
}

/** Retain unchanged rows without hashing every character or losing metadata-only changes. */
export function sameHistory(left: CommitRow[], right: CommitRow[]) {
  if (left === right) return true;
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    const a = left[index], b = right[index];
    if (a === b) continue;
    if (a.id !== b.id || a.shortId !== b.shortId || a.summary !== b.summary
      || a.author !== b.author || a.email !== b.email || a.at !== b.at || a.when !== b.when
      || a.lane !== b.lane || a.unpushed !== b.unpushed || a.remoteOnly !== b.remoteOnly
      || a.remoteMarksPending !== b.remoteMarksPending
      || a.parents.length !== b.parents.length || a.refs.length !== b.refs.length
      || a.parents.some((parent, at) => parent !== b.parents[at])
      || a.refs.some((ref, at) => ref !== b.refs[at])) return false;
  }
  return true;
}

export type CommitMatchRow = {
  id: string;
  shortId?: string;
  summary?: string;
  author?: string;
  email?: string;
  refs?: readonly string[];
  badges?: readonly string[];
};

const NO_COMMIT_HITS: readonly number[] = [];

function commitHaystack(row: CommitMatchRow | undefined) {
  const labels = row?.refs ?? row?.badges ?? [];
  return `${row?.summary ?? ""}\n${row?.author ?? ""}\n${row?.email ?? ""}\n${labels.join("\n")}`.toLowerCase();
}

/** Lowercased text searched by the history find box. Built once per row list, not per keystroke. */
export function commitHaystacks(rows: readonly CommitMatchRow[]) {
  const text = new Array<string>(rows.length);
  for (let index = 0; index < rows.length; index += 1) text[index] = commitHaystack(rows[index]);
  return text;
}

/** Indexes of commits the find box should ring. `S:` and `G:` stay content searches and match nothing here. */
export function commitHitIndexes(
  rows: readonly CommitMatchRow[],
  query: string,
  needles?: readonly string[],
  messageHits?: ReadonlySet<string>,
): readonly number[] {
  const needle = query.trim().toLowerCase();
  if (!needle || needle.startsWith("s:") || needle.startsWith("g:")) return NO_COMMIT_HITS;
  const hex = /^[0-9a-f]{4,}$/.test(needle);
  const hits: number[] = [];
  for (let index = 0; index < rows.length; index += 1) {
    const row = rows[index];
    if (!row) continue;
    const haystack = needles ? (needles[index] ?? "") : commitHaystack(row);
    if (haystack.includes(needle)
      || messageHits?.has(row.id)
      || (hex && (row.id.toLowerCase().startsWith(needle) || (row.shortId ?? "").toLowerCase().startsWith(needle)))) hits.push(index);
  }
  return hits;
}

/** `indexes` is sorted. Visible rows use this instead of allocating a set for every keystroke. */
export function hitContains(indexes: readonly number[], at: number) {
  let low = 0;
  let high = indexes.length - 1;
  while (low <= high) {
    const mid = (low + high) >> 1;
    const value = indexes[mid] ?? -1;
    if (value === at) return true;
    if (value < at) low = mid + 1;
    else high = mid - 1;
  }
  return false;
}

/** Coalesce scroll events so a virtual list writes state at most once per frame. */
export function onVirtualScroll(apply: (top: number) => void) {
  let frame = 0;
  let latest: HTMLElement;
  return (event: Event) => {
    latest = event.currentTarget as HTMLElement;
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (latest.isConnected) apply(latest.scrollTop);
    });
  };
}

export type VirtualScrollSync = {
  contentKey?: unknown;
  getTop: () => number;
  setTop: (top: number) => void;
};

/** Reconcile a virtual list after its content or viewport changes. */
export function syncVirtualScroll(node: HTMLElement, options: VirtualScrollSync) {
  let current = options;
  let frame = 0;
  let pending = false;

  const schedule = () => {
    pending = true;
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (!pending || !node.isConnected) return;
      pending = false;
      const max = Math.max(0, node.scrollHeight - node.clientHeight);
      const requested = current.getTop();
      const next = Math.min(Math.max(0, Number.isFinite(requested) ? requested : 0), max);
      if (Math.abs(node.scrollTop - next) > 1) node.scrollTop = next;
      if (Math.abs(current.getTop() - next) > 1) current.setTop(next);
    });
  };

  let resize: ResizeObserver;
  let content: Element | null = null;
  const observeContent = () => {
    const next = node.querySelector<HTMLElement>(".commit-window");
    if (next === content) return;
    if (content) resize.unobserve(content);
    content = next;
    if (content) resize.observe(content);
  };
  resize = new ResizeObserver(() => {
    observeContent();
    schedule();
  });
  resize.observe(node);
  const mutations = new MutationObserver(() => {
    observeContent();
    schedule();
  });
  mutations.observe(node, { childList: true });
  observeContent();
  schedule();

  return {
    update(next: VirtualScrollSync) {
      if (next.contentKey !== current.contentKey) schedule();
      current = next;
    },
    destroy() {
      if (frame) cancelAnimationFrame(frame);
      resize.disconnect();
      mutations.disconnect();
    },
  };
}

export type SplitRow = {
  left: string;
  right: string;
  leftKind: string;
  rightKind: string;
  leftNo?: number;
  rightNo?: number;
  leftLine?: DiffLine;
  rightLine?: DiffLine;
  /** Index of this cell in the original unified diff. */
  leftIndex?: number;
  rightIndex?: number;
  lineIndex?: number;
  hunkIndex?: number;
  /** Diff metadata (hunk header, file header) shown once across both columns. */
  meta?: boolean;
};

// Diff lines are replaced when a read completes, so their array identity is a
// stable and safe cache key. This lets the main diff, file history, and commit
// detail panels reuse the same split layout.
const splitRowsCache = new WeakMap<object, SplitRow[]>();

/** Pair removed and added lines inside each hunk for a split diff. */
export function splitDiff(lines: DiffLine[]): SplitRow[] {
  const cached = splitRowsCache.get(lines);
  if (cached) return cached;

  const rows: SplitRow[] = [];
  let removed: { line: DiffLine; index: number }[] = [];
  let added: { line: DiffLine; index: number }[] = [];
  let hunkIndex = -1;
  let oldNo = 0;
  let newNo = 0;
  const flush = () => {
    const count = Math.max(removed.length, added.length);
    for (let index = 0; index < count; index += 1) {
      const left = removed[index];
      const right = added[index];
      rows.push({
        left: left?.line.text.slice(1) ?? "",
        right: right?.line.text.slice(1) ?? "",
        leftKind: left ? "delete" : "",
        rightKind: right ? "add" : "",
        leftNo: left ? oldNo++ : undefined,
        rightNo: right ? newNo++ : undefined,
        leftLine: left?.line,
        rightLine: right?.line,
        leftIndex: left?.index,
        rightIndex: right?.index,
      });
    }
    removed = [];
    added = [];
  };
  lines.forEach((line, index) => {
    if (line.kind === "delete") {
      removed.push({ line, index });
      return;
    }
    if (line.kind === "add") {
      added.push({ line, index });
      return;
    }
    flush();
    if (line.kind === "hunk") {
      hunkIndex += 1;
      const start = line.text.match(/@@ -(\d+)(?:,\d+)? \+(\d+)/);
      if (start) {
        oldNo = Number(start[1]);
        newNo = Number(start[2]);
      }
    }
    if (line.kind === "context") {
      const text = line.text.startsWith(" ") ? line.text.slice(1) : line.text;
      rows.push({ left: text, right: text, leftKind: "", rightKind: "", leftNo: oldNo++, rightNo: newNo++, lineIndex: index });
    } else {
      rows.push({
        left: line.text,
        right: line.text,
        leftKind: "meta",
        rightKind: "meta",
        lineIndex: index,
        hunkIndex: line.kind === "hunk" ? hunkIndex : undefined,
        meta: true,
      });
    }
  });
  flush();
  splitRowsCache.set(lines, rows);
  return rows;
}

function tokenize(text: string) {
  return text.match(/[A-Za-z0-9_]+|[\u3400-\u9fff]|\s+|[^\s]/g) ?? [];
}

/** Character ranges in `text` that are not shared with `other`, at word granularity. */
export function changedRanges(other: string, text: string): Array<[number, number]> {
  if (!other || !text || other === text) return [];
  const left = tokenize(other);
  const right = tokenize(text);
  if (left.length === 0 || right.length === 0 || left.length > 96 || right.length > 96) return [];
  if (left.join("") !== other || right.join("") !== text) return [];
  const keep = lcsKeep(left, right);
  const ranges: Array<[number, number]> = [];
  let cursor = 0;
  let start = -1;
  for (let index = 0; index < right.length; index += 1) {
    const token = right[index] ?? "";
    if (!keep[index]) {
      if (start < 0) start = cursor;
    } else if (start >= 0) {
      ranges.push([start, cursor]);
      start = -1;
    }
    cursor += token.length;
  }
  if (start >= 0) ranges.push([start, cursor]);
  return ranges.filter(([from, to]) => text.slice(from, to).trim().length > 0);
}

function lcsKeep(left: string[], right: string[]) {
  const rows = left.length;
  const cols = right.length;
  const score: number[][] = Array.from({ length: rows + 1 }, () => new Array<number>(cols + 1).fill(0));
  for (let row = rows - 1; row >= 0; row -= 1) {
    for (let col = cols - 1; col >= 0; col -= 1) {
      score[row][col] = left[row] === right[col] ? (score[row + 1]?.[col + 1] ?? 0) + 1 : Math.max(score[row + 1]?.[col] ?? 0, score[row]?.[col + 1] ?? 0);
    }
  }
  const keep = new Array<boolean>(cols).fill(false);
  let row = 0;
  let col = 0;
  while (row < rows && col < cols) {
    if (left[row] === right[col]) {
      keep[col] = true;
      row += 1;
      col += 1;
    } else if ((score[row + 1]?.[col] ?? 0) >= (score[row]?.[col + 1] ?? 0)) {
      row += 1;
    } else {
      col += 1;
    }
  }
  return keep;
}

/** Split syntax tokens so changed characters can take a stronger background. */
export function markTokens<T extends { text: string }>(tokens: T[], ranges: Array<[number, number]>): Array<T & { hot: boolean }> {
  if (ranges.length === 0) return tokens.map((token) => ({ ...token, hot: false }));
  const out: Array<T & { hot: boolean }> = [];
  let cursor = 0;
  for (const token of tokens) {
    const start = cursor;
    const end = cursor + token.text.length;
    cursor = end;
    let pos = start;
    for (const [from, to] of ranges) {
      if (to <= pos || from >= end) continue;
      if (from > pos) {
        out.push({ ...token, text: token.text.slice(pos - start, from - start), hot: false });
        pos = from;
      }
      const cut = Math.min(to, end);
      out.push({ ...token, text: token.text.slice(pos - start, cut - start), hot: true });
      pos = cut;
      if (pos >= end) break;
    }
    if (pos < end) out.push({ ...token, text: token.text.slice(pos - start), hot: false });
  }
  return out.filter((token) => token.text.length > 0);
}

export function formatWhen(at: number, pattern: string, hour24: boolean) {
  if (!at) return "";
  const date = new Date(at * 1000);
  if (!pattern.trim()) return date.toLocaleString();
  const hours = date.getHours();
  const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  const map: Record<string, string> = {
    yyyy: String(date.getFullYear()),
    MMM: months[date.getMonth()] ?? "",
    MM: pad(date.getMonth() + 1),
    dd: pad(date.getDate()),
    HH: pad(hour24 ? hours : (hours % 12 || 12)),
    hh: pad(hours % 12 || 12),
    A: hours < 12 ? "AM" : "PM",
    mm: pad(date.getMinutes()),
    ss: pad(date.getSeconds()),
  };
  return pattern.replace(/yyyy|MMM|MM|dd|HH|hh|mm|ss|A/g, (token) => map[token] ?? token);
}

function pad(value: number) {
  return String(value).padStart(2, "0");
}

export function hiddenName(name: string, pattern: string) {
  return pattern
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean)
    .some((token) => name === token || name.startsWith(token.endsWith("/") ? token : `${token}/`));
}

/** First path segment used as a sidebar group. A name without `/` stays on its own. */
export function branchGroup(name: string) {
  const slash = name.indexOf("/");
  return slash > 0 ? name.slice(0, slash) : "";
}

/** Folders (names with a first path segment) stay together, ahead of bare names. */
export function orderRefNames(names: readonly string[], pinned?: ReadonlySet<string>) {
  const folders: string[] = [];
  const loose: string[] = [];
  for (const name of names) (branchGroup(name) ? folders : loose).push(name);
  const byName = (a: string, b: string) => a.localeCompare(b);
  folders.sort((a, b) => {
    const group = branchGroup(a).localeCompare(branchGroup(b));
    return group || byName(a, b);
  });
  loose.sort((a, b) => {
    const pin = Number(pinned?.has(b) ?? false) - Number(pinned?.has(a) ?? false);
    return pin || byName(a, b);
  });
  return [...folders, ...loose];
}

export function gravatarUrl(email: string) {
  const hash = md5(email.trim().toLowerCase());
  return `https://www.gravatar.com/avatar/${hash}?s=32&d=blank`;
}

function md5(value: string) {
  const bytes = new TextEncoder().encode(value);
  const words = new Uint32Array((((bytes.length + 8) >>> 6) + 1) * 16);
  for (let index = 0; index < bytes.length; index += 1) words[index >> 2] |= bytes[index] << ((index % 4) * 8);
  words[bytes.length >> 2] |= 0x80 << ((bytes.length % 4) * 8);
  words[words.length - 2] = bytes.length * 8;
  let a = 0x67452301;
  let b = 0xefcdab89;
  let c = 0x98badcfe;
  let d = 0x10325476;
  const s = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
  const k = new Uint32Array(64);
  for (let index = 0; index < 64; index += 1) k[index] = Math.floor(Math.abs(Math.sin(index + 1)) * 2 ** 32);
  for (let offset = 0; offset < words.length; offset += 16) {
    let aa = a;
    let bb = b;
    let cc = c;
    let dd = d;
    for (let index = 0; index < 64; index += 1) {
      let f = 0;
      let g = 0;
      if (index < 16) {
        f = (bb & cc) | (~bb & dd);
        g = index;
      } else if (index < 32) {
        f = (dd & bb) | (~dd & cc);
        g = (5 * index + 1) % 16;
      } else if (index < 48) {
        f = bb ^ cc ^ dd;
        g = (3 * index + 5) % 16;
      } else {
        f = cc ^ (bb | ~dd);
        g = (7 * index) % 16;
      }
      const turn = (aa + f + k[index] + words[offset + g]) >>> 0;
      const shift = s[(index >> 4) * 4 + (index % 4)];
      const next = bb + ((turn << shift) | (turn >>> (32 - shift)));
      aa = dd;
      dd = cc;
      cc = bb;
      bb = next >>> 0;
    }
    a = (a + aa) >>> 0;
    b = (b + bb) >>> 0;
    c = (c + cc) >>> 0;
    d = (d + dd) >>> 0;
  }
  return [a, b, c, d].map((word) => [word & 255, (word >>> 8) & 255, (word >>> 16) & 255, (word >>> 24) & 255].map((byte) => byte.toString(16).padStart(2, "0")).join("")).join("");
}
