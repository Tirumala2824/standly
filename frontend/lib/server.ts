import { getJSONOr, todayIST } from "./api";
import type { DemoStatus, HeatmapRange } from "./types";

/** The backend's clock and run mode. In demo mode the clock is pinned, so "today" is the demo day. */
export async function getAppContext(cookieHeader: string): Promise<{ status: DemoStatus | null; today: string }> {
  const status = await getJSONOr<DemoStatus | null>("/api/demo/status", cookieHeader, null);
  const today = status?.clock ? status.clock.slice(0, 10) : todayIST();
  return { status, today };
}

export function isIsoDate(value: string | undefined): value is string {
  return Boolean(value && /^\d{4}-\d{2}-\d{2}$/.test(value));
}

export function shiftDate(iso: string, days: number): string {
  const d = new Date(`${iso}T00:00:00Z`);
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10);
}

export const TIME_RANGES: readonly HeatmapRange[] = ["today", "week", "month"];

export const TIME_RANGE_LABELS: Record<HeatmapRange, string> = {
  today: "Today",
  week: "Week",
  month: "Month",
};

export function parseTimeRange(value: string | undefined, fallback: HeatmapRange = "today"): HeatmapRange {
  if (value === "today" || value === "week" || value === "month") {
    return value;
  }
  return fallback;
}

export function getDateRangeBounds(
  asOf: string,
  range: HeatmapRange
): { startDate: string; endDate: string; days: number } {
  const span = range === "today" ? 0 : range === "week" ? 6 : 29;
  return {
    startDate: shiftDate(asOf, -span),
    endDate: asOf,
    days: span + 1,
  };
}

export function isDateInRange(date: string | null | undefined, startDate: string, endDate: string): boolean {
  if (!date || !isIsoDate(date)) return false;
  return date >= startDate && date <= endDate;
}

export function buildRangeQuery(
  basePath: string,
  range: HeatmapRange,
  preserveParams?: Record<string, string | undefined>
): string {
  const qs = new URLSearchParams();
  qs.set("range", range);
  if (preserveParams) {
    for (const key of ["date", "team", "source", "status"]) {
      const val = preserveParams[key]?.trim();
      if (val) {
        qs.set(key, val);
      }
    }
  }
  return `${basePath}?${qs.toString()}`;
}

