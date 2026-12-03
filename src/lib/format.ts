const numberFormats = new Map<string, Intl.NumberFormat>();
const relativeFormats = new Map<string, Intl.RelativeTimeFormat>();

function numberFormat(locale: string, digits: number) {
  const key = `${locale}:${digits}`;
  let format = numberFormats.get(key);
  if (!format) {
    format = new Intl.NumberFormat(locale === "zh" ? "zh-CN" : "en-US", { maximumFractionDigits: digits });
    numberFormats.set(key, format);
  }
  return format;
}

/** Compact size such as `917 KB` or `1.03 MB`; exact bytes stay available through `formatInt`. */
export function formatBytes(bytes: number, locale = "en") {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 ? 0 : value >= 100 ? 0 : value >= 10 ? 1 : 2;
  return `${numberFormat(locale, digits).format(value)} ${units[unit]}`;
}

export function formatInt(value: number, locale = "en") {
  return numberFormat(locale, 0).format(value);
}

function relativeFormat(locale: string) {
  const key = locale === "zh" ? "zh-CN" : "en-US";
  let format = relativeFormats.get(key);
  if (!format) {
    format = new Intl.RelativeTimeFormat(key, { numeric: "auto" });
    relativeFormats.set(key, format);
  }
  return format;
}

/** Elapsed time against the local clock, such as `3 天前` or `yesterday`; `at` is Unix seconds. */
export function formatAgo(at: number, locale = "en", now = Date.now()) {
  if (!at) return "";
  const seconds = Math.round(at - now / 1000);
  const abs = Math.abs(seconds);
  const steps: Array<[Intl.RelativeTimeFormatUnit, number]> = [
    ["year", 31536000],
    ["month", 2592000],
    ["week", 604800],
    ["day", 86400],
    ["hour", 3600],
    ["minute", 60],
  ];
  for (const [unit, size] of steps) {
    if (abs >= size) return relativeFormat(locale).format(Math.round(seconds / size), unit);
  }
  return relativeFormat(locale).format(seconds, "second");
}
