import { settings } from "./settings.svelte";

// Dates and times, following More -> Appearance: date format, time format (12/24 h) and
// relative timestamps ("Today" instead of a date), like the old app's Display settings.

/** "" = the system's short date. Patterns use MM (month), MMM (month name), dd, yy, yyyy. */
export const DATE_FORMATS = ["", "MM/dd/yy", "dd/MM/yy", "yyyy-MM-dd", "dd MMM yyyy", "MMM dd, yyyy"] as const;
export type DateFormat = (typeof DATE_FORMATS)[number];
/** "" = follow the language, "12" / "24" hour clock. */
export type TimeFormat = "" | "12" | "24";

const systemDate = new Intl.DateTimeFormat(undefined, { year: "numeric", month: "short", day: "numeric" });
const monthName = new Intl.DateTimeFormat(undefined, { month: "short" });
const timeFormats: Record<TimeFormat, Intl.DateTimeFormat> = {
  "": new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }),
  "12": new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", hour12: true }),
  "24": new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
};

const pad = (n: number) => String(n).padStart(2, "0");

/** A date in one of DATE_FORMATS ("" = system). */
export function formatDateWith(ms: number, pattern: string): string {
  if (ms <= 0) return "";
  if (!pattern) return systemDate.format(ms);
  const d = new Date(ms);
  return pattern.replace(/yyyy|yy|MMM|MM|dd/g, (t) => {
    switch (t) {
      case "yyyy": return String(d.getFullYear());
      case "yy": return pad(d.getFullYear() % 100);
      case "MMM": return monthName.format(d);
      case "MM": return pad(d.getMonth() + 1);
      default: return pad(d.getDate());
    }
  });
}

/** Whole days between `ms` and `now` by calendar day (0 = same day). */
export function daysAgo(ms: number, now = Date.now()): number {
  const startOfDay = (t: number) => {
    const d = new Date(t);
    return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  };
  return Math.round((startOfDay(now) - startOfDay(ms)) / 86_400_000);
}

/** "Today" / "Yesterday" / "N days ago" within a week (when `relative`), else the date. */
export function relativeDayWith(ms: number, pattern: string, relative: boolean, now = Date.now()): string {
  if (ms <= 0) return "";
  if (relative) {
    const days = daysAgo(ms, now);
    if (days === 0) return "Today";
    if (days === 1) return "Yesterday";
    if (days > 1 && days < 7) return `${days} days ago`;
  }
  return formatDateWith(ms, pattern);
}

/** Whole local days from today until `ms` (negative = past). */
export function daysUntil(ms: number, now = Date.now()): number {
  const a = new Date(now), b = new Date(ms);
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  return Math.round((day(b) - day(a)) / 86_400_000);
}

/** A day ahead (Upcoming): Today, Tomorrow, "In N days" within a week, else the date. */
export function upcomingDay(ms: number, now = Date.now()): string {
  const d = daysUntil(ms, now);
  if (d <= 0) return "Today";
  if (d === 1) return "Tomorrow";
  if (d < 7) return `In ${d} days`;
  return formatDate(ms);
}

/** A date in the chosen format. */
export function formatDate(ms: number): string {
  return formatDateWith(ms, settings.values.dateFormat);
}

/** Chapter dates and day headers: relative when "Relative timestamps" is on. */
export function relativeDay(ms: number): string {
  return relativeDayWith(ms, settings.values.dateFormat, settings.values.relativeTimestamps);
}

export function formatTime(ms: number): string {
  return (timeFormats[settings.values.timeFormat as TimeFormat] ?? timeFormats[""]).format(ms);
}

/** Groups items under relative-day headers, keeping input order. */
export function groupByDay<T>(items: T[], time: (t: T) => number): { day: string; items: T[] }[] {
  const out: { day: string; items: T[] }[] = [];
  for (const it of items) {
    const day = relativeDay(time(it));
    const last = out[out.length - 1];
    if (last && last.day === day) last.items.push(it);
    else out.push({ day, items: [it] });
  }
  return out;
}
