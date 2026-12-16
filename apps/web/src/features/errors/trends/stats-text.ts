import type { ErrorStats } from "../../../api/learning";

export type Rate = { kind: "none" } | { kind: "value"; text: string };

/** A rate per 100 as text with one decimal; `null` is "no data", never 0 or NaN. */
export function rateOf(value: number | null | undefined): Rate {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return { kind: "none" };
  }
  return { kind: "value", text: value.toFixed(1) };
}

export interface Change {
  /** Absolute change in wrong answers per 100, one decimal. */
  amount: string;
  direction: "down" | "up" | "same";
}

/** The change against the period before; `null` when either side has no rate. */
export function changeOf(stats: Pick<ErrorStats, "totals" | "previous">): Change | null {
  const before = stats.previous?.rate_per_100;
  const now = stats.totals.rate_per_100;
  if (before === null || before === undefined || now === null || !Number.isFinite(now - before)) {
    return null;
  }
  const delta = Math.round((now - before) * 10) / 10;
  return {
    amount: Math.abs(delta).toFixed(1),
    direction: delta < 0 ? "down" : delta > 0 ? "up" : "same",
  };
}

export const percentOf = (share: number): number =>
  Number.isFinite(share) ? Math.round(share * 100) : 0;

/** A bar's width in percent of its scale, kept inside 0 to 100. */
export function widthOf(value: number, scale: number): number {
  if (!Number.isFinite(value) || !Number.isFinite(scale) || scale <= 0) {
    return 0;
  }
  return Math.min(100, Math.max(0, (value / scale) * 100));
}

/** A day `YYYY-MM-DD` shown in the same day for every zone. */
export function dayLabel(date: string, language: string): string {
  const time = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(time.getTime())) {
    return date;
  }
  return new Intl.DateTimeFormat(language, { dateStyle: "medium", timeZone: "UTC" }).format(time);
}

export const RANGES = ["7d", "30d", "90d"] as const;
export const MODES = ["all", "practice", "exam"] as const;
export const isRange = (value: string | null): value is (typeof RANGES)[number] =>
  RANGES.some((item) => item === value);
export const isMode = (value: string | null): value is (typeof MODES)[number] =>
  MODES.some((item) => item === value);
