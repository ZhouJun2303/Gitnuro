export type Counts = { total: number; early: number; late: number; rest: number; night: number; index: number };
export type Month = Counts & { days: number; offDays: number; nightDays: number; restDays: number };
export type Ranked = [string, number][];
export type Workload = {
  total: number; off: number; days: number; lateDays: number; veryLateDays: number; nightDays: number; restDays: number; fatigue: number | null;
};
export type Schedule = {
  hours: [number, number]; workload: Workload;
  overtime: { workdays: number; late: number; veryLate: number };
};
export type Person = {
  name: string; email: string; bot: boolean; minZone: number; maxZone: number; counts: Counts; workload: Workload;
};
export function grade(fatigue: number) {
  return fatigue <= 10 ? "S" : fatigue <= 20 ? "A" : fatigue <= 35 ? "B" : fatigue <= 50 ? "C" : "D";
}
export type Activity = Schedule & {
  head: string; sampled: number; truncated: boolean; shallow: boolean;
  first: string | null; last: string | null; days: number; streak: number;
  contributors: number; totals: Counts; halfHours: number[]; heat: number[][];
  zones: [number, number][]; kinds: Ranked; months: [string, Month][]; authors: Person[];
  recent: Schedule | null; mixedCalendar: boolean;
  scopes: [string, { total: number; feat: number; fix: number }][];
  china: boolean; firstWindow: [number, number]; samples: number;
  confidence: number; alternative: [number, number]; medianLast: number | null; medianSpan: number | null;
  nightDays: number; restDays: number; sustainedDays: number; afterShift: number[]; nightSlots: number[];
};
export type FileStats = {
  sampled: number; files: number; added: number; deleted: number;
  binary: number; hot: Ranked; folders: Ranked;
};

export const pad = (n: number) => String(n).padStart(2, "0");
export const time = (m: number | null) => m === null ? "—" : pad(Math.floor(m / 60)) + ":" + pad(m % 60);
export const offset = (m: number) => "UTC" + (m < 0 ? "−" : "+") + time(Math.abs(m));
export const off = (c: Counts) => c.rest + c.early + c.late;
export const percent = (n: number, total: number) => total ? +(100 * n / total).toFixed(1) + "%" : "—";
export const offRate = (c: Counts) => percent(off(c), c.total);
export const sufficient = (c: { days: number; total: number }) => c.days >= 5 && c.total >= 20;
export const defaultThreshold = 150;
export const severe = (c: Month, threshold: number) => sufficient(c) && c.index >= threshold;
export const monthLabel = (id: number) => Math.floor(id / 12) + "-" + pad(id % 12 + 1);
export const monthlyMetrics = ["index", "off", "commits", "nightDays", "restDays", "offDays"] as const;
export type MonthlyMetric = typeof monthlyMetrics[number];
export function amount(c: Month, metric: MonthlyMetric) {
  if (metric === "off") return 100 * off(c) / c.total;
  return metric === "commits" ? c.total : c[metric];
}

// History arrives most recent first. Calendar offsets keep gaps in both the
// chart and consecutive-month counts without allocating rows for empty months.
export function monthSeries(a: Activity, name: string, id: string, threshold: number) {
  const rows = new Map<number, Month>();
  let count = 0, longest = 0, run = 0, previous = -1, limited = 0;
  let peak: number | undefined;
  for (const [label, c] of a.months) {
    const [year, month] = label.split("-").map(Number);
    const key = year * 12 + month - 1;
    rows.set(key, c);
    if (!sufficient(c)) limited++;
    if (!severe(c, threshold)) continue;
    count++;
    run = previous === key + 1 ? run + 1 : 1;
    previous = key;
    longest = Math.max(longest, run);
    const best = peak === undefined ? undefined : rows.get(peak);
    if (!best || c.index > best.index || (c.index === best.index && c.offDays > best.offDays)) peak = key;
  }
  return { rows, name, id, count, longest, peak, limited };
}
export type MonthSeries = ReturnType<typeof monthSeries>;

export function pattern(a: Activity) {
  const c = a.totals;
  if (!sufficient({ days: a.days, total: c.total })) return "limited";
  if (c.rest * 2 >= c.total) return "restPattern";
  if (c.late * 2 >= c.total) return "latePattern";
  if (c.early * 2 >= c.total) return "earlyPattern";
  if ((c.total - off(c)) * 2 >= c.total) return "dayPattern";
  return "mixedPattern";
}
export const bucket = (index: number, half: boolean) => time(index * (half ? 30 : 60));
export function histogram(data: Activity, half: boolean) {
  return half ? data.halfHours : Array.from({ length: 24 }, (_, i) => data.halfHours[i * 2] + data.halfHours[i * 2 + 1]);
}

export function dateAgo(days: number, clock = "") {
  if (clock) return new Date(Date.now() + (Number(clock) - days * 1440) * 60000).toISOString().slice(0, 10);
  const date = new Date();
  date.setDate(date.getDate() - days);
  return [date.getFullYear(), pad(date.getMonth() + 1), pad(date.getDate())].join("-");
}
