import type { CallRecord, CommitmentEvent, Evidence, UpdateRow } from "./types";

function formatShortDayMonth(iso: string): string {
  const parts = iso.split("-");
  if (parts.length !== 3) return iso;
  const d = new Date(Date.UTC(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2])));
  return d.toLocaleDateString("en-GB", { day: "numeric", month: "short", timeZone: "UTC" });
}

export type DatedPoint = {
  date: string;
  value: number;
};

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/;

const COMMITMENT_STATUS_LEVEL: Record<string, number> = {
  blocked: 0,
  delayed: 0,
  not_completed: 0,
  open: 1,
  in_progress: 2,
  reported_done: 3,
  completed: 3,
  verified: 4,
};

const COMMITMENT_LEVEL_LABEL: Record<number, string> = {
  0: "blocked",
  1: "open",
  2: "in progress",
  3: "reported done",
  4: "verified",
};

export function isIsoDateString(value: string | null | undefined): value is string {
  return typeof value === "string" && ISO_DATE_RE.test(value);
}

/**
 * Normalizes dated points by filtering invalid dates/values, deduplicating by ISO date
 * (keeping the last entry per date), and sorting ascending by ISO date without fabricating gaps.
 */
export function normalizeDatedPoints(points: readonly DatedPoint[]): DatedPoint[] {
  const byDate = new Map<string, number>();
  for (const point of points) {
    if (!isIsoDateString(point.date)) continue;
    if (typeof point.value !== "number" || !Number.isFinite(point.value)) continue;
    byDate.set(point.date, point.value);
  }
  return Array.from(byDate.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([date, value]) => ({ date, value }));
}

export function bucketUpdatesByDate(
  updates: readonly UpdateRow[],
  options?: { employeeIds?: ReadonlySet<number>; upToDate?: string },
): { updatesReceived: DatedPoint[]; activeBlockers: DatedPoint[] } {
  const counts = new Map<string, { updates: number; blockers: number }>();
  const employeeIds = options?.employeeIds;
  const upToDate = isIsoDateString(options?.upToDate) ? options?.upToDate : undefined;

  for (const row of updates) {
    if (!isIsoDateString(row.update_date)) continue;
    if (upToDate && row.update_date > upToDate) continue;
    if (employeeIds && !employeeIds.has(row.employee_id)) continue;

    const current = counts.get(row.update_date) ?? { updates: 0, blockers: 0 };
    current.updates += 1;
    current.blockers += Array.isArray(row.blockers) ? row.blockers.length : 0;
    counts.set(row.update_date, current);
  }

  const dates = Array.from(counts.keys()).sort((a, b) => a.localeCompare(b));
  return {
    updatesReceived: dates.map((date) => ({ date, value: counts.get(date)!.updates })),
    activeBlockers: dates.map((date) => ({ date, value: counts.get(date)!.blockers })),
  };
}

export function bucketEvidenceByDate(evidence: readonly Evidence[]): DatedPoint[] {
  const counts = new Map<string, number>();
  for (const item of evidence) {
    if (!isIsoDateString(item.update_date)) continue;
    counts.set(item.update_date, (counts.get(item.update_date) ?? 0) + 1);
  }
  return Array.from(counts.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([date, value]) => ({ date, value }));
}

export function bucketCallsByDate(calls: readonly CallRecord[]): {
  volume: DatedPoint[];
  avgDuration: DatedPoint[];
} {
  const volumeMap = new Map<string, number>();
  const durationMap = new Map<string, { sum: number; count: number }>();

  for (const call of calls) {
    if (!isIsoDateString(call.call_date)) continue;
    volumeMap.set(call.call_date, (volumeMap.get(call.call_date) ?? 0) + 1);

    if (typeof call.duration_seconds === "number" && Number.isFinite(call.duration_seconds)) {
      const agg = durationMap.get(call.call_date) ?? { sum: 0, count: 0 };
      agg.sum += call.duration_seconds;
      agg.count += 1;
      durationMap.set(call.call_date, agg);
    }
  }

  const volume = Array.from(volumeMap.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([date, value]) => ({ date, value }));

  const avgDuration = Array.from(durationMap.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([date, agg]) => ({ date, value: Math.round(agg.sum / agg.count) }));

  return { volume, avgDuration };
}

export function bucketCommitmentEventsByDate(
  events: readonly CommitmentEvent[] | null | undefined,
): DatedPoint[] {
  if (!events || events.length === 0) return [];

  const sorted = [...events]
    .filter((e) => isIsoDateString(e.day))
    .sort((a, b) => {
      const dayCmp = (a.day ?? "").localeCompare(b.day ?? "");
      if (dayCmp !== 0) return dayCmp;
      const createdCmp = (a.created_at ?? "").localeCompare(b.created_at ?? "");
      if (createdCmp !== 0) return createdCmp;
      return a.id - b.id;
    });

  const byDate = new Map<string, number>();
  for (const event of sorted) {
    if (!isIsoDateString(event.day)) continue;
    const level = COMMITMENT_STATUS_LEVEL[event.status] ?? 1;
    byDate.set(event.day, level);
  }

  return Array.from(byDate.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([date, value]) => ({ date, value }));
}

export function formatCommitmentLevel(level: number): string {
  return COMMITMENT_LEVEL_LABEL[level] ?? String(level);
}

export function describeTrend(
  points: readonly DatedPoint[],
  metricLabel: string,
  options?: { unit?: string; formatValue?: (value: number) => string },
): string {
  const normalized = normalizeDatedPoints(points);
  if (normalized.length < 2) return metricLabel;

  const first = normalized[0];
  const last = normalized[normalized.length - 1];
  const fmt = (v: number) => {
    if (options?.formatValue) return options.formatValue(v);
    if (!options?.unit) return String(v);
    return options.unit === "s" ? `${v}s` : `${v} ${options.unit}`;
  };

  const span = `${normalized.length} days (${formatShortDayMonth(first.date)} to ${formatShortDayMonth(last.date)})`;
  if (last.value > first.value) {
    return `${metricLabel} trending up from ${fmt(first.value)} to ${fmt(last.value)} across ${span}`;
  }
  if (last.value < first.value) {
    return `${metricLabel} trending down from ${fmt(first.value)} to ${fmt(last.value)} across ${span}`;
  }
  return `${metricLabel} steady at ${fmt(last.value)} across ${span}`;
}
